use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::event::{DeltaChannel, EnvEvent, StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::AgentKind;
use s1_protocol::model::ThreadStatus;
use s1_protocol::ops::{
    EnvSubscribe, Hello, MessageAccepted, MessageDispatch, MessageDispatchParams, MessageSend,
    MessageSendParams, ProjectCreate, ProjectCreateParams, QuestionAnswer, QuestionAnswerParams,
    QuestionDismiss, QuestionDismissParams, RunCancel, SettingsGet, SettingsUpdate, ThreadCreate,
    ThreadCreateParams, ThreadRef, ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription,
    ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::{EventFrame, Op, Request, ServerMessage};
use s1_protocol::settings::{ChatDefaults, FollowUp, SettingsUpdateParams};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, Env,
    LaunchCommand, Prompt, Provider, ProviderStatus, SessionConfig, TurnOptions,
};
use s1_transport::Connection;
use tokio::sync::{Semaphore, mpsc};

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

    async fn prompted(&mut self, text: &str) -> Prompt {
        match self.next().await {
            DriverCommand::Prompt(prompt) if prompt.text == text && !prompt.wake => prompt,
            other => panic!("expected the prompt {text:?}, got {other:?}"),
        }
    }

    async fn configured(&mut self, model: &str) {
        match self.next().await {
            DriverCommand::Configure(options) if options.model.as_deref() == Some(model) => {}
            other => panic!("expected the model {model:?}, got {other:?}"),
        }
    }

    fn emit(&self, event: DriverEvent) {
        self.events.send(event).unwrap();
    }

    fn reject(&self, prompt: Prompt) {
        self.emit(DriverEvent::SteerRejected(prompt));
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
    starts: Arc<Semaphore>,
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
        let starts = self.starts.clone();
        Box::pin(async move {
            drop(starts.acquire().await);
            Ok(DriverHandle { commands, events })
        })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::default() })
    }
}

struct Harness {
    engine: Arc<Engine>,
    starts: Arc<Semaphore>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    drivers: mpsc::UnboundedReceiver<Driver>,
    thread: ThreadId,
    _dir: tempfile::TempDir,
}

async fn harness(steer: bool) -> Harness {
    harness_with(steer, Store::open_in_memory().unwrap()).await
}

async fn harness_with(steer: bool, store: Store) -> Harness {
    let (driver_tx, drivers) = mpsc::unbounded_channel();
    let starts = Arc::new(Semaphore::new(1));
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty()
                .with(AgentSpec::new("man", "Manual", AgentKind::Fake, "man"))
                .with(AgentSpec::new("alt", "Alternate", AgentKind::Fake, "alt")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Fake,
            Arc::new(ManualProvider {
                steer,
                starts: starts.clone(),
                drivers: Mutex::new(driver_tx),
            }),
        ),
    );
    let engine = Engine::new(Arc::new(store), launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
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
            tracked_folders: Vec::new(),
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
        engine,
        starts,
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

    async fn dispatch(&self, text: &str, configuration: u64, fresh_context: bool) {
        self.try_dispatch(text, configuration, fresh_context)
            .await
            .unwrap();
    }

    async fn try_dispatch(
        &self,
        text: &str,
        configuration: u64,
        fresh_context: bool,
    ) -> Result<MessageAccepted, s1_protocol::RpcError> {
        self.client
            .request::<MessageDispatch>(&MessageDispatchParams {
                transition: None,
                configuration,
                message: MessageSendParams {
                    follow_up: None,
                    title_seed: None,
                    thread_id: self.thread.clone(),
                    client_msg_id: ClientMsgId::new(),
                    text: text.into(),
                    fresh_context,
                    context: None,
                    attachments: Vec::new(),
                },
            })
            .await
    }

    fn change_elsewhere(&self, mode: PermissionMode) {
        let patch = ThreadUpdateParams {
            permission_mode: Some(mode),
            ..ThreadUpdateParams::new(self.thread.clone())
        };
        self.engine
            .store()
            .update_thread(&patch, Some("another device"), 1)
            .unwrap();
    }

    fn switch(
        &self,
        text: &str,
        agent: &str,
        model: &str,
        follow_up: FollowUp,
        running: Option<&TurnId>,
    ) -> Request {
        request::<MessageDispatch>(
            text,
            serde_json::json!({
                "thread_id":self.thread, "client_msg_id":format!("cm_{text}"), "configuration":0,
                "text":text, "follow_up":follow_up,
                "transition":{"selection":{"agent_id":agent,"model_id":model},"replace_turn":running}
            }),
        )
    }

    fn model(&self) -> Option<String> {
        self.engine.store().thread(&self.thread).unwrap().model_id
    }

    async fn handoffs(&self) -> Vec<(String, String)> {
        let items = self.items().await.into_iter();
        items
            .filter_map(|item| match item.body {
                ItemBody::ContextReset { handoff, .. } => handoff,
                _ => None,
            })
            .map(|pair| (pair.from.model_id, pair.to.model_id))
            .collect()
    }

    fn queued(&self) -> Vec<s1_daemon::store::QueuedMessage> {
        self.engine.store().queued(&self.thread).unwrap()
    }

    fn queue_change(&self, item: &s1_protocol::ids::ItemId, action: &str) -> Request {
        request::<s1_protocol::ops::QueueUpdate>(
            action,
            serde_json::json!({
                "thread_id":self.thread, "item_id":item, "action":action, "text":"revised"
            }),
        )
    }

    async fn cancel(&self, turn: &TurnId) {
        self.client
            .request::<s1_protocol::ops::CancelTurn>(&s1_protocol::ops::CancelTurnParams {
                thread_id: self.thread.clone(),
                turn_id: turn.clone(),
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

    async fn archive(&self) {
        self.client
            .request::<ThreadUpdate>(&ThreadUpdateParams {
                archived: Some(true),
                ..ThreadUpdateParams::new(self.thread.clone())
            })
            .await
            .unwrap();
    }

    async fn raw(&self, buffer: usize) -> Connection {
        let (near, far) = tokio::io::duplex(buffer);
        tokio::spawn(handle_connection(self.engine.clone(), Connection::new(far)));
        let mut conn = Connection::new(near);
        let hello = serde_json::json!({
            "version": s1_protocol::PROTOCOL_VERSION, "client_name": "test", "client_version": "test"
        });
        conn.send_json(&request::<Hello>("hello", hello))
            .await
            .unwrap();
        answer(&mut conn).await;
        conn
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

    async fn items(&self) -> Vec<Item> {
        let subscribed = self
            .client
            .request::<ThreadSubscribe>(&ThreadSubscribeParams {
                thread_id: self.thread.clone(),
                after_seq: None,
            })
            .await
            .unwrap();
        match subscribed {
            ThreadSubscription::Snapshot { items, .. } => items,
            ThreadSubscription::Catchup { .. } => panic!("expected a full snapshot"),
        }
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

    async fn turn_failed(&mut self) {
        self.event(|event| {
            matches!(event, ThreadEvent::TurnEnded { stop_reason, .. } if *stop_reason == StopReason::Failed)
        })
        .await;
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

fn request<O: Op>(id: impl Into<String>, params: serde_json::Value) -> Request {
    Request {
        id: id.into(),
        op: O::NAME.into(),
        params,
    }
}

async fn prompt_reply<T>(reply: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), reply)
        .await
        .expect("the reply waits for the agent to start")
}

async fn answer(conn: &mut Connection) -> serde_json::Value {
    match conn.recv_json().await.unwrap().expect("the daemon hung up") {
        ServerMessage::Response(reply) => reply.into_result().unwrap(),
        ServerMessage::Event(frame) => panic!("unexpected event {frame:?}"),
    }
}

#[tokio::test]
async fn message_typed_after_stop_waits_for_the_next_turn() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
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
    assert!(
        h.items()
            .await
            .iter()
            .any(|item| item.status == s1_protocol::item::ItemStatus::Pending
                && matches!(&item.body, ItemBody::UserMsg { text, .. } if text == "second"))
    );
    driver.end_turn(StopReason::Cancelled);
    driver.prompted("second").await;
    let second = h.user_msg_turn("second").await;
    assert_ne!(second, first);
    h.client
        .request::<s1_protocol::ops::CancelTurn>(&s1_protocol::ops::CancelTurnParams {
            thread_id: h.thread.clone(),
            turn_id: first,
        })
        .await
        .unwrap();
    h.fence(PermissionMode::FullAccess).await;
    assert_eq!(driver.until_set_mode().await, Vec::new());
}

#[tokio::test]
async fn rejected_steer_is_sent_as_the_next_prompt() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    h.send("steer me").await;
    assert_eq!(h.user_msg_turn("steer me").await, first);
    let mut steer = driver.prompted("steer me").await;
    steer.attachments = vec![s1_provider::SavedAttachment {
        attachment: serde_json::from_value(serde_json::json!({"id":"file-1","type":"file","name":"a.txt","mimeType":"text/plain","sizeBytes":1})).unwrap(),
        path: None,
        text: None,
    }];
    driver.reject(steer.clone());
    driver.end_turn(StopReason::EndTurn);
    assert_eq!(driver.next().await, DriverCommand::Prompt(steer));
    let next = h.turn_started().await;
    assert_ne!(next, first);
}

#[tokio::test]
async fn a_rejected_steer_is_judged_by_its_own_settings_even_among_equal_texts() {
    for rejected in ["outdated", "current"] {
        let mut h = harness(true).await;
        h.send("first").await;
        let mut driver = h.driver().await;
        driver.prompted("first").await;
        h.dispatch("go on", 0, false).await;
        let outdated = driver.prompted("go on").await;
        h.change_elsewhere(PermissionMode::AutoAcceptEdits);
        h.dispatch("go on", 1, false).await;
        let current = driver.prompted("go on").await;
        assert_ne!(outdated, current);
        if rejected == "outdated" {
            driver.reject(outdated);
            driver.end_turn(StopReason::EndTurn);
            h.turn_failed().await;
        } else {
            driver.reject(current.clone());
            driver.end_turn(StopReason::EndTurn);
            assert!(driver.until_set_mode().await.is_empty());
            assert_eq!(driver.next().await, DriverCommand::Prompt(current));
        }
    }
}

#[tokio::test]
async fn a_steer_rejected_after_the_next_turn_began_is_still_checked() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.dispatch("steered", 0, false).await;
    let steered = driver.prompted("steered").await;
    h.send_with("second", Some(FollowUp::Queue)).await;
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("second").await;
    h.change_elsewhere(PermissionMode::AutoAcceptEdits);
    driver.reject(steered);
    driver.end_turn(StopReason::EndTurn);
    h.turn_failed().await;
    h.send("third").await;
    assert!(driver.until_set_mode().await.is_empty());
    driver.prompted("third").await;
}

#[tokio::test]
async fn an_outdated_steer_does_not_take_the_others_down_with_it() {
    for newest_first in [false, true] {
        let mut h = harness(true).await;
        h.send("first").await;
        let mut driver = h.driver().await;
        driver.prompted("first").await;
        h.dispatch("before", 0, false).await;
        let mut rejected = vec![driver.prompted("before").await];
        h.change_elsewhere(PermissionMode::AutoAcceptEdits);
        h.dispatch("after", 1, false).await;
        rejected.push(driver.prompted("after").await);
        if newest_first {
            rejected.reverse();
        }
        for prompt in rejected {
            driver.reject(prompt);
        }
        driver.end_turn(StopReason::EndTurn);
        assert!(driver.until_set_mode().await.is_empty());
        driver.prompted("after").await;
    }
}

#[tokio::test]
async fn a_steer_outdated_while_its_agent_restarts_leaves_the_others_alone() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.dispatch("outdated", 0, false).await;
    let outdated = driver.prompted("outdated").await;
    h.send("current").await;
    let current = driver.prompted("current").await;
    let starting = h.starts.clone().acquire_owned().await.unwrap();
    driver.reject(outdated);
    driver.reject(current.clone());
    driver.emit(DriverEvent::Exited {
        detail: "stopped".into(),
    });
    let mut driver = h.driver().await;
    h.change_elsewhere(PermissionMode::AutoAcceptEdits);
    drop(starting);
    assert!(driver.until_set_mode().await.is_empty());
    assert_eq!(driver.next().await, DriverCommand::Prompt(current));
}

#[tokio::test]
async fn a_refused_message_does_not_hold_up_the_next_one() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.dispatch("outdated", 0, false).await;
    h.change_elsewhere(PermissionMode::AutoAcceptEdits);
    h.dispatch("current", 1, false).await;
    driver.end_turn(StopReason::EndTurn);
    assert!(driver.until_set_mode().await.is_empty());
    driver.prompted("current").await;
}

#[tokio::test]
async fn a_message_to_an_archived_chat_brings_it_back_after_the_queued_ones() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.dispatch("queued", 0, false).await;
    h.archive().await;
    assert!(h.engine.store().thread(&h.thread).unwrap().archived);
    h.dispatch("late", 0, false).await;
    assert!(!h.engine.store().thread(&h.thread).unwrap().archived);
    driver.end_turn(StopReason::EndTurn);
    let mut driver = h.driver().await;
    driver.prompted("queued").await;
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("late").await;
}

#[tokio::test]
async fn a_queued_message_follows_the_settings_its_sender_changes_later() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.dispatch("second", 0, false).await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert!(driver.until_set_mode().await.is_empty());
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("second").await;
}

#[tokio::test]
async fn a_message_runs_with_the_settings_changed_while_its_agent_starts() {
    let mut h = harness(false).await;
    let starting = h.starts.clone().acquire_owned().await.unwrap();
    h.dispatch("first", 0, false).await;
    let mut driver = h.driver().await;
    h.client
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            permission_mode: Some(PermissionMode::ApprovalRequired),
            effort: Some("high".into()),
            ..ThreadUpdateParams::new(h.thread.clone())
        })
        .await
        .unwrap();
    drop(starting);
    assert_eq!(
        driver.next().await,
        DriverCommand::SetMode(PermissionMode::ApprovalRequired)
    );
    assert_eq!(
        driver.next().await,
        DriverCommand::Configure(TurnOptions {
            effort: Some("high".into()),
            ..TurnOptions::default()
        })
    );
    driver.prompted("first").await;
    driver.end_turn(StopReason::EndTurn);
    h.send("second").await;
    driver.prompted("second").await;
}

#[tokio::test]
async fn a_refused_message_leaves_the_conversation_of_the_agent_alone() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    driver.emit(DriverEvent::Ready {
        native_id: "native".into(),
    });
    h.dispatch("start over", 0, true).await;
    h.change_elsewhere(PermissionMode::AutoAcceptEdits);
    driver.end_turn(StopReason::EndTurn);
    let refused = h.user_msg_turn("start over").await;
    assert_ne!(refused, first);
    let ended = h
        .event(
            |event| matches!(event, ThreadEvent::TurnEnded { turn_id, .. } if *turn_id == refused),
        )
        .await;
    assert!(
        matches!(ended, ThreadEvent::TurnEnded { stop_reason, .. } if stop_reason == StopReason::Failed)
    );
    h.send("go on").await;
    assert!(driver.until_set_mode().await.is_empty());
    driver.prompted("go on").await;
    assert!(
        !h.items()
            .await
            .iter()
            .any(|item| matches!(item.body, ItemBody::ContextReset { .. }))
    );
}

#[tokio::test]
async fn unsupported_steering_preserves_follow_up_as_a_separate_turn() {
    let mut h = harness(false).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    h.send("second").await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert!(driver.until_set_mode().await.is_empty());
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("second").await;
    assert_ne!(h.user_msg_turn("second").await, first);
}

#[tokio::test]
async fn a_single_steer_passes_a_queued_message_without_changing_its_destination() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    h.send_with("later", Some(FollowUp::Queue)).await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    assert!(driver.until_set_mode().await.is_empty());
    h.send_with("now", Some(FollowUp::Steer)).await;
    driver.prompted("now").await;
    assert_eq!(h.user_msg_turn("now").await, first);
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("later").await;
    assert_ne!(h.user_msg_turn("later").await, first);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipelined_messages_keep_wire_order_in_a_busy_thread() {
    let mut h = harness(false).await;
    h.send("start").await;
    let mut driver = h.drivers.recv().await.unwrap();
    driver.prompted("start").await;
    let mut conn = h.raw(65536).await;
    for i in 0..32 {
        let message = serde_json::json!({
            "thread_id": h.thread, "client_msg_id": format!("cm_pipe_{i}"), "text": i.to_string()
        });
        conn.send_json(&request::<MessageSend>(i.to_string(), message))
            .await
            .unwrap();
    }
    for _ in 0..32 {
        answer(&mut conn).await;
    }
    let queued = h.engine.store().queued(&h.thread).unwrap();
    assert_eq!(
        queued.into_iter().map(|m| m.text).collect::<Vec<_>>(),
        (0..32).map(|i| i.to_string()).collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_and_settings_changes_of_one_connection_apply_in_the_order_they_were_sent() {
    let mut h = harness(false).await;
    h.send("start").await;
    let mut driver = h.drivers.recv().await.unwrap();
    driver.prompted("start").await;
    let mut conn = h.raw(65536).await;
    for i in 0..16 {
        let mode = [PermissionMode::AutoAcceptEdits, PermissionMode::FullAccess][i % 2];
        let message = serde_json::json!({
            "thread_id": h.thread, "client_msg_id": format!("cm_order_{i}"), "text": i.to_string(),
            "configuration": i
        });
        let change = serde_json::json!({"thread_id": h.thread, "permission_mode": mode});
        conn.send_json(&request::<MessageDispatch>(format!("send-{i}"), message))
            .await
            .unwrap();
        conn.send_json(&request::<ThreadUpdate>(format!("change-{i}"), change))
            .await
            .unwrap();
    }
    for _ in 0..32 {
        answer(&mut conn).await;
    }
    let queued = h.engine.store().queued(&h.thread).unwrap();
    assert_eq!(
        queued.into_iter().map(|m| m.text).collect::<Vec<_>>(),
        (0..16).map(|i| i.to_string()).collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_burst_of_settings_changes_is_applied_completely() {
    let h = harness(false).await;
    let mut conn = h.raw(65536).await;
    for i in 0..200 {
        let change = serde_json::json!({"thread_id": h.thread, "title": format!("title {i}")});
        conn.send_json(&request::<ThreadUpdate>(i.to_string(), change))
            .await
            .unwrap();
    }
    for _ in 0..200 {
        answer(&mut conn).await;
    }
    let thread = h.engine.store().thread(&h.thread).unwrap();
    assert_eq!(thread.title, "title 199");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_congested_connection_answers_late_instead_of_closing() {
    let h = harness(false).await;
    let mut conn = h.raw(4096).await;
    conn.send_json(&request::<EnvSubscribe>("env", serde_json::json!({})))
        .await
        .unwrap();
    answer(&mut conn).await;
    let mut changes = h.engine.hub().subscribe_env();
    let thread = h.engine.store().thread(&h.thread).unwrap();
    for _ in 0..512 {
        h.engine.hub().thread_upserted(&thread);
    }
    let (mut writer, mut reader) = conn.split();
    let thread = serde_json::json!({"thread_id": h.thread});
    writer
        .send_json(&request::<ThreadSubscribe>("opened", thread))
        .await
        .unwrap();
    for i in 0..200 {
        writer
            .send_json(&request::<SettingsGet>(
                i.to_string(),
                serde_json::json!({}),
            ))
            .await
            .unwrap();
    }
    let pin = serde_json::json!({"thread_id": h.thread, "pinned": true});
    writer
        .send_json(&request::<ThreadUpdate>("pin", pin))
        .await
        .unwrap();
    let pinned = async {
        loop {
            if let Some(EnvEvent::ThreadUpserted { thread }) =
                changes.recv().await.unwrap().env_event()
                && thread.organization.pinned_at.is_some()
            {
                return;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), pinned)
        .await
        .expect("the daemon stopped handling requests");
    h.send("sent while the line is full").await;
    let mut missing = 202;
    let mut opened = false;
    while missing > 0 {
        match reader
            .recv_json()
            .await
            .unwrap()
            .expect("the daemon hung up")
        {
            ServerMessage::Response(reply) => {
                opened |= reply.id == "opened";
                missing -= 1;
                reply.into_result().unwrap();
            }
            ServerMessage::Event(frame) => assert!(opened || frame.thread_event().is_none()),
        }
    }
}

#[tokio::test]
async fn repeated_launch_returns_one_thread_and_rejects_a_different_payload() {
    let mut h = harness(false).await;
    let project = h.engine.store().thread(&h.thread).unwrap().project_id;
    let mut req = s1_protocol::Request {
        id: "1".into(),
        op: "thread.launch".into(),
        params: serde_json::json!({
            "command_id":"cm_launch_test","project_id":project,"agent_id":"man","initial_message":"hello"
        }),
    };
    let (a, b) = tokio::join!(h.engine.handle(&req), h.engine.handle(&req));
    let thread = a.unwrap()["thread_id"].clone();
    assert!(thread.is_string());
    assert_eq!(thread, b.unwrap()["thread_id"]);
    let mut driver = h.driver().await;
    driver.prompted("hello").await;
    req.params["initial_message"] = "other".into();
    assert_eq!(
        h.engine.handle(&req).await.unwrap_err().code,
        s1_protocol::ErrorCode::AlreadyExists
    );
    assert_eq!(
        h.engine
            .store()
            .threads()
            .unwrap()
            .iter()
            .filter(|t| t.project_id == project && t.thread_id != h.thread)
            .count(),
        1
    );
}

#[tokio::test]
async fn guarded_dispatch_refuses_settings_changed_on_another_device() {
    let h = harness(false).await;
    h.fence(PermissionMode::AutoAcceptEdits).await;
    let req = s1_protocol::Request {
        id: "1".into(),
        op: "message.dispatch".into(),
        params: serde_json::json!({
            "thread_id":h.thread,"client_msg_id":"cm_dispatch_test","text":"hello","configuration":0
        }),
    };
    assert_eq!(
        h.engine.handle(&req).await.unwrap_err().code,
        ErrorCode::ThreadChanged
    );
    assert!(h.engine.store().queued(&h.thread).unwrap().is_empty());
}

#[tokio::test]
async fn a_queued_model_change_waits_for_the_running_turn_and_the_messages_before_it() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    h.send_with("earlier", Some(FollowUp::Queue)).await;
    let req = h.switch("next", "man", "second", FollowUp::Queue, Some(&first));
    let result = h.engine.handle(&req).await.unwrap();
    let later = h.switch("last", "man", "third", FollowUp::Queue, Some(&first));
    h.engine.handle(&later).await.unwrap();
    let retried = h.engine.handle(&req).await.unwrap();
    assert_eq!(retried["item_id"], result["item_id"]);
    assert_eq!(retried["duplicate"], true);
    assert_eq!(h.model(), None);
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("earlier").await;
    assert_eq!(h.model(), None);
    driver.end_turn(StopReason::EndTurn);
    driver.configured("second").await;
    driver.prompted("next").await;
    assert_ne!(first, h.user_msg_turn("next").await);
    driver.end_turn(StopReason::EndTurn);
    driver.configured("third").await;
    driver.prompted("last").await;
    assert_eq!(
        h.handoffs().await,
        [("", "second"), ("second", "third")].map(|(from, to)| (from.to_owned(), to.to_owned()))
    );
}

#[tokio::test]
async fn a_steered_model_change_joins_the_running_turn() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    let req = h.switch("next", "man", "second", FollowUp::Steer, Some(&first));
    h.engine.handle(&req).await.unwrap();
    driver.configured("second").await;
    driver.prompted("next").await;
    assert_eq!(h.user_msg_turn("next").await, first);
    assert_eq!(h.model().as_deref(), Some("second"));
    assert_eq!(h.handoffs().await, [(String::new(), "second".to_owned())]);
}

#[tokio::test]
async fn a_steer_to_another_agent_waits_for_its_own_turn() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    let req = h.switch("next", "alt", "second", FollowUp::Steer, Some(&first));
    h.engine.handle(&req).await.unwrap();
    let entry = h.queued().remove(0);
    let steer = request::<s1_protocol::ops::QueueUpdate>(
        "steer",
        serde_json::json!({
            "thread_id":h.thread, "item_id":entry.item_id, "action":"steer", "target":first
        }),
    );
    assert_eq!(
        h.engine.handle(&steer).await.unwrap_err().code,
        ErrorCode::ThreadBusy
    );
    driver.end_turn(StopReason::EndTurn);
    let mut other = h.driver().await;
    let DriverCommand::Prompt(prompt) = other.next().await else {
        panic!("missing handoff prompt")
    };
    assert!(prompt.text.ends_with("next"));
    assert_eq!(h.user_msg_turn("next").await, entry.turn_id);
}

#[tokio::test]
async fn a_queued_model_change_can_be_edited_steered_or_dropped() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    for (text, model) in [("dropped", "second"), ("draft", "third")] {
        let req = h.switch(text, "man", model, FollowUp::Queue, Some(&first));
        h.engine.handle(&req).await.unwrap();
    }
    let selections = |h: &Harness| -> Vec<Option<String>> {
        let entries = h.queued().into_iter();
        entries
            .map(|entry| entry.transition.map(|change| change.handoff.to.model_id))
            .collect()
    };
    let [dropped, draft] = &h.queued()[..] else {
        panic!("expected two queued messages")
    };
    for change in [
        h.queue_change(&dropped.item_id, "remove"),
        h.queue_change(&draft.item_id, "edit"),
    ] {
        h.engine.handle(&change).await.unwrap();
    }
    assert_eq!(selections(&h), [Some("third".to_owned())]);
    let mut steer = h.queue_change(&draft.item_id, "steer");
    steer.params["target"] = serde_json::json!(first);
    h.engine.handle(&steer).await.unwrap();
    driver.configured("third").await;
    driver.prompted("revised").await;
    assert_eq!(h.user_msg_turn("revised").await, first);
    assert_eq!(h.handoffs().await, [(String::new(), "third".to_owned())]);
}

#[tokio::test]
async fn stopping_a_turn_sends_the_queued_messages_in_order() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    h.send_with("second", Some(FollowUp::Queue)).await;
    h.send_with("third", Some(FollowUp::Queue)).await;
    let entry = h.queued().remove(0);
    let edit = h.queue_change(&entry.item_id, "edit");
    h.engine.handle(&edit).await.unwrap();
    h.cancel(&first).await;
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    driver.end_turn(StopReason::Cancelled);
    driver.prompted("revised").await;
    assert_eq!(h.user_msg_turn("revised").await, entry.turn_id);
    let send = h.queue_change(&entry.item_id, "send");
    assert_eq!(
        h.engine.handle(&send).await.unwrap_err().code,
        ErrorCode::AlreadyResolved
    );
    h.cancel(&entry.turn_id).await;
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    driver.end_turn(StopReason::Cancelled);
    driver.prompted("third").await;
    assert!(h.queued().is_empty());
}

#[tokio::test]
async fn queued_messages_can_be_changed_while_the_agent_is_still_starting() {
    let mut h = harness(true).await;
    let starting = h.starts.clone().acquire_owned().await.unwrap();
    h.send("first").await;
    let mut driver = h.driver().await;
    let first = h.turn_started().await;
    h.send_with("second", Some(FollowUp::Queue)).await;
    h.send_with("third", Some(FollowUp::Queue)).await;
    let entry = h.queued().remove(0);
    let remove = h.queue_change(&entry.item_id, "remove");
    prompt_reply(h.engine.handle(&remove)).await.unwrap();
    assert_eq!(h.queued().len(), 1);
    h.cancel(&first).await;
    drop(starting);
    driver.prompted("first").await;
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    driver.end_turn(StopReason::Cancelled);
    driver.prompted("third").await;
}

#[tokio::test]
async fn a_chat_with_queued_messages_can_be_deleted_while_its_agent_starts() {
    let mut h = harness(true).await;
    let _starting = h.starts.clone().acquire_owned().await.unwrap();
    h.send("first").await;
    let _driver = h.driver().await;
    h.turn_started().await;
    h.send_with("second", Some(FollowUp::Queue)).await;
    let delete = request::<s1_protocol::ops::ThreadDelete>(
        "delete",
        serde_json::json!({"thread_id":h.thread}),
    );
    prompt_reply(h.engine.handle(&delete)).await.unwrap();
    assert!(h.engine.store().thread(&h.thread).is_err());
    assert!(h.drivers.try_recv().is_err());
}

#[tokio::test]
async fn the_next_message_takes_a_waiting_one_along() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.send_with("waiting", Some(FollowUp::Queue)).await;
    let entry = h.queued().remove(0);
    let remove = h.queue_change(&entry.item_id, "remove");
    h.engine.handle(&remove).await.unwrap();
    driver.end_turn(StopReason::EndTurn);
    h.event(|event| matches!(event, ThreadEvent::TurnEnded { .. }))
        .await;
    let restore = h.queue_change(&entry.item_id, "restore");
    h.engine.handle(&restore).await.unwrap();
    assert!(h.engine.store().next_queued(&h.thread).unwrap().is_none());
    h.send("new").await;
    driver.prompted("waiting").await;
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("new").await;
}

#[tokio::test]
async fn a_removed_follow_up_comes_back_in_place_and_never_sends_itself_once_idle() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    h.turn_started().await;
    h.send_with("second", Some(FollowUp::Queue)).await;
    h.send_with("third", Some(FollowUp::Queue)).await;
    let queued = |h: &Harness| -> Vec<String> {
        let entries = h.engine.store().queued(&h.thread).unwrap();
        entries.into_iter().map(|entry| entry.text).collect()
    };
    let entries = h.engine.store().queued(&h.thread).unwrap();
    let thread_id = h.thread.clone();
    let change = |entry: usize, action: &str| Request {
        op: "message.queue.update".into(),
        id: action.into(),
        params: serde_json::json!({"thread_id":thread_id,"item_id":entries[entry].item_id,"action":action}),
    };
    h.engine.handle(&change(0, "remove")).await.unwrap();
    assert_eq!(queued(&h), ["third"]);
    h.engine.handle(&change(0, "restore")).await.unwrap();
    assert_eq!(queued(&h), ["second", "third"]);
    assert_eq!(
        h.engine
            .handle(&change(0, "restore"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::AlreadyResolved
    );
    h.engine.handle(&change(0, "remove")).await.unwrap();
    h.engine.handle(&change(1, "remove")).await.unwrap();
    driver.end_turn(StopReason::EndTurn);
    h.event(|event| matches!(event, ThreadEvent::TurnEnded { .. }))
        .await;
    h.engine.handle(&change(0, "restore")).await.unwrap();
    assert_eq!(queued(&h), ["second"]);
    assert!(h.engine.store().next_queued(&h.thread).unwrap().is_none());
    h.engine.handle(&change(0, "send")).await.unwrap();
    driver.prompted("second").await;
}

#[tokio::test]
async fn changing_agent_carries_history_only_after_the_last_explicit_clear() {
    let mut h = harness(false).await;
    h.send("before clear").await;
    let mut driver = h.driver().await;
    driver.prompted("before clear").await;
    driver.end_turn(StopReason::EndTurn);
    h.event(|event| matches!(event, ThreadEvent::TurnEnded { .. }))
        .await;
    h.dispatch("remember this", 0, true).await;
    let mut driver = h.driver().await;
    driver.prompted("remember this").await;
    let first = h.user_msg_turn("remember this").await;
    let req = request::<MessageDispatch>(
        "handoff",
        serde_json::json!({
            "thread_id":h.thread, "client_msg_id":"cm_handoff", "configuration":0,
            "text":"continue here",
            "transition":{"selection":{"agent_id":"alt","model_id":"new"},"replace_turn": first}
        }),
    );
    h.engine.handle(&req).await.unwrap();
    driver.end_turn(StopReason::EndTurn);
    let mut other = h.driver().await;
    let DriverCommand::Prompt(prompt) = other.next().await else {
        panic!("missing handoff prompt")
    };
    assert!(!prompt.text.contains("before clear"));
    assert_eq!(prompt.text.matches("remember this").count(), 1);
    assert_eq!(prompt.text.matches("continue here").count(), 1);
    assert!(prompt.text.ends_with("continue here"));
    let items = h.items().await;
    assert_eq!(items.iter().filter(|i| matches!(&i.body, ItemBody::ContextReset { handoff: Some(pair), .. } if pair.from.agent_id == "man" && pair.to.agent_id == "alt")).count(), 1);
    assert!(
        matches!(&items.last().unwrap().body, ItemBody::UserMsg { text, .. } if text == "continue here")
    );
}

#[tokio::test]
async fn a_queued_model_change_runs_with_the_permission_chosen_after_it() {
    let mut h = harness(true).await;
    h.send("start").await;
    let mut driver = h.driver().await;
    driver.prompted("start").await;
    let first = h.turn_started().await;
    let req = h.switch("next", "man", "other", FollowUp::Queue, Some(&first));
    h.engine.handle(&req).await.unwrap();
    h.fence(PermissionMode::ApprovalRequired).await;
    assert_eq!(
        driver.next().await,
        DriverCommand::SetMode(PermissionMode::ApprovalRequired)
    );
    driver.end_turn(StopReason::EndTurn);
    driver.configured("other").await;
    driver.prompted("next").await;
    let thread = h.engine.store().thread(&h.thread).unwrap();
    assert_eq!(thread.permission_mode, PermissionMode::ApprovalRequired);
    assert_eq!(thread.model_id.as_deref(), Some("other"));
}

#[tokio::test]
async fn a_queued_model_change_is_refused_after_a_change_on_another_device() {
    let mut h = harness(true).await;
    h.send("start").await;
    let mut driver = h.driver().await;
    driver.prompted("start").await;
    let first = h.turn_started().await;
    let req = h.switch("next", "man", "other", FollowUp::Queue, Some(&first));
    h.engine.handle(&req).await.unwrap();
    h.change_elsewhere(PermissionMode::ApprovalRequired);
    driver.end_turn(StopReason::EndTurn);
    h.turn_failed().await;
    assert_eq!(h.model(), None);
    assert!(h.handoffs().await.is_empty());
}

#[tokio::test]
async fn compression_never_steers_into_an_unfinished_answer() {
    let mut h = harness(true).await;
    h.send("start").await;
    let mut driver = h.driver().await;
    driver.prompted("start").await;
    let first = h.turn_started().await;
    h.send_with("/compact", Some(FollowUp::Steer)).await;
    driver.end_turn(StopReason::EndTurn);
    driver.prompted("/compact").await;
    assert_ne!(first, h.user_msg_turn("/compact").await);
}

#[tokio::test]
async fn a_message_sent_while_a_compact_command_runs_starts_its_own_turn() {
    for follow_up in [None, Some(FollowUp::Steer)] {
        let mut h = harness(true).await;
        h.send("/compact").await;
        let mut driver = h.driver().await;
        driver.prompted("/compact").await;
        let compaction = h.turn_started().await;
        h.send_with("next", follow_up).await;
        let queued = h.queued();
        assert_eq!(queued.len(), 1);
        let steer = request::<s1_protocol::ops::QueueUpdate>(
            "steer",
            serde_json::json!({
                "thread_id":h.thread, "item_id":queued[0].item_id, "action":"steer", "target":compaction
            }),
        );
        assert_eq!(
            h.engine.handle(&steer).await.unwrap_err().code,
            ErrorCode::ThreadBusy
        );
        driver.end_turn(StopReason::EndTurn);
        driver.prompted("next").await;
        assert_eq!(h.user_msg_turn("next").await, queued[0].turn_id);
        assert_ne!(queued[0].turn_id, compaction);
        h.send("steer me").await;
        driver.prompted("steer me").await;
        assert_eq!(h.user_msg_turn("steer me").await, queued[0].turn_id);
    }
}

#[tokio::test]
async fn a_steer_during_a_reply_neither_cuts_nor_repeats_it() {
    let mut h = harness(true).await;
    h.send("start").await;
    let mut driver = h.driver().await;
    driver.prompted("start").await;
    let text = |delta: &str| DriverEvent::Text {
        key: "reply".into(),
        channel: DeltaChannel::Message,
        delta: delta.into(),
    };
    driver.emit(text("The parser "));
    h.event(|e| matches!(e, ThreadEvent::AgentDelta { .. }))
        .await;
    h.send("and the tests").await;
    driver.prompted("and the tests").await;
    driver.emit(text("is fixed."));
    driver.emit(DriverEvent::TextDone {
        key: "reply".into(),
        channel: DeltaChannel::Message,
        text: Some("The parser is fixed.".into()),
    });
    driver.end_turn(StopReason::EndTurn);
    h.event(|e| matches!(e, ThreadEvent::TurnEnded { .. }))
        .await;
    let items = h.items().await;
    let said: Vec<_> = items
        .iter()
        .filter_map(|item| match &item.body {
            ItemBody::UserMsg { text, .. } | ItemBody::AgentMsg { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["start", "The parser is fixed.", "and the tests"]);
}

fn color_question() -> DriverEvent {
    DriverEvent::MessageQuestion {
        key: "call_ef".into(),
        questions: vec![s1_protocol::item::Question {
            id: "0".into(),
            header: "Question 1".into(),
            question: "Which color?".into(),
            options: Vec::new(),
            multi_select: false,
        }],
    }
}

impl Harness {
    async fn question(&mut self, status: ItemStatus) -> RequestId {
        match self
            .event(move |e| matches!(e, ThreadEvent::Item { item } if item.status == status && matches!(item.body, ItemBody::Question { by_message: true, .. })))
            .await
        {
            ThreadEvent::Item { item } => match item.body {
                ItemBody::Question { request_id, .. } => request_id,
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }

    async fn answer_blue(&self, request_id: &RequestId) -> Result<(), s1_protocol::RpcError> {
        self.client
            .request::<QuestionAnswer>(&QuestionAnswerParams {
                thread_id: self.thread.clone(),
                request_id: request_id.clone(),
                answers: [("0".to_owned(), vec!["Blue".to_owned()])].into(),
            })
            .await
            .map(|_| ())
    }

    async fn dismiss(&self, request_id: &RequestId) -> Result<(), s1_protocol::RpcError> {
        self.client
            .request::<QuestionDismiss>(&QuestionDismissParams {
                thread_id: self.thread.clone(),
                request_id: request_id.clone(),
            })
            .await
            .map(|_| ())
    }

    fn status(&self) -> ThreadStatus {
        self.engine.store().thread(&self.thread).unwrap().status
    }

    fn pending(&self) -> Option<RequestId> {
        let thread = self.engine.store().thread(&self.thread).unwrap();
        thread.pending_request.map(|request| request.request_id)
    }
}

#[tokio::test]
async fn a_question_answered_by_message_is_steered_into_its_turn() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    driver.emit(color_question());
    let request = h.question(ItemStatus::Pending).await;
    assert_eq!(h.status(), ThreadStatus::WaitingApproval);
    h.answer_blue(&request).await.unwrap();
    driver.prompted("Which color?\nBlue").await;
    assert_eq!(h.question(ItemStatus::Completed).await, request);
    assert_eq!(h.status(), ThreadStatus::Running);
}

#[tokio::test]
async fn a_question_answered_by_message_outlives_its_turn_and_its_answer_starts_the_next() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let first = h.turn_started().await;
    driver.emit(color_question());
    let request = h.question(ItemStatus::Pending).await;
    driver.end_turn(StopReason::EndTurn);
    h.event(|e| matches!(e, ThreadEvent::TurnEnded { .. }))
        .await;
    assert_eq!(h.status(), ThreadStatus::Completed);
    assert_eq!(h.pending(), Some(request.clone()));
    h.answer_blue(&request).await.unwrap();
    driver.prompted("Which color?\nBlue").await;
    assert_ne!(h.turn_started().await, first);
    assert!(
        !h.items().await.iter().any(
            |item| matches!(&item.body, ItemBody::UserMsg { text, .. } if text.contains("Blue"))
        )
    );
}

#[tokio::test]
async fn a_question_answered_by_message_can_be_dismissed_and_outlives_a_stop() {
    let mut h = harness(true).await;
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    driver.emit(color_question());
    let request = h.question(ItemStatus::Pending).await;
    driver.end_turn(StopReason::EndTurn);
    h.event(|e| matches!(e, ThreadEvent::TurnEnded { .. }))
        .await;
    h.dismiss(&request).await.unwrap();
    assert_eq!(h.question(ItemStatus::Cancelled).await, request);
    assert_eq!(h.status(), ThreadStatus::Completed);
    assert_eq!(h.pending(), None);
    assert_eq!(
        h.dismiss(&request).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    h.send("second").await;
    driver.prompted("second").await;
    driver.emit(color_question());
    let request = h.question(ItemStatus::Pending).await;
    h.client
        .request::<RunCancel>(&ThreadRef {
            thread_id: h.thread.clone(),
        })
        .await
        .unwrap();
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    driver.end_turn(StopReason::Cancelled);
    h.event(|e| matches!(e, ThreadEvent::TurnEnded { .. }))
        .await;
    assert_eq!(h.status(), ThreadStatus::Cancelled);
    assert_eq!(h.pending(), Some(request.clone()));
    h.answer_blue(&request).await.unwrap();
    driver.prompted("Which color?\nBlue").await;
}

struct FullDisk(rusqlite::Connection);

const REFUSED_WRITES: [(&str, &str); 3] = [
    ("turns", "UPDATE"),
    ("threads", "UPDATE"),
    ("thread_events", "INSERT"),
];

impl FullDisk {
    fn fill(database: &std::path::Path) -> Self {
        let conn = rusqlite::Connection::open(database).unwrap();
        for (table, write) in REFUSED_WRITES {
            conn.execute_batch(&format!(
                "CREATE TRIGGER full_{table} BEFORE {write} ON {table}
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END"
            ))
            .unwrap();
        }
        Self(conn)
    }

    fn free(self) {
        for (table, _) in REFUSED_WRITES {
            self.0
                .execute_batch(&format!("DROP TRIGGER full_{table}"))
                .unwrap();
        }
    }
}

impl Harness {
    async fn shown_end(&mut self, turn: &TurnId, wanted: ThreadStatus) {
        tokio::time::timeout(Duration::from_secs(10), async {
            let (mut ended, mut status) = (false, false);
            while !(ended && status) {
                let frame = self.events.recv().await.expect("stream closed");
                ended |= matches!(frame.thread_event(), Some((_, ThreadEvent::TurnEnded { turn_id, .. })) if turn_id == *turn);
                status |= matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted { thread }) if thread.status == wanted);
            }
        })
        .await
        .expect("timed out waiting for the end to show");
    }

    async fn stored_end(&mut self, turn: &TurnId) -> StopReason {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let frame = self.events.recv().await.expect("stream closed");
                if frame.seq > 0
                    && let Some((
                        _,
                        ThreadEvent::TurnEnded {
                            turn_id,
                            stop_reason,
                            ..
                        },
                    )) = frame.thread_event()
                    && turn_id == *turn
                {
                    return stop_reason;
                }
            }
        })
        .await
        .expect("timed out waiting for the saved turn end")
    }
}

#[tokio::test]
async fn a_turn_stopped_on_a_full_disk_ends_on_screen_and_is_saved_once_there_is_room() {
    let home = tempfile::tempdir().unwrap();
    let database = home.path().join("s1.db");
    let mut h = harness_with(true, Store::open(&database).unwrap()).await;
    h.client
        .request::<EnvSubscribe>(&serde_json::from_value(serde_json::json!({})).unwrap())
        .await
        .unwrap();
    h.send("first").await;
    let mut driver = h.driver().await;
    driver.prompted("first").await;
    let turn = h.turn_started().await;

    let disk = FullDisk::fill(&database);
    driver.emit(DriverEvent::TextDone {
        key: "reply".into(),
        channel: DeltaChannel::Message,
        text: Some("Half an answer".into()),
    });
    h.event(|event| matches!(event, ThreadEvent::AgentMsg { .. }))
        .await;
    h.cancel(&turn).await;
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
    driver.end_turn(StopReason::Cancelled);
    h.shown_end(&turn, ThreadStatus::Cancelled).await;
    assert_eq!(h.status(), ThreadStatus::Running);

    disk.free();
    assert_eq!(h.stored_end(&turn).await, StopReason::Cancelled);
    assert_eq!(h.status(), ThreadStatus::Cancelled);
    assert!(h.items().await.iter().any(|item| matches!(
        &item.body,
        ItemBody::AgentMsg { text } if text == "Half an answer"
    )));
    h.send("second").await;
    driver.prompted("second").await;
}

#[tokio::test]
async fn stopping_a_turn_that_nothing_works_on_any_more_closes_it() {
    let mut h = harness(true).await;
    let turn = TurnId::new();
    let store = h.engine.store();
    store
        .start_turn(&h.thread, &turn, s1_protocol::event::TurnTrigger::User, 1)
        .unwrap();
    store
        .set_status(&h.thread, ThreadStatus::Running, 1)
        .unwrap();
    h.cancel(&turn).await;
    assert_eq!(h.stored_end(&turn).await, StopReason::Cancelled);
    assert_eq!(h.status(), ThreadStatus::Cancelled);
}
