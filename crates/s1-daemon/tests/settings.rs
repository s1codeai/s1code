use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::ClientMsgId;
use s1_protocol::item::ItemBody;
use s1_protocol::model::AgentStatus;
use s1_protocol::ops::{
    AgentList, AgentRefresh, DaemonInfoGet, DaemonRestart, DaemonStop, Empty, EnvSubscribe,
    MessageSend, MessageSendParams, ProjectCreate, ProjectCreateParams, ProjectRef, ProjectRemove,
    ProjectUpdate, ProjectUpdateParams, SettingsGet, SettingsUpdate, ThreadCreate,
    ThreadCreateParams, ThreadDelete, ThreadRef, ThreadSubscribe, ThreadSubscribeParams,
    ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use s1_protocol::rpc::EventFrame;
use s1_protocol::settings::{AgentSettings, ChatDefaults, FollowUp, SettingsUpdateParams};
use s1_protocol::{ErrorCode, ProjectSummary, ThreadSummary};
use s1_transport::Connection;
use tokio::sync::mpsc;

mod common;
#[path = "settings/onboarding.rs"]
#[cfg(unix)]
mod onboarding;

struct Harness {
    engine: Arc<Engine>,
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    _dir: tempfile::TempDir,
}

async fn harness(pace: Duration) -> Harness {
    harness_with_launcher(common::fake_launcher(pace)).await
}

async fn harness_with_launcher(launcher: Arc<s1_daemon::agent::launcher::Launcher>) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("settings").await.unwrap();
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
async fn debug_web_cannot_configure_the_daemon_listener() {
    use s1_daemon::rpc::server::{Principal, handle_as};
    use s1_protocol::{ops::NetworkAccessConfigure, remote::NetworkAccessOptions};
    let h = harness(Duration::ZERO).await;
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    let (close, closed) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(handle_as(
        h.engine,
        Connection::new(server_io),
        Principal::DebugWeb,
        async { closed.await.unwrap() },
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    client.hello("browser").await.unwrap();
    let error = client
        .request::<NetworkAccessConfigure>(&NetworkAccessOptions { enabled: true })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::LocalOwnerRequired);
    close.send(()).unwrap();
    task.await.unwrap();
}

fn create(h: &Harness) -> ThreadCreateParams {
    ThreadCreateParams {
        workspace_strategy: None,
        project_id: h.project.project_id.clone(),
        agent_id: "fake".into(),
        title: Some("t".into()),
        permission_mode: None,
        model_id: None,
        effort: None,
        service_tier: None,
        interaction_mode: None,
    }
}

async fn thread(h: &Harness) -> ThreadSummary {
    h.client.request::<ThreadCreate>(&create(h)).await.unwrap()
}

async fn update(h: &Harness, params: SettingsUpdateParams) {
    h.client.request::<SettingsUpdate>(&params).await.unwrap();
}

async fn env_event(
    events: &mut mpsc::UnboundedReceiver<EventFrame>,
    pick: impl Fn(&EnvEvent) -> bool,
) -> EnvEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = events.recv().await.expect("stream closed");
            if let Some(event) = frame.env_event()
                && pick(&event)
            {
                return event;
            }
        }
    })
    .await
    .expect("timed out waiting for env event")
}

async fn thread_event(
    events: &mut mpsc::UnboundedReceiver<EventFrame>,
    pick: impl Fn(&ThreadEvent) -> bool,
) -> ThreadEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = events.recv().await.expect("stream closed");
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

#[tokio::test]
async fn environment_name_updates_the_hello_and_subscribed_settings() {
    let mut h = harness(Duration::ZERO).await;
    let greetings = h.client.hello("settings").await.unwrap();
    assert!(greetings.capabilities.environment_name && greetings.settings_write);
    let machine = greetings.machine_label.unwrap();
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let patch = |name: String| SettingsUpdateParams {
        environment_name: Some(name),
        ..Default::default()
    };
    let limit = s1_protocol::settings::ENVIRONMENT_NAME_MAX_LENGTH;
    for (input, expected) in [
        ("A".repeat(limit), "A".repeat(limit)),
        (" X ".into(), "X".into()),
        (String::new(), machine),
    ] {
        let settings = h
            .client
            .request::<SettingsUpdate>(&patch(input.clone()))
            .await
            .unwrap();
        assert_eq!(settings.environment_name, input.trim());
        env_event(&mut h.events, |event| matches!(event, EnvEvent::SettingsChanged { settings } if settings.environment_name == input.trim())).await;
        assert_eq!(
            h.client.hello("settings").await.unwrap().daemon_name,
            expected
        );
    }
    let error = h
        .client
        .request::<SettingsUpdate>(&patch("X".repeat(limit + 1)))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParams);
}

#[tokio::test]
async fn repository_defaults_preserve_explicit_project_values_and_restore_inheritance() {
    use s1_protocol::settings::DefaultPullRequestMergeMethod::{LastSelected, Squash};

    let h = harness(Duration::ZERO).await;
    let project = h.project.project_id.clone();
    let update_json = |fields| {
        serde_json::from_value(serde_json::json!({ "repository_defaults": fields })).unwrap()
    };
    update(
        &h,
        update_json(serde_json::json!({
            "default_merge_method": "squash",
            "remove_agent_credits_on_merge": true,
        })),
    )
    .await;
    update(
        &h,
        update_json(serde_json::json!({
            "project_id": project,
            "default_merge_method": "last-selected",
            "remove_agent_credits_on_merge": false,
        })),
    )
    .await;
    let overridden = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert_eq!(
        overridden.git.project_default_merge_method(&project),
        LastSelected
    );
    assert!(!overridden.git.project_removes_agent_credits(&project));

    update(
        &h,
        update_json(serde_json::json!({
            "project_id": project,
            "default_merge_method": null,
            "remove_agent_credits_on_merge": null,
        })),
    )
    .await;
    let inherited = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert!(
        !inherited
            .git
            .project_settings_overrides
            .contains_key(&project)
    );
    assert_eq!(inherited.git.project_default_merge_method(&project), Squash);
    assert!(inherited.git.project_removes_agent_credits(&project));
}

#[tokio::test]
async fn project_chat_defaults_preserve_independent_overrides_and_restore_inheritance() {
    let h = harness(Duration::ZERO).await;
    let project = h.project.project_id.clone();
    let patch =
        |fields| serde_json::from_value(serde_json::json!({ "chat_defaults": fields })).unwrap();
    update(
        &h,
        patch(serde_json::json!({
            "permission_mode": "full-access",
            "follow_up": "steer",
            "continue_after_restart": false,
            "mode": "worktree",
            "start_from_origin": true,
        })),
    )
    .await;
    update(
        &h,
        patch(serde_json::json!({
            "project_id": project,
            "permission_mode": "approval-required",
            "follow_up": "queue",
            "continue_after_restart": true,
            "start_from_origin": false,
        })),
    )
    .await;
    let thread = h.client.request::<ThreadCreate>(&create(&h)).await.unwrap();
    assert_eq!(thread.permission_mode, PermissionMode::ApprovalRequired);
    update(
        &h,
        patch(serde_json::json!({
            "project_id": project,
            "permission_mode": null,
        })),
    )
    .await;
    let thread = h.client.request::<ThreadCreate>(&create(&h)).await.unwrap();
    assert_eq!(thread.permission_mode, PermissionMode::FullAccess);
    let settings = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    let json = serde_json::to_value(settings).unwrap();
    let saved = &json["project_chat_defaults"][project.to_string()];
    assert_eq!(saved["follow_up"], "queue");
    assert_eq!(saved["continue_after_restart"], true);
    assert_eq!(saved["start_from_origin"], false);
    assert!(saved.get("permission_mode").is_none());
    update(
        &h,
        patch(serde_json::json!({
            "project_id": project,
            "follow_up": null,
            "continue_after_restart": null,
            "start_from_origin": null,
        })),
    )
    .await;
    let settings = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert!(!settings.project_continue_after_restart(&project));
    assert!(
        serde_json::to_value(settings).unwrap()["project_chat_defaults"]
            .get(project.to_string())
            .is_none()
    );
}

#[tokio::test]
async fn custom_provider_routing_and_login_use_the_instance_configuration() {
    use s1_protocol::model::AgentKind;
    use s1_protocol::ops::{ProviderLogin, TerminalAttach, TerminalClose};
    use s1_protocol::settings::{ProviderInstance, ProviderInstanceMutation};
    use s1_protocol::terminal::{
        ProviderLoginParams, TerminalAttachParams, TerminalEvent, TerminalRef,
    };

    let mut h = harness(Duration::ZERO).await;
    let instance_id = "codex-work".to_owned();
    let mut instance = ProviderInstance::new(AgentKind::Codex);
    instance.display_name = Some("Work account".into());
    #[cfg(unix)]
    {
        let home = h._dir.path();
        let shims = home.join("mise/shims");
        let bin = home.join("bin");
        std::fs::create_dir_all(&shims).unwrap();
        std::fs::create_dir(&bin).unwrap();
        let mise = s1_provider::testing::install_script(&bin, "mise", "#!/bin/sh\nexit 1\n");
        std::os::unix::fs::symlink(mise, shims.join("work-codex")).unwrap();
        std::os::unix::fs::symlink("/bin/echo", bin.join("work-codex")).unwrap();
        instance.config.binary_path = Some("work-codex".into());
        instance.environment.insert(
            "PATH".into(),
            format!("{}:{}", shims.display(), bin.display()),
        );
    }
    #[cfg(windows)]
    {
        let echo = h._dir.path().join("login-echo.cmd");
        std::fs::write(&echo, "@echo %*\r\n").unwrap();
        instance.config.binary_path = Some(echo.display().to_string());
    }
    let mutate = |mutation| SettingsUpdateParams {
        provider_instance_mutation: Some(mutation),
        ..SettingsUpdateParams::default()
    };
    update(
        &h,
        mutate(ProviderInstanceMutation::Create {
            instance_id: instance_id.clone(),
            instance,
        }),
    )
    .await;

    let listing = h.client.request::<AgentList>(&Empty {}).await.unwrap();
    let agent = listing
        .iter()
        .find(|agent| agent.agent_id == instance_id)
        .unwrap();
    assert_eq!(agent.name, "Work account");
    assert_eq!(agent.kind, AgentKind::Codex);
    assert!(agent.removable);

    let opened = h
        .client
        .request::<ProviderLogin>(&ProviderLoginParams {
            instance_id: instance_id.clone(),
            cols: 80,
            rows: 20,
        })
        .await
        .unwrap();
    let terminal_id = opened.terminal_id;
    let attachment = h
        .client
        .request::<TerminalAttach>(&TerminalAttachParams {
            terminal_id: terminal_id.clone(),
            after: None,
        })
        .await
        .unwrap();
    let mut output = attachment.data;
    if attachment.terminal.exited.is_none() {
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(frame) = h.events.recv().await {
                if let Some((id, event)) = frame.terminal_event()
                    && id == terminal_id
                {
                    match event {
                        TerminalEvent::Output { data } => output.push_str(&data),
                        TerminalEvent::Exited { code } => {
                            assert_eq!(code, 0);
                            return;
                        }
                    }
                }
            }
            panic!("terminal stream closed");
        })
        .await
        .unwrap();
    }
    assert!(output.contains("login"));
    h.client
        .request::<TerminalClose>(&TerminalRef { terminal_id })
        .await
        .unwrap();

    update(
        &h,
        mutate(ProviderInstanceMutation::Remove {
            instance_id: instance_id.clone(),
        }),
    )
    .await;
    let listing = h.client.request::<AgentList>(&Empty {}).await.unwrap();
    assert!(!listing.iter().any(|agent| agent.agent_id == instance_id));
}

#[tokio::test]
async fn project_edits_can_use_the_event_sequence_or_the_full_legacy_reply() {
    use s1_protocol::ops::{EditParams, EnvEdit, ProjectReceipt};

    let h = harness(Duration::ZERO).await;
    let mut events = h.engine.hub().subscribe_env();
    let id = &h.project.project_id;
    for receipt_only in [true, false] {
        let name = if receipt_only {
            "Optimistic"
        } else {
            "Confirmed"
        };
        let edit = EditParams {
            change: ProjectUpdateParams {
                project_id: id.clone(),
                name: Some(name.to_owned()),
                default_agent_id: None,
                worktree_sparse_patterns_path: None,
                tracked_folders: None,
            },
            receipt_only,
        };
        let ack = h
            .client
            .request::<EnvEdit<ProjectUpdate>>(&edit)
            .await
            .unwrap();
        let event = events.try_recv().unwrap();
        assert!(matches!(event.env_event(),
            Some(EnvEvent::ProjectUpserted { project }) if project.project_id == *id && project.name == name));
        match ack {
            ProjectReceipt::Applied { applied_seq } => {
                assert!(receipt_only);
                assert_eq!(applied_seq, event.seq);
            }
            ProjectReceipt::Legacy(project) => {
                assert!(!receipt_only);
                assert_eq!(project.project_id, *id);
                assert_eq!(project.name, name);
            }
        }
    }
}

#[tokio::test]
async fn a_diff_preference_does_not_publish_the_provider_catalog() {
    let h = harness(Duration::ZERO).await;
    let mut events = h.engine.hub().subscribe_env();
    let edit = s1_protocol::ops::EditParams {
        change: serde_json::from_value(serde_json::json!({"diff":{"wrap_lines":false}})).unwrap(),
        receipt_only: true,
    };
    let receipt = h
        .client
        .request::<s1_protocol::ops::EnvEdit<SettingsUpdate>>(&edit)
        .await
        .unwrap();
    let first = events.try_recv().unwrap();
    assert_eq!(
        serde_json::to_value(receipt).unwrap(),
        serde_json::json!({"applied_seq":first.seq})
    );
    assert!(matches!(
        first.env_event(),
        Some(EnvEvent::SettingsChanged { settings }) if !settings.diff.wrap_lines
    ));
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
}

#[tokio::test]
async fn diff_preferences_are_patched_and_published() {
    let mut h = harness(Duration::ZERO).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    update(
        &h,
        serde_json::from_value(serde_json::json!({
            "diff": {
                "layout": "split",
                "color_scheme": "blue-orange",
                "ignore_whitespace": false,
                "files_collapsed": false,
                "wrap_lines": false,
                "pull_request_links_open_in_app": false,
                "proactive_panels": true
            }
        }))
        .unwrap(),
    )
    .await;
    let EnvEvent::SettingsChanged { settings } = env_event(&mut h.events, |e| {
        matches!(e, EnvEvent::SettingsChanged { .. })
    })
    .await
    else {
        unreachable!()
    };
    let published = serde_json::to_value(&*settings).unwrap();
    assert_eq!(published["diff"]["layout"], "split");
    assert_eq!(published["diff"]["color_scheme"], "blue-orange");
    assert_eq!(published["diff"]["ignore_whitespace"], false);

    update(
        &h,
        serde_json::from_value(serde_json::json!({ "diff": { "files_collapsed": true } })).unwrap(),
    )
    .await;
    let snapshot = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let reconnected = serde_json::to_value(snapshot.settings).unwrap();
    assert_eq!(reconnected["diff"]["layout"], "split");
    assert_eq!(reconnected["diff"]["color_scheme"], "blue-orange");
    assert_eq!(reconnected["diff"]["ignore_whitespace"], false);
    assert_eq!(reconnected["diff"]["files_collapsed"], true);
    assert_eq!(reconnected["diff"]["wrap_lines"], false);
    assert_eq!(reconnected["diff"]["pull_request_links_open_in_app"], false);
    assert_eq!(reconnected["diff"]["proactive_panels"], true);
}

#[tokio::test]
async fn settings_round_trip_and_shape_new_threads() {
    let mut h = harness(Duration::ZERO).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let mut fake = AgentSettings::new("fake");
    fake.default_model = Some("m-large".into());
    fake.default_effort = Some("high".into());
    fake.custom_models = vec!["m-custom".into()];
    update(
        &h,
        SettingsUpdateParams {
            defaults: Some(ChatDefaults {
                agent_id: Some("fake".into()),
                permission_mode: Some(PermissionMode::AutoAcceptEdits),
                ..ChatDefaults::default()
            }),
            agents: vec![fake],
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    let EnvEvent::SettingsChanged { settings } = env_event(&mut h.events, |e| {
        matches!(e, EnvEvent::SettingsChanged { .. })
    })
    .await
    else {
        unreachable!()
    };
    assert_eq!(settings.permission_mode(), PermissionMode::AutoAcceptEdits);
    let fetched = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert_eq!(fetched, *settings);
    let snapshot = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    assert_eq!(snapshot.settings, *settings);
    let agents = h.client.request::<AgentList>(&Empty {}).await.unwrap();
    assert!(
        agents[0]
            .models
            .iter()
            .any(|m| m.model_id == "m-custom" && m.custom)
    );
    let created = thread(&h).await;
    assert_eq!(created.permission_mode, PermissionMode::AutoAcceptEdits);
    assert_eq!(created.model_id.as_deref(), Some("m-large"));
    assert_eq!(created.effort.as_deref(), Some("high"));
    let explicit = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: Some("m-small".into()),
            effort: Some("low".into()),
            service_tier: None,
            ..create(&h)
        })
        .await
        .unwrap();
    assert_eq!(explicit.permission_mode, PermissionMode::FullAccess);
    assert_eq!(explicit.model_id.as_deref(), Some("m-small"));
    let changed = h
        .client
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            model_id: Some(String::new()),
            effort: Some("max".into()),
            ..ThreadUpdateParams::new(explicit.thread_id.clone())
        })
        .await
        .unwrap();
    assert_eq!(changed.model_id, None);
    assert_eq!(changed.effort.as_deref(), Some("max"));
    let bad = h
        .client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            agents: vec![AgentSettings::new("nope")],
            ..SettingsUpdateParams::default()
        })
        .await
        .unwrap_err();
    assert_eq!(bad.code, ErrorCode::AgentNotFound);
}

struct Gated(
    s1_provider::ProviderStatus,
    Option<Arc<tokio::sync::Notify>>,
);

impl s1_provider::Provider for Gated {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities::native()
    }

    fn start(
        &self,
        _config: s1_provider::SessionConfig,
    ) -> s1_provider::BoxFuture<Result<s1_provider::DriverHandle, s1_provider::StartError>> {
        Box::pin(async { Err(s1_provider::StartError::Failed("gated".into())) })
    }

    fn probe(
        &self,
        _command: s1_provider::LaunchCommand,
    ) -> s1_provider::BoxFuture<s1_provider::ProviderStatus> {
        let (status, gate) = (self.0.clone(), self.1.clone());
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            status
        })
    }
}

#[tokio::test]
async fn each_agent_shows_its_check_without_waiting_for_slower_ones() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::AgentKind;
    use s1_provider::{AgentRegistry, Env, ProviderStatus};

    let gate = Arc::new(tokio::sync::Notify::new());
    let launcher = Launcher::new(AgentRegistry::builtin(), Env::new())
        .with_provider(
            AgentKind::Claude,
            Arc::new(Gated(ProviderStatus::installed(None), Some(gate.clone()))),
        )
        .with_provider(
            AgentKind::Codex,
            Arc::new(Gated(ProviderStatus::installed(None), None)),
        );
    let mut h = harness_with_launcher(Arc::new(launcher)).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let engine = h.engine.clone();
    let checking = tokio::spawn(async move { engine.refresh_agents().await });
    let seen = |claude_busy: bool| {
        move |event: &EnvEvent| {
            let EnvEvent::AgentsChanged { agents } = event else {
                return false;
            };
            let find = |id: &str| agents.iter().find(|agent| agent.agent_id == id).unwrap();
            let (claude, codex) = (find("claude"), find("codex"));
            claude.probe_pending == claude_busy
                && !codex.probe_pending
                && codex.health.as_ref().is_some_and(|health| health.installed)
        }
    };
    env_event(&mut h.events, seen(true)).await;
    gate.notify_one();
    env_event(&mut h.events, seen(false)).await;
    checking.await.unwrap();
}

#[tokio::test]
async fn a_setup_check_is_quiet_and_leaves_fresh_answers_alone() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::AgentKind;
    use s1_protocol::ops::AgentRefreshParams;
    use s1_provider::{AgentRegistry, Env, ProviderStatus};

    let gate = Arc::new(tokio::sync::Notify::new());
    let launcher = Launcher::new(AgentRegistry::builtin(), Env::new()).with_provider(
        AgentKind::Dsh,
        Arc::new(Gated(ProviderStatus::installed(None), Some(gate.clone()))),
    );
    let mut h = harness_with_launcher(Arc::new(launcher)).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let setup = AgentRefreshParams {
        limits_only: true,
        setup: true,
        ..AgentRefreshParams::default()
    };
    gate.notify_one();
    h.client.request::<AgentRefresh>(&setup).await.unwrap();
    let event = env_event(&mut h.events, |event| {
        matches!(event, EnvEvent::AgentsChanged { .. })
    });
    let EnvEvent::AgentsChanged { agents } = event.await else {
        unreachable!();
    };
    let dsh = agents.iter().find(|agent| agent.agent_id == "dsh").unwrap();
    assert!(!dsh.probe_pending && dsh.health.as_ref().unwrap().installed);

    let seq = h.engine.hub().env_seq();
    h.client.request::<AgentRefresh>(&setup).await.unwrap();
    assert_eq!(h.engine.hub().env_seq(), seq);
}

#[tokio::test(start_paused = true)]
async fn off_suspends_periodic_health_checks_until_reenabled() {
    use s1_protocol::settings::Maintenance;

    let mut h = harness(Duration::ZERO).await;
    let interval = |minutes| SettingsUpdateParams {
        maintenance: Some(Maintenance {
            health_check_minutes: Some(minutes),
            ..Maintenance::default()
        }),
        ..SettingsUpdateParams::default()
    };
    update(&h, interval(1)).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    h.engine.spawn_agent_refresh();
    let agents_changed = |e: &EnvEvent| matches!(e, EnvEvent::AgentsChanged { .. });
    env_event(&mut h.events, agents_changed).await;

    update(&h, interval(0)).await;
    env_event(&mut h.events, agents_changed).await;
    let seq = h.engine.hub().env_seq();
    tokio::time::advance(Duration::from_secs(120)).await;
    let settings = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert_eq!(settings.maintenance.health_check_minutes(), 0);
    assert_eq!(h.engine.hub().env_seq(), seq);

    h.client
        .request::<AgentRefresh>(&Default::default())
        .await
        .unwrap();
    env_event(&mut h.events, agents_changed).await;

    update(&h, interval(1)).await;
    env_event(&mut h.events, agents_changed).await;
    tokio::time::advance(Duration::from_secs(60)).await;
    env_event(&mut h.events, agents_changed).await;
}

#[tokio::test]
async fn model_edit_does_not_restore_stale_provider_runtime() {
    use s1_protocol::model::AgentKind;
    use s1_protocol::settings::{
        AgentModelPatch, ProviderInstance, ProviderInstanceMutation, ProviderInstancePatch,
    };

    let h = harness(Duration::ZERO).await;
    let id = "codex-work";
    let mut instance = ProviderInstance::new(AgentKind::Codex);
    instance.enabled = false;
    update(
        &h,
        SettingsUpdateParams {
            provider_instance_mutation: Some(ProviderInstanceMutation::Create {
                instance_id: id.into(),
                instance,
            }),
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    let model_edit = SettingsUpdateParams {
        agent_model_patch: Some(AgentModelPatch {
            agent_id: id.into(),
            custom_models: Some(vec!["work-model".into()]),
            ..AgentModelPatch::default()
        }),
        ..SettingsUpdateParams::default()
    };

    update(
        &h,
        SettingsUpdateParams {
            provider_instance_mutation: Some(ProviderInstanceMutation::Patch {
                instance_id: id.into(),
                driver: AgentKind::Codex,
                patch: ProviderInstancePatch {
                    enabled: Some(true),
                    ..ProviderInstancePatch::default()
                },
            }),
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    update(&h, model_edit).await;
    let agent = h.engine.settings().agent_or_default(id);
    assert!(agent.enabled);
    assert_eq!(agent.custom_models, ["work-model"]);
}

#[tokio::test]
async fn provider_model_tiers_and_health_survive_resubscribe() {
    use s1_protocol::settings::{AgentModelPatch, ModelTier};

    let h = harness(Duration::ZERO).await;
    h.client
        .request::<AgentRefresh>(&Default::default())
        .await
        .unwrap();
    for (model, tier) in [("older", ModelTier::More), ("hidden", ModelTier::Off)] {
        update(
            &h,
            SettingsUpdateParams {
                agent_model_patch: Some(AgentModelPatch {
                    agent_id: "fake".into(),
                    custom_models: Some(vec!["older".into(), "hidden".into(), "new".into()]),
                    model_tiers: [(model.to_owned(), tier)].into(),
                    ..AgentModelPatch::default()
                }),
                ..SettingsUpdateParams::default()
            },
        )
        .await;
    }
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _) = DaemonClient::over(Connection::new(client_io));
    client.hello("settings-reconnect").await.unwrap();
    let snapshot = client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let fake = snapshot
        .agents
        .iter()
        .find(|agent| agent.agent_id == "fake")
        .unwrap();
    assert_eq!(fake.status, AgentStatus::Ready);
    assert!(!fake.probe_pending);
    assert!(fake.health.as_ref().unwrap().installed);
    assert!(
        fake.models
            .iter()
            .any(|model| model.model_id == "older" && model.more && !model.hidden)
    );
    assert!(
        fake.models
            .iter()
            .any(|model| model.model_id == "hidden" && model.hidden && !model.more)
    );
    assert!(
        fake.models
            .iter()
            .any(|model| model.model_id == "new" && !model.hidden && !model.more)
    );
    let preferences = snapshot.settings.agent_or_default("fake");
    assert_eq!(preferences.more_models, ["older"]);
    assert_eq!(preferences.hidden_models, ["hidden"]);
}

#[tokio::test]
async fn disabled_agent_is_reported_and_refused() {
    let mut h = harness(Duration::ZERO).await;
    let existing = thread(&h).await;
    let mut fake = AgentSettings::new("fake");
    fake.enabled = false;
    update(
        &h,
        SettingsUpdateParams {
            agents: vec![fake],
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    let agents = h
        .client
        .request::<AgentRefresh>(&Default::default())
        .await
        .unwrap();
    assert_eq!(agents[0].status, AgentStatus::Disabled);
    assert!(!agents[0].enabled);
    let refused = h
        .client
        .request::<ThreadCreate>(&create(&h))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::AgentDisabled);
    assert_eq!(
        send_and_read_system_code(&mut h, existing.thread_id).await,
        "agent_disabled"
    );
}

#[tokio::test]
async fn missing_installation_and_removed_instance_have_distinct_turn_errors() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::AgentKind;
    use s1_protocol::settings::{ProviderInstance, ProviderInstanceMutation};
    use s1_provider::{AgentRegistry, Env};

    let launcher = Launcher::new(AgentRegistry::empty(), Env::new())
        .with_provider(
            AgentKind::Claude,
            Arc::new(s1_claude::ClaudeProvider::new()),
        )
        .with_provider(AgentKind::Codex, Arc::new(s1_codex::CodexProvider::new()))
        .with_provider(AgentKind::Agy, Arc::new(s1_acp::AcpProvider::agy()))
        .with_provider(AgentKind::Dsh, Arc::new(s1_acp::AcpProvider::dsh()))
        .with_provider(AgentKind::Grok, Arc::new(s1_acp::AcpProvider::grok()))
        .with_provider(AgentKind::Pi, Arc::new(s1_pi::PiProvider::new()))
        .with_provider(
            AgentKind::Opencode,
            Arc::new(s1_opencode::OpencodeProvider::new()),
        )
        .with_provider(AgentKind::Acp, Arc::new(s1_acp::AcpProvider::generic()));
    let mut h = harness_with_launcher(Arc::new(launcher)).await;
    for driver in [
        AgentKind::Claude,
        AgentKind::Codex,
        AgentKind::Agy,
        AgentKind::Dsh,
        AgentKind::Grok,
        AgentKind::Pi,
        AgentKind::Opencode,
        AgentKind::Acp,
    ] {
        let id = "work";
        let mut instance = ProviderInstance::new(driver);
        instance.config.binary_path = Some(
            h._dir
                .path()
                .join("missing-executable")
                .display()
                .to_string(),
        );
        update(
            &h,
            SettingsUpdateParams {
                provider_instance_mutation: Some(ProviderInstanceMutation::Create {
                    instance_id: id.into(),
                    instance,
                }),
                ..SettingsUpdateParams::default()
            },
        )
        .await;
        let existing = h
            .client
            .request::<ThreadCreate>(&ThreadCreateParams {
                agent_id: id.into(),
                ..create(&h)
            })
            .await
            .unwrap();
        assert_eq!(
            send_and_read_system_code(&mut h, existing.thread_id.clone()).await,
            "agent_not_installed"
        );
        update(
            &h,
            SettingsUpdateParams {
                provider_instance_mutation: Some(ProviderInstanceMutation::Remove {
                    instance_id: id.into(),
                }),
                ..SettingsUpdateParams::default()
            },
        )
        .await;
        assert_eq!(
            send_and_read_system_code(&mut h, existing.thread_id).await,
            "agent_not_found"
        );
    }
}

async fn send_and_read_system_code(h: &mut Harness, thread_id: s1_protocol::ThreadId) -> String {
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    h.client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: "hi".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    let ThreadEvent::System { item } = thread_event(&mut h.events, |event| {
        matches!(event, ThreadEvent::System { .. })
    })
    .await
    else {
        unreachable!()
    };
    let ItemBody::System { code, .. } = item.body else {
        unreachable!()
    };
    serde_json::to_value(code)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn delete_thread_and_manage_projects() {
    let mut h = harness(Duration::ZERO).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let doomed = thread(&h).await;
    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: doomed.thread_id.clone(),
        })
        .await
        .unwrap();
    let removed = env_event(&mut h.events, |e| {
        matches!(e, EnvEvent::ThreadRemoved { .. })
    })
    .await;
    assert_eq!(
        removed,
        EnvEvent::ThreadRemoved {
            thread_id: doomed.thread_id.clone()
        }
    );
    assert!(h.store.thread(&doomed.thread_id).is_err());
    let kept = thread(&h).await;
    let renamed = h
        .client
        .request::<ProjectUpdate>(&ProjectUpdateParams {
            project_id: h.project.project_id.clone(),
            name: Some(" renamed ".into()),
            default_agent_id: Some("fake".into()),
            worktree_sparse_patterns_path: None,
            tracked_folders: None,
        })
        .await
        .unwrap();
    assert_eq!(renamed.name, "renamed");
    assert_eq!(renamed.default_agent_id.as_deref(), Some("fake"));
    let unknown = h
        .client
        .request::<ProjectUpdate>(&ProjectUpdateParams {
            project_id: h.project.project_id.clone(),
            name: None,
            default_agent_id: Some("ghost".into()),
            worktree_sparse_patterns_path: None,
            tracked_folders: None,
        })
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::AgentNotFound);
    h.client
        .request::<ProjectRemove>(&ProjectRef {
            project_id: h.project.project_id.clone(),
        })
        .await
        .unwrap();
    env_event(&mut h.events, |e| {
        matches!(e, EnvEvent::ProjectRemoved { .. })
    })
    .await;
    assert!(h.store.thread(&kept.thread_id).is_err());
    assert!(h.store.projects().unwrap().is_empty());
}

#[tokio::test]
async fn daemon_info_reports_paths_and_process() {
    let h = harness(Duration::ZERO).await;
    h.engine.set_paths(DaemonPaths {
        home: "/tmp/s1".into(),
        socket: "/tmp/s1/run/daemon.sock".into(),
        database: "/tmp/s1/s1code.db".into(),
        log: None,
    });
    let info = h.client.request::<DaemonInfoGet>(&Empty {}).await.unwrap();
    assert_eq!(info.pid, std::process::id());
    assert_eq!(info.home, "/tmp/s1");
    assert_eq!(info.database_path, "/tmp/s1/s1code.db");
    assert_eq!(info.daemon_version, env!("CARGO_PKG_VERSION"));
    assert!(info.started_at > 0);
}

#[tokio::test]
async fn restart_needs_a_supervisor_and_then_closes_every_connection() {
    let mut h = harness(Duration::ZERO).await;
    let info = h.client.request::<DaemonInfoGet>(&Empty {}).await.unwrap();
    assert_eq!(
        info.restart_unavailable,
        Some(ErrorCode::RestartUnsupported)
    );
    let refused = h
        .client
        .request::<DaemonRestart>(&Empty {})
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::RestartUnsupported);

    h.engine.set_supervised(true);
    let info = h.client.request::<DaemonInfoGet>(&Empty {}).await.unwrap();
    assert_eq!(info.restart_unavailable, None);
    let engine = h.engine.clone();
    let requested = tokio::spawn(async move { engine.restart_requested().await });
    h.client.request::<DaemonRestart>(&Empty {}).await.unwrap();
    requested.await.unwrap();
    h.engine.close_connections().await;
    while h.events.recv().await.is_some() {}
    let after = h
        .client
        .request::<DaemonInfoGet>(&Empty {})
        .await
        .unwrap_err();
    assert_eq!(after.code, ErrorCode::Disconnected);
}

#[tokio::test]
async fn daemon_stop_cancels_a_running_turn_before_exit() {
    let mut h = harness(Duration::ZERO).await;
    let thread = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            model_id: Some("approvals".into()),
            ..create(&h)
        })
        .await
        .unwrap();
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    h.client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: "review".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    env_event(&mut h.events, |event| {
        matches!(event, EnvEvent::PermissionPending { .. })
    })
    .await;
    let engine = h.engine.clone();
    let shutdown = tokio::spawn(async move {
        engine.stop_requested().await;
        engine.close_connections().await;
        engine.shutdown().await;
    });
    h.client.request::<DaemonStop>(&Empty {}).await.unwrap();
    shutdown.await.unwrap();
    assert_eq!(
        h.store.runs(&thread.thread_id).unwrap()[0].stop_reason,
        Some(s1_protocol::event::StopReason::Cancelled)
    );
}

async fn second_message_turn(follow_up: FollowUp, project: Option<FollowUp>) -> bool {
    let mut h = harness(Duration::from_millis(150)).await;
    update(
        &h,
        SettingsUpdateParams {
            defaults: Some(ChatDefaults {
                follow_up: Some(follow_up),
                ..ChatDefaults::default()
            }),
            ..SettingsUpdateParams::default()
        },
    )
    .await;
    if let Some(follow_up) = project {
        update(
            &h,
            SettingsUpdateParams {
                chat_defaults: Some(s1_protocol::settings::ChatDefaultsUpdate {
                    project_id: Some(h.project.project_id.clone()),
                    follow_up: Some(Some(follow_up)),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await;
    }
    let t = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            permission_mode: Some(PermissionMode::FullAccess),
            ..create(&h)
        })
        .await
        .unwrap();
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: t.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let send = |text: &str| MessageSendParams {
        follow_up: None,
        title_seed: None,
        thread_id: t.thread_id.clone(),
        client_msg_id: ClientMsgId::new(),
        text: text.into(),
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    };
    h.client
        .request::<MessageSend>(&send("first"))
        .await
        .unwrap();
    let ThreadEvent::TurnStarted { turn_id: first, .. } = thread_event(&mut h.events, |e| {
        matches!(e, ThreadEvent::TurnStarted { .. })
    })
    .await
    else {
        unreachable!()
    };
    thread_event(&mut h.events, |e| matches!(e, ThreadEvent::UserMsg { .. })).await;
    h.client
        .request::<MessageSend>(&send("second"))
        .await
        .unwrap();
    let ThreadEvent::UserMsg { item } = thread_event(&mut h.events, |e| {
        matches!(e, ThreadEvent::UserMsg { item } if item.status == s1_protocol::item::ItemStatus::Completed && matches!(&item.body, ItemBody::UserMsg { text, .. } if text == "second"))
    })
    .await
    else {
        unreachable!()
    };
    item.turn_id == first
}

#[tokio::test]
async fn follow_ups_queue_by_default_and_steer_when_asked() {
    assert!(
        !second_message_turn(FollowUp::Queue, None).await,
        "queued message should start its own turn"
    );
    assert!(
        second_message_turn(FollowUp::Steer, None).await,
        "steered message should join the running turn"
    );
}

#[tokio::test]
async fn project_follow_up_overrides_the_machine_in_both_directions() {
    assert!(second_message_turn(FollowUp::Queue, Some(FollowUp::Steer)).await);
    assert!(!second_message_turn(FollowUp::Steer, Some(FollowUp::Queue)).await);
}

fn seed_git(h: &Harness) {
    let root = std::path::Path::new(&h.project.workspace_root);
    for args in [
        &["init", "-b", "main"][..],
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-m",
            "base",
        ],
    ] {
        let output = std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[tokio::test]
async fn thread_create_prepares_and_registers_a_worktree() {
    let h = harness(Duration::ZERO).await;
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    seed_git(&h);
    let mut params = serde_json::to_value(create(&h)).unwrap();
    params["workspace_strategy"] = serde_json::json!({
        "type": "worktree",
        "baseRef": "main",
        "branch": "test/shared-workspace-strategy",
        "startFromOrigin": false
    });
    let params = serde_json::from_value(params).unwrap();
    let thread = h.client.request::<ThreadCreate>(&params).await.unwrap();
    let path = std::path::Path::new(thread.worktree_path.as_deref().unwrap());
    assert!(path.join(".git").is_file());
    assert_eq!(
        thread.branch.as_deref(),
        Some("test/shared-workspace-strategy")
    );
    assert_eq!(h.store.thread(&thread.thread_id).unwrap(), thread);
}

#[tokio::test]
async fn worktree_locations_preserve_history_and_reject_invalid_roots() {
    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    let locations = tempfile::tempdir().unwrap();
    let a = locations.path().join("a").display().to_string();
    let b = locations.path().join("b").display().to_string();
    let native = canonicalize(locations.path()).unwrap();
    let root = native.ancestors().last().unwrap();
    #[cfg(unix)]
    let alias = {
        let alias = locations.path().join("root-link");
        std::os::unix::fs::symlink(root, &alias).unwrap();
        alias
    };
    let set = |directory: &str| {
        let params = serde_json::from_value(serde_json::json!({
            "worktrees_directory": directory,
            "previous_worktrees_directories": ["/ignored"]
        }))
        .unwrap();
        let client = &h.client;
        async move { client.request::<SettingsUpdate>(&params).await }
    };
    let mut created = Vec::new();
    for (value, previous) in [
        (a.as_str(), vec![]),
        (b.as_str(), vec![a.as_str()]),
        ("", vec![a.as_str(), b.as_str()]),
        (a.as_str(), vec![b.as_str()]),
    ] {
        let settings = set(value).await.unwrap();
        assert_eq!(settings.worktrees_directory, value);
        assert_eq!(settings.previous_worktrees_directories, previous);
        if created.len() < 2 {
            let thread = h
                .client
                .request::<ThreadCreate>(&ThreadCreateParams {
                    workspace_strategy: Some(s1_protocol::ops::WorkspaceStrategy::Worktree {
                        base_ref: "main".into(),
                        branch: Some(format!("locations/{}", created.len())),
                        start_from_origin: Some(false),
                    }),
                    ..create(&h)
                })
                .await
                .unwrap();
            let path = std::path::PathBuf::from(thread.worktree_path.unwrap());
            let parent = canonicalize(value).unwrap();
            let relative = path.strip_prefix(&parent).unwrap();
            assert_eq!(
                path.as_os_str(),
                canonicalize(parent.join(relative)).unwrap().as_os_str()
            );
            created.push(path);
        }
    }
    assert!(created.iter().all(|path| path.join(".git").is_file()));
    let orphan = std::path::Path::new(&b).join("unowned/orphan");
    std::fs::create_dir_all(&orphan).unwrap();
    let list = h
        .client
        .request::<s1_protocol::ops::WorktreeList>(&Empty {})
        .await
        .unwrap();
    assert!(list.worktrees.iter().any(|worktree| worktree.orphan
        && std::path::Path::new(&worktree.path).ends_with("unowned/orphan")));
    for path in &created {
        assert!(
            list.worktrees
                .iter()
                .any(|worktree| std::path::Path::new(&worktree.path) == path)
        );
    }
    for (value, reason) in [
        ("relative", "not_absolute"),
        (root.to_str().unwrap(), "filesystem_root"),
        #[cfg(unix)]
        (alias.to_str().unwrap(), "filesystem_root"),
    ] {
        let error = set(value).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidParams);
        assert_eq!(error.params["field"], "worktreesDirectory");
        assert_eq!(error.params["reason"], reason);
    }
    let settings = h.client.request::<SettingsGet>(&Empty {}).await.unwrap();
    assert_eq!(
        serde_json::to_value(settings).unwrap()["worktrees_directory"],
        a
    );
}

#[tokio::test]
async fn a_project_exposes_checkout_refs_before_a_thread_exists() {
    use s1_protocol::rpc::Request;
    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    let request = Request {
        id: "refs".into(),
        op: "project.worktree.refs".into(),
        params: serde_json::json!({ "project_id": h.project.project_id }),
    };
    let result = h.engine.handle(&request).await.unwrap();
    assert_eq!(result["repository"], true);
    assert_eq!(result["current_branch"], "main");
    assert_eq!(result["refs"]["branches"][0]["name"], "main");
    assert!(h.store.threads().unwrap().is_empty());
}

#[tokio::test]
async fn forced_cleanup_keeps_tracked_edits_made_during_the_base_fetch() {
    use s1_protocol::ops::WorkspaceStrategy;
    use s1_protocol::rpc::Request;
    use s1_protocol::worktree::{WorktreeCleanupRules, WorktreeKeepWhen};

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    let root = std::path::Path::new(&h.project.workspace_root);
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    std::fs::write(root.join("tracked"), "original").unwrap();
    git(&["add", "tracked"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-m",
        "tracked",
    ]);
    let remote = h._dir.path().join("origin.git");
    git(&["clone", "--bare", ".", remote.to_str().unwrap()]);
    git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&["fetch", "origin"]);
    git(&["remote", "set-head", "origin", "main"]);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let thread = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("cleanup/race".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    h.engine
        .handle(&Request {
            id: "archive".into(),
            op: "thread.update".into(),
            params: serde_json::json!({ "thread_id": thread.thread_id, "archived": true }),
        })
        .await
        .unwrap();
    let path = std::path::PathBuf::from(thread.worktree_path.unwrap());
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(WorktreeCleanupRules {
                worktree_keep_when: WorktreeKeepWhen::TrackedChanges,
                worktree_unchanged: true,
                ..WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    let shell_path = |path: &std::path::Path| {
        let path = path.to_string_lossy();
        #[cfg(windows)]
        let path = path.replace('\\', "/");
        format!("'{}'", path.replace('\'', "'\"'\"'"))
    };
    let upload_pack = h._dir.path().join("upload-pack");
    let fetched = h._dir.path().join("fetched");
    std::fs::write(&upload_pack, format!(
        "if test -e {fetched}; then printf edited > {tracked}; else touch {fetched}; fi\nexec git-upload-pack \"$@\"\n",
        fetched = shell_path(&fetched),
        tracked = shell_path(&path.join("tracked")),
    )).unwrap();
    git(&[
        "config",
        "remote.origin.uploadpack",
        &format!("sh {}", shell_path(&upload_pack)),
    ]);
    let result = h
        .engine
        .handle(&Request {
            id: "sweep".into(),
            op: "worktree.cleanup".into(),
            params: serde_json::json!({}),
        })
        .await
        .unwrap();
    assert_eq!(
        result["entries"][0]["reason"], "changed_since_check",
        "{result}"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("tracked")).unwrap(),
        "edited"
    );
    git(&["-C", path.to_str().unwrap(), "restore", "tracked"]);
    std::fs::remove_file(&fetched).unwrap();
    let merge = std::process::Command::new("git")
        .current_dir(&path)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "MERGE_HEAD",
        ])
        .output()
        .unwrap();
    assert!(merge.status.success());
    let merge = std::path::PathBuf::from(String::from_utf8(merge.stdout).unwrap().trim());
    std::fs::write(&upload_pack, format!(
        "if test -e {}; then git -C {} rev-parse HEAD > {}; else touch {}; fi\nexec git-upload-pack \"$@\"\n",
        shell_path(&fetched), shell_path(&path), shell_path(&merge), shell_path(&fetched),
    )).unwrap();
    let report = h
        .client
        .request::<s1_protocol::ops::WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    assert_eq!(report.removed, 0);
    assert!(merge.is_file());
}

#[tokio::test]
async fn an_interrupted_removal_keeps_registration_and_can_be_retried() {
    use s1_protocol::ops::{WorkspaceStrategy, WorktreeList};
    use s1_protocol::rpc::Request;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(windows)]
    use std::os::windows::fs::OpenOptionsExt;

    #[cfg(unix)]
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let checkout = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("cleanup/retry".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = std::path::PathBuf::from(checkout.worktree_path.unwrap());
    let blocked = path.join("blocked");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("artifact"), "cache").unwrap();
    let root = std::path::Path::new(&h.project.workspace_root);
    std::fs::write(root.join(".git/info/exclude"), "blocked/\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o555)).unwrap();
    #[cfg(windows)]
    let deletion_blocker = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x0000_0003)
        .open(blocked.join("artifact"))
        .unwrap();
    let remove = Request {
        id: "remove".into(),
        op: "worktree.remove".into(),
        params: serde_json::json!({ "path": path }),
    };
    let failure = h.engine.handle(&remove).await;
    #[cfg(windows)]
    drop(deletion_blocker);
    #[cfg(unix)]
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(failure.unwrap()["reason"], "removal_incomplete");
    assert!(path.join(".git").is_file());
    let list = h.client.request::<WorktreeList>(&Empty {}).await.unwrap();
    let listed = list
        .worktrees
        .iter()
        .find(|entry| std::path::Path::new(&entry.path) == path)
        .unwrap();
    assert_eq!(
        serde_json::to_value(listed).unwrap()["removal_incomplete"],
        true
    );
    assert_eq!(
        listed.protection,
        Some(s1_protocol::worktree::WorktreeProtection::RemovalIncomplete)
    );
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["outcome"],
        "removed"
    );
    assert!(!path.exists());
    assert_eq!(
        h.store
            .thread(&checkout.thread_id)
            .unwrap()
            .worktree_recovery,
        Some(s1_protocol::worktree::WorktreeRecovery::Restorable)
    );
}

#[tokio::test]
async fn managed_worktree_removal_rechecks_safety_and_preserves_the_branch() {
    use s1_protocol::ops::WorkspaceStrategy;
    use s1_protocol::rpc::Request;

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules::none()),
            ..Default::default()
        },
    )
    .await;
    let owned = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("cleanup/owned".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = owned.worktree_path.as_deref().unwrap();
    let remove = Request {
        id: "remove".into(),
        op: "worktree.remove".into(),
        params: serde_json::json!({ "path": path }),
    };
    std::fs::write(std::path::Path::new(path).join("uncommitted"), "keep").unwrap();
    let result = h.engine.handle(&remove).await.unwrap();
    assert_eq!(result["reason"], "dirty");
    let cleanup = Request {
        id: "sweep".into(),
        op: "worktree.cleanup".into(),
        params: serde_json::json!({}),
    };
    let report = h.engine.handle(&cleanup).await.unwrap();
    assert_eq!(report["kept"], 1);
    assert_eq!(report["entries"][0]["reason"], "no_rule");
    assert!(std::path::Path::new(path).exists());
    std::fs::remove_file(std::path::Path::new(path).join("uncommitted")).unwrap();
    let pointer = std::path::Path::new(path).join(".git");
    let saved = pointer.with_file_name("pointer");
    std::fs::rename(&pointer, &saved).unwrap();
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "not_linked"
    );
    assert_eq!(
        h.engine.handle(&cleanup).await.unwrap()["entries"][0]["reason"],
        "no_rule"
    );
    std::fs::rename(saved, pointer).unwrap();
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .current_dir(&h.project.workspace_root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    let cache = std::path::Path::new(path).join("node_modules");
    let common = std::path::Path::new(&h.project.workspace_root).join(".git");
    std::fs::write(common.join("info/exclude"), "node_modules\n").unwrap();
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules {
                worktree_keep_when: s1_protocol::worktree::WorktreeKeepWhen::AnyLocalFiles,
                ..s1_protocol::worktree::WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    std::fs::write(&cache, "local file").unwrap();
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "ignored_files"
    );
    std::fs::remove_file(&cache).unwrap();
    std::fs::create_dir(&cache).unwrap();
    git(&["init", "--bare", cache.to_str().unwrap()]);
    for mode in [
        s1_protocol::worktree::WorktreeKeepWhen::UncommittedChanges,
        s1_protocol::worktree::WorktreeKeepWhen::AnyLocalFiles,
        s1_protocol::worktree::WorktreeKeepWhen::TrackedChanges,
    ] {
        update(
            &h,
            SettingsUpdateParams {
                worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules {
                    worktree_keep_when: mode,
                    worktree_unchanged: true,
                    ..s1_protocol::worktree::WorktreeCleanupRules::none()
                }),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            h.engine.handle(&remove).await.unwrap()["reason"],
            "nested_repository"
        );
        assert_eq!(
            h.engine.handle(&cleanup).await.unwrap()["entries"][0]["reason"],
            "no_rule"
        );
        assert!(cache.join("HEAD").is_file());
    }
    std::fs::remove_dir_all(&cache).unwrap();
    std::fs::create_dir(&cache).unwrap();
    std::fs::write(cache.join(".git"), "gitdir: ../somewhere\n").unwrap();
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "nested_repository"
    );
    std::fs::remove_dir_all(&cache).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&common, &cache).unwrap();
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules::none()),
            ..Default::default()
        },
    )
    .await;
    git(&["worktree", "lock", path]);
    assert_eq!(h.engine.handle(&remove).await.unwrap()["reason"], "locked");
    git(&["worktree", "unlock", path]);
    let external = std::path::Path::new(path).with_file_name("external");
    git(&[
        "worktree",
        "add",
        "-b",
        "cleanup/external",
        external.to_str().unwrap(),
        "main",
    ]);
    h.client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::ExistingWorktree {
                worktree_path: external.display().to_string(),
                branch: None,
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let mut attached = remove.clone();
    attached.params["path"] = serde_json::json!(external);
    assert_eq!(
        h.engine.handle(&attached).await.unwrap()["reason"],
        "external"
    );
    assert!(external.is_dir());
    let mut check = remove.clone();
    #[cfg(unix)]
    {
        let alias = std::path::Path::new(path).with_file_name("symlink");
        std::os::unix::fs::symlink(path, &alias).unwrap();
        check.params["path"] = serde_json::json!(alias);
        assert_eq!(h.engine.handle(&check).await.unwrap()["reason"], "symlink");
    }
    check.params["path"] = serde_json::json!(h._dir.path().join("outside"));
    assert_eq!(
        h.engine.handle(&check).await.unwrap()["reason"],
        "outside_managed"
    );
    h.store
        .set_status(
            &owned.thread_id,
            s1_protocol::model::ThreadStatus::Running,
            0,
        )
        .unwrap();
    assert_eq!(h.engine.handle(&remove).await.unwrap()["reason"], "running");
    h.store
        .set_status(&owned.thread_id, s1_protocol::model::ThreadStatus::Idle, 0)
        .unwrap();
    h.engine.mcp().rosters.open(&owned.thread_id);
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "session_open"
    );
    h.engine.mcp().rosters.close(&owned.thread_id);
    git(&[
        "-C",
        path,
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "--allow-empty",
        "-m",
        "Unmerged",
    ]);
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "unmerged"
    );
    git(&["-C", path, "reset", "--hard", "main"]);
    let shared = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::ExistingWorktree {
                worktree_path: path.into(),
                branch: None,
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    assert_eq!(h.engine.handle(&remove).await.unwrap()["reason"], "shared");
    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: shared.thread_id,
        })
        .await
        .unwrap();
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["outcome"],
        "removed"
    );
    assert!(!std::path::Path::new(path).exists());
    git(&["show-ref", "--verify", "refs/heads/cleanup/owned"]);
    let state = serde_json::to_value(h.store.thread(&owned.thread_id).unwrap()).unwrap();
    assert_eq!(state["worktree_removed"], true);
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    client.hello("worktree-reconnect").await.unwrap();
    let snapshot = client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    assert!(snapshot.threads.iter().any(|thread| {
        thread.thread_id == owned.thread_id
            && thread.worktree_removed
            && thread.worktree_path.as_deref() == Some(path)
    }));
    git(&["worktree", "add", path, "cleanup/owned"]);
    h.client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::ExistingWorktree {
                worktree_path: path.into(),
                branch: None,
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    assert_eq!(
        h.engine.handle(&remove).await.unwrap()["reason"],
        "external"
    );
    assert!(std::path::Path::new(path).is_dir());
}

#[tokio::test]
async fn cleanup_rules_keep_orphans_and_record_removed_deleted_threads() {
    use s1_protocol::ops::{WorkspaceStrategy, WorktreeCleanup, WorktreeList};
    use s1_protocol::worktree::{WorktreeCleanupCause, WorktreeCleanupRules, WorktreeProtection};

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let owned = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("cleanup/deleted".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = std::path::PathBuf::from(owned.worktree_path.unwrap());
    let orphan = path.with_file_name("orphan-folder");
    std::fs::create_dir(&orphan).unwrap();

    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: owned.thread_id,
        })
        .await
        .unwrap();
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(WorktreeCleanupRules::none()),
            ..Default::default()
        },
    )
    .await;
    let disabled = h
        .client
        .request::<WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    assert_eq!((disabled.removed, disabled.kept), (0, 2));
    assert!(
        disabled
            .entries
            .iter()
            .any(|entry| entry.reason == Some(WorktreeProtection::NoRule))
    );
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(WorktreeCleanupRules {
                worktree_on_delete: true,
                ..WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    let report = h
        .client
        .request::<WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    assert_eq!((report.removed, report.kept, report.failed), (1, 1, 0));
    assert!(
        report
            .entries
            .iter()
            .any(|entry| entry.cause == Some(WorktreeCleanupCause::ThreadDeleted))
    );
    assert!(
        report
            .entries
            .iter()
            .any(|entry| entry.reason == Some(WorktreeProtection::Orphan))
    );
    assert!(!path.exists());
    assert!(orphan.exists());
    let list = h.client.request::<WorktreeList>(&Empty {}).await.unwrap();
    assert_eq!(list.last_run, Some(report));
}

#[tokio::test]
async fn missing_managed_worktree_requires_restore_and_keeps_a_branch_in_use() {
    use s1_protocol::ops::WorkspaceStrategy;
    use s1_protocol::rpc::Request;

    let mut h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let owned = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("managed/restore".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = std::path::PathBuf::from(owned.worktree_path.unwrap());
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .current_dir(&h.project.workspace_root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    let commit = git(&["rev-parse", "refs/heads/managed/restore"]);
    std::fs::remove_dir_all(&path).unwrap();
    h.engine.reconcile_worktrees_on_startup().await.unwrap();
    assert_eq!(
        h.store.thread(&owned.thread_id).unwrap().worktree_recovery,
        Some(s1_protocol::worktree::WorktreeRecovery::Restorable)
    );
    let terminal = Request {
        id: "terminal".into(),
        op: "terminal.open".into(),
        params: serde_json::json!({
            "thread_id": owned.thread_id,
            "cols": 80,
            "rows": 24,
        }),
    };
    let opened = h.engine.handle(&terminal).await.unwrap();
    assert!(path.join(".git").is_file());
    h.engine
        .handle(&Request {
            id: "close".into(),
            op: "terminal.close".into(),
            params: serde_json::json!({ "terminal_id": opened["terminal_id"] }),
        })
        .await
        .unwrap();
    git(&["worktree", "remove", path.to_str().unwrap()]);
    let send = Request {
        id: "send".into(),
        op: "message.send".into(),
        params: serde_json::json!({
            "thread_id": owned.thread_id,
            "client_msg_id": "cm_restore",
            "text": "Keep this draft",
        }),
    };
    let unrelated = h._dir.path().join("unrelated");
    git(&[
        "worktree",
        "add",
        "-b",
        "unrelated",
        unrelated.to_str().unwrap(),
    ]);
    std::fs::remove_dir_all(&unrelated).unwrap();
    let restore = Request {
        id: "restore".into(),
        op: "worktree.restore".into(),
        params: serde_json::json!({ "thread_id": owned.thread_id }),
    };
    h.engine.handle(&restore).await.unwrap();
    assert!(
        git(&["worktree", "list", "--porcelain"])
            .lines()
            .any(|line| {
                line.strip_prefix("worktree ").is_some_and(|entry| {
                    std::path::Path::new(entry).file_name() == unrelated.file_name()
                })
            })
    );
    git(&["worktree", "remove", path.to_str().unwrap()]);
    let other = h._dir.path().join("other");
    git(&[
        "worktree",
        "add",
        other.to_str().unwrap(),
        "managed/restore",
    ]);
    std::fs::remove_dir_all(&other).unwrap();
    let error = h.engine.handle(&restore).await.unwrap_err();
    assert_eq!(error.params["status"], "branch_in_use");
    assert!(!path.exists());
    assert!(
        git(&["worktree", "list", "--porcelain"])
            .lines()
            .any(|line| {
                line.strip_prefix("worktree ").is_some_and(|entry| {
                    std::path::Path::new(entry).file_name() == other.file_name()
                })
            })
    );
    git(&["worktree", "remove", other.to_str().unwrap()]);
    h.engine.handle(&restore).await.unwrap();
    let summary = h.store.thread(&owned.thread_id).unwrap();
    assert!(!summary.worktree_removed);
    assert_eq!(
        git(&["-C", path.to_str().unwrap(), "rev-parse", "HEAD"]),
        commit
    );
    assert!(path.join(".git").is_file());

    git(&["worktree", "remove", path.to_str().unwrap()]);
    git(&["branch", "-D", "managed/restore"]);
    h.engine.handle(&restore).await.unwrap();
    assert_eq!(
        git(&["-C", path.to_str().unwrap(), "rev-parse", "HEAD"]),
        commit
    );
    git(&["worktree", "remove", path.to_str().unwrap()]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--allow-empty",
        "-m",
        "Advance default",
    ]);
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let accepted = h.engine.handle(&send).await.unwrap();
    assert_eq!(accepted["duplicate"], false);
    assert!(path.join(".git").is_file());
    let duplicate = h.engine.handle(&send).await.unwrap();
    assert_eq!(duplicate["duplicate"], true);
    assert_eq!(duplicate["item_id"], accepted["item_id"]);
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules {
                worktree_on_merge: true,
                ..s1_protocol::worktree::WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    let result = h
        .engine
        .handle(&Request {
            id: "cleanup-active-restore".into(),
            op: "worktree.cleanup".into(),
            params: serde_json::json!({}),
        })
        .await
        .unwrap();
    let entry = result["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == path.to_str().unwrap())
        .unwrap();
    assert_eq!(entry["outcome"], "kept");
    assert!(matches!(
        entry["reason"].as_str(),
        Some("running" | "session_open")
    ));
    assert!(path.join(".git").is_file());
    let mut status = h.store.thread(&owned.thread_id).unwrap().status;
    if matches!(
        status,
        s1_protocol::model::ThreadStatus::Idle | s1_protocol::model::ThreadStatus::Running
    ) && let EnvEvent::ThreadUpserted { thread } = env_event(&mut h.events, |event| {
        matches!(
            event,
            EnvEvent::ThreadUpserted { thread }
                if thread.thread_id == owned.thread_id
                    && !matches!(
                        thread.status,
                        s1_protocol::model::ThreadStatus::Idle
                            | s1_protocol::model::ThreadStatus::Running
                    )
        )
    })
    .await
    {
        status = thread.status;
    }
    if status.is_busy() {
        h.client
            .request::<s1_protocol::ops::RunCancel>(&ThreadRef {
                thread_id: owned.thread_id.clone(),
            })
            .await
            .unwrap();
        if h.store.thread(&owned.thread_id).unwrap().status.is_busy() {
            env_event(&mut h.events, |event| {
                matches!(
                    event,
                    EnvEvent::ThreadUpserted { thread }
                        if thread.thread_id == owned.thread_id && !thread.status.is_busy()
                )
            })
            .await;
        }
    }
    h.engine.checkpoints().settle(&owned.thread_id).await;
    h.engine.handle(&restore).await.unwrap();
    std::fs::rename(&path, h._dir.path().join("removed-again")).unwrap();
    let replay = h.engine.handle(&send).await.unwrap();
    assert_eq!(replay["item_id"], accepted["item_id"]);
    assert_eq!(replay["duplicate"], true);
    assert!(!path.exists());
}

#[tokio::test]
async fn worktree_creation_uses_exact_refs_and_surfaces_fetch_failure() {
    use s1_protocol::rpc::Request;

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .current_dir(&h.project.workspace_root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let origin = h._dir.path().join("origin.git");
    git(&[
        "init",
        "--bare",
        "--initial-branch=release",
        origin.to_str().unwrap(),
    ]);
    git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&["push", "origin", "refs/heads/main:refs/heads/release"]);
    let remote = git(&["rev-parse", "refs/remotes/origin/release"]);
    git(&["commit", "--allow-empty", "-m", "Local collision"]);
    git(&["branch", "origin/release"]);
    assert_ne!(git(&["rev-parse", "refs/heads/origin/release"]), remote);
    let mut request = Request {
        id: "exact-base".into(),
        op: "thread.create".into(),
        params: serde_json::to_value(create(&h)).unwrap(),
    };
    request.params["workspace_strategy"] = serde_json::json!({
        "type": "worktree",
        "baseRef": { "kind": "remote", "refName": "refs/remotes/origin/release" },
        "branch": "test/exact",
        "startFromOrigin": false,
    });
    let created = h.engine.handle(&request).await.unwrap();
    let path = created["worktree_path"].as_str().unwrap();
    assert_eq!(git(&["-C", path, "rev-parse", "HEAD"]), remote);
    git(&[
        "remote",
        "set-url",
        "origin",
        h._dir.path().join("unreachable.git").to_str().unwrap(),
    ]);
    request.params["workspace_strategy"] = serde_json::json!({
        "type": "worktree",
        "baseRef": { "kind": "local", "refName": "refs/heads/main" },
        "branch": "test/fetch",
        "startFromOrigin": true,
    });
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.code.as_str(), "worktree_fetch_failed");
    assert!(
        error.params["detail"]
            .as_str()
            .is_some_and(|text| text.contains("unreachable.git"))
    );
    request.params["workspace_strategy"]["startFromOrigin"] = false.into();
    assert!(h.engine.handle(&request).await.is_ok());
}

#[tokio::test]
async fn an_idle_lineage_can_remove_a_checkout_behind_the_default() {
    use s1_protocol::ops::{WorkspaceStrategy, WorktreeCleanup};
    use s1_protocol::worktree::{WorktreeCleanupCause, WorktreeCleanupRules, WorktreeProtection};

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let owned = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("cleanup/lineage".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = owned.worktree_path.as_deref().unwrap();
    let child = h
        .store
        .create_thread(
            s1_daemon::store::NewThread {
                project_id: owned.project_id.clone(),
                parent_thread_id: Some(owned.thread_id.clone()),
                title: "Side chat".into(),
                agent_id: owned.agent_id.clone(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: owned.permission_mode,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: s1_protocol::model::CreationSource::SideChat,
            },
            0,
        )
        .unwrap();
    h.store
        .set_worktree(&child.thread_id, path, Some("cleanup/lineage"))
        .unwrap();
    for member in [&owned.thread_id, &child.thread_id] {
        h.store
            .set_organization(
                member,
                &s1_protocol::model::Organization {
                    settled_override: Some(s1_protocol::model::SettledOverride::Settled),
                    settled_at: Some(1),
                    ..Default::default()
                },
                s1_daemon::store::UpdatedAt::Keep,
                1,
            )
            .unwrap();
    }
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .current_dir(&h.project.workspace_root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    git(&["commit", "--allow-empty", "-m", "Advance default"]);
    git(&["-C", path, "switch", "--detach"]);
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(WorktreeCleanupRules {
                worktree_unchanged: true,
                ..WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    h.engine.mcp().rosters.open(&child.thread_id);
    let report = h
        .client
        .request::<WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    assert_eq!(
        report.entries[0].reason,
        Some(WorktreeProtection::SessionOpen)
    );
    h.engine.mcp().rosters.close(&child.thread_id);
    let report = h
        .client
        .request::<WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(
        report.entries[0].cause,
        Some(WorktreeCleanupCause::Unchanged)
    );
    assert_eq!(
        serde_json::to_value(&report.entries[0]).unwrap()["checked_base_ref"],
        "refs/heads/main"
    );
    assert!(h.store.thread(&child.thread_id).unwrap().worktree_removed);
    assert!(h.store.thread(&owned.thread_id).unwrap().worktree_removed);
}

#[tokio::test]
async fn a_worktree_rename_refreshes_all_members_and_delete_offers_last_owner() {
    use s1_protocol::ops::{GitStatusRefresh, WorkspaceStrategy};

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules::none()),
            ..Default::default()
        },
    )
    .await;
    let owner = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("managed/before".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = owner.worktree_path.as_deref().unwrap();
    let other = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::ExistingWorktree {
                worktree_path: path.to_owned(),
                branch: None,
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let rename = std::process::Command::new("git")
        .current_dir(path)
        .args(["branch", "-m", "managed/after"])
        .output()
        .unwrap();
    assert!(rename.status.success(), "{rename:?}");
    h.client
        .request::<GitStatusRefresh>(&ThreadRef {
            thread_id: owner.thread_id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        h.store.thread(&other.thread_id).unwrap().branch.as_deref(),
        Some("managed/after")
    );
    let result = h
        .engine
        .handle(
            &s1_protocol::rpc::Request::new::<ThreadDelete>(
                "other",
                &ThreadRef {
                    thread_id: other.thread_id,
                },
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert!(result.get("worktree_path").is_none());
    let result = h
        .engine
        .handle(
            &s1_protocol::rpc::Request::new::<ThreadDelete>(
                "owner",
                &ThreadRef {
                    thread_id: owner.thread_id,
                },
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(result["worktree_path"], path);
    assert!(std::path::Path::new(path).is_dir());
}

#[tokio::test]
async fn worktree_storage_only_counts_untracked_ignored_artifact_directories() {
    use s1_protocol::ops::{TerminalClose, TerminalOpen, WorkspaceStrategy, WorktreeList};
    use s1_protocol::terminal::{TerminalOpenParams, TerminalRef};
    use s1_protocol::worktree::WorktreeProtection;

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let worktree = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("managed/storage".into()),
                start_from_origin: Some(false),
            }),
            ..create(&h)
        })
        .await
        .unwrap();
    let path = std::path::Path::new(worktree.worktree_path.as_deref().unwrap());
    let ignore = std::path::Path::new(&h.project.workspace_root).join(".git/info/exclude");
    std::fs::write(ignore, "target/\ndist/\n.next/\n").unwrap();
    for name in ["target", "dist", ".next", "build"] {
        let folder = path.join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("content"), vec![b'x'; 8192]).unwrap();
    }
    let tracked = std::process::Command::new("git")
        .current_dir(path)
        .args(["add", "-f", "dist/content"])
        .output()
        .unwrap();
    assert!(tracked.status.success(), "{tracked:?}");
    std::fs::write(path.join(".next/.git"), "gitdir: nowhere\n").unwrap();
    let output = h.client.request::<WorktreeList>(&Empty {}).await.unwrap();
    let row = serde_json::to_value(&output.worktrees[0]).unwrap();
    let bytes = row["reclaimable_bytes"]
        .as_u64()
        .expect("build artifacts should be measured");
    assert!((8192..row["allocated_bytes"].as_u64().unwrap()).contains(&bytes));
    let external = h._dir.path().join("external-cache");
    std::fs::create_dir(&external).unwrap();
    std::fs::write(external.join("keep"), "outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&external, path.join("target/linked")).unwrap();
    let request = s1_protocol::rpc::Request {
        id: "clear".into(),
        op: "worktree.clear_caches".into(),
        params: serde_json::json!({ "type": "path", "path": path }),
    };
    let terminal = h
        .client
        .request::<TerminalOpen>(&TerminalOpenParams {
            thread_id: worktree.thread_id,
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap();
    let listed = h.client.request::<WorktreeList>(&Empty {}).await.unwrap();
    assert_eq!(
        listed.worktrees[0].cache_protection,
        Some(WorktreeProtection::TerminalOpen)
    );
    let skipped = h.engine.handle(&request).await.unwrap();
    assert_eq!(skipped["entries"][0]["reason"], "terminal_open");
    assert!(path.join("target/content").is_file());
    h.client
        .request::<TerminalClose>(&TerminalRef {
            terminal_id: terminal.terminal_id,
        })
        .await
        .unwrap();
    let report = h.engine.handle(&request).await.unwrap();
    assert!(report["recovered_bytes"].as_u64().unwrap() >= bytes);
    assert!(!path.join("target").exists());
    assert!(path.join("dist/content").is_file());
    assert!(path.join(".next/.git").is_file());
    assert!(path.join("build/content").is_file());
    assert!(external.join("keep").is_file());
}

#[tokio::test]
async fn bulk_removal_keeps_untracked_files_and_rechecks_the_preview() {
    use s1_protocol::ops::WorkspaceStrategy;
    use s1_protocol::rpc::Request;

    let h = harness(Duration::ZERO).await;
    seed_git(&h);
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join("daemon"),
        ..DaemonPaths::default()
    });
    let mut paths = Vec::new();
    for branch in ["ready", "dirty"] {
        paths.push(
            h.client
                .request::<ThreadCreate>(&ThreadCreateParams {
                    workspace_strategy: Some(WorkspaceStrategy::Worktree {
                        base_ref: "main".into(),
                        branch: Some(format!("bulk/{branch}")),
                        start_from_origin: Some(false),
                    }),
                    ..create(&h)
                })
                .await
                .unwrap()
                .worktree_path
                .unwrap(),
        );
    }
    std::fs::write(std::path::Path::new(&paths[1]).join("keep"), "untracked").unwrap();
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules {
                worktree_keep_when: s1_protocol::worktree::WorktreeKeepWhen::TrackedChanges,
                ..s1_protocol::worktree::WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    let preview = Request {
        id: "preview".into(),
        op: "worktree.bulk_preview".into(),
        params: serde_json::json!({ "project_id": h.project.project_id }),
    };
    let list = h.engine.handle(&preview).await.unwrap();
    let rows = list.as_array().unwrap();
    assert_eq!(
        rows.iter().find(|row| row["path"] == paths[1]).unwrap()["reason"],
        "dirty"
    );
    let confirm = Request {
        id: "remove".into(),
        op: "worktree.bulk_remove".into(),
        params: serde_json::json!({ "project_id": h.project.project_id, "entries": list }),
    };
    std::fs::write(
        std::path::Path::new(&paths[0]).join("added-after-preview"),
        "keep",
    )
    .unwrap();
    let report = h.engine.handle(&confirm).await.unwrap();
    assert!(
        report
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["outcome"] == "kept")
    );
    assert!(paths.iter().all(|path| std::path::Path::new(path).is_dir()));
    update(
        &h,
        SettingsUpdateParams {
            worktree_cleanup: Some(s1_protocol::worktree::WorktreeCleanupRules {
                storage_budget_gb: Some(1),
                ..s1_protocol::worktree::WorktreeCleanupRules::none()
            }),
            ..Default::default()
        },
    )
    .await;
    let report = h
        .client
        .request::<s1_protocol::ops::WorktreeCleanup>(&Empty {})
        .await
        .unwrap();
    let budget = report.budget.unwrap();
    assert!(budget.met);
    assert_eq!(budget.limit_bytes, 1_000_000_000);
    assert!(budget.remaining_bytes > 0);
    assert_eq!(report.removed, 0);
}
