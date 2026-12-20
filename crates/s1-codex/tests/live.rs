use std::path::Path;
use std::time::Duration;

use s1_codex::CodexProvider;
use s1_protocol::event::StopReason;
use s1_protocol::permission::Decision;
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::testing::next_within;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, LaunchCommand, Provider, SessionConfig,
};

const READY_WAIT: Duration = Duration::from_secs(60);
const TURN_WAIT: Duration = Duration::from_secs(300);
const PONG: &str = "Reply with exactly the word: pong. Do not run any commands.";

fn live_config(thread_key: &str, cwd: &Path) -> SessionConfig {
    SessionConfig {
        env: fix_path(inherited()),
        ..SessionConfig::new(thread_key, cwd, "codex")
    }
}

async fn codex_turn(handle: &mut DriverHandle, text: &str) -> Vec<DriverEvent> {
    handle.send(DriverCommand::prompt(text));
    let mut seen = Vec::new();
    loop {
        let event = next_within(handle, TURN_WAIT).await;
        eprintln!("{event:?}");
        match &event {
            DriverEvent::Approval(request) => {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::Deny,
                });
            }
            DriverEvent::Exited { detail } => panic!("exited: {detail}"),
            _ => {}
        }
        let end = matches!(event, DriverEvent::TurnEnded { .. });
        seen.push(event);
        if end {
            return seen;
        }
    }
}

fn ended_normally(events: &[DriverEvent]) -> bool {
    matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    )
}

#[tokio::test]
#[ignore]
async fn live_codex_turn_in_approval_required_mode() {
    let provider = CodexProvider::new();
    let status = provider
        .probe(LaunchCommand {
            program: "codex".into(),
            args: Vec::new(),
            env: fix_path(inherited()),
        })
        .await;
    eprintln!("probe: {status:?}");
    assert!(status.installed, "{status:?}");
    assert_eq!(status.authenticated, Some(true), "{status:?}");

    let dir = tempfile::tempdir().unwrap();
    let mut handle = provider
        .start(live_config("thr_live", dir.path()))
        .await
        .expect("start codex session");
    let ready = next_within(&mut handle, READY_WAIT).await;
    eprintln!("{ready:?}");
    assert!(matches!(ready, DriverEvent::Ready { .. }));

    let events = codex_turn(&mut handle, PONG).await;
    let text: String = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert!(ended_normally(&events), "{events:?}");
    assert!(text.to_lowercase().contains("pong"), "{text}");
    handle.send(DriverCommand::Shutdown);
    provider.shutdown().await;
}

#[tokio::test]
#[ignore]
async fn live_codex_compact_command_runs_native_compaction() {
    let provider = CodexProvider::new();
    let dir = tempfile::tempdir().unwrap();
    let mut handle = provider
        .start(live_config("thr_live_compact", dir.path()))
        .await
        .expect("start codex session");
    let ready = next_within(&mut handle, READY_WAIT).await;
    assert!(matches!(ready, DriverEvent::Ready { .. }));
    codex_turn(&mut handle, PONG).await;
    let events = codex_turn(&mut handle, "/compact").await;
    assert!(
        events.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { body, .. } if body.is_compaction()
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
    assert!(ended_normally(&after));
    handle.send(DriverCommand::Shutdown);
    provider.shutdown().await;
}

#[tokio::test]
#[cfg(unix)]
#[ignore = "uses a real Codex app-server turn"]
async fn live_background_terminal() {
    use s1_protocol::task::BackgroundKind;
    use s1_provider::testing::{live, shutdown};
    let provider = CodexProvider::new();
    let dir = tempfile::tempdir().unwrap();
    let listener = live::background_job(dir.path());
    let mut handle = live::start(&provider, dir.path(), "codex", "gpt-6-luna", Some("low")).await;
    let events = live::turn(&mut handle, "Run exec_command with cmd='python3 job.py' and yield_time_ms=10. Leave the session running. Do not poll it. Immediately end your turn.").await;
    assert!(live::roster(&events).iter().any(|task| {
        task.kind == BackgroundKind::Command
            && task
                .command
                .as_deref()
                .is_some_and(|cmd| cmd.contains("python3 job.py"))
    }));
    let output_key = live::roster(&events)
        .iter()
        .find(|task| task.kind == BackgroundKind::Command)
        .map(|task| task.tool_key.as_deref().expect("linked command"));
    live::interrupt_job(&mut handle, &listener, output_key).await;
    shutdown(handle).await;
    provider.shutdown().await;
}

#[tokio::test]
#[ignore = "uses a real Codex app-server turn"]
async fn live_default_mode_asks_with_request_user_input() {
    let provider = CodexProvider::new();
    let dir = tempfile::tempdir().unwrap();
    let mut handle = provider
        .start(live_config("thr_live_question", dir.path()))
        .await
        .expect("start codex session");
    assert!(matches!(
        next_within(&mut handle, READY_WAIT).await,
        DriverEvent::Ready { .. }
    ));
    handle.send(DriverCommand::prompt(
        "Use the request_user_input tool to ask me one question: which color, with the options Red and Blue. Then reply with only the color I chose. Do not run any commands.",
    ));
    let mut asked = false;
    let mut text = String::new();
    loop {
        let event = next_within(&mut handle, TURN_WAIT).await;
        eprintln!("{event:?}");
        match event {
            DriverEvent::Question {
                request_key,
                questions,
                ..
            } => {
                asked = true;
                handle.send(DriverCommand::AnswerQuestion {
                    request_key,
                    answers: [(questions[0].id.clone(), vec!["Blue".to_owned()])].into(),
                });
            }
            DriverEvent::Approval(request) => {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key,
                    decision: Decision::Deny,
                });
            }
            DriverEvent::Text { delta, .. } => text.push_str(&delta),
            DriverEvent::TurnEnded { .. } => break,
            DriverEvent::Exited { detail } => panic!("exited: {detail}"),
            _ => {}
        }
    }
    assert!(asked, "Default mode never asked: {text}");
    assert!(text.contains("Blue"), "{text}");
    handle.send(DriverCommand::Shutdown);
    provider.shutdown().await;
}
