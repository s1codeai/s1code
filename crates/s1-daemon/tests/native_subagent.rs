use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::{DeltaChannel, EnvEvent, StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{ActionCode, CommandOutput, DelegationStatus, ItemBody, ItemStatus};
use s1_protocol::model::{AgentKind, CreationSource};
use s1_protocol::ops::{
    Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::EventFrame;
use s1_provider::{
    AgentRegistry, AgentSpec, ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Env, LaunchCommand, Provider, ProviderStatus, SessionConfig, SubagentUpdate,
};
use s1_transport::Connection;
use tokio::sync::mpsc;

type Log = Arc<Mutex<Vec<DriverCommand>>>;

struct ScriptedProvider {
    log: Log,
    configs: Arc<Mutex<Vec<SessionConfig>>>,
}

impl Provider for ScriptedProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities::native()
    }

    fn start(&self, config: SessionConfig) -> Start {
        self.configs.lock().unwrap().push(config);
        let log = self.log.clone();
        Box::pin(async move { Ok(driver(log)) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::default() })
    }
}

fn exec(status_output: &str, exit: Option<i32>) -> ItemBody {
    ItemBody::ExecCommand {
        command: "cargo test".into(),
        cwd: None,
        exit_code: exit,
        duration_ms: None,
        output: CommandOutput {
            head: status_output.into(),
            ..CommandOutput::default()
        },
    }
}

fn delegate(result: Option<&str>) -> ItemBody {
    ItemBody::Generic {
        viewed_image_path: None,
        action: ActionCode::Delegate,
        tool: "subAgent".into(),
        target: Some("Reviewer".into()),
        result: result.map(|r| serde_json::json!(r)),
    }
}

fn child(event: DriverEvent) -> DriverEvent {
    DriverEvent::subagent("sub", event)
}

fn ended(stop: StopReason) -> DriverEvent {
    DriverEvent::TurnEnded {
        stop,
        failure: None,
        usage: Usage::default(),
    }
}

fn driver(log: Log) -> DriverHandle {
    let (commands, mut rx) = mpsc::unbounded_channel::<DriverCommand>();
    let (tx, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _ = tx.send(DriverEvent::Ready {
            native_id: "parent-native".into(),
        });
        while let Some(command) = rx.recv().await {
            log.lock().unwrap().push(command.clone());
            match command {
                DriverCommand::Prompt { text, .. }
                    if text == "monitor" || text == "monitor-exit" =>
                {
                    let _ = tx.send(DriverEvent::BackgroundTasks(vec![
                        s1_provider::BackgroundTask {
                            task_id: "m1".into(),
                            kind: s1_protocol::task::BackgroundKind::Monitor,
                            description: Some("CI".into()),
                            command: None,
                            auto_awaited: false,
                            scheduled_at: None,
                        },
                    ]));
                    let _ = tx.send(ended(StopReason::EndTurn));
                    if text == "monitor-exit" {
                        let _ = tx.send(DriverEvent::Exited {
                            detail: "driver exited".into(),
                        });
                        break;
                    }
                }
                DriverCommand::Interrupt => {
                    let _ = tx.send(DriverEvent::BackgroundTasks(vec![]));
                }
                DriverCommand::Prompt { text, .. } if text.starts_with("background") => {
                    let wake = (text == "background-wake")
                        .then(|| {
                            [
                                DriverEvent::WakeStarted,
                                DriverEvent::TextDone {
                                    key: "wake-msg".into(),
                                    channel: DeltaChannel::Message,
                                    text: Some("The reviewer reported back".into()),
                                },
                                ended(StopReason::EndTurn),
                            ]
                        })
                        .into_iter()
                        .flatten();
                    for event in [
                        DriverEvent::Tool {
                            key: "sub".into(),
                            status: ItemStatus::Running,
                            body: delegate(None),
                            urgent: true,
                        },
                        DriverEvent::Subagent {
                            key: "sub".into(),
                            update: SubagentUpdate::Started {
                                title: Some("Reviewer".into()),
                                model: None,
                            },
                        },
                        DriverEvent::Subagent {
                            key: "sub".into(),
                            update: SubagentUpdate::Prompt("review in the background".into()),
                        },
                        DriverEvent::Tool {
                            key: "sub".into(),
                            status: ItemStatus::Completed,
                            body: delegate(Some("Async agent launched")),
                            urgent: true,
                        },
                        ended(StopReason::EndTurn),
                        child(DriverEvent::TextDone {
                            key: "child-msg".into(),
                            channel: DeltaChannel::Message,
                            text: Some("Background review done".into()),
                        }),
                        child(ended(StopReason::EndTurn)),
                    ]
                    .into_iter()
                    .chain(wake)
                    {
                        let hold = text == "background-held"
                            && matches!(event, DriverEvent::TurnEnded { .. });
                        let _ = tx.send(event);
                        if hold {
                            break;
                        }
                    }
                }
                DriverCommand::Prompt { text, .. } if text.starts_with("delegate") => {
                    let send = |event| {
                        let _ = tx.send(event);
                    };
                    send(DriverEvent::Tool {
                        key: "sub".into(),
                        status: ItemStatus::Running,
                        body: delegate(None),
                        urgent: true,
                    });
                    send(DriverEvent::Subagent {
                        key: "sub".into(),
                        update: SubagentUpdate::Started {
                            title: Some("Reviewer".into()),
                            model: None,
                        },
                    });
                    send(DriverEvent::Subagent {
                        key: "sub".into(),
                        update: SubagentUpdate::Prompt("review the parser".into()),
                    });
                    send(child(DriverEvent::Tool {
                        key: "child-exec".into(),
                        status: ItemStatus::Pending,
                        body: exec("", None),
                        urgent: true,
                    }));
                    send(child(DriverEvent::Approval(ApprovalRequest {
                        request_key: "child-request".into(),
                        tool_key: Some("child-exec".into()),
                        action: ActionCode::Execute,
                        title: None,
                        command: Some("cargo test".into()),
                        path: None,
                        cwd: None,
                        offers_session: false,
                        session_covers_kind: false,
                        always_ask: false,
                    })));
                }
                DriverCommand::Prompt { text, .. } => {
                    let _ = tx.send(DriverEvent::TextDone {
                        key: "follow".into(),
                        channel: DeltaChannel::Message,
                        text: Some(format!("seen {} chars", text.len())),
                    });
                    let _ = tx.send(ended(StopReason::EndTurn));
                }
                DriverCommand::Answer { request_key, .. } if request_key == "child-request" => {
                    for event in [
                        child(DriverEvent::Tool {
                            key: "child-exec".into(),
                            status: ItemStatus::Completed,
                            body: exec("test result: ok", Some(0)),
                            urgent: true,
                        }),
                        child(DriverEvent::TextDone {
                            key: "child-msg".into(),
                            channel: DeltaChannel::Message,
                            text: Some("Parser looks fine".into()),
                        }),
                        child(ended(StopReason::EndTurn)),
                        DriverEvent::Tool {
                            key: "sub".into(),
                            status: ItemStatus::Completed,
                            body: delegate(Some("Parser looks fine")),
                            urgent: true,
                        },
                        DriverEvent::TextDone {
                            key: "parent-msg".into(),
                            channel: DeltaChannel::Message,
                            text: Some("The reviewer is done".into()),
                        },
                        ended(StopReason::EndTurn),
                    ] {
                        let _ = tx.send(event);
                    }
                }
                DriverCommand::Shutdown => break,
                _ => {}
            }
        }
    });
    DriverHandle { commands, events }
}

struct Harness {
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    log: Log,
    configs: Arc<Mutex<Vec<SessionConfig>>>,
    thread: ThreadId,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let log: Log = Arc::default();
    let configs = Arc::default();
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("nat", "Native", AgentKind::Codex, "nat")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Codex,
            Arc::new(ScriptedProvider {
                log: log.clone(),
                configs: Arc::clone(&configs),
            }),
        ),
    );
    let engine = Engine::new(store.clone(), launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("native-subagent").await.unwrap();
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
            agent_id: "nat".into(),
            title: Some("parent".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    Harness {
        store,
        client,
        events,
        log,
        configs,
        thread: thread.thread_id,
        _dir: dir,
    }
}

impl Harness {
    async fn send(&self, thread: &ThreadId, text: &str) {
        self.client
            .request::<MessageSend>(&MessageSendParams {
                thread_id: thread.clone(),
                client_msg_id: ClientMsgId::new(),
                text: text.into(),
                fresh_context: false,
                context: None,
                attachments: Vec::new(),
            })
            .await
            .unwrap();
    }

    async fn until_turn_ends(&mut self, thread: &ThreadId) -> Vec<ThreadId> {
        let mut asked = Vec::new();
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(10), self.events.recv())
                .await
                .expect("timed out")
                .expect("closed");
            if let Some(EnvEvent::PermissionPending { permission }) = frame.env_event() {
                asked.push(permission.thread_id.clone());
                self.client
                    .request::<PermissionResolve>(&PermissionResolveParams {
                        request_id: permission.request_id,
                        decision: Decision::AllowOnce,
                    })
                    .await
                    .unwrap();
                continue;
            }
            if let Some((id, ThreadEvent::TurnEnded { .. })) = frame.thread_event()
                && id == *thread
            {
                return asked;
            }
        }
    }

    fn child(&self) -> s1_protocol::model::ThreadSummary {
        self.store
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.parent_thread_id.as_ref() == Some(&self.thread))
            .expect("child thread")
    }

    fn answered(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| match c {
                DriverCommand::Answer { request_key, .. } => Some(request_key.clone()),
                _ => None,
            })
            .collect()
    }
}

#[tokio::test]
async fn native_subagent_becomes_a_linked_child_thread_with_its_own_approval() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "delegate").await;
    let asked = h.until_turn_ends(&parent).await;
    let child = h.child();
    assert_eq!(asked, vec![child.thread_id.clone()]);
    assert_eq!(h.answered(), vec!["child-request".to_owned()]);
    assert_eq!(child.creation_source, CreationSource::Provider);
    assert_eq!(child.title, "Reviewer");
    assert_eq!(child.agent_id, "nat");
    assert_eq!(h.store.agent_session(&child.thread_id).unwrap(), None);
    let row = h
        .store
        .timeline(&parent)
        .unwrap()
        .into_iter()
        .find_map(|item| match item.body {
            ItemBody::Delegation {
                child_thread_id,
                task_status,
                conclusion,
                task,
                ..
            } => Some((child_thread_id, task_status, conclusion, task)),
            _ => None,
        })
        .expect("linked delegation row");
    assert_eq!(
        row,
        (
            Some(child.thread_id.clone()),
            DelegationStatus::Completed,
            Some("Parser looks fine".to_owned()),
            "Reviewer".to_owned()
        )
    );
    let timeline = h.store.timeline(&child.thread_id).unwrap();
    assert!(matches!(
        &timeline[0].body,
        ItemBody::UserMsg { text, delegated_from: Some(from), .. }
            if text == "review the parser" && from.parent_thread_id == parent
    ));
    assert!(timeline.iter().any(|item| matches!(
        item.body,
        ItemBody::ExecCommand {
            exit_code: Some(0),
            ..
        }
    ) && item.status == ItemStatus::Completed));
    assert!(timeline.iter().any(
        |item| matches!(&item.body, ItemBody::AgentMsg { text } if text == "Parser looks fine")
    ));
    assert!(!h.store.timeline(&parent).unwrap().iter().any(
        |item| matches!(&item.body, ItemBody::AgentMsg { text } if text == "Parser looks fine")
    ));
    let runs = h.store.runs(&child.thread_id).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].stop_reason, Some(StopReason::EndTurn));
}

#[tokio::test]
async fn follow_ups_seed_a_native_subagent_thread_with_its_history() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "delegate").await;
    h.until_turn_ends(&parent).await;
    let child = h.child().thread_id;
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: child.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    h.send(&child, "anything else?").await;
    h.until_turn_ends(&child).await;
    let config = h.configs.lock().unwrap().last().unwrap().clone();
    let prompt = h
        .log
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|c| match c {
            DriverCommand::Prompt { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(config.resume, None);
    assert!(prompt.contains("review the parser"), "{prompt}");
    assert!(prompt.contains("Parser looks fine"), "{prompt}");
    assert!(prompt.ends_with("anything else?"), "{prompt}");
}

#[tokio::test]
async fn a_background_subagent_settles_its_row_after_the_parent_turn() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "background").await;
    let row = |event: &ThreadEvent| match event {
        ThreadEvent::Item { item } => match &item.body {
            ItemBody::Delegation {
                task_status,
                conclusion,
                ..
            } => Some((item.status, *task_status, conclusion.clone())),
            _ => None,
        },
        _ => None,
    };
    let mut rows = Vec::new();
    let mut parent_ended = false;
    let mut background = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), h.events.recv())
            .await
            .expect("timed out")
            .expect("closed");
        if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event()
            && thread.thread_id == parent
        {
            background.extend(thread.background);
        }
        let Some((id, event)) = frame.thread_event() else {
            continue;
        };
        if id != parent {
            continue;
        }
        if matches!(event, ThreadEvent::TurnEnded { .. }) {
            parent_ended = true;
        }
        if let Some(row) = row(&event) {
            let settled = row.1 == DelegationStatus::Completed;
            rows.push((parent_ended, row));
            if settled {
                break;
            }
        }
    }
    let (after_turn, last) = rows.last().unwrap().clone();
    assert!(after_turn);
    assert!(
        background
            .iter()
            .any(|work| work.label.as_deref() == Some("Reviewer")
                && work.child_thread_id == Some(h.child().thread_id)
                && work.started_at.is_some())
    );
    assert!(h.store.thread(&parent).unwrap().background.is_empty());
    assert_eq!(
        last,
        (
            ItemStatus::Completed,
            DelegationStatus::Completed,
            Some("Background review done".to_owned())
        )
    );
    assert!(
        rows.iter()
            .all(|(_, (_, _, conclusion))| conclusion.as_deref() != Some("Async agent launched"))
    );
}

#[tokio::test]
async fn a_wake_after_background_work_runs_as_its_own_turn() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "background-wake").await;
    let mut turns = Vec::new();
    let mut ended = 0;
    let mut wake_text = None;
    while ended < 2 {
        let frame = tokio::time::timeout(Duration::from_secs(10), h.events.recv())
            .await
            .expect("timed out")
            .expect("closed");
        let Some((id, event)) = frame.thread_event() else {
            continue;
        };
        if id != parent {
            continue;
        }
        match event {
            ThreadEvent::TurnStarted { turn_id, .. } => turns.push(turn_id),
            ThreadEvent::TurnEnded { .. } => ended += 1,
            ThreadEvent::AgentMsg { item } if ended == 1 => {
                wake_text = match item.body {
                    ItemBody::AgentMsg { text, .. } => Some((item.turn_id, text)),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    assert_eq!(turns.len(), 2);
    assert_eq!(
        wake_text,
        Some((turns[1].clone(), "The reviewer reported back".to_owned()))
    );
    let summary = h.store.thread(&parent).unwrap();
    assert_eq!(summary.status, s1_protocol::model::ThreadStatus::Completed);
}

#[tokio::test]
async fn recovery_delivers_lost_background_work_only_to_the_next_provider_turn() {
    for restart in [false, true] {
        let mut h = harness().await;
        let id = h.thread.clone();
        h.send(&id, if restart { "monitor" } else { "monitor-exit" })
            .await;
        h.until_turn_ends(&id).await;
        if restart {
            h.store.reconcile(1234).unwrap();
        } else {
            tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(frame) = h.events.recv().await {
                    if matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted{thread}) if thread.thread_id == id && thread.background.is_empty()) {break}
                }
            }).await.unwrap();
        }
        assert!(h.store.thread(&id).unwrap().background.is_empty());
        h.send(&id, "continue").await;
        h.until_turn_ends(&id).await;
        h.send(&id, "again").await;
        h.until_turn_ends(&id).await;
        let cause = if restart {
            "the T3 server restarted"
        } else {
            "the agent runtime process exited"
        };
        let expected = format!(
            "Note: {cause}, and this background work was cancelled before it finished. It will not report back on its own, so resume or restart what you still need and wait for its result:\n- monitor: CI (id m1)\n\ncontinue"
        );
        let log = h.log.lock().unwrap();
        assert!(
            log.iter()
                .any(|cmd| matches!(cmd, DriverCommand::Prompt{text,..} if text == &expected)),
            "{log:?}"
        );
        assert!(
            log.iter()
                .any(|cmd| matches!(cmd, DriverCommand::Prompt{text,..} if text == "again"))
        );
    }
}

#[tokio::test]
async fn stop_forwards_an_idle_interrupt_and_removes_the_monitor() {
    let mut h = harness().await;
    let id = h.thread.clone();
    h.send(&id, "monitor").await;
    h.until_turn_ends(&id).await;
    assert_eq!(h.store.thread(&id).unwrap().background[0].task_id, "m1");
    h.client
        .request::<s1_protocol::ops::RunCancel>(&s1_protocol::ops::ThreadRef {
            thread_id: id.clone(),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(frame) = h.events.recv().await {
            if matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted{thread}) if thread.thread_id == id && thread.background.is_empty()) { break }
        }
    }).await.unwrap();
    assert!(
        h.log
            .lock()
            .unwrap()
            .iter()
            .any(|cmd| matches!(cmd, DriverCommand::Interrupt))
    );
}

#[tokio::test]
async fn stop_after_the_parent_turn_cancels_the_native_child() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "background-held").await;
    h.until_turn_ends(&parent).await;
    let child = h.child().thread_id;
    let summary = h.store.thread(&parent).unwrap();
    assert!(
        summary
            .background
            .iter()
            .any(|work| work.child_thread_id.as_ref() == Some(&child))
    );
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: child.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    h.client
        .request::<s1_protocol::ops::RunCancel>(&s1_protocol::ops::ThreadRef {
            thread_id: parent.clone(),
        })
        .await
        .unwrap();
    h.until_turn_ends(&child).await;
    assert_eq!(
        h.store.runs(&child).unwrap().last().unwrap().stop_reason,
        Some(StopReason::Cancelled)
    );
    assert!(h.store.thread(&parent).unwrap().background.is_empty());
    h.send(&parent, "again").await;
    h.until_turn_ends(&parent).await;
    assert!(
        h.log
            .lock()
            .unwrap()
            .iter()
            .any(|cmd| matches!(cmd,DriverCommand::Prompt{text,..} if text=="again"))
    );
}
