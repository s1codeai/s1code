use super::*;
use s1_daemon::agent::launcher::Launcher;
use s1_protocol::onboarding::*;
use s1_protocol::ops::*;
use s1_provider::{AgentRegistry, testing::install_script};
use serde_json::json;
use std::path::Path;

async fn welcome(home: &Path) -> Harness {
    let env = [
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), format!("{}:/usr/bin:/bin", home.display())),
    ]
    .into();
    let fake = Arc::new(s1_provider::fake::FakeProvider::new(Duration::ZERO));
    let launcher = Launcher::new(AgentRegistry::builtin(), env)
        .with_provider(s1_protocol::AgentKind::Claude, fake.clone())
        .with_provider(s1_protocol::AgentKind::Codex, fake.clone())
        .with_provider(s1_protocol::AgentKind::Agy, fake.clone())
        .with_provider(s1_protocol::AgentKind::Grok, fake);
    harness_with_launcher(Arc::new(launcher)).await
}

async fn auth_phase(h: &Harness, mut s: AuthState, phase: AuthPhase) -> AuthState {
    tokio::time::timeout(Duration::from_secs(8), async {
        while s.phase != phase {
            assert!(
                !matches!(
                    s.phase,
                    AuthPhase::Failed | AuthPhase::Succeeded | AuthPhase::Cancelled
                ),
                "{s:?}"
            );
            s = h
                .client
                .request::<ProviderAuthState>(&StateQuery {
                    instance_id: s.instance_id,
                    after_revision: Some(s.revision),
                })
                .await
                .unwrap();
        }
        s
    })
    .await
    .unwrap()
}

async fn start_auth(h: &Harness, id: &str, method: &str, mode: CallbackMode) -> AuthState {
    h.client
        .request::<ProviderAuthStart>(&AuthStart {
            instance_id: id.into(),
            method_id: Some(method.into()),
            callback_mode: mode,
        })
        .await
        .unwrap()
}

fn flow(s: &AuthState) -> AuthFlow {
    AuthFlow {
        instance_id: s.instance_id.clone(),
        flow_id: s.flow_id.clone().unwrap(),
    }
}

#[tokio::test]
async fn welcome_replays_code_login_and_rejects_stale_flow_and_interaction_ids() {
    let dir = tempfile::tempdir().unwrap();
    install_script(
        dir.path(),
        "claude",
        include_str!("../fixtures/welcome/claude.sh"),
    );
    install_script(
        dir.path(),
        "agy",
        include_str!("../fixtures/welcome/agy.sh"),
    );
    let h = welcome(dir.path()).await;
    let claude = start_auth(&h, "claude", "claudeai", CallbackMode::Client).await;
    let claude = auth_phase(&h, claude, AuthPhase::Waiting).await;
    assert!(matches!(
        claude.interaction,
        Some(Interaction::Browser {
            accepts_callback: true,
            ..
        })
    ));
    let cancelled = h
        .client
        .request::<ProviderAuthCancel>(&flow(&claude))
        .await
        .unwrap();
    assert_eq!(cancelled.phase, AuthPhase::Cancelled);
    let next = start_auth(&h, "claude", "console", CallbackMode::Client).await;
    let next = auth_phase(&h, next, AuthPhase::Waiting).await;
    assert_ne!(claude.flow_id, next.flow_id);
    assert!(
        h.client
            .request::<ProviderAuthCancel>(&flow(&claude))
            .await
            .is_err()
    );
    let sent = h
        .client
        .request::<ProviderAuthComplete>(&AuthComplete {
            flow: flow(&next),
            callback_url: "fixture-code".into(),
        })
        .await
        .unwrap();
    auth_phase(&h, sent, AuthPhase::Succeeded).await;

    let agy = start_auth(&h, "agy", "oauth-personal", CallbackMode::Client).await;
    let agy = auth_phase(&h, agy, AuthPhase::Waiting).await;
    let mut response = AuthRespond {
        flow: flow(&agy),
        interaction_id: "stale".into(),
        values: [("code".into(), "fixture-code".into())].into(),
    };
    assert!(
        h.client
            .request::<ProviderAuthRespond>(&response)
            .await
            .is_err()
    );
    response.interaction_id = "code".into();
    let result = h
        .client
        .request::<ProviderAuthRespond>(&response)
        .await
        .unwrap();
    auth_phase(&h, result, AuthPhase::Succeeded).await;
}

#[tokio::test]
async fn welcome_signs_in_to_grok_with_the_code_its_cli_prints() {
    let dir = tempfile::tempdir().unwrap();
    nix::unistd::mkfifo(&dir.path().join("callback"), nix::sys::stat::Mode::S_IRWXU).unwrap();
    install_script(
        dir.path(),
        "grok",
        include_str!("../fixtures/welcome/grok.sh"),
    );
    let h = welcome(dir.path()).await;
    let state = start_auth(&h, "grok", "grok", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    let Some(Interaction::DeviceCode { url, user_code, .. }) = &state.interaction else {
        panic!("{state:?}");
    };
    assert_eq!(
        url,
        "https://accounts.x.ai/oauth2/device?user_code=G2RN-ZHSQ"
    );
    assert_eq!(user_code, "G2RN-ZHSQ");
    std::fs::write(dir.path().join("callback"), "approved\n").unwrap();
    auth_phase(&h, state, AuthPhase::Succeeded).await;
}

async fn grok_harness(home: &Path) -> Harness {
    let env = [
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), format!("{}:/usr/bin:/bin", home.display())),
    ]
    .into();
    let launcher = Launcher::new(AgentRegistry::builtin(), env).with_provider(
        s1_protocol::AgentKind::Grok,
        Arc::new(s1_acp::AcpProvider::grok()),
    );
    let h = harness_with_launcher(Arc::new(launcher)).await;
    h.engine.refresh_agents().await;
    h
}

fn agent_status(h: &Harness, id: &str) -> AgentStatus {
    let agent = h.engine.agents().into_iter().find(|a| a.agent_id == id);
    let agent = agent.unwrap();
    assert!(!agent.probe_pending);
    agent.status
}

#[tokio::test]
async fn a_finished_sign_in_already_shows_on_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    nix::unistd::mkfifo(&dir.path().join("callback"), nix::sys::stat::Mode::S_IRWXU).unwrap();
    let grok = include_str!("../fixtures/welcome/grok.sh");
    install_script(dir.path(), "grok", grok);
    let h = grok_harness(dir.path()).await;
    assert_eq!(agent_status(&h, "grok"), AgentStatus::Unauthenticated);
    let state = start_auth(&h, "grok", "grok", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    std::fs::write(dir.path().join("callback"), "approved\n").unwrap();
    auth_phase(&h, state, AuthPhase::Succeeded).await;
    assert_eq!(agent_status(&h, "grok"), AgentStatus::Ready);
}

#[tokio::test]
async fn an_account_that_ends_up_signed_in_is_never_reported_as_a_failed_sign_in() {
    let grok = include_str!("../fixtures/welcome/grok.sh");
    for quirk in [&["unprompted"][..], &["unprompted", "crashes"]] {
        let dir = tempfile::tempdir().unwrap();
        install_script(dir.path(), "grok", grok);
        for file in quirk {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let h = grok_harness(dir.path()).await;
        let state = start_auth(&h, "grok", "grok", CallbackMode::Client).await;
        let state = auth_phase(&h, state, AuthPhase::Succeeded).await;
        assert_eq!(state.failure, None, "{quirk:?}");
        assert_eq!(agent_status(&h, "grok"), AgentStatus::Ready, "{quirk:?}");
    }
}

#[tokio::test]
async fn switching_accounts_still_reports_a_failed_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let grok = include_str!("../fixtures/welcome/grok.sh");
    install_script(dir.path(), "grok", grok);
    for file in ["unprompted", "crashes", "signed-in"] {
        std::fs::write(dir.path().join(file), "").unwrap();
    }
    let h = grok_harness(dir.path()).await;
    assert_eq!(agent_status(&h, "grok"), AgentStatus::Ready);
    let state = start_auth(&h, "grok", "grok", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Failed).await;
    assert_eq!(state.failure, Some(SetupFailure::SignInFailed));
}

#[tokio::test]
async fn welcome_replays_claude_local_browser_and_codex_app_server_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    nix::unistd::mkfifo(&dir.path().join("callback"), nix::sys::stat::Mode::S_IRWXU).unwrap();
    install_script(
        dir.path(),
        "claude",
        include_str!("../fixtures/welcome/claude.sh"),
    );
    install_script(
        dir.path(),
        "codex",
        include_str!("../../../s1-codex/tests/support/fake_app_server.py"),
    );
    let h = welcome(dir.path()).await;
    let state = start_auth(&h, "claude", "sso", CallbackMode::Server).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    assert!(matches!(
        state.interaction,
        Some(Interaction::Browser {
            accepts_callback: false,
            ..
        })
    ));
    std::fs::write(dir.path().join("callback"), "complete\n").unwrap();
    auth_phase(&h, state, AuthPhase::Succeeded).await;
    for mode in [CallbackMode::Client, CallbackMode::Server] {
        let state = start_auth(&h, "codex", "chatgpt", mode).await;
        auth_phase(&h, state, AuthPhase::Succeeded).await;
    }
    let state = start_auth(&h, "codex", "apiKey", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    let result = h
        .client
        .request::<ProviderAuthRespond>(&AuthRespond {
            flow: flow(&state),
            interaction_id: "apiKey".into(),
            values: [("apiKey".into(), "fixture-key".into())].into(),
        })
        .await
        .unwrap();
    auth_phase(&h, result, AuthPhase::Succeeded).await;
}

async fn install_phase(h: &Harness, mut s: InstallState, phase: InstallPhase) -> InstallState {
    tokio::time::timeout(Duration::from_secs(8), async {
        while s.phase != phase {
            assert!(
                !matches!(
                    s.phase,
                    InstallPhase::Failed | InstallPhase::Succeeded | InstallPhase::Cancelled
                ),
                "{s:?}"
            );
            s = h
                .client
                .request::<ProviderInstallState>(&StateQuery {
                    instance_id: s.driver.as_str().into(),
                    after_revision: Some(s.revision),
                })
                .await
                .unwrap();
        }
        s
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn welcome_installs_offline_and_cancels_only_the_requested_operation() {
    let dir = tempfile::tempdir().unwrap();
    nix::unistd::mkfifo(&dir.path().join("download"), nix::sys::stat::Mode::S_IRWXU).unwrap();
    install_script(dir.path(), "curl", "#!/bin/sh\ncat \"$HOME/download\"\n");
    let h = welcome(dir.path()).await;
    let params = ProviderRefreshParams {
        instance_id: "claude".into(),
    };
    let first = h
        .client
        .request::<ProviderInstallStart>(&params)
        .await
        .unwrap();
    let downloading = install_phase(&h, first, InstallPhase::Downloading).await;
    let same = h
        .client
        .request::<ProviderInstallStart>(&params)
        .await
        .unwrap();
    assert_eq!(same.operation_id, downloading.operation_id);
    let cancel = InstallCancel {
        instance_id: "claude".into(),
        operation_id: same.operation_id.unwrap(),
    };
    assert_eq!(
        h.client
            .request::<ProviderInstallCancel>(&cancel)
            .await
            .unwrap()
            .phase,
        InstallPhase::Cancelled
    );

    install_script(
        dir.path(),
        "curl",
        include_str!("../fixtures/welcome/installer.sh"),
    );
    let next = h
        .client
        .request::<ProviderInstallStart>(&params)
        .await
        .unwrap();
    assert!(
        h.client
            .request::<ProviderInstallCancel>(&cancel)
            .await
            .is_err()
    );
    let done = install_phase(&h, next, InstallPhase::Succeeded).await;
    assert_eq!(done.version.as_deref(), Some("fixture 1.2.3"));
}

#[tokio::test]
async fn a_finished_install_already_shows_on_every_account_of_the_agent() {
    use s1_protocol::settings::{ProviderInstance, ProviderInstanceMutation};

    let dir = tempfile::tempdir().unwrap();
    let release = include_str!("../fixtures/welcome/grok.sh");
    std::fs::write(dir.path().join("release"), release).unwrap();
    let installer = include_str!("../fixtures/welcome/grok-installer.sh");
    install_script(dir.path(), "curl", installer);
    let h = grok_harness(dir.path()).await;
    update(
        &h,
        SettingsUpdateParams {
            provider_instance_mutation: Some(ProviderInstanceMutation::Create {
                instance_id: "grok-work".into(),
                instance: ProviderInstance::new(s1_protocol::AgentKind::Grok),
            }),
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    h.engine.refresh_agents().await;
    for id in ["grok", "grok-work"] {
        assert_eq!(agent_status(&h, id), AgentStatus::NotInstalled);
    }
    let started = h
        .client
        .request::<ProviderInstallStart>(&ProviderRefreshParams {
            instance_id: "grok".into(),
        })
        .await
        .unwrap();
    install_phase(&h, started, InstallPhase::Succeeded).await;
    for id in ["grok", "grok-work"] {
        assert_eq!(agent_status(&h, id), AgentStatus::Unauthenticated, "{id}");
    }
}

fn transcript(home: &Path, file: &str, rows: &[serde_json::Value]) {
    let file = home.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let data = rows
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let bytes = if file.extension().unwrap() == "zst" {
        zstd::encode_all(data.as_bytes(), 1).unwrap()
    } else {
        data.into_bytes()
    };
    std::fs::write(file, bytes).unwrap();
}

#[tokio::test]
async fn welcome_scans_three_histories_and_atomically_imports_visible_resumable_threads() {
    let dir = tempfile::tempdir().unwrap();
    let h = welcome(dir.path()).await;
    let root = &h.project.workspace_root;
    transcript(
        dir.path(),
        ".claude/projects/project/chat.jsonl",
        &[
            json!({"type":"user","cwd":root,"sessionId":"claude-id","message":{"content":"Question"}}),
            json!({"type":"assistant","isSidechain":true,"message":{"content":"hidden"}}),
            json!({"type":"assistant","message":{"content":[{"type":"text","text":"Answer"}]}}),
        ],
    );
    transcript(
        dir.path(),
        ".codex/sessions/2026/01/01/rollout-chat.jsonl.zst",
        &[
            json!({"type":"session_meta","payload":{"cwd":root,"id":"codex-id"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Question"}]}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"Question"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Answer"}]}}),
        ],
    );
    transcript(
        dir.path(),
        ".pi/agent/sessions/chat.jsonl",
        &[
            json!({"type":"session","cwd":root,"id":"pi-id"}),
            json!({"type":"message","id":"1","message":{"role":"user","content":"Question"}}),
            json!({"type":"message","id":"2","parentId":"1","message":{"role":"assistant","content":"abandoned"}}),
            json!({"type":"message","id":"3","parentId":"1","message":{"role":"assistant","content":"Answer"}}),
        ],
    );
    let stale = ".claude/projects/project/stale.jsonl";
    transcript(
        dir.path(),
        stale,
        &[
            json!({"type":"user","cwd":root,"sessionId":"stale-id","message":{"content":"Question"}}),
            json!({"type":"assistant","message":{"content":[{"type":"text","text":"Answer"}]}}),
        ],
    );
    let forty_days = std::time::Duration::from_secs(40 * 24 * 60 * 60);
    std::fs::File::options()
        .write(true)
        .open(dir.path().join(stale))
        .unwrap()
        .set_modified(std::time::SystemTime::now() - forty_days)
        .unwrap();
    let CatalogResult::History(scan) = h
        .client
        .request::<AgentCatalog>(&CatalogQuery::History {
            catalog: HistoryCatalog::AgentSessions,
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(scan.candidates.len(), 1);
    assert!(!scan.truncated);
    assert_eq!(
        scan.candidates[0].project_id.as_ref(),
        Some(&h.project.project_id)
    );
    assert_eq!(scan.candidates[0].thread_count, 4);
    assert_eq!(scan.candidates[0].recent_thread_count, Some(3));
    let mut p = ImportParams {
        project_id: h.project.project_id.clone(),
        expected_workspace_root: "changed".into(),
    };
    assert!(h.client.request::<AgentSessionImport>(&p).await.is_err());
    p.expected_workspace_root = root.clone();
    let (one, two) = tokio::join!(
        h.client.request::<AgentSessionImport>(&p),
        h.client.request::<AgentSessionImport>(&p)
    );
    assert_eq!(one.unwrap().imported_count + two.unwrap().imported_count, 3);
    let threads = h.store.threads().unwrap();
    assert_eq!(threads.len(), 3);
    for t in threads {
        assert_eq!(t.title, "Question");
        assert!(h.store.agent_session(&t.thread_id).unwrap().is_some());
        let (_, rows, _) = h.store.snapshot(&t.thread_id, 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(t.latest_user_message_at, Some(rows[0].created_at));
        assert!(matches!(&rows[1].body,ItemBody::AgentMsg{text} if text=="Answer"));
    }
}

#[tokio::test]
async fn welcome_resolves_codex_scratch_projects_and_replays_a_rewound_archived_prefix() {
    let home = tempfile::tempdir().unwrap();
    let h = welcome(home.path()).await;
    let root = Path::new(&h.project.workspace_root);
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::write(
        root.join(".git/config"),
        "[remote \"origin\"]\nurl = git@github.com:Example/Repo.git\n",
    )
    .unwrap();
    let scratch = home.path().join("Downloads");
    std::fs::create_dir(&scratch).unwrap();
    let base = "6fdcf312-4b0f-4038-ad7c-0d30477f02fe";
    let original = format!(".codex/archived_sessions/rollout-old-{base}.jsonl");
    transcript(
        home.path(),
        &original,
        &[
            json!({"type":"session_meta","payload":{"cwd":root,"id":base}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"First question"}}),
        ],
    );
    let bytes = std::fs::metadata(home.path().join(&original))
        .unwrap()
        .len();
    transcript(
        home.path(),
        ".codex/sessions/2026/01/01/rollout-new.jsonl",
        &[
            json!({"type":"session_meta","payload":{"cwd":scratch,"id":"new","history_base":{"thread_id":base,"end_byte_offset":bytes}}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Reply"}]}}),
        ],
    );
    transcript(
        home.path(),
        ".codex/session_index.jsonl",
        &[json!({"id":"new","thread_name":"User rename"})],
    );
    transcript(
        home.path(),
        ".codex/sessions/2026/01/01/rollout-child.jsonl",
        &[
            json!({"type":"session_meta","payload":{"cwd":root,"id":"child","source":{"subagent":{}}}}),
        ],
    );
    let db = rusqlite::Connection::open(home.path().join(".codex/state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads(id,project_id);CREATE TABLE project_roots(project_id,position,path);INSERT INTO threads VALUES('new',1)").unwrap();
    db.execute(
        "INSERT INTO project_roots VALUES(1,0,?1)",
        [&h.project.workspace_root],
    )
    .unwrap();
    let CatalogResult::History(scan) = h
        .client
        .request::<AgentCatalog>(&CatalogQuery::History {
            catalog: HistoryCatalog::AgentSessions,
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(scan.candidates.len(), 1);
    let candidate = &scan.candidates[0];
    assert_eq!(candidate.thread_count, 1);
    assert_eq!(
        candidate.git.as_ref().unwrap().remote_key.as_deref(),
        Some("github.com/example/repo")
    );
    let imported = h
        .client
        .request::<AgentSessionImport>(&ImportParams {
            project_id: h.project.project_id.clone(),
            expected_workspace_root: candidate.path.clone(),
        })
        .await
        .unwrap();
    assert_eq!(imported.imported_count, 1);
    let thread = h.store.threads().unwrap().remove(0);
    assert_eq!(thread.title, "User rename");
    assert!(thread.worktree_path.is_none());
    assert_eq!(h.store.snapshot(&thread.thread_id, 10).unwrap().1.len(), 2);
}

#[tokio::test]
async fn welcome_only_the_owning_provider_manager_can_answer_a_sign_in() {
    use s1_daemon::rpc::server::{Principal, handle_as};
    use s1_protocol::remote::{Grants, Scope};
    let dir = tempfile::tempdir().unwrap();
    install_script(
        dir.path(),
        "claude",
        include_str!("../fixtures/welcome/claude.sh"),
    );
    let h = welcome(dir.path()).await;
    let initial = start_auth(&h, "claude", "claudeai", CallbackMode::Client).await;
    let state = auth_phase(&h, initial, AuthPhase::Waiting).await;
    let reader = |grants: Grants| {
        let (c, s) = tokio::io::duplex(65536);
        tokio::spawn(handle_as(
            h.engine.clone(),
            Connection::new(s),
            Principal::PairedClient {
                session: s1_daemon::rpc::server::SessionRef::new("other".into()),
                grants,
            },
            std::future::pending(),
        ));
        DaemonClient::over(Connection::new(c)).0
    };
    let other = reader(Grants::from_scopes(&[Scope::Providers]));
    other.hello("other").await.unwrap();
    let q = StateQuery {
        instance_id: "claude".into(),
        after_revision: None,
    };
    let redacted = other.request::<ProviderAuthState>(&q).await.unwrap();
    assert_eq!(redacted.phase, AuthPhase::Waiting);
    assert!(
        redacted.flow_id.is_none()
            && redacted.interaction.is_none()
            && redacted.authorization_url.is_none()
    );
    assert!(
        other
            .request::<ProviderAuthCancel>(&flow(&state))
            .await
            .is_err()
    );
    let readonly = reader(Grants::read_only());
    readonly.hello("readonly").await.unwrap();
    assert_eq!(
        readonly
            .request::<ProviderAuthState>(&q)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let cancelled = h
        .client
        .request::<ProviderAuthCancel>(&flow(&state))
        .await
        .unwrap();
    assert_eq!(cancelled.phase, AuthPhase::Cancelled);
}

#[tokio::test]
async fn a_claude_key_is_saved_for_the_agent_and_signing_in_with_an_account_drops_it() {
    let dir = tempfile::tempdir().unwrap();
    install_script(
        dir.path(),
        "claude",
        include_str!("../fixtures/welcome/claude.sh"),
    );
    let h = welcome(dir.path()).await;
    let environment = async || {
        h.client
            .request::<SettingsGet>(&Empty {})
            .await
            .unwrap()
            .agent_or_default("claude")
            .env
    };
    let state = start_auth(&h, "claude", "apiKey", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    let submitted = h
        .client
        .request::<ProviderAuthRespond>(&AuthRespond {
            flow: flow(&state),
            interaction_id: "apiKey".into(),
            values: [("apiKey".into(), "fixture-key".into())].into(),
        })
        .await
        .unwrap();
    auth_phase(&h, submitted, AuthPhase::Succeeded).await;
    assert_eq!(environment().await["ANTHROPIC_API_KEY"], "fixture-key");

    let state = start_auth(&h, "claude", "claudeai", CallbackMode::Client).await;
    let state = auth_phase(&h, state, AuthPhase::Waiting).await;
    let submitted = h
        .client
        .request::<ProviderAuthComplete>(&AuthComplete {
            flow: flow(&state),
            callback_url: "fixture-code".into(),
        })
        .await
        .unwrap();
    auth_phase(&h, submitted, AuthPhase::Succeeded).await;
    assert!(environment().await.is_empty());
}

#[tokio::test]
async fn welcome_classifies_vendor_errors_without_exposing_the_submitted_secret() {
    let home = tempfile::tempdir().unwrap();
    install_script(
        home.path(),
        "codex",
        include_str!("../../../s1-codex/tests/support/fake_app_server.py"),
    );
    let h = welcome(home.path()).await;
    let started = start_auth(&h, "codex", "apiKey", CallbackMode::Client).await;
    let waiting = auth_phase(&h, started, AuthPhase::Waiting).await;
    let submitted = h
        .client
        .request::<ProviderAuthRespond>(&AuthRespond {
            flow: flow(&waiting),
            interaction_id: "apiKey".into(),
            values: [("apiKey".into(), "invalid-fixture-secret".into())].into(),
        })
        .await
        .unwrap();
    let failed = auth_phase(&h, submitted, AuthPhase::Failed).await;
    assert!(failed.failure.is_some());
    let wire = serde_json::to_string(&failed).unwrap();
    assert!(!wire.contains("invalid-fixture-secret"));
    assert!(failed.interaction.is_none());
}
