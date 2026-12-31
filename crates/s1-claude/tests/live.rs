use std::time::Duration;

use s1_claude::ClaudeProvider;
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::permission::Decision;
use s1_protocol::task::BackgroundKind;
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::testing::{live, next_within, shutdown};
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

#[cfg(unix)]
async fn background_command(prompt: &str, kind: BackgroundKind, awaited: bool) {
    let dir = tempfile::tempdir().unwrap();
    let listener = live::background_job(dir.path());
    let mut handle = live::start(&ClaudeProvider::new(), dir.path(), "claude", "haiku", None).await;
    let events = live::turn(&mut handle, prompt).await;
    let tasks = live::roster(&events);
    assert!(
        tasks.iter().any(|task| task.kind == kind
            && task.auto_awaited == awaited
            && task.command.as_deref() == Some("python3 job.py")),
        "unexpected roster: {tasks:?}"
    );
    let output_key = tasks
        .iter()
        .find(|task| task.kind == BackgroundKind::Command)
        .map(|task| task.tool_key.as_deref().expect("linked command"));
    live::interrupt_job(&mut handle, &listener, output_key).await;
    shutdown(handle).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "uses a real Claude Code turn"]
async fn live_background_bash() {
    background_command(
        "Call Bash with command 'python3 job.py' and run_in_background=true. End your turn immediately.",
        BackgroundKind::Command, false,
    ).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "uses a real Claude Code turn"]
async fn live_background_monitor() {
    background_command(
        "Call Monitor with command exactly 'python3 job.py' (verbatim, no cd, redirects or suffix). End your turn immediately.",
        BackgroundKind::Monitor, true,
    ).await;
}

#[tokio::test]
#[ignore = "requires Claude Code with ScheduleWakeup enabled"]
async fn live_background_schedule_wakeup() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = live::start(&ClaudeProvider::new(), dir.path(), "claude", "haiku", None).await;
    let events = live::turn(&mut handle, "Call ScheduleWakeup for 5 minutes from now, then end your turn. If unavailable, say so; use no substitute.").await;
    let tasks = live::roster(&events);
    assert!(
        tasks
            .iter()
            .any(|task| task.kind == BackgroundKind::BackgroundTask && task.scheduled_at.is_some()),
        "unexpected roster: {tasks:?}"
    );
    live::interrupt(&mut handle).await;
    shutdown(handle).await;
}

#[tokio::test]
#[ignore = "uses real Claude Code parent and child turns"]
async fn live_background_agent_wakes_parent() {
    use s1_provider::SubagentUpdate;
    use s1_provider::testing::turn_ended;
    let dir = tempfile::tempdir().unwrap();
    let mut handle = live::start(&ClaudeProvider::new(), dir.path(), "claude", "haiku", None).await;
    let parent = live::turn(&mut handle, "Spawn one background Agent (haiku, run_in_background=true): 'Use Bash to sleep 12 then reply CHILD-PONG'. End your turn immediately. When notified, relay its reply.").await;
    let key = parent
        .iter()
        .find_map(|event| match event {
            DriverEvent::Subagent {
                key,
                update: SubagentUpdate::Started { .. },
            } => Some(key),
            _ => None,
        })
        .expect("child started before parent ended");
    let child_ended = |event: &DriverEvent| matches!(event, DriverEvent::Subagent { key: child, update: SubagentUpdate::Event(inner) } if child == key && matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::EndTurn, failure: None, .. }));
    assert!(!parent.iter().any(child_ended), "child already ended");
    let child = live::until(&mut handle, child_ended).await;
    assert!(!child.contains(&DriverEvent::WakeStarted));
    let follow = live::until(&mut handle, turn_ended).await;
    let wake = follow
        .iter()
        .position(|event| matches!(event, DriverEvent::WakeStarted))
        .expect("parent woke");
    let reply: String = follow[wake + 1..]
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert!(reply.contains("CHILD-PONG"), "{reply}");
    shutdown(handle).await;
}
