#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use s1_acp::grok_cloud;
use s1_protocol::event::StopReason;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, SystemCode};
use s1_provider::testing::{install_script, next, turn_ended, until, user_prompt};
use s1_provider::{DriverCommand, DriverEvent, DriverHandle, Prompt, SessionConfig};

const TRANSCRIPT: &str = include_str!("fixtures/grok-cloud.jsonl");
const URL: &str = "https://cursor.com/agents/bc-1";
const CLI: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$CLOUD/calls"
case "$2" in
  send)
    [ -f "$CLOUD/refusal" ] && { cat "$CLOUD/refusal" >&2; exit 1; }
    printf 'Checking git status\nCreating cloud agent\nVerifying cloud agent\n'
    printf '{"bcId":"bc-1","url":"https://cursor.com/agents/bc-1","branch":"main","status":"RUNNING"}\n' ;;
  get)
    step=$(($(cat "$CLOUD/step" 2>/dev/null || echo 0) + 1))
    [ -f "$CLOUD/state-$step" ] && echo "$step" > "$CLOUD/step"
    cat "$CLOUD/state-$(cat "$CLOUD/step")" ;;
  transcript)
    head -n "$(cat "$CLOUD/rows-$(cat "$CLOUD/step")")" "$CLOUD/transcript" ;;
esac
"#;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new(steps: &[(&str, usize)]) -> Self {
        let bench = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        install_script(bench.path(), "grok", CLI);
        bench.write("transcript", TRANSCRIPT);
        for (index, (status, rows)) in steps.iter().enumerate() {
            let step = index + 1;
            bench.write(
                &format!("state-{step}"),
                &format!(
                    r#"{{"bcId":"bc-1","status":"{status}","updatedAtMs":{step},"isKilled":false}}"#
                ),
            );
            bench.write(&format!("rows-{step}"), &rows.to_string());
        }
        bench
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path().join(name), text).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.path().join("calls"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn start(&self, resume: Option<&str>) -> DriverHandle {
        let mut config = SessionConfig::new(
            "thread",
            self.path(),
            self.path().join("grok").display().to_string(),
        );
        config.env = [
            ("PATH".to_owned(), std::env::var("PATH").unwrap()),
            ("CLOUD".to_owned(), self.path().display().to_string()),
        ]
        .into_iter()
        .collect();
        config.model = Some("grok-4.7".into());
        config.resume = resume.map(str::to_owned);
        config.cloud = true;
        grok_cloud::start(config, Duration::from_millis(1))
    }
}

fn reattach() -> DriverCommand {
    DriverCommand::Prompt(Prompt {
        wake: true,
        ..Prompt::default()
    })
}

fn ended(events: &[DriverEvent]) -> (StopReason, Option<(SystemCode, String)>) {
    match events.last() {
        Some(DriverEvent::TurnEnded { stop, failure, .. }) => (*stop, failure.clone()),
        other => panic!("the turn did not end: {other:?}"),
    }
}

fn tools(events: &[DriverEvent]) -> Vec<(&str, ItemStatus, &ItemBody)> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Tool {
                key, status, body, ..
            } => Some((key.as_str(), *status, body)),
            _ => None,
        })
        .collect()
}

fn texts(events: &[DriverEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn sessions(events: &[DriverEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Ready { native_id } => Some(native_id.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_cloud_agent_reports_its_steps_and_result_while_it_runs() {
    let bench = Bench::new(&[
        ("CREATING", 0),
        ("RUNNING", 5),
        ("RUNNING", 9),
        ("FINISHED", 11),
    ]);
    let mut handle = bench.start(None);
    handle.send(DriverCommand::Prompt(user_prompt(
        "Check the build on macOS.",
    )));
    let events = until(&mut handle, turn_ended).await;

    assert_eq!(events[0], DriverEvent::CloudAgent { url: URL.into() });
    assert_eq!(sessions(&events), ["bc-1@0", "bc-1@5", "bc-1@9", "bc-1@11"]);
    assert_eq!(
        texts(&events),
        [
            "I'll read the docs first.",
            "The build cannot run: cargo is missing on macOS 26.6.2.",
        ]
    );
    let settled: Vec<_> = tools(&events)
        .into_iter()
        .filter(|(_, status, _)| status.is_terminal())
        .collect();
    let seen: Vec<_> = settled
        .iter()
        .map(|(key, status, _)| (*key, *status))
        .collect();
    assert_eq!(
        seen,
        [
            ("row-4-0", ItemStatus::Completed),
            ("row-2-0", ItemStatus::Completed),
            ("row-3-0", ItemStatus::Completed),
            ("row-6-0", ItemStatus::Completed),
            ("row-8-0", ItemStatus::Failed),
        ]
    );
    assert!(matches!(
        settled[1].2,
        ItemBody::Generic { action: ActionCode::Read, target: Some(path), .. }
            if path.ends_with("README.md")
    ));
    assert!(matches!(
        settled[4].2,
        ItemBody::ExecCommand { command, exit_code: Some(127), output, .. }
            if command == "cargo build" && output.head.contains("command not found")
    ));
    assert_eq!(ended(&events), (StopReason::EndTurn, None));
    assert_eq!(
        bench.calls()[0],
        "cloud send --format json --message=Check the build on macOS. --model grok-4.7"
    );
}

#[tokio::test]
async fn a_restarted_daemon_continues_after_the_rows_it_already_showed() {
    let bench = Bench::new(&[("FINISHED", 11)]);
    let mut handle = bench.start(Some("bc-1@7"));
    handle.send(reattach());
    let events = until(&mut handle, turn_ended).await;

    let keys: Vec<_> = tools(&events).iter().map(|(key, ..)| *key).collect();
    assert_eq!(keys, ["row-6-0", "row-8-0", "row-8-0"]);
    assert_eq!(texts(&events).len(), 1);
    assert_eq!(ended(&events).0, StopReason::EndTurn);
    assert!(bench.calls().iter().all(|call| !call.contains("send")));
}

#[tokio::test]
async fn a_follow_up_starts_a_new_cloud_agent() {
    let bench = Bench::new(&[("FINISHED", 11)]);
    let mut handle = bench.start(Some("bc-0@4"));
    handle.send(DriverCommand::Prompt(user_prompt("- And on Windows?")));
    let events = until(&mut handle, turn_ended).await;

    assert_eq!(sessions(&events), ["bc-1@0", "bc-1@11"]);
    assert!(bench.calls()[0].contains("send --format json --message=- And on Windows?"));
}

#[tokio::test]
async fn stopping_ends_the_turn_while_the_cloud_agent_runs_on() {
    let bench = Bench::new(&[("RUNNING", 2)]);
    let mut handle = bench.start(None);
    handle.send(DriverCommand::Prompt(user_prompt(
        "Check the build on macOS.",
    )));
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::Ready { native_id } if native_id == "bc-1@2"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;

    assert_eq!(ended(&events), (StopReason::Cancelled, None));
}

#[tokio::test]
async fn a_refused_launch_says_why() {
    for (refusal, code, detail) in [
        (
            "Error: this folder isn't trusted. Trust the folder first (grok --trust), then try again.",
            SystemCode::AgentError,
            "this folder isn't trusted. Trust the folder first (grok --trust), then try again.",
        ),
        (
            "Error: Not logged in. Run `grok login`.",
            SystemCode::AgentAuthRequired,
            "Not logged in. Run `grok login`.",
        ),
    ] {
        let bench = Bench::new(&[]);
        bench.write("refusal", refusal);
        let mut handle = bench.start(None);
        handle.send(DriverCommand::Prompt(user_prompt(
            "Check the build on macOS.",
        )));
        let event = next(&mut handle).await;
        assert_eq!(
            ended(&[event]),
            (StopReason::Failed, Some((code, detail.to_owned())))
        );
    }
}

#[tokio::test]
async fn a_cloud_agent_that_fails_or_is_stopped_elsewhere_ends_the_turn() {
    let failing = Bench::new(&[("ERROR", 2)]);
    let mut handle = failing.start(None);
    handle.send(DriverCommand::Prompt(user_prompt(
        "Check the build on macOS.",
    )));
    let (stop, failure) = ended(&until(&mut handle, turn_ended).await);
    assert_eq!(stop, StopReason::Failed);
    assert_eq!(
        failure.unwrap().1,
        "The cloud agent ended with status ERROR"
    );

    let killed = Bench::new(&[("RUNNING", 2)]);
    killed.write(
        "state-1",
        r#"{"bcId":"bc-1","status":"FINISHED","updatedAtMs":1,"isKilled":true}"#,
    );
    let mut handle = killed.start(None);
    handle.send(DriverCommand::Prompt(user_prompt(
        "Check the build on macOS.",
    )));
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(ended(&events), (StopReason::Cancelled, None));
}
