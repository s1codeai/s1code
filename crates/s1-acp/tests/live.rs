use std::time::Duration;

use s1_acp::AcpProvider;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::task::BackgroundKind;
use s1_provider::testing::{live, shutdown};
use s1_provider::{DriverCommand, DriverEvent, SessionConfig};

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
    config.resume = Some(format!("{agent}@0"));
    config.cloud = true;
    let mut handle = s1_acp::grok_cloud::start(config, Duration::from_secs(1));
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
