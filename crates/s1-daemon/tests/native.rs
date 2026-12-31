use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::{
    DeltaChannel, EnvEvent, PermissionOutcome, StopReason, ThreadEvent, Usage,
};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{ActionCode, CommandOutput, ContextResetReason, ItemBody, ItemStatus};
use s1_protocol::model::AgentKind;
use s1_protocol::ops::{
    Empty, EnvSubscribe, MessageAccepted, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::EventFrame;
use s1_provider::{
    AgentRegistry, AgentSpec, ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Env, LaunchCommand, Prompt, Provider, ProviderStatus, SessionConfig,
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
        Box::pin(async move { Ok(fake_driver(log)) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::default() })
    }
}

fn exec(command: &str, output: &str, exit: Option<i32>) -> ItemBody {
    ItemBody::ExecCommand {
        command: command.into(),
        cwd: None,
        exit_code: exit,
        duration_ms: None,
        output: CommandOutput {
            head: output.into(),
            ..CommandOutput::default()
        },
    }
}

fn fake_driver(log: Log) -> DriverHandle {
    let (commands, mut rx) = mpsc::unbounded_channel::<DriverCommand>();
    let (tx, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _ = tx.send(DriverEvent::Ready {
            native_id: "native-session-1".into(),
        });
        let mut turn = 0;
        let mut unanswered = 0;
        let mut command = String::new();
        while let Some(cmd) = rx.recv().await {
            log.lock().unwrap().push(cmd.clone());
            match cmd {
                DriverCommand::Prompt(Prompt { text, .. }) if text.contains("late end") => {
                    let streamed = [
                        ("late:reasoning", DeltaChannel::Thought, "Plan", "Plan"),
                        (
                            "late:text",
                            DeltaChannel::Message,
                            "Reading firs",
                            "Reading first",
                        ),
                    ];
                    for (key, channel, delta, _) in streamed {
                        let _ = tx.send(DriverEvent::Text {
                            key: key.into(),
                            channel,
                            delta: delta.into(),
                        });
                    }
                    let _ = tx.send(DriverEvent::Tool {
                        key: "late-tool".into(),
                        status: ItemStatus::Completed,
                        body: exec("ls", "README.md", Some(0)),
                        urgent: true,
                    });
                    for (key, channel, _, text) in streamed {
                        let _ = tx.send(DriverEvent::TextDone {
                            key: key.into(),
                            channel,
                            text: Some(text.into()),
                        });
                    }
                    let _ = tx.send(DriverEvent::TurnEnded {
                        stop: StopReason::EndTurn,
                        failure: None,
                        usage: Usage::default(),
                    });
                }
                DriverCommand::Prompt(Prompt { text, .. }) => {
                    turn += 1;
                    let kind_wide = text.contains("kind");
                    command = if kind_wide {
                        format!("ls dir{turn}")
                    } else {
                        "cargo test".into()
                    };
                    let message = format!("m{turn}");
                    for delta in ["Run", "ning"] {
                        let _ = tx.send(DriverEvent::Text {
                            key: message.clone(),
                            channel: DeltaChannel::Message,
                            delta: delta.into(),
                        });
                    }
                    let _ = tx.send(DriverEvent::TextDone {
                        key: message,
                        channel: DeltaChannel::Message,
                        text: Some("Running tests".into()),
                    });
                    let _ = tx.send(DriverEvent::Tool {
                        key: format!("t{turn}"),
                        status: ItemStatus::Pending,
                        body: exec(&command, "", None),
                        urgent: true,
                    });
                    unanswered = if text.contains("parallel") { 2 } else { 1 };
                    for call in 0..unanswered {
                        let _ = tx.send(DriverEvent::Approval(ApprovalRequest {
                            tool_key: Some(format!("t{turn}")),
                            command: Some(command.clone()),
                            offers_session: true,
                            session_covers_kind: kind_wide,
                            always_ask: text.contains("network"),
                            ..ApprovalRequest::new(format!("r{turn}-{call}"), ActionCode::Execute)
                        }));
                    }
                }
                DriverCommand::Answer { decision, .. } => {
                    unanswered -= 1;
                    if unanswered > 0 {
                        continue;
                    }
                    let key = format!("t{turn}");
                    if decision == Decision::Deny {
                        let _ = tx.send(DriverEvent::Tool {
                            key,
                            status: ItemStatus::Cancelled,
                            body: exec(&command, "", None),
                            urgent: true,
                        });
                    } else {
                        let _ = tx.send(DriverEvent::Tool {
                            key: key.clone(),
                            status: ItemStatus::Running,
                            body: exec(&command, "running", None),
                            urgent: false,
                        });
                        let _ = tx.send(DriverEvent::Tool {
                            key,
                            status: ItemStatus::Completed,
                            body: exec(&command, "test result: ok", Some(0)),
                            urgent: true,
                        });
                    }
                    let _ = tx.send(DriverEvent::TextDone {
                        key: format!("final{turn}"),
                        channel: DeltaChannel::Message,
                        text: Some("All green".into()),
                    });
                    let _ = tx.send(DriverEvent::TurnEnded {
                        stop: StopReason::EndTurn,
                        failure: None,
                        usage: Usage {
                            input_tokens: Some(10),
                            output_tokens: Some(5),
                            context_tokens: Some(8),
                            context_window: Some(1000),
                            ..Usage::default()
                        },
                    });
                }
                DriverCommand::Interrupt => {
                    let _ = tx.send(DriverEvent::TurnEnded {
                        stop: StopReason::Cancelled,
                        failure: None,
                        usage: Usage::default(),
                    });
                }
                DriverCommand::StopSubagent { .. }
                | DriverCommand::SetMode(_)
                | DriverCommand::SetInteractionMode(_)
                | DriverCommand::AnswerQuestion { .. }
                | DriverCommand::Configure(_) => {}
                DriverCommand::Shutdown => break,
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
            AgentRegistry::empty()
                .with(AgentSpec::new("nat", "Native", AgentKind::Claude, "nat"))
                .with(AgentSpec::new("alt", "Alternate", AgentKind::Claude, "nat")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Claude,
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
    client.hello("native").await.unwrap();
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
            title: Some("native".into()),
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
    async fn send(&self, text: &str) -> MessageAccepted {
        self.send_with(text, false).await
    }

    async fn send_with(&self, text: &str, fresh_context: bool) -> MessageAccepted {
        self.client
            .request::<MessageSend>(&MessageSendParams {
                follow_up: None,
                title_seed: None,
                thread_id: self.thread.clone(),
                client_msg_id: ClientMsgId::new(),
                text: text.into(),
                fresh_context,
                context: None,
                attachments: Vec::new(),
            })
            .await
            .unwrap()
    }

    async fn turn(&mut self, decision: Option<Decision>) -> (Vec<ThreadEvent>, usize) {
        let mut thread_events = Vec::new();
        let mut asked = 0;
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(10), self.events.recv())
                .await
                .expect("timed out")
                .expect("closed");
            if let Some(EnvEvent::PermissionPending { permission }) = frame.env_event() {
                asked += 1;
                if let Some(decision) = decision {
                    self.client
                        .request::<PermissionResolve>(&PermissionResolveParams {
                            request_id: permission.request_id,
                            decision,
                        })
                        .await
                        .unwrap();
                }
                continue;
            }
            let Some((_, event)) = frame.thread_event() else {
                continue;
            };
            let done = matches!(event, ThreadEvent::TurnEnded { .. });
            thread_events.push(event);
            if done {
                return (thread_events, asked);
            }
        }
    }

    fn answers(&self) -> Vec<Decision> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| match c {
                DriverCommand::Answer { decision, .. } => Some(*decision),
                _ => None,
            })
            .collect()
    }
}

fn assert_context_boundary(events: &[ThreadEvent], sent: &MessageAccepted) {
    let mut boundary = events.iter().filter(|event| {
        matches!(
            event,
            ThreadEvent::ContextReset { .. } | ThreadEvent::UserMsg { .. }
        )
    });
    if sent.queued {
        assert!(matches!(
            boundary.next(),
            Some(ThreadEvent::UserMsg { item })
                if item.item_id == sent.item_id && item.status == ItemStatus::Pending
        ));
    }
    let Some(ThreadEvent::ContextReset { item: reset }) = boundary.next() else {
        panic!("expected a context reset before delivery");
    };
    assert!(matches!(
        reset.body,
        ItemBody::ContextReset {
            reason: ContextResetReason::UserRequested,
            ..
        }
    ));
    let Some(ThreadEvent::UserMsg { item }) = boundary.next() else {
        panic!("expected the message in the new context");
    };
    assert_eq!(item.item_id, sent.item_id);
    assert_eq!(item.status, ItemStatus::Completed);
    assert_eq!(item.turn_id, reset.turn_id);
    assert!(boundary.next().is_none());
}

#[tokio::test]
async fn changing_agents_opens_one_new_context_on_the_next_message() {
    let mut h = harness().await;
    let switch = |id: &str| ThreadUpdateParams {
        agent_id: Some(id.into()),
        ..ThreadUpdateParams::new(h.thread.clone())
    };
    let alternate = switch("alt");
    let original = switch("nat");
    for patch in [&alternate, &original] {
        h.client.request::<ThreadUpdate>(patch).await.unwrap();
    }
    h.send("first").await;
    let (events, _) = h.turn(Some(Decision::AllowOnce)).await;
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ThreadEvent::ContextReset { .. }))
    );
    for patch in [&alternate, &original] {
        h.client.request::<ThreadUpdate>(patch).await.unwrap();
    }
    assert!(
        !h.store
            .timeline(&h.thread)
            .unwrap()
            .iter()
            .any(|item| matches!(item.body, ItemBody::ContextReset { .. }))
    );
    h.send("same context").await;
    let (events, _) = h.turn(Some(Decision::AllowOnce)).await;
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ThreadEvent::ContextReset { .. }))
    );
    assert_eq!(
        h.configs.lock().unwrap().last().unwrap().resume.as_deref(),
        Some("native-session-1")
    );
    let before = h.store.timeline(&h.thread).unwrap();
    h.client.request::<ThreadUpdate>(&alternate).await.unwrap();
    assert_eq!(h.store.timeline(&h.thread).unwrap(), before);
    assert!(h.store.agent_session(&h.thread).unwrap().is_none());
    let sent = h.send("new context").await;
    let (events, _) = h.turn(Some(Decision::AllowOnce)).await;
    assert_context_boundary(&events, &sent);
    assert!(h.configs.lock().unwrap().last().unwrap().resume.is_none());
}

#[tokio::test]
async fn a_fresh_message_starts_a_new_session_and_marks_the_boundary() {
    let mut h = harness().await;
    h.send("first").await;
    h.turn(Some(Decision::AllowOnce)).await;
    h.send("same session").await;
    h.turn(Some(Decision::AllowOnce)).await;
    assert_eq!(h.configs.lock().unwrap().len(), 1);
    assert_eq!(
        h.store.agent_session(&h.thread).unwrap().as_deref(),
        Some("native-session-1")
    );
    let sent = h.send_with("fresh start", true).await;
    let (events, _) = h.turn(Some(Decision::AllowOnce)).await;
    assert_context_boundary(&events, &sent);
    let configs = h.configs.lock().unwrap();
    assert_eq!(configs.len(), 2);
    assert!(configs.last().unwrap().resume.is_none());
}

#[tokio::test]
async fn text_that_ends_after_a_later_tool_stays_one_item_with_its_final_text() {
    let mut h = harness().await;
    h.send("late end").await;
    let (events, _) = h.turn(None).await;
    let mut texts: Vec<(String, &'static str, String)> = Vec::new();
    for event in &events {
        let (item, kind) = match event {
            ThreadEvent::AgentMsg { item } => (item, "message"),
            ThreadEvent::Thought { item } => (item, "thought"),
            _ => continue,
        };
        let (ItemBody::AgentMsg { text } | ItemBody::Thought { text, .. }) = &item.body else {
            continue;
        };
        let id = item.item_id.to_string();
        match texts.iter_mut().find(|(known, _, _)| *known == id) {
            Some(entry) => entry.2 = text.clone(),
            None => texts.push((id, kind, text.clone())),
        }
    }
    let texts: Vec<(&str, &str)> = texts
        .iter()
        .map(|(_, kind, text)| (*kind, text.as_str()))
        .collect();
    assert_eq!(texts, [("thought", "Plan"), ("message", "Reading first")]);
}

#[tokio::test]
async fn native_turn_streams_items_and_routes_the_approval() {
    let mut h = harness().await;
    h.send("fix it").await;
    let (events, asked) = h.turn(Some(Decision::AllowSession)).await;
    assert_eq!(asked, 1);
    assert_eq!(h.answers(), vec![Decision::AllowSession]);
    assert!(events.iter().any(|e| matches!(
        e,
        ThreadEvent::Permission {
            outcome: Some(PermissionOutcome::ApprovedSession),
            ..
        }
    )));
    match events.last().unwrap() {
        ThreadEvent::TurnEnded {
            stop_reason, usage, ..
        } => {
            assert_eq!(*stop_reason, StopReason::EndTurn);
            assert_eq!(usage.output_tokens, Some(5));
            assert_eq!(usage.context_tokens, Some(8));
            assert_eq!(usage.context_window, Some(1000));
        }
        other => panic!("unexpected {other:?}"),
    }
    let (_, items, _) = h.store.snapshot(&h.thread, 100).unwrap();
    let texts: Vec<String> = items
        .iter()
        .filter_map(|i| match &i.body {
            ItemBody::AgentMsg { text } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec!["Running tests", "All green"]);
    let exec = items
        .iter()
        .find_map(|i| match &i.body {
            ItemBody::ExecCommand { exit_code, .. } => Some((i.status, *exit_code)),
            _ => None,
        })
        .unwrap();
    assert_eq!(exec, (ItemStatus::Completed, Some(0)));
    assert_eq!(
        h.store.agent_session(&h.thread).unwrap().as_deref(),
        Some("native-session-1")
    );
    let config = h.configs.lock().unwrap()[0].clone();
    assert_eq!(config.mode, PermissionMode::ApprovalRequired);
    assert_eq!(config.resume, None);

    h.send("again").await;
    let (_, asked) = h.turn(None).await;
    assert_eq!(asked, 0, "same command prefix is allowed for the session");
    assert_eq!(
        h.answers(),
        vec![Decision::AllowSession, Decision::AllowOnce]
    );
}

#[tokio::test]
async fn session_allow_also_answers_the_requests_already_waiting() {
    let mut h = harness().await;
    h.send("parallel checks").await;
    let mut waiting = Vec::new();
    let mut outcomes = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), h.events.recv())
            .await
            .expect("timed out")
            .expect("closed");
        if let Some(EnvEvent::PermissionPending { permission }) = frame.env_event() {
            waiting.push(permission.request_id);
            if let [first, _] = waiting.as_slice() {
                h.client
                    .request::<PermissionResolve>(&PermissionResolveParams {
                        request_id: first.clone(),
                        decision: Decision::AllowSession,
                    })
                    .await
                    .unwrap();
            }
            continue;
        }
        match frame.thread_event() {
            Some((
                _,
                ThreadEvent::Permission {
                    outcome: Some(outcome),
                    ..
                },
            )) => outcomes.push(outcome),
            Some((_, ThreadEvent::TurnEnded { .. })) => break,
            _ => {}
        }
    }
    assert_eq!(
        outcomes,
        [
            PermissionOutcome::ApprovedSession,
            PermissionOutcome::ApprovedOnce
        ]
    );
    assert_eq!(h.answers(), [Decision::AllowSession, Decision::AllowOnce]);
}

#[tokio::test]
async fn kind_wide_session_allow_answers_later_requests_for_session() {
    let mut h = harness().await;
    h.send("kind network").await;
    let (_, asked) = h.turn(Some(Decision::AllowSession)).await;
    assert_eq!(asked, 1);
    h.send("kind one").await;
    let (_, asked) = h.turn(Some(Decision::AllowSession)).await;
    assert_eq!(asked, 1);
    h.send("kind two").await;
    let (_, asked) = h.turn(None).await;
    assert_eq!(asked, 0);
    assert_eq!(h.answers(), vec![Decision::AllowSession; 3]);
}

#[tokio::test]
async fn denied_native_approval_cancels_the_tool() {
    let mut h = harness().await;
    h.send("fix it").await;
    let (events, _) = h.turn(Some(Decision::Deny)).await;
    assert!(events.iter().any(|e| matches!(
        e,
        ThreadEvent::Permission {
            outcome: Some(PermissionOutcome::Denied),
            ..
        }
    )));
    let (_, items, _) = h.store.snapshot(&h.thread, 100).unwrap();
    let status = items
        .iter()
        .find(|i| matches!(i.body, ItemBody::ExecCommand { .. }))
        .map(|i| i.status);
    assert_eq!(status, Some(ItemStatus::Cancelled));
}
