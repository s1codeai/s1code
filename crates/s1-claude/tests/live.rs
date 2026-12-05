use std::time::Duration;

use s1_claude::ClaudeProvider;
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::{DriverCommand, DriverEvent, DriverHandle, LaunchCommand, SessionConfig};

fn live_config(cwd: &std::path::Path) -> SessionConfig {
    SessionConfig {
        thread_key: "live".into(),
        cwd: cwd.to_path_buf(),
        env: fix_path(inherited()),
        program: "claude".into(),
        args: Vec::new(),
        effort: None,
        service_tier: None,
        mode: PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: None,
        title: Some("s1 live test".into()),
        client_name: "s1code".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
        mcp: None,
        instructions: Vec::new(),
        interaction_mode: Default::default(),
    }
}

async fn next(handle: &mut DriverHandle, wait: Duration) -> DriverEvent {
    tokio::time::timeout(wait, handle.events.recv())
        .await
        .expect("event in time")
        .expect("driver alive")
}

async fn shutdown(mut handle: DriverHandle) {
    handle.send(DriverCommand::Shutdown);
    let closed = tokio::time::timeout(Duration::from_secs(15), async {
        while handle.events.recv().await.is_some() {}
    })
    .await;
    assert!(closed.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_probe_reports_installed_cli() {
    let status = ClaudeProvider::new()
        .probe(&LaunchCommand {
            program: "claude".into(),
            args: Vec::new(),
            env: fix_path(inherited()),
        })
        .await;
    println!("{status:?}");
    assert!(status.installed);
    assert!(status.version.is_some());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_boot_and_shutdown_without_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = ClaudeProvider::new()
        .start(live_config(dir.path()))
        .await
        .expect("start");
    let event = next(&mut handle, Duration::from_secs(60)).await;
    println!("{event:?}");
    assert!(matches!(event, DriverEvent::Ready { .. }));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_prompt_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = ClaudeProvider::new()
        .start(live_config(dir.path()))
        .await
        .expect("start");
    let ready = next(&mut handle, Duration::from_secs(60)).await;
    println!("{ready:?}");
    assert!(matches!(ready, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt(
        "Reply with exactly the word pong and nothing else. Do not use any tools.",
    ));
    let mut reply = String::new();
    let stop = loop {
        let event = next(&mut handle, Duration::from_secs(180)).await;
        println!("{event:?}");
        match event {
            DriverEvent::Approval(request) => {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key,
                    decision: Decision::Deny,
                });
            }
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => reply.push_str(&delta),
            DriverEvent::TurnEnded { stop, failure, .. } => {
                assert!(failure.is_none(), "{failure:?}");
                break stop;
            }
            DriverEvent::Exited { detail } => panic!("exited: {detail}"),
            _ => {}
        }
    };
    assert_eq!(stop, StopReason::EndTurn);
    assert!(reply.to_lowercase().contains("pong"), "{reply}");
    shutdown(handle).await;
}

#[tokio::test]
#[ignore = "probes the locally installed claude"]
async fn probe_reports_versioned_model_names() {
    let status = s1_provider::Provider::probe(
        &ClaudeProvider::new(),
        LaunchCommand {
            program: "claude".into(),
            args: Vec::new(),
            env: fix_path(inherited()),
        },
    )
    .await;
    assert!(status.installed);
    assert!(!status.models.is_empty());
    assert!(
        status
            .models
            .iter()
            .all(|m| !m.name.trim().is_empty() && !m.model_id.trim().is_empty())
    );
    assert!(
        status
            .models
            .iter()
            .any(|m| m.name.chars().any(|c| c.is_ascii_digit()))
    );
    println!(
        "{:?}",
        status
            .models
            .iter()
            .map(|m| (m.model_id.as_str(), m.name.as_str()))
            .collect::<Vec<_>>()
    );
}
