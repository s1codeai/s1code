use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use s1_protocol::event::StopReason;
use s1_protocol::permission::PermissionMode;
use s1_provider::{DriverCommand, DriverEvent, SessionConfig};
use serde_json::{Value, json};

use crate::CodexProvider;

const SCRIPT: &str = include_str!("../tests/support/fake_app_server.py");

fn entries(log: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn received(log: &std::path::Path, method: &str) -> Vec<Value> {
    entries(log)
        .into_iter()
        .filter(|e| e["kind"] == "recv" && e["payload"]["method"] == method)
        .map(|e| e["payload"].clone())
        .collect()
}

fn alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

#[tokio::test]
async fn idle_release_unsubscribes_kills_and_reattaches_on_next_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("fake-codex");
    std::fs::write(&program, SCRIPT).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let log = dir.path().join("log.jsonl");
    let mut env = s1_provider::shell_env::inherited();
    env.insert("FAKE_LOG".into(), log.display().to_string());
    let provider = CodexProvider::with_idle_timeout(Duration::from_millis(300));
    let config = SessionConfig {
        thread_key: "thr_idle".into(),
        cwd: dir.path().to_path_buf(),
        env,
        program: program.display().to_string(),
        args: Vec::new(),
        effort: None,
        service_tier: None,
        mode: PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: Some("gpt-6-astra".into()),
        title: None,
        client_name: "s1code".into(),
        client_version: "1.0.0".into(),
        mcp: None,
        instructions: Vec::new(),
        interaction_mode: Default::default(),
        auto_compact: true,
    };
    let mut handle = provider.start(config).await.unwrap();
    let thread = match handle.events.recv().await {
        Some(DriverEvent::Ready { native_id }) => native_id,
        other => panic!("unexpected {other:?}"),
    };
    assert!(received(&log, "model/list").is_empty());
    let first_pid = entries(&log)[0]["payload"]["pid"].as_i64().unwrap() as i32;

    let mut released = false;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if !received(&log, "thread/unsubscribe").is_empty() && !alive(first_pid) {
            released = true;
            break;
        }
    }
    assert!(released, "idle app-server was not released");
    assert_eq!(
        received(&log, "thread/unsubscribe")[0]["params"],
        json!({ "threadId": thread })
    );

    handle.send(DriverCommand::prompt("echo"));
    let mut events = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(15), handle.events.recv())
            .await
            .unwrap()
            .unwrap();
        let end = matches!(event, DriverEvent::TurnEnded { .. });
        events.push(event);
        if end {
            break;
        }
    }
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DriverEvent::Ready { .. }))
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert_eq!(received(&log, "initialize").len(), 2);
    let resume = &received(&log, "thread/resume")[0]["params"];
    assert_eq!(resume["threadId"], json!(thread));
    assert_eq!(resume["excludeTurns"], true);
    assert_eq!(resume["model"], "gpt-6-astra");
    let turn = &received(&log, "turn/start")[0]["params"];
    assert_eq!(turn["effort"], "medium");
    assert_eq!(
        turn["collaborationMode"],
        json!({ "mode": "default", "settings": { "model": "gpt-6-astra", "reasoning_effort": "medium" } })
    );
    provider.shutdown().await;
}
