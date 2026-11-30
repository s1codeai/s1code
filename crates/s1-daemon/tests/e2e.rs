use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use s1_acp::jsonrpc::{RpcPeer, Tap};
use s1_acp::registry::{AgentRegistry, AgentSpec};
use s1_daemon::client::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::launcher::{AgentLauncher, LaunchError, Launched};
use s1_daemon::server::handle_connection;
use s1_daemon::store::Store;
use s1_fake_agent::{BASIC, Frame, ReplayOptions, parse, replay};
use s1_protocol::event::{EnvEvent, PermissionOutcome, StopReason, ThreadEvent};
use s1_protocol::ids::ClientMsgId;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::ThreadStatus;
use s1_protocol::ops::{
    Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::EventFrame;
use s1_protocol::{ErrorCode, ProjectSummary, ThreadSummary};
use s1_transport::Connection;
use tokio::sync::mpsc;

struct FakeLauncher {
    registry: AgentRegistry,
    frames: Vec<Frame>,
    options: ReplayOptions,
}

impl AgentLauncher for FakeLauncher {
    fn launch(
        &self,
        _agent_id: &str,
        _cwd: &Path,
        tap: Option<Tap>,
    ) -> Result<Launched, LaunchError> {
        let (client_side, agent_side) = tokio::io::duplex(1 << 16);
        let (agent_r, agent_w) = tokio::io::split(agent_side);
        let frames = self.frames.clone();
        let options = self.options;
        tokio::spawn(async move {
            let _ = replay(&frames, agent_r, agent_w, options).await;
        });
        let (client_r, client_w) = tokio::io::split(client_side);
        let (peer, incoming) = RpcPeer::start(client_r, client_w, tap);
        Ok(Launched {
            peer,
            incoming,
            process: None,
        })
    }

    fn registry(&self) -> &AgentRegistry {
        &self.registry
    }
}

struct Harness {
    engine: Arc<Engine>,
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    harness_with(ReplayOptions::instant()).await
}

async fn harness_with(options: ReplayOptions) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let launcher = Arc::new(FakeLauncher {
        registry: AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", "s1-fake-agent", &[])),
        frames: parse(BASIC).unwrap(),
        options,
    });
    let engine = Engine::new(store.clone(), launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("e2e").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
        })
        .await
        .unwrap();
    Harness {
        engine,
        store,
        client,
        events,
        project,
        _dir: dir,
    }
}

async fn new_thread(h: &Harness) -> ThreadSummary {
    h.client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("fix parser".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: None,
            orchestration: false,
        })
        .await
        .unwrap()
}

async fn next_event(events: &mut mpsc::UnboundedReceiver<EventFrame>) -> EventFrame {
    tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .expect("timed out waiting for an event")
        .expect("event stream closed")
}

#[tokio::test]
async fn approval_flow_runs_end_to_end() {
    let mut h = harness().await;
    let thread = new_thread(&h).await;
    let snapshot = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    assert_eq!(snapshot.threads.len(), 1);
    let sub = h
        .client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    assert!(matches!(
        sub,
        ThreadSubscription::Snapshot {
            snapshot_seq: 0,
            ..
        }
    ));

    let sent = h
        .client
        .request::<MessageSend>(&MessageSendParams {
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_1"),
            text: "Fix the failing parser test".into(),
        })
        .await
        .unwrap();
    assert!(!sent.duplicate);

    let mut thread_seqs = Vec::new();
    let mut thread_events = Vec::new();
    let mut env_events = Vec::new();
    let mut resolved = false;
    loop {
        let frame = next_event(&mut h.events).await;
        if let Some(event) = frame.env_event() {
            env_events.push(event);
            continue;
        }
        let (_, event) = frame.thread_event().unwrap();
        thread_seqs.push(frame.seq);
        if let ThreadEvent::Permission {
            permission,
            outcome: None,
        } = &event
        {
            assert_eq!(permission.action, ActionCode::Execute);
            assert_eq!(permission.command.as_deref(), Some("cargo test"));
            let scope = permission.scope.as_ref().unwrap();
            assert_eq!(scope.label.as_deref(), Some("cargo test"));
            assert_eq!(
                h.store.thread(&thread.thread_id).unwrap().status,
                ThreadStatus::WaitingApproval
            );
            h.client
                .request::<PermissionResolve>(&PermissionResolveParams {
                    request_id: permission.request_id.clone(),
                    decision: Decision::AllowSession,
                })
                .await
                .unwrap();
            let again = h
                .client
                .request::<PermissionResolve>(&PermissionResolveParams {
                    request_id: permission.request_id.clone(),
                    decision: Decision::Deny,
                })
                .await
                .unwrap_err();
            assert_eq!(again.code, ErrorCode::AlreadyResolved);
            resolved = true;
        }
        let done = matches!(event, ThreadEvent::TurnEnded { .. });
        thread_events.push(event);
        if done {
            break;
        }
    }
    assert!(resolved);
    assert!(
        thread_seqs.windows(2).all(|w| w[0] < w[1]),
        "{thread_seqs:?}"
    );

    match thread_events.last().unwrap() {
        ThreadEvent::TurnEnded { stop_reason, .. } => assert_eq!(*stop_reason, StopReason::EndTurn),
        other => panic!("unexpected {other:?}"),
    }
    assert!(thread_events.iter().any(|e| matches!(
        e,
        ThreadEvent::Permission {
            outcome: Some(PermissionOutcome::ApprovedSession),
            ..
        }
    )));
    assert!(
        env_events
            .iter()
            .any(|e| matches!(e, EnvEvent::PermissionPending { .. }))
    );
    assert!(
        env_events
            .iter()
            .any(|e| matches!(e, EnvEvent::PermissionResolved { .. }))
    );

    let (_, items, _) = h.store.snapshot(&thread.thread_id, 100).unwrap();
    let kinds: Vec<&str> = items.iter().map(|i| i.kind()).collect();
    assert_eq!(kinds.first(), Some(&"user_msg"));
    for kind in [
        "thought",
        "plan",
        "read_search",
        "edit_diff",
        "exec_command",
        "agent_msg",
    ] {
        assert!(kinds.contains(&kind), "missing {kind} in {kinds:?}");
    }
    let exec = items
        .iter()
        .find_map(|i| match &i.body {
            ItemBody::ExecCommand {
                command,
                exit_code,
                output,
                ..
            } => Some((i.status, command.clone(), *exit_code, output.head.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(exec.0, ItemStatus::Completed);
    assert_eq!(exec.1, "cargo test");
    assert_eq!(exec.2, Some(0));
    assert!(exec.3.contains("test result: ok. 3 passed"), "{}", exec.3);
    let edit = items
        .iter()
        .find_map(|i| match &i.body {
            ItemBody::EditDiff { added, removed, .. } => Some((*added, *removed)),
            _ => None,
        })
        .unwrap();
    assert_eq!(edit, (1, 1));
    let answers: Vec<&str> = items
        .iter()
        .filter_map(|i| match &i.body {
            ItemBody::AgentMsg { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(answers.last().unwrap().contains("3 parser tests pass"));

    let stored = h.store.raw_event_types(&thread.thread_id).unwrap();
    assert!(stored.iter().all(|(_, t)| t != "agent_delta"), "{stored:?}");
    assert!(stored.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(
        h.store.thread(&thread.thread_id).unwrap().status,
        ThreadStatus::Completed
    );

    let dup = h
        .client
        .request::<MessageSend>(&MessageSendParams {
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_1"),
            text: "Fix the failing parser test".into(),
        })
        .await
        .unwrap();
    assert!(dup.duplicate);
    assert_eq!(dup.item_id, sent.item_id);

    let last_seq = h.store.thread(&thread.thread_id).unwrap().last_seq;
    let (client2_io, server2_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server2_io),
    ));
    let (client2, mut events2) = DaemonClient::over(Connection::new(client2_io));
    client2.hello("second").await.unwrap();
    let resumed = client2
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: Some(last_seq - 2),
        })
        .await
        .unwrap();
    assert_eq!(
        resumed,
        ThreadSubscription::Catchup {
            from_seq: last_seq - 2
        }
    );
    let mut caught = Vec::new();
    while caught.len() < 2 {
        caught.push(next_event(&mut events2).await.seq);
    }
    assert_eq!(caught.last(), Some(&last_seq));

    let fresh = client2
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    match fresh {
        ThreadSubscription::Snapshot {
            snapshot_seq,
            items,
            turns,
            ..
        } => {
            assert_eq!(snapshot_seq, last_seq);
            assert!(items.len() >= 8);
            assert_eq!(turns.len(), 1);
            assert!(turns[0].ended_at.is_some());
        }
        other => panic!("unexpected {other:?}"),
    }
    h.engine.shutdown().await;
}

#[tokio::test]
async fn denied_command_is_not_run_by_the_terminal_gate() {
    let mut h = harness().await;
    let thread = new_thread(&h).await;
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    h.client
        .request::<MessageSend>(&MessageSendParams {
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_deny"),
            text: "go".into(),
        })
        .await
        .unwrap();
    loop {
        let frame = next_event(&mut h.events).await;
        let Some((_, event)) = frame.thread_event() else {
            continue;
        };
        if let ThreadEvent::Permission {
            permission,
            outcome: None,
        } = &event
        {
            h.client
                .request::<PermissionResolve>(&PermissionResolveParams {
                    request_id: permission.request_id.clone(),
                    decision: Decision::Deny,
                })
                .await
                .unwrap();
        }
        if matches!(event, ThreadEvent::TurnEnded { .. }) {
            break;
        }
    }
    let (_, items, _) = h.store.snapshot(&thread.thread_id, 100).unwrap();
    let exec_output = items.iter().find_map(|i| match &i.body {
        ItemBody::ExecCommand { output, .. } => Some(output.head.clone()),
        _ => None,
    });
    assert_eq!(exec_output.as_deref().unwrap_or(""), "");
    h.engine.shutdown().await;
}

#[tokio::test]
async fn messages_require_hello_and_unknown_ops_fail() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let launcher = Arc::new(FakeLauncher {
        registry: AgentRegistry::empty(),
        frames: vec![],
        options: ReplayOptions::instant(),
    });
    let engine = Engine::new(store, launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    let err = client.request::<EnvSubscribe>(&Empty {}).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HandshakeRequired);
    client.hello("t").await.unwrap();
    let err = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: "prj_missing".into(),
            agent_id: "nope".into(),
            title: None,
            permission_mode: None,
            model_id: None,
            orchestration: false,
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[tokio::test]
#[ignore = "regenerates crates/s1-client-core/fixtures/approval.jsonl"]
async fn record_client_fixture() {
    use s1_client_core::{Fixture, FixtureFrame};
    use s1_protocol::rpc::ServerMessage;

    let mut h = harness_with(ReplayOptions::default()).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let thread = new_thread(&h).await;
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let started = std::time::Instant::now();
    h.client
        .request::<MessageSend>(&MessageSendParams {
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_fixture"),
            text: "Fix the failing parser test".into(),
        })
        .await
        .unwrap();
    let mut fixture = Fixture::default();
    let mut due: Option<(tokio::time::Instant, s1_protocol::RequestId)> = None;
    loop {
        let frame = match &due {
            Some((at, _)) => tokio::select! {
                frame = next_event(&mut h.events) => Some(frame),
                _ = tokio::time::sleep_until(*at) => None,
            },
            None => Some(next_event(&mut h.events).await),
        };
        let Some(frame) = frame else {
            if let Some((_, request_id)) = due.take() {
                h.client
                    .request::<PermissionResolve>(&PermissionResolveParams {
                        request_id,
                        decision: Decision::AllowOnce,
                    })
                    .await
                    .unwrap();
            }
            continue;
        };
        let t_ms = started.elapsed().as_millis() as u64;
        if let Some((
            _,
            ThreadEvent::Permission {
                permission,
                outcome: None,
            },
        )) = frame.thread_event()
        {
            due = Some((
                tokio::time::Instant::now() + Duration::from_millis(1200),
                permission.request_id,
            ));
        }
        let ended = matches!(
            frame.thread_event(),
            Some((_, ThreadEvent::TurnEnded { .. }))
        );
        fixture.frames.push(FixtureFrame {
            t_ms,
            msg: ServerMessage::Event(frame),
        });
        if ended {
            break;
        }
    }
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../s1-client-core/fixtures/approval.jsonl");
    let root = std::fs::canonicalize(h._dir.path())
        .unwrap()
        .display()
        .to_string();
    std::fs::write(path, fixture.to_jsonl().replace(&root, "/work/sandbox")).unwrap();
    h.engine.shutdown().await;
}
