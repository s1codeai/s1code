use std::sync::Arc;

use s1_protocol::event::EnvEvent;
use tokio::process::{Child, Command};
use tokio::sync::broadcast::error::RecvError;

use crate::engine::Engine;

const PROGRAM: &str = "caffeinate";

fn wanted(engine: &Engine) -> bool {
    engine.settings().maintenance.keep_awake
        && engine
            .store()
            .threads()
            .map(|threads| threads.iter().any(|t| t.status.is_busy()))
            .unwrap_or(false)
}

fn hold() -> Option<Child> {
    let mut command = Command::new(PROGRAM);
    command
        .arg("-i")
        .arg("-w")
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    match command.spawn() {
        Ok(child) => {
            tracing::info!("keeping the machine awake while agents work");
            Some(child)
        }
        Err(err) => {
            tracing::warn!("cannot start {PROGRAM}: {err}");
            None
        }
    }
}

fn relevant(event: &EnvEvent) -> bool {
    matches!(
        event,
        EnvEvent::ThreadUpserted { .. }
            | EnvEvent::ThreadRemoved { .. }
            | EnvEvent::ProjectRemoved { .. }
            | EnvEvent::SettingsChanged { .. }
    )
}

pub fn spawn(engine: Arc<Engine>) {
    let mut events = engine.hub().subscribe_env();
    tokio::spawn(async move {
        let mut child: Option<Child> = None;
        let mut failed = false;
        loop {
            let want = wanted(&engine);
            if want && child.is_none() && !failed {
                child = hold();
                failed = child.is_none();
            } else if !want && let Some(mut held) = child.take() {
                let _ = held.kill().await;
                tracing::info!("released keep-awake");
            }
            if !want {
                failed = false;
            }
            loop {
                match events.recv().await {
                    Ok(frame) if frame.env_event().is_some_and(|e| relevant(&e)) => break,
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => return,
                }
            }
        }
    });
}
