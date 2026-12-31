use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::{EnvEvent, PermissionOutcome, StopReason, ThreadEvent};
use s1_protocol::ids::ClientMsgId;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::ThreadStatus;
use s1_protocol::ops::{
    Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::EventFrame;
use s1_protocol::{ErrorCode, ProjectSummary, ThreadSummary};
use s1_transport::Connection;
use tokio::sync::mpsc;

mod common;

struct Harness {
    engine: Arc<Engine>,
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    harness_with(Duration::ZERO).await
}

async fn harness_with(pace: Duration) -> Harness {
    harness_with_store(pace, Store::open_in_memory().unwrap()).await
}

async fn harness_with_store(pace: Duration, store: Store) -> Harness {
    let store = Arc::new(store);
    let launcher = common::fake_launcher(pace);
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
            tracked_folders: Vec::new(),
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

#[tokio::test]
async fn unreadable_turns_are_reported_on_both_page_reads_and_recover_after_repair() {
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::TurnId;
    use s1_protocol::item::Item;
    use s1_protocol::ops::{ThreadHistory, ThreadHistoryParams};

    let dir = tempfile::tempdir().unwrap();
    let db = Store::path(dir.path());
    let h = harness_with_store(Duration::ZERO, Store::open(&db).unwrap()).await;
    let thread_id = new_thread(&h).await.thread_id;
    let turn = TurnId::new();
    h.store
        .start_turn(&thread_id, &turn, TurnTrigger::User, 1)
        .unwrap();
    let message = |text: &str| {
        Item::new(
            turn.clone(),
            ItemStatus::Completed,
            ItemBody::AgentMsg { text: text.into() },
            2,
        )
    };
    let last = message("second");
    for item in [message("first"), last.clone()] {
        h.store
            .append(&thread_id, &ThreadEvent::for_item(item), 2)
            .unwrap();
    }
    let subscription = ThreadSubscribeParams {
        thread_id: thread_id.clone(),
        after_seq: None,
    };
    let history = ThreadHistoryParams {
        thread_id,
        before_item: last.item_id,
        limit: 1,
    };
    let connection = rusqlite::Connection::open(db).unwrap();
    connection
        .execute("UPDATE turns SET trigger = 'unknown'", [])
        .unwrap();
    let page = h.client.request::<ThreadHistory>(&history).await;
    let snapshot = h.client.request::<ThreadSubscribe>(&subscription).await;
    for error in [page.unwrap_err(), snapshot.unwrap_err()] {
        assert_eq!(error.code, ErrorCode::Internal);
        assert!(!error.allows_retry());
    }
    connection
        .execute(
            "UPDATE turns SET trigger = ?1",
            [TurnTrigger::User.as_str()],
        )
        .unwrap();
    let page = h.client.request::<ThreadHistory>(&history).await.unwrap();
    assert_eq!(page.turns[0].turn_id, turn);
    let snapshot = h
        .client
        .request::<ThreadSubscribe>(&subscription)
        .await
        .unwrap();
    assert!(matches!(snapshot, ThreadSubscription::Snapshot { turns, .. } if turns == page.turns));
    h.engine.shutdown().await;
}

async fn new_thread(h: &Harness) -> ThreadSummary {
    h.client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("fix parser".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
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
async fn pin_is_persisted_and_broadcast() {
    let mut h = harness().await;
    let thread = new_thread(&h).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let patch = |pinned| ThreadUpdateParams {
        pinned: Some(pinned),
        ..ThreadUpdateParams::new(thread.thread_id.clone())
    };
    let pinned = h
        .client
        .request::<ThreadUpdate>(&patch(true))
        .await
        .unwrap();
    assert!(pinned.organization.pinned_at.is_some());
    assert_eq!(pinned.updated_at, thread.updated_at);
    loop {
        if let Some(EnvEvent::ThreadUpserted { thread: t }) =
            next_event(&mut h.events).await.env_event()
            && t.thread_id == thread.thread_id
        {
            assert_eq!(t.organization.pinned_at, pinned.organization.pinned_at);
            break;
        }
    }
    let snapshot = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    assert_eq!(
        snapshot.threads[0].organization.pinned_at,
        pinned.organization.pinned_at
    );
    let unpinned = h
        .client
        .request::<ThreadUpdate>(&patch(false))
        .await
        .unwrap();
    assert_eq!(unpinned.organization.pinned_at, None);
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
            follow_up: None,
            title_seed: None,
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_1"),
            text: "Fix the failing parser test".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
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
        ThreadEvent::TurnEnded {
            stop_reason, usage, ..
        } => {
            assert_eq!(*stop_reason, StopReason::EndTurn);
            assert!(usage.context_tokens.is_some_and(|t| t > 0));
            assert_eq!(usage.context_window, Some(200_000));
        }
        other => panic!("unexpected {other:?}"),
    }
    match h
        .client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap()
    {
        ThreadSubscription::Snapshot { turns, .. } => {
            assert_eq!(turns.len(), 1);
            assert!(turns[0].context_tokens.is_some_and(|t| t > 0));
            assert_eq!(turns[0].context_window, Some(200_000));
        }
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
    assert_eq!(kinds.first().copied(), Some("user_msg"));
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
            follow_up: None,
            title_seed: None,
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_1"),
            text: "Fix the failing parser test".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    assert!(dup.duplicate);
    assert_eq!(dup.item_id, sent.item_id);

    h.engine.checkpoints().settle(&thread.thread_id).await;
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
async fn messages_require_hello_and_unknown_ops_fail() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, common::fake_launcher(Duration::ZERO), "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    let err = client.request::<EnvSubscribe>(&Empty {}).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HandshakeRequired);
    client.hello("t").await.unwrap();
    let err = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: "prj_missing".into(),
            agent_id: "nope".into(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn uploaded_images_and_files_are_claimed_by_the_message_that_sends_them() {
    use s1_protocol::ops::{
        AttachmentImageParams, AttachmentImageRead, AttachmentUpload, AttachmentUploadParams,
    };
    let h = harness().await;
    let thread = new_thread(&h).await;
    let upload = |mime_type: &str| AttachmentUploadParams {
        name: "shot.png".into(),
        mime_type: mime_type.into(),
        data_base64: "cG5n".into(),
    };
    let drawing = h
        .client
        .request::<AttachmentUpload>(&upload("image/svg+xml"))
        .await
        .unwrap();
    assert_eq!(drawing.kind, s1_protocol::attachment::AttachmentKind::File);
    let empty = AttachmentUploadParams {
        data_base64: String::new(),
        ..upload("image/png")
    };
    let rejected = h
        .client
        .request::<AttachmentUpload>(&empty)
        .await
        .unwrap_err();
    assert_eq!(rejected.code, ErrorCode::AttachmentRejected);
    assert_eq!(rejected.params["reason"], "unreadable");
    let pending = h
        .client
        .request::<AttachmentUpload>(&upload("image/png"))
        .await
        .unwrap();
    assert!(pending.id.starts_with("pending-"));
    let file = h
        .client
        .request::<AttachmentUpload>(&AttachmentUploadParams {
            name: "notes.md".into(),
            ..upload("text/markdown")
        })
        .await
        .unwrap();
    assert_eq!(file.kind, s1_protocol::attachment::AttachmentKind::File);
    let read = |thread_id: Option<&s1_protocol::ids::ThreadId>, attachment_id: &str| {
        AttachmentImageParams {
            thread_id: thread_id.cloned(),
            attachment_id: attachment_id.into(),
        }
    };
    let preview = h
        .client
        .request::<AttachmentImageRead>(&read(None, &pending.id))
        .await
        .unwrap();
    assert_eq!(
        (preview.mime_type.as_str(), preview.data_base64.as_str()),
        ("image/png", "cG5n")
    );
    h.client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::from_raw("cm_image"),
            text: String::new(),
            fresh_context: false,
            context: None,
            attachments: vec![pending.clone(), file],
        })
        .await
        .unwrap();
    let sent = h
        .store
        .timeline(&thread.thread_id)
        .unwrap()
        .into_iter()
        .find_map(|item| match item.body {
            ItemBody::UserMsg { attachments, .. } if !attachments.is_empty() => Some(attachments),
            _ => None,
        })
        .expect("the user message keeps its image");
    assert_eq!(sent[1].name, "notes.md");
    let mut params = s1_protocol::asset::AssetUrlParams {
        subject: s1_protocol::asset::AssetSubject::Attachment {
            thread_id: Some(thread.thread_id.clone()),
            attachment_id: sent[1].id.clone(),
            name: sent[1].name.clone(),
            mime_type: sent[1].mime_type.clone(),
        },
        purpose: s1_protocol::asset::AssetPurpose::View,
    };
    let file = h
        .client
        .request::<s1_protocol::ops::AssetUrl>(&params)
        .await
        .unwrap();
    assert_eq!(file.kind, s1_protocol::asset::PreviewKind::Text);
    assert_eq!(
        reqwest::get(file.url).await.unwrap().bytes().await.unwrap(),
        "png"
    );
    if let s1_protocol::asset::AssetSubject::Attachment { thread_id, .. } = &mut params.subject {
        *thread_id = None;
    }
    assert_eq!(
        h.client
            .request::<s1_protocol::ops::AssetUrl>(&params)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert!(!sent[1].id.starts_with("pending-"));
    assert!(!sent[0].id.starts_with("pending-"));
    assert_eq!(sent[0].name, "shot.png");
    let shown = h
        .client
        .request::<AttachmentImageRead>(&read(Some(&thread.thread_id), &sent[0].id))
        .await
        .unwrap();
    assert_eq!(shown.data_base64, "cG5n");
    let unscoped = h
        .client
        .request::<AttachmentImageRead>(&read(None, &sent[0].id))
        .await
        .unwrap_err();
    assert_eq!(unscoped.code, ErrorCode::NotFound);
}
