use std::time::Duration;

use s1_claude::ClaudeProvider;
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::permission::Decision;
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::testing::{next_within, shutdown};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, LaunchCommand, Provider, SessionConfig,
};

fn live_config(cwd: &std::path::Path) -> SessionConfig {
    SessionConfig {
        env: fix_path(inherited()),
        title: Some("s1 live test".into()),
        ..SessionConfig::new("live", cwd, "claude")
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_probe_reports_installed_cli() {
    let status = Provider::probe(
        &ClaudeProvider::new(),
        LaunchCommand {
            program: "claude".into(),
            args: Vec::new(),
            env: fix_path(inherited()),
        },
    )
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
    let event = next_within(&mut handle, Duration::from_secs(60)).await;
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
    let ready = next_within(&mut handle, Duration::from_secs(60)).await;
    println!("{ready:?}");
    assert!(matches!(ready, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt(
        "Reply with exactly the word pong and nothing else. Do not use any tools.",
    ));
    let mut reply = String::new();
    let stop = loop {
        let event = next_within(&mut handle, Duration::from_secs(180)).await;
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
    let status = Provider::probe(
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

async fn run_turn(handle: &mut DriverHandle, text: &str) -> Vec<DriverEvent> {
    handle.send(DriverCommand::prompt(text));
    let mut seen = Vec::new();
    loop {
        let event = next_within(handle, Duration::from_secs(300)).await;
        println!("{event:?}");
        if let DriverEvent::Approval(request) = &event {
            handle.send(DriverCommand::Answer {
                request_key: request.request_key.clone(),
                decision: Decision::Deny,
            });
        }
        if let DriverEvent::Exited { detail } = &event {
            panic!("exited: {detail}");
        }
        let end = matches!(event, DriverEvent::TurnEnded { .. });
        seen.push(event);
        if end {
            return seen;
        }
    }
}

fn compacted(events: &[DriverEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            DriverEvent::Tool { body, .. } if body.is_compaction()
        )
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_compact_command_compacts_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = ClaudeProvider::new()
        .start(live_config(dir.path()))
        .await
        .expect("start");
    assert!(matches!(
        next_within(&mut handle, Duration::from_secs(60)).await,
        DriverEvent::Ready { .. }
    ));
    run_turn(
        &mut handle,
        "Reply with exactly the word pong and nothing else. Do not use any tools.",
    )
    .await;
    let events = run_turn(&mut handle, "/compact").await;
    assert!(compacted(&events), "no compaction row: {events:?}");
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    let after = run_turn(
        &mut handle,
        "Reply with exactly the word ping and nothing else. Do not use any tools.",
    )
    .await;
    assert!(matches!(
        after.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    shutdown(handle).await;
}

fn has_autocompact_buffer(events: &[DriverEvent]) -> Option<bool> {
    events.iter().rev().find_map(|event| match event {
        DriverEvent::Context(report) if !report.slices.is_empty() => Some(
            report
                .slices
                .iter()
                .any(|slice| slice.kind == s1_protocol::context::ContextKind::AutocompactBuffer),
        ),
        _ => None,
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_auto_compact_setting_reaches_claude() {
    for auto in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut config = live_config(dir.path());
        config.auto_compact = auto;
        let mut handle = ClaudeProvider::new().start(config).await.expect("start");
        assert!(matches!(
            next_within(&mut handle, Duration::from_secs(60)).await,
            DriverEvent::Ready { .. }
        ));
        let mut events = run_turn(
            &mut handle,
            "Reply with exactly the word pong and nothing else. Do not use any tools.",
        )
        .await;
        while has_autocompact_buffer(&events).is_none() {
            events.push(next_within(&mut handle, Duration::from_secs(30)).await);
        }
        assert_eq!(
            has_autocompact_buffer(&events),
            Some(auto),
            "auto_compact={auto}"
        );
        shutdown(handle).await;
    }
}
