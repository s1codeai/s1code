use std::time::Duration;

use s1_codex::CodexProvider;
use s1_protocol::event::StopReason;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::{DriverCommand, DriverEvent, LaunchCommand, SessionConfig};

#[tokio::test]
#[ignore]
async fn live_codex_turn_in_approval_required_mode() {
    let env = fix_path(inherited());
    let provider = CodexProvider::new();
    let status = provider
        .probe(&LaunchCommand {
            program: "codex".into(),
            args: Vec::new(),
            env: env.clone(),
        })
        .await;
    eprintln!("probe: {status:?}");
    assert!(status.installed, "{status:?}");
    assert_eq!(status.authenticated, Some(true), "{status:?}");

    let dir = tempfile::tempdir().unwrap();
    let mut handle = provider
        .start(SessionConfig {
            thread_key: "thr_live".into(),
            cwd: dir.path().to_path_buf(),
            env,
            program: "codex".into(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode: PermissionMode::ApprovalRequired,
            resume: None,
            resume_at: None,
            model: None,
            title: None,
            client_name: "s1code".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
            auto_compact: true,
        })
        .await
        .expect("start codex session");
    let ready = tokio::time::timeout(Duration::from_secs(60), handle.events.recv())
        .await
        .unwrap()
        .unwrap();
    eprintln!("{ready:?}");
    assert!(matches!(ready, DriverEvent::Ready { .. }));

    handle.send(DriverCommand::prompt(
        "Reply with exactly the word: pong. Do not run any commands.",
    ));
    let mut text = String::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(180), handle.events.recv())
            .await
            .expect("timed out")
            .expect("events closed");
        eprintln!("{event:?}");
        match event {
            DriverEvent::Text { delta, .. } => text.push_str(&delta),
            DriverEvent::Approval(request) => {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key,
                    decision: Decision::Deny,
                });
            }
            DriverEvent::TurnEnded { stop, failure, .. } => {
                assert_eq!(stop, StopReason::EndTurn, "{failure:?}");
                break;
            }
            DriverEvent::Exited { detail } => panic!("exited: {detail}"),
            _ => {}
        }
    }
    assert!(text.to_lowercase().contains("pong"), "{text}");
    handle.send(DriverCommand::Shutdown);
    provider.shutdown().await;
}

async fn codex_turn(handle: &mut s1_provider::DriverHandle, text: &str) -> Vec<DriverEvent> {
    handle.send(DriverCommand::prompt(text));
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(300), handle.events.recv())
            .await
            .expect("event in time")
            .expect("driver alive");
        eprintln!("{event:?}");
        if let DriverEvent::Approval(request) = &event {
            handle.send(DriverCommand::Answer {
                request_key: request.request_key.clone(),
                decision: Decision::Deny,
            });
        }
        let end = matches!(event, DriverEvent::TurnEnded { .. });
        seen.push(event);
        if end {
            return seen;
        }
    }
}

#[tokio::test]
#[ignore]
async fn live_codex_compact_command_runs_native_compaction() {
    let env = fix_path(inherited());
    let provider = CodexProvider::new();
    let dir = tempfile::tempdir().unwrap();
    let mut handle = provider
        .start(SessionConfig {
            thread_key: "thr_live_compact".into(),
            cwd: dir.path().to_path_buf(),
            env,
            program: "codex".into(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode: PermissionMode::ApprovalRequired,
            resume: None,
            resume_at: None,
            model: None,
            title: None,
            client_name: "s1code".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
            auto_compact: true,
        })
        .await
        .expect("start codex session");
    let ready = tokio::time::timeout(Duration::from_secs(60), handle.events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(ready, DriverEvent::Ready { .. }));
    codex_turn(
        &mut handle,
        "Reply with exactly the word: pong. Do not run any commands.",
    )
    .await;
    let events = codex_turn(&mut handle, "/compact").await;
    assert!(
        events.iter().any(|event| matches!(
            event,
            DriverEvent::Tool {
                body: s1_protocol::item::ItemBody::Generic { tool, .. },
                ..
            } if tool == "context_compaction"
        )),
        "no compaction row: {events:?}"
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    let after = codex_turn(
        &mut handle,
        "Reply with exactly the word: ping. Do not run any commands.",
    )
    .await;
    assert!(matches!(
        after.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    handle.send(DriverCommand::Shutdown);
    provider.shutdown().await;
}
