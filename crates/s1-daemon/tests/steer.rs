use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::{StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId, TurnId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::AgentKind;
use s1_protocol::ops::{
    MessageSend, MessageSendParams, ProjectCreate, ProjectCreateParams, RunCancel, SettingsUpdate,
    ThreadCreate, ThreadCreateParams, ThreadRef, ThreadSubscribe, ThreadSubscribeParams,
    ThreadSubscription, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::EventFrame;
use s1_protocol::settings::{ChatDefaults, FollowUp, SettingsUpdateParams};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, Env,
    LaunchCommand, Provider, ProviderStatus, SessionConfig,
};
use s1_transport::Connection;
use tokio::sync::mpsc;

struct Driver {
    commands: mpsc::UnboundedReceiver<DriverCommand>,
    events: mpsc::UnboundedSender<DriverEvent>,
}

impl Driver {
    async fn next(&mut self) -> DriverCommand {
        tokio::time::timeout(Duration::from_secs(10), self.commands.recv())
            .await
            .expect("timed out waiting for a driver command")
            .expect("driver closed")
    }

    async fn until_set_mode(&mut self) -> Vec<DriverCommand> {
        let mut seen = Vec::new();
        loop {
            match self.next().await {
                DriverCommand::SetMode(_) => return seen,
                other => seen.push(other),
            }
        }
    }

    fn emit(&self, event: DriverEvent) {
        self.events.send(event).unwrap();
    }

    fn end_turn(&self, stop: StopReason) {
        self.emit(DriverEvent::TurnEnded {
            stop,
            failure: None,
            usage: Usage::default(),
        });
    }
}

struct ManualProvider {
    steer: bool,
    drivers: Mutex<mpsc::UnboundedSender<Driver>>,
}

impl Provider for ManualProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities {
            steer: self.steer,
            ..s1_protocol::model::Capabilities::native()
        }
    }

    fn start(&self, _config: SessionConfig) -> Start {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let _ = self.drivers.lock().unwrap().send(Driver {
            commands: command_rx,
            events: event_tx,
        });
        Box::pin(async move { Ok(DriverHandle { commands, events }) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::default() })
    }
}

struct Harness {
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    drivers: mpsc::UnboundedReceiver<Driver>,
    thread: ThreadId,
    _dir: tempfile::TempDir,
}

async fn harness(steer: bool) -> Harness {
    let (driver_tx, drivers) = mpsc::unbounded_channel();
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("man", "Manual", AgentKind::Fake, "man")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Fake,
            Arc::new(ManualProvider {
                steer,
                drivers: Mutex::new(driver_tx),
            }),
        ),
    );
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("steer").await.unwrap();
    client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            defaults: Some(ChatDefaults {
                follow_up: Some(FollowUp::Steer),
                ..ChatDefaults::default()
            }),
            ..SettingsUpdateParams::default()
        })
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
        })
        .await
        .unwrap();
    let thread = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id,
            agent_id: "man".into(),
            title: Some("steer".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    Harness {
        client,
        events,
        drivers,
        thread: thread.thread_id,
        _dir: dir,
    }
}

impl Harness {
    async fn send(&self, text: &str) {
        self.send_with(text, None).await;
    }

    async fn send_with(&self, text: &str, follow_up: Option<FollowUp>) {
        self.client
            .request::<MessageSend>(&MessageSendParams {
                follow_up,
                title_seed: None,
                thread_id: self.thread.clone(),
                client_msg_id: ClientMsgId::new(),
                text: text.into(),
                fresh_context: false,
                context: None,
                attachments: Vec::new(),
            })
            .await
            .unwrap();
    }

    async fn driver(&mut self) -> Driver {
        tokio::time::timeout(Duration::from_secs(10), self.drivers.recv())
            .await
            .expect("timed out waiting for a driver")
            .expect("provider dropped")
    }

    async fn fence(&self, mode: PermissionMode) {
        self.client
            .request::<ThreadUpdate>(&ThreadUpdateParams {
                permission_mode: Some(mode),
                ..ThreadUpdateParams::new(self.thread.clone())
            })
            .await
            .unwrap();
    }

    async fn event(&mut self, pick: impl Fn(&ThreadEvent) -> bool) -> ThreadEvent {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let frame = self.events.recv().await.expect("stream closed");
                if let Some((_, event)) = frame.thread_event()
                    && pick(&event)
                {
                    return event;
                }
            }
        })
        .await
        .expect("timed out waiting for thread event")
    }

    async fn turn_started(&mut self) -> TurnId {
        match self
            .event(|e| matches!(e, ThreadEvent::TurnStarted { .. }))
            .await
        {
            ThreadEvent::TurnStarted { turn_id, .. } => turn_id,
            _ => unreachable!(),
        }
    }

    async fn user_msg_turn(&mut self, wanted: &str) -> TurnId {
        let wanted = wanted.to_owned();
        match self
            .event(move |e| {
                matches!(e, ThreadEvent::UserMsg { item }
                    if item.status == s1_protocol::item::ItemStatus::Completed && matches!(&item.body, ItemBody::UserMsg { text, .. } if *text == wanted))
            })
            .await
        {
            ThreadEvent::UserMsg { item } => item.turn_id,
            _ => unreachable!(),
        }
    }
}

fn prompt(text: &str) -> DriverCommand {
    DriverCommand::Prompt {
        wake: false,
        text: text.into(),
        attachments: Vec::new(),
    }
}

#[tokio::test]
async fn message_typed_after_stop_waits_for_the_next_turn() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    assert_eq!(driver.next().await, prompt("first"));
    let first = h.turn_started().await;
    h.client
        .request::<RunCancel>(&ThreadRef {
            thread_id: h.thread.clone(),
        })
        .await
        .unwrap();
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    h.send("second").await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert_eq!(driver.until_set_mode().await, Vec::new());
    let snapshot = h
        .client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: h.thread.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let ThreadSubscription::Snapshot { items, .. } = snapshot else {
        panic!("expected a full snapshot")
    };
    assert!(
        items
            .iter()
            .any(|item| item.status == s1_protocol::item::ItemStatus::Pending
                && matches!(&item.body, ItemBody::UserMsg { text, .. } if text == "second"))
    );
    driver.end_turn(StopReason::Cancelled);
    assert_eq!(driver.next().await, prompt("second"));
    let second = h.user_msg_turn("second").await;
    assert_ne!(second, first);
}

#[tokio::test]
async fn rejected_steer_is_sent_as_the_next_prompt() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    assert_eq!(driver.next().await, prompt("first"));
    let first = h.turn_started().await;
    h.send("steer me").await;
    assert_eq!(h.user_msg_turn("steer me").await, first);
    assert_eq!(driver.next().await, prompt("steer me"));
    let attachment = s1_provider::SavedAttachment {
        attachment: serde_json::from_value(serde_json::json!({"id":"file-1","type":"file","name":"a.txt","mimeType":"text/plain","sizeBytes":1})).unwrap(),
        path: None,
    };
    driver.emit(DriverEvent::SteerRejected {
        attachments: vec![attachment.clone()],
        text: "steer me".into(),
    });
    driver.end_turn(StopReason::EndTurn);
    assert_eq!(
        driver.next().await,
        DriverCommand::Prompt {
            wake: false,
            text: "steer me".into(),
            attachments: vec![attachment]
        }
    );
    let next = h.turn_started().await;
    assert_ne!(next, first);
}

#[tokio::test]
async fn unsupported_steering_preserves_follow_up_as_a_separate_turn() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    assert_eq!(driver.next().await, prompt("first"));
    let first = h.turn_started().await;
    h.send("second").await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert!(driver.until_set_mode().await.is_empty());
    driver.end_turn(StopReason::EndTurn);
    assert_eq!(driver.next().await, prompt("second"));
    assert_ne!(h.user_msg_turn("second").await, first);
}

#[tokio::test]
async fn a_single_steer_passes_a_queued_message_without_changing_its_destination() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    assert_eq!(driver.next().await, prompt("first"));
    let first = h.turn_started().await;
    h.send_with("later", Some(FollowUp::Queue)).await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert!(driver.until_set_mode().await.is_empty());
    h.send_with("now", Some(FollowUp::Steer)).await;
    assert_eq!(driver.next().await, prompt("now"));
    assert_eq!(h.user_msg_turn("now").await, first);
    driver.end_turn(StopReason::EndTurn);
    assert_eq!(driver.next().await, prompt("later"));
    assert_ne!(h.user_msg_turn("later").await, first);
}
