#![cfg(unix)]

use s1_opencode::OpencodeProvider;
use s1_protocol::item::ItemStatus;
use s1_protocol::task::BackgroundKind;
use s1_provider::DriverEvent;
use s1_provider::testing::{live, shutdown};

async fn check_background(prompt: &str, kind: BackgroundKind) {
    let dir = tempfile::tempdir().unwrap();
    let listener = live::background_job(dir.path());
    let provider = OpencodeProvider::new();
    let mut handle = live::start(
        &provider,
        dir.path(),
        "opencode",
        "opencode/deepseek-v4.1-flash-free",
        None,
    )
    .await;
    let events = live::turn(&mut handle, prompt).await;
    let tasks = live::roster(&events);
    assert!(
        tasks.iter().any(|task| task.kind == kind),
        "unexpected roster: {tasks:?}"
    );
    let output_key = tasks
        .iter()
        .find(|task| task.kind == BackgroundKind::Command)
        .map(|task| task.tool_key.as_deref().expect("linked command"));
    live::interrupt_job(&mut handle, &listener, output_key).await;
    shutdown(handle).await;
    provider.shutdown().await;
}

#[tokio::test]
#[ignore = "uses real OpenCode 2.x turns"]
async fn live_context_speed_and_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let provider = OpencodeProvider::new();
    let mut handle = live::start(
        &provider,
        dir.path(),
        "opencode",
        "opencode/deepseek-v4.1-flash-free",
        None,
    )
    .await;
    let events = live::turn(
        &mut handle,
        "Write two sentences about the sea. Use no tools.",
    )
    .await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, DriverEvent::Generated(_))),
        "{events:?}"
    );
    assert!(
        events.iter().any(
            |event| matches!(event, DriverEvent::Context(report) if report.used > 0 && report.window > 0)
        ),
        "{events:?}"
    );
    let events = live::turn(&mut handle, "/compact").await;
    let rows: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Tool { body, status, .. } if body.is_compaction() => Some(*status),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [ItemStatus::Running, ItemStatus::Completed]);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, DriverEvent::Context(_))),
        "{events:?}"
    );
    shutdown(handle).await;
    provider.shutdown().await;
}

#[tokio::test]
#[ignore = "uses a real OpenCode 2.x turn"]
async fn live_background_shell() {
    check_background("Use shell to run 'python3 job.py' as a native background shell (no '&', yield immediately). End your turn without polling.", BackgroundKind::Command).await;
}

#[tokio::test]
#[ignore = "uses real OpenCode 2.x parent and child turns"]
async fn live_background_child() {
    check_background("Use subagent with background=true, prompt: Run exactly 'python3 job.py' in the current directory in the foreground, wait for exit, then reply pong. Parent: immediately end your turn.", BackgroundKind::Subagent).await;
}
