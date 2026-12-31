use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::{Dispatch, NewMessage, Store};
use s1_protocol::event::{DeltaChannel, EnvEvent, StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId};
use s1_protocol::item::{ActionCode, CommandOutput, DelegationStatus, ItemBody, ItemStatus};
use s1_protocol::model::{AgentKind, CreationSource};
use s1_protocol::ops::{
    Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, QueueAction, QueueUpdate,
    QueueUpdateParams, ThreadCreate, ThreadCreateParams, ThreadSubscribe, ThreadSubscribeParams,
    ThreadUpdateParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::EventFrame;
use s1_protocol::settings::FollowUp;
use s1_provider::{
    AgentRegistry, AgentSpec, ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Env, LaunchCommand, Prompt, Provider, ProviderStatus, SessionConfig, SubagentUpdate,
};
use s1_transport::Connection;
use tokio::sync::mpsc;

type Log = Arc<Mutex<Vec<DriverCommand>>>;

type DriverEvents = mpsc::UnboundedSender<DriverEvent>;

struct ScriptedProvider {
    kind: AgentKind,
    source: mpsc::UnboundedSender<DriverEvents>,
    log: Log,
    configs: Arc<Mutex<Vec<SessionConfig>>>,
}

impl Provider for ScriptedProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities::of(self.kind)
    }

    fn start(&self, config: SessionConfig) -> Start {
        self.configs.lock().unwrap().push(config);
        let log = self.log.clone();
        let source = self.source.clone();
        Box::pin(async move { Ok(driver(log, source)) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::installed(None) })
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

fn driver(log: Log, source: mpsc::UnboundedSender<DriverEvents>) -> DriverHandle {
    let (commands, mut rx) = mpsc::unbounded_channel::<DriverCommand>();
    let (tx, events) = mpsc::unbounded_channel();
    let _ = source.send(tx.clone());
    tokio::spawn(async move {
        let mut held_child = false;
        let _ = tx.send(DriverEvent::Ready {
            native_id: "parent-native".into(),
        });
        while let Some(command) = rx.recv().await {
            log.lock().unwrap().push(command.clone());
            match command {
                DriverCommand::Prompt(Prompt { text, .. }) if text == "manual" => {}
                DriverCommand::Prompt(Prompt { text, .. }) if text.ends_with("hold-child") => {
                    held_child = true;
                }
                DriverCommand::Prompt(Prompt { text, .. }) if text == "monitor" => {
                    let _ = tx.send(DriverEvent::BackgroundTasks(vec![
                        s1_provider::BackgroundTask {
                            task_id: "m1".into(),
                            tool_key: None,
                            kind: s1_protocol::task::BackgroundKind::Monitor,
                            description: Some("CI".into()),
                            command: None,
                            auto_awaited: false,
                            scheduled_at: None,
                        },
                    ]));
                    let _ = tx.send(ended(StopReason::EndTurn));
                }
                DriverCommand::Interrupt if held_child => {
                    held_child = false;
                    let _ = tx.send(ended(StopReason::Cancelled));
                }
                DriverCommand::Interrupt => {
                    let _ = tx.send(DriverEvent::BackgroundTasks(vec![]));
                }
                DriverCommand::Prompt(Prompt { text, .. }) if text == "revise" => {
                    for (key, prompt, reply) in [
                        ("again", "Retest", "One error"),
                        ("last", "Fix it", "Fixed"),
                    ] {
                        let _ = tx.send(DriverEvent::tool(
                            key,
                            ItemStatus::Completed,
                            ItemBody::generic(
                                ActionCode::Call,
                                "SendMessage",
                                Some(prompt.into()),
                                None,
                            ),
                        ));
                        for update in [
                            SubagentUpdate::Resumed {
                                launch_key: "sub".into(),
                            },
                            SubagentUpdate::Prompt(prompt.into()),
                            SubagentUpdate::Event(Box::new(DriverEvent::TextDone {
                                key: "reply".into(),
                                channel: DeltaChannel::Message,
                                text: Some(reply.into()),
                            })),
                            SubagentUpdate::Event(Box::new(ended(StopReason::EndTurn))),
                        ] {
                            let _ = tx.send(DriverEvent::Subagent {
                                key: key.into(),
                                update,
                            });
                        }
                    }
                    let _ = tx.send(ended(StopReason::EndTurn));
                }
                DriverCommand::Prompt(Prompt { text, .. }) if text.starts_with("background") => {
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
                DriverCommand::Prompt(Prompt { text, .. }) if text.starts_with("delegate") => {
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
                        session_label: None,
                        session_covers_kind: false,
                        always_ask: false,
                    })));
                }
                DriverCommand::Prompt(Prompt { text, .. }) => {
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
                DriverCommand::StopSubagent { key } => {
                    let _ = tx.send(DriverEvent::subagent(&key, ended(StopReason::Cancelled)));
                }
                DriverCommand::Shutdown => break,
                _ => {}
            }
        }
    });
    DriverHandle { commands, events }
}

struct Harness {
    engine: Arc<Engine>,
    source: mpsc::UnboundedReceiver<DriverEvents>,
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    log: Log,
    configs: Arc<Mutex<Vec<SessionConfig>>>,
    thread: ThreadId,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    harness_for(AgentKind::Codex).await
}

async fn harness_for(kind: AgentKind) -> Harness {
    let (source, events_rx) = mpsc::unbounded_channel();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let log: Log = Arc::default();
    let configs = Arc::default();
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("nat", "Native", kind, "nat")),
            Env::new(),
        )
        .with_provider(
            kind,
            Arc::new(ScriptedProvider {
                kind,
                source,
                log: log.clone(),
                configs: Arc::clone(&configs),
            }),
        ),
    );
    let engine = Engine::new(store.clone(), launcher, "test");
    s1_daemon::mcp::wake::spawn(engine.clone());
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("native-subagent").await.unwrap();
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
        engine,
        source: events_rx,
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
    async fn next_driver(&mut self) -> DriverEvents {
        tokio::time::timeout(Duration::from_secs(5), self.source.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn send(&self, thread: &ThreadId, text: &str) {
        self.follow_up(thread, text, None).await;
    }

    async fn follow_up(&self, thread: &ThreadId, text: &str, mode: Option<FollowUp>) {
        self.client
            .request::<MessageSend>(&MessageSendParams {
                follow_up: mode,
                title_seed: None,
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

    async fn cancel(&self, id: &ThreadId) {
        self.client
            .request::<s1_protocol::ops::RunCancel>(&s1_protocol::ops::ThreadRef {
                thread_id: id.clone(),
            })
            .await
            .unwrap();
    }

    async fn until_row(&mut self, child: &ThreadId, expected: DelegationStatus) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = self.events.recv().await.unwrap();
                if let Some((id, ThreadEvent::Item { item })) = frame.thread_event()
                    && id == self.thread
                    && matches!(item.body, ItemBody::Delegation { child_thread_id: Some(id), task_status, .. } if id == *child && task_status == expected)
                { return; }
            }
        }).await.unwrap();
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

    async fn until_child(&mut self, busy: bool) -> ThreadId {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = self.events.recv().await.unwrap();
                if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event()
                    && thread.parent_thread_id.as_ref() == Some(&self.thread)
                    && thread.status.is_busy() == busy
                {
                    return thread.thread_id;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn until_pending(&mut self, thread: &ThreadId, text: &str) -> ItemId {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = self.events.recv().await.unwrap();
                if let Some((id, ThreadEvent::UserMsg { item })) = frame.thread_event()
                    && id == *thread
                    && item.status == ItemStatus::Pending
                    && matches!(&item.body, ItemBody::UserMsg { text: sent, .. } if sent == text)
                {
                    return item.item_id;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn until_report(&mut self, status: &str, result: &str) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = self.events.recv().await.unwrap();
                if let Some((id, ThreadEvent::UserMsg { item } | ThreadEvent::Item { item })) =
                    frame.thread_event()
                    && id == self.thread
                    && matches!(&item.body, ItemBody::UserMsg { text, .. }
                        if text.starts_with("Delegated task ")
                            && text.contains(&format!("[{status}]:\n{result}")))
                {
                    return;
                }
            }
        })
        .await
        .unwrap();
    }

    fn start_subagent(&self, tx: &DriverEvents, key: &str) {
        for event in [
            DriverEvent::tool(key, ItemStatus::Running, delegate(None)),
            DriverEvent::Subagent {
                key: key.into(),
                update: SubagentUpdate::Started {
                    title: Some(key.into()),
                    model: None,
                },
            },
        ] {
            tx.send(event).unwrap();
        }
    }

    fn logged(&self, wanted: impl Fn(&DriverCommand) -> bool) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|command| wanted(command))
            .count()
    }

    fn prompts_ending(&self, text: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|c| matches!(c, DriverCommand::Prompt(prompt) if prompt.text.ends_with(text)))
            .count()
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
async fn follow_ups_seed_a_native_subagent_thread_with_its_history_once() {
    for refused_first in [false, true] {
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
        if refused_first {
            let outdated = NewMessage {
                dispatch: Some(Dispatch {
                    configuration: h.child().organization.configuration,
                    ..Dispatch::default()
                }),
                ..NewMessage::text("never delivered")
            };
            h.store
                .enqueue(&child, &ClientMsgId::new(), outdated, 1)
                .unwrap();
            let change = ThreadUpdateParams {
                effort: Some("high".into()),
                ..ThreadUpdateParams::new(child.clone())
            };
            h.store
                .update_thread(&change, Some("another device"), 2)
                .unwrap();
        }
        h.send(&child, "anything else?").await;
        for _ in 0..=usize::from(refused_first) {
            h.until_turn_ends(&child).await;
        }
        let config = h.configs.lock().unwrap().last().unwrap().clone();
        let prompt = h
            .log
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|c| match c {
                DriverCommand::Prompt(Prompt { text, .. }) => Some(text.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(config.resume, None);
        assert_eq!(prompt.matches("review the parser").count(), 1, "{prompt}");
        assert_eq!(prompt.matches("Parser looks fine").count(), 1, "{prompt}");
        assert!(!prompt.contains("never delivered"), "{prompt}");
        assert!(prompt.ends_with("anything else?"), "{prompt}");
    }
}

#[tokio::test]
async fn steering_a_native_subagent_waits_until_its_parent_stops_driving_it() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let tx = h.next_driver().await;
    let rounds = [
        (
            "sub",
            SubagentUpdate::Started {
                title: Some("Reviewer".into()),
                model: None,
            },
            "also check empty input",
        ),
        (
            "again",
            SubagentUpdate::Resumed {
                launch_key: "sub".into(),
            },
            "one more thing",
        ),
    ];
    for (key, begin, text) in rounds {
        tx.send(DriverEvent::tool(key, ItemStatus::Running, delegate(None)))
            .unwrap();
        for update in [begin, SubagentUpdate::Prompt("review".into())] {
            tx.send(DriverEvent::Subagent {
                key: key.into(),
                update,
            })
            .unwrap();
        }
        let child = h.until_child(true).await;
        h.client
            .request::<ThreadSubscribe>(&ThreadSubscribeParams {
                thread_id: child.clone(),
                after_seq: None,
            })
            .await
            .unwrap();
        h.follow_up(&child, text, Some(FollowUp::Steer)).await;
        let item_id = h.until_pending(&child, text).await;
        let run = h.store.runs(&child).unwrap().pop().unwrap();
        let steered = h
            .client
            .request::<QueueUpdate>(&QueueUpdateParams {
                thread_id: child.clone(),
                item_id,
                action: QueueAction::Steer,
                text: None,
                target: Some(run.turn_id),
            })
            .await;
        assert!(steered.is_err());
        assert_eq!(h.prompts_ending(text), 0);
        tx.send(DriverEvent::subagent(key, ended(StopReason::EndTurn)))
            .unwrap();
        h.until_child(false).await;
        h.until_child(true).await;
        h.until_child(false).await;
        assert_eq!(h.prompts_ending(text), 1);
    }
    tx.send(ended(StopReason::EndTurn)).unwrap();
    h.until_report("completed", "seen ").await;
    let summaries: Vec<_> = h
        .store
        .tasks_for_parent(&parent)
        .unwrap()
        .into_iter()
        .map(|task| task.summary.unwrap_or_default())
        .collect();
    assert_eq!(summaries.len(), 2);
    assert!(
        summaries.iter().all(|text| text.starts_with("seen ")),
        "{summaries:?}"
    );
}

#[tokio::test]
async fn immediate_follow_ups_settle_their_own_rows_in_one_child() {
    let mut h = harness_for(AgentKind::Claude).await;
    let parent = h.thread.clone();
    h.send(&parent, "background").await;
    h.until_turn_ends(&parent).await;
    let child = h.child().thread_id;
    h.until_row(&child, DelegationStatus::Completed).await;
    h.engine.shutdown().await;
    h.engine.recover().unwrap();
    h.send(&parent, "revise").await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let frame = h.events.recv().await.unwrap();
            if let Some((id, ThreadEvent::Item { item })) = frame.thread_event()
                && id == parent
                && matches!(&item.body,ItemBody::Delegation{conclusion:Some(t),..} if t=="Fixed")
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    let reports: Vec<_> = h
        .store
        .timeline(&parent)
        .unwrap()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::Delegation {
                child_thread_id,
                conclusion,
                ..
            } => {
                assert_eq!(child_thread_id.as_ref(), Some(&child));
                conclusion
            }
            _ => None,
        })
        .collect();
    assert_eq!(reports, ["Background review done", "One error", "Fixed"]);
    let prompts: Vec<_> = h
        .store
        .timeline(&child)
        .unwrap()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::UserMsg { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(prompts, ["review in the background", "Retest", "Fix it"]);
}

#[tokio::test]
async fn a_child_stopped_before_any_output_settles_the_parent_row() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let tx = h.next_driver().await;
    tx.send(DriverEvent::WakeStarted).unwrap();
    tx.send(DriverEvent::tool(
        "sub",
        ItemStatus::Running,
        delegate(None),
    ))
    .unwrap();
    tx.send(DriverEvent::Subagent {
        key: "sub".into(),
        update: SubagentUpdate::Started {
            title: Some("Reviewer".into()),
            model: None,
        },
    })
    .unwrap();
    tx.send(ended(StopReason::EndTurn)).unwrap();
    h.until_turn_ends(&parent).await;
    let child = h.child().thread_id;
    tx.send(DriverEvent::subagent("sub", ended(StopReason::Cancelled)))
        .unwrap();
    h.until_row(&child, DelegationStatus::Cancelled).await;
    assert!(h.store.thread(&parent).unwrap().background.is_empty());
}

#[tokio::test]
async fn a_native_child_keeps_its_history_when_the_driver_reconnects() {
    let mut h = harness().await;
    let parent = h.thread.clone();
    h.send(&parent, "background").await;
    h.until_turn_ends(&parent).await;
    let first = h.child();
    h.until_row(&first.thread_id, DelegationStatus::Completed)
        .await;
    h.engine.shutdown().await;
    h.engine.recover().unwrap();
    h.send(&parent, "background").await;
    h.until_turn_ends(&parent).await;
    let linked: Vec<_> = h
        .store
        .timeline(&parent)
        .unwrap()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::Delegation {
                child_thread_id, ..
            } => child_thread_id,
            _ => None,
        })
        .collect();
    assert_eq!(linked, [first.thread_id.clone(), first.thread_id.clone()]);
    h.until_row(&first.thread_id, DelegationStatus::Completed)
        .await;
    let runs = h.store.runs(&first.thread_id).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(
        runs.iter()
            .all(|r| r.stop_reason == Some(StopReason::EndTurn))
    );
    assert!(h.store.thread(&parent).unwrap().background.is_empty());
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
async fn background_output_updates_the_original_command_until_completion_or_stop() {
    for stop in [false, true] {
        let mut h = harness().await;
        let id = h.thread.clone();
        h.send(&id, "manual").await;
        let driver = h.next_driver().await;
        driver
            .send(DriverEvent::tool(
                "build",
                ItemStatus::Running,
                exec("", None),
            ))
            .unwrap();
        driver
            .send(DriverEvent::BackgroundTasks(vec![
                s1_provider::BackgroundTask {
                    task_id: "job".into(),
                    tool_key: Some("build".into()),
                    kind: s1_protocol::task::BackgroundKind::Command,
                    description: None,
                    command: Some("cargo test".into()),
                    auto_awaited: false,
                    scheduled_at: None,
                },
            ]))
            .unwrap();
        driver.send(ended(StopReason::EndTurn)).unwrap();
        h.until_turn_ends(&id).await;
        let original = h
            .store
            .timeline(&id)
            .unwrap()
            .into_iter()
            .find(|item| matches!(item.body, ItemBody::ExecCommand { .. }))
            .unwrap();
        let summary = h.store.thread(&id).unwrap();
        let work = s1_client_core::background::pending(
            &summary,
            s1_protocol::model::ThreadStatus::Completed,
        );
        assert_eq!(work[0].item_id.as_ref(), Some(&original.item_id));
        driver
            .send(DriverEvent::tool_progress("build", exec("ready", None)))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(frame) = h.events.recv().await {
                if let Some((thread, ThreadEvent::Item { item })) = frame.thread_event()
                    && thread == id
                    && item.body == exec("ready", None)
                {
                    assert_eq!(item.item_id, original.item_id);
                    assert_eq!(item.turn_id, original.turn_id);
                    assert_eq!(item.status, ItemStatus::Running);
                    return;
                }
            }
            panic!("event stream closed");
        })
        .await
        .unwrap();
        if stop {
            h.cancel(&id).await;
        } else {
            driver.send(DriverEvent::WakeStarted).unwrap();
            driver
                .send(DriverEvent::tool(
                    "build",
                    ItemStatus::Completed,
                    exec("done", Some(0)),
                ))
                .unwrap();
            driver.send(DriverEvent::BackgroundTasks(vec![])).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(frame) = h.events.recv().await {
                if matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted {thread}) if thread.thread_id == id && thread.background.is_empty()) {return;}
            }
            panic!("event stream closed");
        }).await.unwrap();
        if !stop {
            driver.send(ended(StopReason::EndTurn)).unwrap();
            h.until_turn_ends(&id).await;
        }
        driver
            .send(DriverEvent::tool_progress("build", exec("late", None)))
            .unwrap();
        driver.send(DriverEvent::WakeStarted).unwrap();
        driver.send(ended(StopReason::EndTurn)).unwrap();
        h.until_turn_ends(&id).await;
        let item = h.store.item(&id, &original.item_id).unwrap().unwrap();
        assert_eq!(item.turn_id, original.turn_id);
        if stop {
            assert_eq!(item.body, exec("ready", None));
            assert_eq!(item.status, ItemStatus::Cancelled);
        } else {
            assert_eq!(item.body, exec("done", Some(0)));
            assert_eq!(item.status, ItemStatus::Completed);
        }
    }
}

#[tokio::test]
async fn restart_prompts_once_for_awaited_work_and_exit_waits_for_a_message() {
    for restart in [false, true] {
        let mut h = harness().await;
        let id = h.thread.clone();
        h.send(&id, "manual").await;
        let driver = h.next_driver().await;
        use s1_protocol::task::BackgroundKind::{BackgroundTask, Command, Monitor, Subagent};
        let tasks = [
            ("m1", Monitor, Some("CI"), Some("tail -f log"), true, None),
            (
                "server",
                Command,
                Some("Dev server"),
                Some("npm start"),
                false,
                None,
            ),
            (
                "timer",
                Command,
                Some("Timer"),
                Some("sleep 5 && date"),
                true,
                None,
            ),
            ("agent", Subagent, Some("Reviewer"), None, false, None),
            (
                "claude-scheduled-wakeup",
                BackgroundTask,
                None,
                None,
                false,
                Some(1000),
            ),
        ]
        .map(|(id, kind, label, command, auto_awaited, scheduled_at)| {
            s1_provider::BackgroundTask {
                task_id: id.into(),
                tool_key: None,
                kind,
                description: label.map(str::to_owned),
                command: command.map(str::to_owned),
                auto_awaited,
                scheduled_at,
            }
        });
        driver
            .send(DriverEvent::BackgroundTasks(tasks.to_vec()))
            .unwrap();
        driver.send(ended(StopReason::EndTurn)).unwrap();
        h.until_turn_ends(&id).await;
        let work = h.store.thread(&id).unwrap().background;
        assert_eq!(work.len(), tasks.len());
        for (entry, task) in work.iter().zip(tasks) {
            assert_eq!(entry.task_id, task.task_id);
            assert_eq!(entry.kind, task.kind);
            assert_eq!(entry.awaited, task.auto_awaited);
            assert_eq!(entry.label, task.description);
            assert_eq!(entry.command, task.command);
            assert_eq!(entry.scheduled_at, task.scheduled_at);
        }

        h.send(&id, "manual").await;
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = h.events.recv().await.unwrap();
                if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event()
                    && thread.thread_id == id
                    && thread.status.is_busy()
                {
                    assert_eq!(thread.background, work);
                    assert!(s1_client_core::background::pending(&thread, thread.status).is_empty());
                    break;
                }
            }
        })
        .await
        .unwrap();
        driver.send(ended(StopReason::EndTurn)).unwrap();
        h.until_turn_ends(&id).await;
        assert_eq!(h.store.thread(&id).unwrap().background, work);
        if restart {
            h.engine.shutdown().await;
            h.engine.recover().unwrap();
            h.until_turn_ends(&id).await;
            h.engine.shutdown().await;
            h.engine.recover().unwrap();
        } else {
            driver
                .send(DriverEvent::Exited {
                    detail: "driver exited".into(),
                })
                .unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let frame = h.events.recv().await.unwrap();
                    if matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted{thread}) if thread.thread_id == id && thread.background.is_empty()) {break}
                }
            }).await.unwrap();
        }
        assert!(h.store.thread(&id).unwrap().background.is_empty());
        if !restart {
            h.send(&id, "continue").await;
            h.until_turn_ends(&id).await;
        }
        h.send(&id, "again").await;
        h.until_turn_ends(&id).await;
        let cause = if restart {
            "the s1code daemon restarted"
        } else {
            "the agent runtime process exited"
        };
        let suffix = if restart { "" } else { "\n\ncontinue" };
        let expected = format!(
            "Note: {cause}, and this background work was cancelled before it finished. It will not report back on its own, so resume or restart what you still need and wait for its result:\n- monitor: CI (id m1)\n- shell: Dev server (id server)\n- shell: Timer (id timer)\n- subagent: Reviewer (id agent)\n- task: claude-scheduled-wakeup{suffix}"
        );
        let log = h.log.lock().unwrap();
        let prompts: Vec<_> = log
            .iter()
            .filter_map(|cmd| match cmd {
                DriverCommand::Prompt(Prompt { text, .. }) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(prompts, ["manual", "manual", &expected, "again"]);
    }
}

#[tokio::test]
async fn an_unheld_monitor_waits_for_the_next_message_and_skips_commands() {
    let mut h = harness().await;
    let id = h.thread.clone();
    h.send(&id, "monitor").await;
    h.until_turn_ends(&id).await;
    h.engine.shutdown().await;
    h.engine.recover().unwrap();
    for text in ["/compact", "/ship it", "continue", "again"] {
        h.send(&id, text).await;
        h.until_turn_ends(&id).await;
    }
    let log = h.log.lock().unwrap();
    let prompts: Vec<_> = log
        .iter()
        .filter_map(|command| {
            if let DriverCommand::Prompt(Prompt { text, .. }) = command {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(prompts.len(), 5);
    assert_eq!(prompts[1], "/compact");
    assert_eq!(prompts[2], "/ship it");
    assert!(prompts[3].ends_with("- monitor: CI (id m1)\n\ncontinue"));
    assert_eq!(prompts[4], "again");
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
            .any(|cmd| matches!(cmd,DriverCommand::Prompt(Prompt { text, .. }) if text=="again"))
    );
}

#[tokio::test]
async fn a_failed_detached_child_leaves_its_sibling_running_until_stop() {
    for kind in [AgentKind::Claude, AgentKind::Codex] {
        let mut h = harness_for(kind).await;
        let id = h.thread.clone();
        h.send(&id, "manual").await;
        let tx = h.next_driver().await;
        tx.send(DriverEvent::WakeStarted).unwrap();
        for key in ["one", "two"] {
            tx.send(DriverEvent::Tool {
                key: key.into(),
                status: ItemStatus::Running,
                body: delegate(None),
                urgent: true,
            })
            .unwrap();
            tx.send(DriverEvent::Subagent {
                key: key.into(),
                update: SubagentUpdate::Started {
                    title: Some(key.into()),
                    model: None,
                },
            })
            .unwrap();
            tx.send(DriverEvent::Subagent {
                key: key.into(),
                update: SubagentUpdate::Prompt("Review it".into()),
            })
            .unwrap();
        }
        tx.send(ended(StopReason::EndTurn)).unwrap();
        h.until_turn_ends(&id).await;
        let snapshot = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
        let summary = snapshot
            .threads
            .into_iter()
            .find(|t| t.thread_id == id)
            .unwrap();
        let work = summary.background;
        assert_eq!(
            work.iter().map(|w| w.task_id.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert!(
            work.iter()
                .all(|w| w.holds() && !w.awaited && w.label.as_ref() == Some(&w.task_id))
        );
        assert_eq!(h.store.runs(&id).unwrap().len(), 1);
        let first = work[0].child_thread_id.clone().unwrap();
        let second = work[1].child_thread_id.clone().unwrap();
        tx.send(DriverEvent::subagent("one", ended(StopReason::Failed)))
            .unwrap();
        h.until_row(&first, DelegationStatus::Failed).await;
        assert_eq!(h.store.thread(&id).unwrap().background, work[1..]);
        assert_eq!(
            h.store.runs(&first).unwrap()[0].stop_reason,
            Some(StopReason::Failed)
        );
        h.cancel(&id).await;
        h.until_row(&second, DelegationStatus::Cancelled).await;
        assert!(h.store.thread(&id).unwrap().background.is_empty());
        assert_eq!(
            h.store.runs(&second).unwrap()[0].stop_reason,
            Some(StopReason::Cancelled)
        );
        h.cancel(&id).await;
        assert_eq!(h.store.runs(&id).unwrap().len(), 1);
    }
}

#[tokio::test]
async fn idle_stop_reaches_claude_when_only_an_unlisted_cron_can_be_running() {
    let mut h = harness_for(AgentKind::Claude).await;
    let id = h.thread.clone();
    h.send(&id, "cron").await;
    h.until_turn_ends(&id).await;
    assert!(h.store.thread(&id).unwrap().background.is_empty());
    h.cancel(&id).await;
    h.send(&id, "again").await;
    h.until_turn_ends(&id).await;
    assert!(
        h.log
            .lock()
            .unwrap()
            .iter()
            .any(|cmd| matches!(cmd, DriverCommand::Interrupt))
    );
    assert_eq!(h.store.runs(&id).unwrap().len(), 2);
}

#[tokio::test]
async fn detached_delegations_report_failure_and_idle_stop_cancels_the_remaining_child() {
    use s1_daemon::mcp::{Capability, tools};
    use s1_protocol::ids::TaskId;
    use s1_protocol::task::CompletionDelivery;
    use serde_json::json;

    let mut h = harness().await;
    h.engine.refresh_agents().await;
    s1_daemon::mcp::wake::spawn(h.engine.clone());
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let parent_driver = h.next_driver().await;
    let (scope, _) =
        h.engine
            .mcp()
            .registry
            .issue(&parent, "nat", false, [Capability::Orchestration].into());
    let engine = h.engine.clone();
    let cx = tools::Context::new(&engine, &scope);
    let mut launch = async |title: &str| {
        let args = json!({"mode":"async","task":"hold-child","title":title});
        let started = tools::call(
            &cx,
            tools::ToolName::DelegateTask,
            args.as_object().unwrap().clone(),
        )
        .await
        .unwrap();
        let child = ThreadId::from_raw(started["childThreadId"].as_str().unwrap());
        let task = TaskId::from_raw(started["taskId"].as_str().unwrap());
        (child, task, h.next_driver().await)
    };
    let (failed, failed_task, failed_driver) = launch("Build").await;
    let (held, held_task, _held_driver) = launch("Review").await;
    parent_driver.send(ended(StopReason::EndTurn)).unwrap();
    h.until_turn_ends(&parent).await;
    let work = h.store.thread(&parent).unwrap().background;
    assert_eq!(work.len(), 2);
    for (entry, task, child, title) in [
        (&work[0], &failed_task, &failed, "Build"),
        (&work[1], &held_task, &held, "Review"),
    ] {
        assert_eq!(entry.task_id, task.as_str());
        assert_eq!(entry.child_thread_id.as_ref(), Some(child));
        assert_eq!(entry.label.as_deref(), Some(title));
        assert!(entry.holds() && !entry.awaited && entry.started_at.is_some());
    }

    failed_driver.send(ended(StopReason::Failed)).unwrap();
    h.until_turn_ends(&parent).await;
    assert_eq!(
        h.store.task(&failed_task).unwrap().unwrap().status,
        DelegationStatus::Failed
    );
    assert_eq!(
        h.store.thread(&parent).unwrap().background,
        work[1..],
        "{:?}",
        h.log.lock().unwrap()
    );
    assert!(h.log.lock().unwrap().iter().any(|cmd| matches!(cmd, DriverCommand::Prompt(Prompt { text, .. }) if text.contains(failed_task.as_str()) && text.contains("[failed]"))));
    let mut changes = h.engine.notices().subscribe();
    h.cancel(&parent).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !h.store.thread(&parent).unwrap().background.is_empty()
            || h.store
                .runs(&held)
                .unwrap()
                .last()
                .unwrap()
                .ended_at
                .is_none()
        {
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(
        h.store.runs(&held).unwrap()[0].stop_reason,
        Some(StopReason::Cancelled)
    );
    let stopped = h.store.task(&held_task).unwrap().unwrap();
    assert_eq!(stopped.status, DelegationStatus::Cancelled);
    assert_eq!(
        stopped.completion_delivery,
        Some(CompletionDelivery::Disposed)
    );
}

#[tokio::test]
async fn stopping_one_native_subagent_keeps_its_parent_and_sibling_running() {
    let mut h = harness_for(AgentKind::Claude).await;
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let tx = h.next_driver().await;
    h.start_subagent(&tx, "one");
    let first = h.until_child(true).await;
    h.start_subagent(&tx, "two");
    let second = h.until_child(true).await;
    assert_ne!(first, second);
    h.cancel(&first).await;
    h.until_row(&first, DelegationStatus::Cancelled).await;
    assert_eq!(
        h.logged(|c| matches!(c, DriverCommand::StopSubagent { key } if key == "one")),
        1
    );
    assert_eq!(h.logged(|c| matches!(c, DriverCommand::Interrupt)), 0);
    for id in [&parent, &second] {
        assert!(h.store.thread(id).unwrap().status.is_busy());
    }
}

#[tokio::test]
async fn an_agent_without_single_stops_refuses_to_stop_one_subagent() {
    let mut h = harness_for(AgentKind::Codex).await;
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let tx = h.next_driver().await;
    h.start_subagent(&tx, "one");
    let child = h.until_child(true).await;
    let refused = h
        .client
        .request::<s1_protocol::ops::RunCancel>(&s1_protocol::ops::ThreadRef {
            thread_id: child.clone(),
        })
        .await;
    assert!(
        matches!(refused, Err(ref error) if error.code == s1_protocol::error::ErrorCode::StopUnsupported),
        "{refused:?}"
    );
    assert_eq!(
        h.logged(|c| matches!(
            c,
            DriverCommand::StopSubagent { .. } | DriverCommand::Interrupt
        )),
        0
    );
    assert!(h.store.thread(&child).unwrap().status.is_busy());
}

#[tokio::test]
async fn a_stopped_subagent_the_user_continues_reports_to_its_parent() {
    let mut h = harness_for(AgentKind::Claude).await;
    let parent = h.thread.clone();
    h.send(&parent, "manual").await;
    let tx = h.next_driver().await;
    h.start_subagent(&tx, "one");
    let child = h.until_child(true).await;
    h.cancel(&child).await;
    h.until_row(&child, DelegationStatus::Cancelled).await;
    tx.send(ended(StopReason::EndTurn)).unwrap();
    h.until_turn_ends(&parent).await;
    assert!(h.store.tasks_for_parent(&parent).unwrap().is_empty());
    h.send(&child, "/compact").await;
    h.until_child(false).await;
    assert!(h.store.tasks_for_parent(&parent).unwrap().is_empty());
    h.send(&child, "keep going").await;
    let work = h.store.thread(&parent).unwrap().background;
    assert!(
        work.iter()
            .any(|w| w.delegated && w.child_thread_id.as_ref() == Some(&child)),
        "{work:?}"
    );
    h.until_report("completed", "seen ").await;
    h.until_turn_ends(&parent).await;
    assert!(h.store.thread(&parent).unwrap().background.is_empty());
}

#[tokio::test]
async fn a_delegated_child_the_user_continues_wakes_its_parent_again() {
    let mut h = harness().await;
    let parent = h.store.thread(&h.thread).unwrap();
    let child = h
        .store
        .create_thread(
            s1_daemon::store::NewThread {
                project_id: parent.project_id.clone(),
                parent_thread_id: Some(parent.thread_id.clone()),
                title: "Review".into(),
                agent_id: parent.agent_id.clone(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: parent.permission_mode,
                interaction_mode: parent.interaction_mode,
                created_by: s1_protocol::model::Actor::Agent,
                creation_source: CreationSource::Mcp,
            },
            1,
        )
        .unwrap()
        .thread_id;
    h.store
        .insert_task(&s1_daemon::store::DelegatedTask {
            remote_child: None,
            remote_stop: None,
            after: Vec::new(),
            task_id: s1_protocol::ids::TaskId::new(),
            parent_thread_id: h.thread.clone(),
            parent_run_id: None,
            child_thread_id: Some(child.clone()),
            title: "Review".into(),
            task: "Review".into(),
            role: None,
            isolation: s1_protocol::task::Isolation::Shared,
            mode: s1_protocol::task::DelegationMode::Async,
            provider_instance_id: "nat".into(),
            model: None,
            options: Vec::new(),
            runtime_mode: PermissionMode::ApprovalRequired,
            interaction_mode: s1_protocol::task::InteractionMode::Default,
            status: DelegationStatus::Cancelled,
            completion_wake: s1_protocol::task::CompletionWake::Always,
            completion_delivery: Some(s1_protocol::task::CompletionDelivery::Delivered),
            summary: None,
            client_request_id: None,
            created_at: 1,
            updated_at: 1,
            completed_at: Some(1),
        })
        .unwrap();
    h.send(&child, "keep going").await;
    h.until_report("completed", "seen ").await;
}
