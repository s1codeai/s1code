use s1_acp::AcpProvider;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::task::BackgroundKind;
use s1_provider::DriverEvent;
use s1_provider::testing::{live, shutdown};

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
