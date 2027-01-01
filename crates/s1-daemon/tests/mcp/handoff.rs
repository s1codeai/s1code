use super::*;
use s1_protocol::{
    event::{StopReason, Usage},
    handoff::{Action, Decision, OptionsRequest, Phase, Problem, State},
    ids::{ClientMsgId, ItemId, ThreadId},
    ops::{PeerHandoff, PeerHandoffOptions},
};
use std::{fs, path::Path};

impl Linked {
    async fn handoff_fixture(scratch: bool) -> Self {
        Self::for_move(
            paced_harness(Duration::ZERO, PermissionMode::FullAccess).await,
            scratch,
        )
        .await
    }
    async fn for_move(h: Harness, scratch: bool) -> Self {
        let mut node = Self::with_harness(h).await;
        let h = &mut node.h;
        let project = if scratch {
            h.engine.ensure_scratch_project().await.unwrap()
        } else {
            let folder = h._dir.path().join("checkout");
            fs::create_dir(&folder).unwrap();
            git(&folder, &["init", "-q", "-b", "main"]).await;
            fs::write(folder.join("readme"), "base").unwrap();
            git(&folder, &["add", "."]).await;
            git(
                &folder,
                &[
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgSign=false",
                    "commit",
                    "-qm",
                    "base",
                ],
            )
            .await;
            git(
                &folder,
                &[
                    "remote",
                    "add",
                    "origin",
                    "https://example.test/org/repo.git",
                ],
            )
            .await;
            h.engine
                .store()
                .create_project(folder.to_str().unwrap(), "Project", None, 0)
                .unwrap()
        };
        h.thread.project_id = project.project_id.clone();
        h.thread = thread_with_modes(h, PermissionMode::FullAccess, Default::default());
        if scratch {
            h.thread = h
                .engine
                .place_in_scratch(&project, &h.thread.thread_id, "notes")
                .await
                .unwrap();
        }
        node
    }

    async fn decide(&self, id: &ThreadId, action: Action) -> Result<(), Problem> {
        self.rpc
            .request::<PeerHandoff>(&Decision {
                thread_id: id.clone(),
                action,
            })
            .await
            .unwrap()
            .map(|_| ())
    }

    async fn wait_for_move(&self) -> Box<State> {
        let mut events = self.h.engine.hub().subscribe_env();
        let state = || {
            self.h
                .engine
                .store()
                .thread(&self.h.thread.thread_id)
                .unwrap()
                .handoff
        };
        until_published(&mut events, || {
            state().is_some_and(|s| matches!(s.phase, Phase::Failed | Phase::Moved))
        })
        .await;
        state().unwrap()
    }
}

#[tokio::test]
async fn a_cloud_run_cannot_move_its_parent_checkout_to_a_local_worktree() {
    let host = Linked::handoff_fixture(false).await;
    let id = &host.h.thread.thread_id;
    let store = host.h.engine.store();
    store
        .set_cloud(id, &s1_protocol::model::CloudRun::default())
        .unwrap();
    let moved = host
        .rpc
        .request::<s1_protocol::ops::ThreadMoveToWorktree>(
            &s1_protocol::worktree::ThreadMoveToWorktreeParams {
                thread_id: id.clone(),
                branch: Some("cloud-task".into()),
                base_ref: Some("main".into()),
                start_from_origin: Some(false),
            },
        )
        .await;
    let error = moved.unwrap_err();
    assert_eq!(error.code, s1_protocol::ErrorCode::InvalidParams);
    assert_eq!(error.params["reason"], "cloud_workspace");
    assert!(store.thread(id).unwrap().worktree_path.is_none());
}

#[tokio::test]
async fn a_project_stays_with_its_memory_and_library() {
    let host = Linked::handoff_fixture(false).await;
    let mut create = s1_protocol::workstream::WorkstreamCreateParams {
        command_id: s1_protocol::ids::ClientMsgId::new(),
        create: s1_protocol::ops::ThreadCreateParams {
            workspace_strategy: None,
            project_id: host.h.thread.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Launch".into()),
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        },
        look: Default::default(),
        fallback_model: None,
        goal: None,
        opening: None,
    };
    create.look.icon = Some("bolt".into());
    let project = host
        .rpc
        .request::<s1_protocol::ops::WorkstreamCreate>(&create)
        .await
        .unwrap();
    let options = host
        .rpc
        .request::<PeerHandoffOptions>(&OptionsRequest {
            thread_id: project.thread_id,
            item_id: None,
        })
        .await
        .unwrap();
    assert!(matches!(options, Err(Problem::Workstream)), "{options:?}");
}

#[tokio::test]
async fn a_provider_cloud_workspace_cannot_offer_the_local_checkout_for_handoff() {
    let host = Linked::handoff_fixture(false).await;
    let id = &host.h.thread.thread_id;
    let run = s1_protocol::model::CloudRun {
        url: Some("https://example.invalid/run".to_owned()),
    };
    host.h.engine.store().set_cloud(id, &run).unwrap();
    let options = host
        .rpc
        .request::<PeerHandoffOptions>(&OptionsRequest {
            thread_id: id.clone(),
            item_id: None,
        })
        .await
        .unwrap();
    assert!(
        matches!(options, Err(Problem::CloudWorkspace)),
        "{options:?}"
    );
    let action = Action::Start {
        environment_id: "another-machine".into(),
        project_id: None,
        item_id: None,
    };
    assert_eq!(host.decide(id, action).await, Err(Problem::CloudWorkspace));
    let live = host.h.engine.store().thread(id).unwrap();
    assert_eq!(live.cloud, Some(run));
    assert!(live.handoff.is_none());
}

#[tokio::test]
async fn a_handoff_carries_git_history_once_and_holds_to_the_link_until_adopted() {
    let a = Linked::handoff_fixture(false).await;
    let b = Linked::handoff_fixture(false).await;
    let source = &a.h.thread.thread_id;
    let folder = a.h._dir.path().join("checkout");
    fs::write(folder.join("readme"), "staged").unwrap();
    git(&folder, &["add", "readme"]).await;
    fs::write(folder.join("readme"), "unstaged").unwrap();
    fs::write(folder.join("added"), [0, 1, 2]).unwrap();
    fs::write(a.h._dir.path().join("sibling"), "no").unwrap();
    start_parent_turn(&a.h).await;
    until_run_ended(&a.h, source).await;
    let before = a.h.engine.store().timeline(source).unwrap();
    a.add(&b, Access::ApprovalRequired).await;
    let options = a
        .rpc
        .request::<PeerHandoffOptions>(&OptionsRequest {
            thread_id: source.clone(),
            item_id: None,
        })
        .await
        .unwrap()
        .unwrap();
    assert!(!options.scratch);
    let target = options
        .targets
        .iter()
        .find(|item| item.environment_id == b.id)
        .unwrap();
    assert!(target.reason.is_none(), "{target:?}");
    assert_eq!(target.selected.as_ref(), Some(&b.h.thread.project_id));
    let action = Action::Start {
        environment_id: b.id.clone(),
        project_id: None,
        item_id: None,
    };
    let (one, two) = tokio::join!(a.decide(source, action.clone()), a.decide(source, action));
    assert_ne!(one.is_ok(), two.is_ok(), "{one:?} {two:?}");
    let moved = a.wait_for_move().await;
    assert_eq!(moved.phase, Phase::Moved, "{moved:?}");
    assert!(
        a.h.engine
            .store()
            .enqueue_message(source, &ClientMsgId::new(), "forbidden", now_ms())
            .is_err()
    );
    let id = moved.other_thread.unwrap();
    let mut permissions = b.h.engine.hub().subscribe_env();
    let pending = || {
        b.h.engine
            .store()
            .pending_permissions()
            .unwrap()
            .into_iter()
            .find(|p| p.thread_id == id)
    };
    until_published(&mut permissions, || {
        pending().is_some()
            || b.h
                .engine
                .store()
                .runs(&id)
                .unwrap()
                .last()
                .is_some_and(|run| run.ended_at.is_some())
    })
    .await;
    let permission = pending().expect("the destination must honor the restricted link");
    b.h.engine
        .resolve_permission(
            permission.request_id,
            s1_protocol::permission::Decision::Deny,
            None,
        )
        .await
        .unwrap();
    until_run_ended(&b.h, &id).await;
    let received = b.h.engine.store().thread(&id).unwrap();
    assert_eq!(received.permission_mode, PermissionMode::ApprovalRequired);
    let root = Path::new(received.worktree_path.as_ref().unwrap());
    assert_eq!(fs::read(root.join("readme")).unwrap(), b"unstaged");
    assert_eq!(fs::read(root.join("added")).unwrap(), [0, 1, 2]);
    assert!(!root.join("sibling").exists());
    assert_eq!(
        fs::read(b.h._dir.path().join("checkout/readme")).unwrap(),
        b"base"
    );
    assert_eq!(b.h.engine.store().runs(&id).unwrap().len(), 1);
    let items = b.h.engine.store().timeline(&id).unwrap();
    assert!(
        before
            .iter()
            .any(|old| matches!(&old.body, ItemBody::AgentMsg { .. })
                && items.iter().any(|new| new.body == old.body))
    );
    let state = received.handoff.unwrap();
    assert!(state.fenced);
    assert_eq!(state.other_thread.as_ref(), Some(source));
    let options = b
        .rpc
        .request::<PeerHandoffOptions>(&OptionsRequest {
            thread_id: id.clone(),
            item_id: None,
        })
        .await
        .unwrap();
    assert!(matches!(options, Err(Problem::Fenced)));
    b.decide(
        &id,
        Action::Adopt {
            id: state.id.clone(),
        },
    )
    .await
    .unwrap();
    assert!(b.decide(&id, Action::Adopt { id: state.id }).await.is_err());
    assert!(
        !b.h.engine
            .store()
            .thread(&id)
            .unwrap()
            .handoff
            .unwrap()
            .fenced
    );
    assert_eq!(
        b.h.engine.store().thread(&id).unwrap().permission_mode,
        PermissionMode::ApprovalRequired
    );
}

#[tokio::test]
async fn a_handoff_request_needs_a_person_and_the_current_turn_to_finish() {
    let a = Linked::handoff_fixture(true).await;
    let b = Linked::handoff_fixture(true).await;
    a.add(&b, Access::FullAccess).await;
    let folder = Path::new(a.h.thread.worktree_path.as_ref().unwrap());
    fs::write(folder.join("note"), "bring this").unwrap();
    fs::write(folder.join(".env"), "do not share").unwrap();
    let source = &a.h.thread.thread_id;
    let turn = TurnId::new();
    let store = a.h.engine.store();
    store
        .start_turn(source, &turn, TurnTrigger::User, now_ms())
        .unwrap();
    let credential = token(&a.h);
    let ask = || {
        call(
            &a.h,
            &credential,
            "s1_thread_handoff",
            json!({"environmentId":b.id,"continuationPrompt":"finish the note"}),
        )
    };
    let proposed = ask().await;
    assert_eq!(proposed["status"], "pending", "{proposed}");
    assert!(store.thread(source).unwrap().handoff.is_none());
    let item_id = ItemId::from_raw(proposed["turnItemId"].as_str().unwrap());
    assert!(
        a.decide(
            source,
            Action::Start {
                environment_id: b.id.clone(),
                project_id: None,
                item_id: None
            }
        )
        .await
        .is_err()
    );
    a.decide(
        source,
        Action::Start {
            environment_id: b.id.clone(),
            project_id: None,
            item_id: Some(item_id.clone()),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        store.thread(source).unwrap().handoff.unwrap().phase,
        Phase::Waiting
    );
    assert!(
        b.h.engine
            .store()
            .threads()
            .unwrap()
            .iter()
            .all(|thread| thread.handoff.is_none())
    );
    store
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), now_ms())
        .unwrap();
    a.h.engine.notices().turn_ended(source, StopReason::EndTurn);
    let moved = a.wait_for_move().await;
    assert_eq!(moved.phase, Phase::Moved, "{moved:?}");
    let thread = moved.other_thread.unwrap();
    until_run_ended(&b.h, &thread).await;
    let destination = b.h.engine.store().thread(&thread).unwrap();
    let target = Path::new(destination.worktree_path.as_ref().unwrap());
    assert_eq!(fs::read(target.join("note")).unwrap(), b"bring this");
    assert!(!target.join(".env").exists());
    assert!(
        b.h.engine
            .store()
            .timeline(&thread)
            .unwrap()
            .iter()
            .any(|item| matches!(&item.body,ItemBody::UserMsg{text,..} if text=="finish the note"))
    );
    assert_eq!(
        store.item(source, &item_id).unwrap().unwrap().status,
        ItemStatus::Completed
    );
    assert!(a.decide(source, Action::Decline { item_id }).await.is_err());
}

#[tokio::test]
async fn a_read_only_handoff_and_a_declined_or_cancelled_request_never_arrive() {
    let a = Linked::handoff_fixture(true).await;
    let b = Linked::handoff_fixture(true).await;
    let id = &a.h.thread.thread_id;
    a.add(&b, Access::ReadOnly).await;
    let action = Action::Start {
        environment_id: b.id.clone(),
        project_id: None,
        item_id: None,
    };
    assert_eq!(a.decide(id, action).await, Err(Problem::ReadOnly));
    a.add(&b, Access::Auto).await;
    make_live(&a.h, &a.h.thread);
    let credential = token(&a.h);
    let ask = || call(&a.h, &credential, "s1_thread_handoff", json!({}));
    let first = ask().await;
    let item_id = ItemId::from_raw(first["turnItemId"].as_str().unwrap());
    a.decide(
        id,
        Action::Decline {
            item_id: item_id.clone(),
        },
    )
    .await
    .unwrap();
    assert!(
        a.decide(
            id,
            Action::Start {
                environment_id: b.id.clone(),
                project_id: None,
                item_id: Some(item_id)
            }
        )
        .await
        .is_err()
    );
    let second = ask().await;
    let item_id = ItemId::from_raw(second["turnItemId"].as_str().unwrap());
    a.decide(
        id,
        Action::Start {
            environment_id: b.id.clone(),
            project_id: None,
            item_id: Some(item_id.clone()),
        },
    )
    .await
    .unwrap();
    let state = a.h.engine.store().thread(id).unwrap().handoff.unwrap();
    a.decide(id, Action::Cancel { id: state.id }).await.unwrap();
    assert!(a.h.engine.store().thread(id).unwrap().handoff.is_none());
    assert_eq!(
        a.h.engine
            .store()
            .item(id, &item_id)
            .unwrap()
            .unwrap()
            .status,
        ItemStatus::Cancelled
    );
    assert!(
        b.h.engine
            .store()
            .threads()
            .unwrap()
            .iter()
            .all(|thread| thread.handoff.is_none())
    );
}

struct Cut {
    bridge: tokio::task::JoinHandle<()>,
    receipt: tokio::sync::oneshot::Receiver<()>,
    release: Arc<tokio::sync::Notify>,
}

impl Cut {
    async fn between(source: &Linked, target: &Linked, after_save: bool) -> Self {
        use bytes::Bytes;
        use http_body_util::{BodyExt, Full};
        use hyper::{Request, Response, body::Incoming, server::conn::http1, service::service_fn};
        use hyper_util::rt::TokioIo;
        let socket = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        route(source, target, &url);
        let target = target.url.clone();
        let release = Arc::new(tokio::sync::Notify::new());
        let ready = release.clone();
        let (sent, receipt) = tokio::sync::oneshot::channel();
        let bridge = tokio::spawn(async move {
            let http = reqwest::Client::builder().no_proxy().build().unwrap();
            let sent = Arc::new(tokio::sync::Mutex::new(Some(sent)));
            let mut connections = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = socket.accept().await {
                let target = target.clone();
                let ready = ready.clone();
                let http = http.clone();
                let sent = sent.clone();
                connections.spawn(async move {
                    let handler = service_fn(move |request: Request<Incoming>| {
                        let (parts, body) = request.into_parts();
                        let mut call =
                            http.request(parts.method, format!("{target}{}", parts.uri.path()));
                        if let Some(header) = parts.headers.get(http::header::AUTHORIZATION) {
                            call = call.header(http::header::AUTHORIZATION, header)
                        }
                        let ready = ready.clone();
                        let sent = sent.clone();
                        async move {
                            let data = body.collect().await.unwrap().to_bytes();
                            let move_data = parts.uri.path() == "/api/peer-link/handoff";
                            let import = move_data
                                && data.get(4..).is_some_and(|rest| {
                                    rest.windows(8).any(|p| p == br#""Import""#)
                                });
                            if import && !after_save {
                                return Err(std::io::Error::other("lost transfer"));
                            }
                            if move_data && !import && data.windows(9).any(|p| p == br#""Confirm""#)
                            {
                                if let Some(done) = sent.lock().await.take() {
                                    done.send(()).unwrap();
                                }
                                ready.notified().await;
                            }
                            let response = call.body(data).send().await.unwrap();
                            let status = response.status();
                            let bytes = response.bytes().await.unwrap();
                            if import {
                                assert!(status.is_success());
                                assert!(
                                    serde_json::from_slice::<Value>(&bytes).unwrap()["Committed"]
                                        .is_string()
                                );
                                return Err(std::io::Error::other("lost receipt"));
                            }
                            Ok(Response::builder()
                                .status(status)
                                .header("Content-Type", "application/json")
                                .body(Full::<Bytes>::from(bytes))
                                .unwrap())
                        }
                    });
                    let _closed = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), handler)
                        .await;
                });
            }
        });
        Self {
            bridge,
            receipt,
            release,
        }
    }
}

#[tokio::test]
async fn a_lost_request_and_a_lost_acknowledgment_keep_the_source_locked_until_the_target_decides()
{
    for after_save in [true, false] {
        let a = Linked::handoff_fixture(true).await;
        let b = Linked::handoff_fixture(true).await;
        a.add(&b, Access::FullAccess).await;
        let cut = Cut::between(&a, &b, after_save).await;
        let id = &a.h.thread.thread_id;
        let start = Action::Start {
            environment_id: b.id.clone(),
            project_id: None,
            item_id: None,
        };
        a.decide(id, start.clone()).await.unwrap();
        tokio::time::timeout(EVENT_WAIT, cut.receipt)
            .await
            .unwrap()
            .unwrap();
        let store = a.h.engine.store();
        let state = store.thread(id).unwrap().handoff.unwrap();
        assert_eq!(state.phase, Phase::Checking);
        assert!(
            store
                .enqueue_message(id, &ClientMsgId::new(), "not yet", now_ms())
                .is_err()
        );
        assert!(a.decide(id, start).await.is_err());
        assert!(a.decide(id, Action::Cancel { id: state.id }).await.is_err());
        cut.release.notify_one();
        let final_state = a.wait_for_move().await;
        let targets: Vec<_> =
            b.h.engine
                .store()
                .threads()
                .unwrap()
                .into_iter()
                .filter(|thread| thread.handoff.is_some())
                .collect();
        if after_save {
            assert_eq!(final_state.phase, Phase::Moved);
            let destination = final_state.other_thread.unwrap();
            assert_eq!(targets.len(), 1);
            assert_eq!(targets[0].thread_id, destination);
            until_run_ended(&b.h, &destination).await;
            assert_eq!(b.h.engine.store().runs(&destination).unwrap().len(), 1);
        } else {
            assert_eq!(final_state.phase, Phase::Failed);
            assert!(targets.is_empty());
            store
                .enqueue_message(id, &ClientMsgId::new(), "here", now_ms())
                .unwrap();
        }
        cut.bridge.abort();
    }
}

#[tokio::test]
async fn restart_after_an_import_was_saved_finds_the_existing_copy_and_never_starts_two_turns() {
    let target = Linked::handoff_fixture(true).await;
    let (target, dir, thread) = tokio::task::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Store::open(&dir.path().join("s1.db")).unwrap());
            let h = harness_in(db, dir, Duration::ZERO, PermissionMode::FullAccess).await;
            let source = Linked::for_move(h, true).await;
            let id = &source.h.thread.thread_id;
            source.add(&target, Access::FullAccess).await;
            let cut = Cut::between(&source, &target, true).await;
            source
                .decide(
                    id,
                    Action::Start {
                        environment_id: target.id.clone(),
                        project_id: None,
                        item_id: None,
                    },
                )
                .await
                .unwrap();
            tokio::time::timeout(EVENT_WAIT, cut.receipt)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                source
                    .h
                    .engine
                    .store()
                    .thread(id)
                    .unwrap()
                    .handoff
                    .unwrap()
                    .phase,
                Phase::Checking
            );
            source.h.engine.close_connections().await;
            cut.bridge.abort();
            route(&source, &target, &target.url);
            (target, source.h._dir, source.h.thread)
        })
    })
    .await
    .unwrap();
    let db = Arc::new(Store::open(&dir.path().join("s1.db")).unwrap());
    db.reconcile(now_ms()).unwrap();
    assert!(
        db.enqueue_message(
            &thread.thread_id,
            &ClientMsgId::new(),
            "cannot race recovery",
            now_ms()
        )
        .is_err()
    );
    let engine = Engine::new(db, common::fake_launcher(Duration::ZERO), "restored");
    engine.refresh_agents().await;
    let endpoint = engine.start_mcp().await.unwrap();
    let source = Linked::with_harness(Harness {
        engine,
        endpoint,
        thread,
        _dir: dir,
    })
    .await;
    let state = source.wait_for_move().await;
    assert_eq!(state.phase, Phase::Moved, "{state:?}");
    let child = state.other_thread.unwrap();
    until_run_ended(&target.h, &child).await;
    let received = target
        .h
        .engine
        .store()
        .threads()
        .unwrap()
        .into_iter()
        .filter(|t| t.handoff.is_some())
        .map(|t| t.thread_id)
        .collect::<Vec<_>>();
    assert_eq!(received, std::slice::from_ref(&child));
    assert_eq!(target.h.engine.store().runs(&child).unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_handoff_preserves_the_checkout_and_marks_the_card_failed_instead_of_accepted() {
    let source = Linked::handoff_fixture(true).await;
    let target = Linked::handoff_fixture(true).await;
    source.add(&target, Access::ApprovalRequired).await;
    let id = &source.h.thread.thread_id;
    let folder = Path::new(source.h.thread.worktree_path.as_ref().unwrap());
    fs::create_dir_all(folder.join("nested/.git")).unwrap();
    fs::write(folder.join("valuable"), "safe").unwrap();
    let turn = TurnId::new();
    let store = source.h.engine.store();
    store
        .start_turn(id, &turn, TurnTrigger::User, now_ms())
        .unwrap();
    let proposed = call(
        &source.h,
        &token(&source.h),
        "s1_thread_handoff",
        json!({"environmentId":target.id}),
    )
    .await;
    let card = ItemId::from_raw(proposed["turnItemId"].as_str().unwrap());
    store
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), now_ms())
        .unwrap();
    source
        .decide(
            id,
            Action::Start {
                environment_id: target.id.clone(),
                project_id: None,
                item_id: Some(card.clone()),
            },
        )
        .await
        .unwrap();
    let state = source.wait_for_move().await;
    assert_eq!(state.phase, Phase::Failed);
    assert_eq!(state.error, Some(Problem::UnsafeFolder));
    assert_eq!(
        store.item(id, &card).unwrap().unwrap().status,
        ItemStatus::Failed
    );
    let mut events = source.h.engine.hub().subscribe_thread(id);
    until_published(&mut events, || {
        store
            .runs(id)
            .unwrap()
            .iter()
            .any(|run| run.turn_id != turn && run.ended_at.is_some())
    })
    .await;
    assert_eq!(
        store
            .timeline(id)
            .unwrap()
            .iter()
            .filter(
                |item| matches!(&item.body,ItemBody::UserMsg{text,client_msg_id:Some(key),..}
            if key.as_str().starts_with("s1-wake:") && text.contains("unsafe_folder"))
            )
            .count(),
        1
    );
    assert_eq!(fs::read(folder.join("valuable")).unwrap(), b"safe");
    assert!(
        target
            .h
            .engine
            .store()
            .threads()
            .unwrap()
            .iter()
            .all(|t| t.handoff.is_none())
    );
    source
        .decide(id, Action::Cancel { id: state.id })
        .await
        .unwrap();
    assert!(store.thread(id).unwrap().handoff.is_none());
    store
        .enqueue_message(id, &ClientMsgId::new(), "here", now_ms())
        .unwrap();
}
