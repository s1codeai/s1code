#![cfg(unix)]

use s1_opencode::OpencodeProvider;
use s1_protocol::task::BackgroundKind;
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
#[ignore = "uses a real OpenCode 2.x turn"]
async fn live_background_shell() {
    check_background("Use shell to run 'python3 job.py' as a native background shell (no '&', yield immediately). End your turn without polling.", BackgroundKind::Command).await;
}

#[tokio::test]
#[ignore = "uses real OpenCode 2.x parent and child turns"]
async fn live_background_child() {
    check_background("Use subagent with background=true, prompt: Run exactly 'python3 job.py' in the current directory in the foreground, wait for exit, then reply pong. Parent: immediately end your turn.", BackgroundKind::Subagent).await;
}
