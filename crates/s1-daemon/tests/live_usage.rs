use std::sync::Arc;
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::{NewMessage, NewThread, Store};
use s1_protocol::event::{ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::model::{AgentKind, LimitWindowKind, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::{AgentRegistry, AgentSpec};

async fn engine(home: &std::path::Path) -> Arc<Engine> {
    let registry = AgentRegistry::empty()
        .with(AgentSpec::new(
            "claude",
            "Claude Code",
            AgentKind::Claude,
            "claude",
        ))
        .with(AgentSpec::new("codex", "Codex", AgentKind::Codex, "codex"))
        .with(AgentSpec::new("agy", "Gemini", AgentKind::Agy, "agy"));
    let launcher = Launcher::new(registry, fix_path(inherited()))
        .with_provider(AgentKind::Agy, Arc::new(s1_acp::AcpProvider::agy()))
        .with_provider(
            AgentKind::Claude,
            Arc::new(s1_claude::ClaudeProvider::new()),
        )
        .with_provider(AgentKind::Codex, Arc::new(s1_codex::CodexProvider::new()));
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, Arc::new(launcher), "live-usage");
    engine.set_paths(DaemonPaths {
        home: home.join("daemon"),
        ..Default::default()
    });
    engine.refresh_agents().await;
    engine
}

async fn run_turn(
    engine: &Arc<Engine>,
    project: &s1_protocol::ids::ProjectId,
    agent: &str,
) -> (ThreadId, Usage) {
    let thread = engine
        .store()
        .create_thread(
            NewThread {
                project_id: project.clone(),
                parent_thread_id: None,
                title: format!("usage {agent}"),
                agent_id: agent.into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::ApprovalRequired,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
        .thread_id;
    let mut events = engine.hub().subscribe_thread(&thread);
    engine
        .send_message(
            &thread,
            &ClientMsgId::new(),
            NewMessage::text("Write three short sentences about the sea. Do not use any tools."),
        )
        .unwrap();
    let usage = tokio::time::timeout(Duration::from_secs(300), async {
        loop {
            let frame = events.recv().await.unwrap();
            if let Some((_, ThreadEvent::TurnEnded { usage, .. })) = frame.thread_event() {
                return usage;
            }
        }
    })
    .await
    .expect("turn ended in time");
    (thread, usage)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "drives the locally installed claude, codex and agy"]
async fn live_turns_record_speed_and_plan_limits() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let engine = engine(temp.path()).await;
    let project = engine
        .store()
        .create_project(workspace.to_str().unwrap(), "Usage", None, now_ms())
        .unwrap()
        .project_id;
    for agent in ["claude", "codex", "agy"] {
        let (thread, usage) = run_turn(&engine, &project, agent).await;
        println!("{agent}: {usage:?}");
        assert!(
            usage.output_tokens.unwrap_or_default() > 0,
            "{agent}: {usage:?}"
        );
        assert!(
            usage.stream_ms.unwrap_or_default() > 0,
            "{agent}: {usage:?}"
        );
        assert!(
            usage.stream_tokens.unwrap_or_default() > 0,
            "{agent}: {usage:?}"
        );
        let rate = usage.stream_tokens.unwrap() as f64 / (usage.stream_ms.unwrap() as f64 / 1000.0);
        println!("{agent}: {rate:.0} tok/s");
        let items = engine.store().timeline(&thread).unwrap();
        let turns = engine.store().turns_for(&thread, &items).unwrap();
        assert_eq!(turns.last().unwrap().stream_ms, usage.stream_ms);
    }
    let agents = engine.agents();
    for agent in &agents {
        println!("{}: {:?}", agent.agent_id, agent.limits);
    }
    let limits = |id: &str| {
        agents
            .iter()
            .find(|a| a.agent_id == id)
            .unwrap()
            .limits
            .clone()
    };
    let claude = limits("claude").expect("claude subscription reports limits");
    assert!(
        claude
            .windows
            .iter()
            .any(|w| w.kind == LimitWindowKind::Weekly || w.kind == LimitWindowKind::FiveHour)
    );
    let codex = limits("codex").expect("codex ChatGPT plan reports limits");
    assert!(!codex.windows.is_empty());
    if let Some(agy) = limits("agy") {
        assert!(agy.windows.iter().any(|w| w.scope.is_some()));
    }
    let buckets = engine.store().usage_buckets(0).unwrap();
    assert_eq!(buckets.iter().map(|b| b.turns).sum::<u64>(), 3);
}
