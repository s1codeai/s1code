use std::time::Duration;

use s1_acp::AcpProvider;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::task::BackgroundKind;
use s1_provider::testing::{live, shutdown};
use s1_provider::{DriverCommand, DriverEvent, Provider, SessionConfig};

async fn check_background(provider: AcpProvider, cli: &str, model: &str, effort: Option<&str>) {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = live::start(&provider, dir.path(), cli, model, effort).await;
    let events = live::turn(&mut handle, "Run exactly 'sleep 15' with the shell tool. Use its native background/yield option if available, no '&'. End your turn as soon as the tool allows. Do not poll.").await;
    let (key, status) = events
        .iter()
        .rev()
        .find_map(|event| {
            let DriverEvent::Tool {
                key, status, body, ..
            } = event
            else {
                return None;
            };
            let shell = match body {
                ItemBody::ExecCommand { command, .. } => command == "sleep 15",
                ItemBody::Generic {
                    action: ActionCode::Execute,
                    tool,
                    ..
                } => tool == "sleep 15",
                ItemBody::Generic { tool, .. } => tool == "bash",
                _ => false,
            };
            shell.then_some((key, status))
        })
        .expect("provider ran the requested shell tool");
    let tasks = live::roster(&events);
    match status {
        ItemStatus::Completed => {
            assert!(
                tasks.is_empty(),
                "completed shell is still listed: {tasks:?}"
            );
            eprintln!("{cli}: ACP closed the shell call before TurnEnded");
        }
        ItemStatus::Pending | ItemStatus::Running => {
            assert!(
                tasks.iter().any(|task| task.task_id == *key
                    && task.kind == BackgroundKind::Command
                    && task.auto_awaited),
                "missing active shell: {tasks:?}"
            );
            live::interrupt(&mut handle).await;
        }
        ItemStatus::Cancelled | ItemStatus::Failed => {
            panic!("shell call {key} ended with {status:?}")
        }
    }
    shutdown(handle).await;
}

#[tokio::test]
#[ignore = "uses a real agy ACP turn"]
async fn live_background_agy() {
    check_background(AcpProvider::agy(), "agy", "gemini-4-hydrogen-low", None).await;
}

#[tokio::test]
#[ignore = "uses a real dsh ACP turn"]
async fn live_background_dsh() {
    check_background(
        AcpProvider::dsh(),
        "dsh",
        r#"["deepseek-official","deepseek-v4-flash"]"#,
        Some("off"),
    )
    .await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "uses real dsh job tools through both the dsh and generic ACP profiles"]
async fn live_dsh_job_outlives_its_completed_bash_call() {
    use s1_acp::{AcpProfile, probe::write_dsh_temp_patch};

    let mut generic = AcpProfile::generic();
    generic.subcommand = AcpProfile::dsh().subcommand;
    for mut profile in [AcpProfile::dsh(), generic] {
        let home = tempfile::tempdir().unwrap();
        let patch = write_dsh_temp_patch(home.path()).unwrap();
        profile
            .subcommand
            .extend(["--patch".into(), patch.display().to_string()]);
        let dir = tempfile::tempdir().unwrap();
        let listener = live::background_job(dir.path());
        let mut handle = live::start(
            &AcpProvider::new(profile),
            dir.path(),
            "dsh",
            r#"["deepseek-official","deepseek-v4-flash"]"#,
            Some("off"),
        )
        .await;
        let started = live::turn(
            &mut handle,
            "Call bash once with command 'python3 job.py' and run_in_background=true. \
             No '&' or other tools. End your turn immediately.",
        )
        .await;
        assert_completed_tool(&started, "bash");
        handle.send(s1_provider::DriverCommand::Interrupt);
        let listed = live::turn(&mut handle, "Call only job_list once, then end your turn.").await;
        assert_completed_tool(&listed, "job_list");
        let job = live::running_job(&mut handle, &listener).await;
        let stopped = live::turn(
            &mut handle,
            "Use only job_kill to stop the job you just listed, then end your turn.",
        )
        .await;
        assert_completed_tool(&stopped, "job_kill");
        job.ended().await;
        shutdown(handle).await;
    }
}

#[cfg(unix)]
fn assert_completed_tool(events: &[DriverEvent], name: &str) {
    let completed = events.iter().any(|event| {
        matches!(
            event,
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body: ItemBody::Generic { tool, .. },
                ..
            } if tool == name
        )
    });
    assert!(completed, "expected completed {name}: {events:?}");
    assert!(live::roster(events).is_empty(), "{events:?}");
}

#[tokio::test]
#[ignore = "reads the finished Grok cloud agent named by S1_GROK_CLOUD_AGENT without starting one"]
async fn live_grok_cloud_agent_reads_back() {
    use s1_provider::testing::turn_ended;
    let agent = std::env::var("S1_GROK_CLOUD_AGENT").unwrap();
    let mut config = SessionConfig::new("live", std::env::current_dir().unwrap(), "grok");
    config.env = std::env::vars().collect();
    config.resume = Some(serde_json::json!({"agent": agent, "texts": 0}).to_string());
    config.cloud = true;
    let mut handle = AcpProvider::grok().start(config).await.unwrap();
    handle.send(DriverCommand::Prompt(s1_provider::Prompt {
        wake: true,
        ..Default::default()
    }));
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let ended = loop {
        let event = s1_provider::testing::next_within(&mut handle, Duration::from_secs(60)).await;
        let kind = match &event {
            DriverEvent::Tool { status, body, .. } if status.is_terminal() => {
                let shown = serde_json::to_value(body).unwrap();
                format!("{} {:?}", shown["kind"], status)
            }
            DriverEvent::Text { .. } => "text".into(),
            DriverEvent::CloudFile { path, bytes } => format!("{path} {}", bytes.len()),
            _ => "other".into(),
        };
        *counts.entry(kind).or_default() += 1;
        if turn_ended(&event) {
            break event;
        }
    };
    eprintln!("{counts:#?}\n{ended:?}");
    assert!(counts["text"] > 0);
}

#[tokio::test]
#[ignore = "asks the finished Grok cloud agent named by S1_GROK_CLOUD_AGENT for a screenshot"]
async fn live_grok_cloud_agent_returns_a_screenshot() {
    use s1_provider::attachment::image_mime_from_bytes;
    use s1_provider::testing::{turn_ended, until_within, user_prompt};
    let agent = std::env::var("S1_GROK_CLOUD_AGENT").unwrap();
    let mut config = SessionConfig::new("live", std::env::current_dir().unwrap(), "grok");
    config.env = std::env::vars().collect();
    config.model = Some("grok-4.7".into());
    config.resume = Some(serde_json::json!({"agent": agent, "texts": 0}).to_string());
    config.cloud = true;
    let mut handle = AcpProvider::grok().start(config).await.unwrap();
    handle.send(DriverCommand::Prompt(user_prompt(
        "Take one screenshot of the current desktop to /opt/cursor/artifacts/screen_now.png and look at it with your read tool. Change nothing else. Then reply DONE.",
    )));
    let events = until_within(&mut handle, Duration::from_secs(120), turn_ended).await;
    let screen = events.iter().find_map(|event| match event {
        DriverEvent::CloudFile { path, bytes } if path.ends_with("screen_now.png") => Some(bytes),
        _ => None,
    });
    assert!(image_mime_from_bytes(screen.unwrap()).is_some());
}

#[tokio::test]
#[ignore = "starts a Grok cloud agent from the trusted, pushed checkout named by S1_GROK_CLOUD_REPO"]
async fn live_grok_cloud_agent_takes_messages_and_stops() {
    use s1_provider::testing::{turn_ended, until_within, user_prompt};
    let wait = Duration::from_secs(180);
    let working = |event: &DriverEvent| {
        assert!(!turn_ended(event), "the turn ended early: {event:?}");
    };
    let mut config =
        SessionConfig::new("live", std::env::var("S1_GROK_CLOUD_REPO").unwrap(), "grok");
    config.model = Some("grok-4.7".into());
    config.env = std::env::vars().collect();
    config.cloud = true;
    let mut handle = AcpProvider::grok().start(config.clone()).await.unwrap();
    handle.send(DriverCommand::Prompt(user_prompt("This checks the connection only. Change no files, make no commits and start no agents. Run `sleep 20; date` six times, one command per step. Answer any message that arrives in between at once, then go on.")));
    until_within(&mut handle, wait, |event| {
        working(event);
        matches!(
            event,
            DriverEvent::Tool {
                status: ItemStatus::Running,
                ..
            }
        )
    })
    .await;
    handle.send(DriverCommand::Prompt(user_prompt(
        "Drop the six runs. Run `sleep 90; date` once in the foreground instead.",
    )));
    until_within(&mut handle, wait, |event| {
        working(event);
        matches!(event, DriverEvent::Tool {
            status: ItemStatus::Running, body: ItemBody::ExecCommand { command, .. }, ..
        } if command.contains("sleep 90"))
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let stopped = until_within(&mut handle, wait, turn_ended).await;
    assert!(
        matches!(
            stopped.last(),
            Some(DriverEvent::TurnEnded {
                stop: s1_protocol::event::StopReason::Cancelled,
                ..
            })
        ),
        "{stopped:?}"
    );
    handle.send(DriverCommand::Prompt(user_prompt(
        "Reply with the single word OTTER and nothing else.",
    )));
    let answered = until_within(&mut handle, wait, turn_ended).await;
    let said: String = answered
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text { key, delta, .. } if key == "agent_message_chunk" => {
                Some(delta.as_str())
            }
            _ => None,
        })
        .collect();
    assert!(said.contains("OTTER"), "{answered:?}");
    assert!(
        !answered
            .iter()
            .any(|event| matches!(event, DriverEvent::Tool {
                body: ItemBody::ExecCommand { command, .. }, ..
            } if command.contains("sleep"))),
        "the follow-up repeated earlier steps: {answered:?}"
    );
    shutdown(handle).await;
}
