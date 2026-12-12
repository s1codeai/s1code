use std::path::Path;
use std::time::Duration;

use s1_protocol::event::StopReason;
use s1_protocol::permission::Decision;

use crate::shell_env::{fix_path, inherited};
use crate::{BackgroundTask, DriverCommand, DriverEvent, DriverHandle, Provider, SessionConfig};

pub async fn start(
    provider: &impl Provider,
    cwd: &Path,
    cli: &str,
    model: &str,
    effort: Option<&str>,
) -> DriverHandle {
    let mut config = SessionConfig::new("live-background", cwd, cli);
    config.env = fix_path(inherited());
    config.model = Some(std::env::var("S1_LIVE_MODEL").unwrap_or_else(|_| model.into()));
    config.effort = effort.map(str::to_owned);
    eprintln!("Starting {cli} with {:?}", config.model);
    let mut handle = tokio::time::timeout(Duration::from_secs(90), provider.start(config))
        .await
        .expect("CLI startup timed out")
        .expect("start live driver");
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Ready { .. })
    })
    .await;
    handle
}

async fn next(handle: &mut DriverHandle) -> DriverEvent {
    let event = handle
        .events
        .recv()
        .await
        .expect("driver closed event stream");
    eprintln!("{event:?}");
    let inner = match &event {
        DriverEvent::Subagent {
            update: crate::SubagentUpdate::Event(inner),
            ..
        } => inner.as_ref(),
        event => event,
    };
    if let DriverEvent::Approval(request) = inner {
        let tool = request.command.as_deref().or(request.title.as_deref());
        let allowed = matches!(
            tool,
            Some(
                "python3 job.py"
                    | "sleep 12"
                    | "sleep 15"
                    | "Agent"
                    | "Monitor"
                    | "ScheduleWakeup"
                    | "subagent"
            )
        );
        assert!(allowed, "unexpected approval: {request:?}");
        handle.send(DriverCommand::Answer {
            request_key: request.request_key.clone(),
            decision: Decision::AllowOnce,
        });
    }
    match &event {
        DriverEvent::Exited { detail } => panic!("driver exited: {detail}"),
        DriverEvent::TurnEnded { stop, failure, .. } => {
            assert_eq!(*stop, StopReason::EndTurn, "{failure:?}");
            assert!(failure.is_none(), "{failure:?}");
        }
        _ => {}
    }
    event
}

pub async fn until(
    handle: &mut DriverHandle,
    done: impl Fn(&DriverEvent) -> bool,
) -> Vec<DriverEvent> {
    tokio::time::timeout(Duration::from_secs(120), async {
        let mut seen = Vec::new();
        loop {
            let event = next(handle).await;
            let finished = done(&event);
            seen.push(event);
            if finished {
                return seen;
            }
        }
    })
    .await
    .expect("timed out waiting for live driver events")
}

pub async fn turn(handle: &mut DriverHandle, prompt: &str) -> Vec<DriverEvent> {
    handle.send(DriverCommand::prompt(prompt));
    until(handle, super::turn_ended).await
}

pub fn roster(events: &[DriverEvent]) -> &[BackgroundTask] {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            DriverEvent::BackgroundTasks(tasks) => Some(tasks.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

pub async fn interrupt(handle: &mut DriverHandle) {
    handle.send(DriverCommand::Interrupt);
    tokio::time::timeout(
        super::WAIT,
        until(
            handle,
            |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
        ),
    )
    .await
    .expect("idle interrupt did not clear the roster");
}

#[cfg(unix)]
pub fn background_job(dir: &Path) -> super::Lifelines {
    let socket = dir.join("job.sock");
    let listener = super::Lifelines::bind(&socket);
    std::fs::write(
        dir.join("job.py"),
        r#"import socket
from pathlib import Path
with socket.socket(socket.AF_UNIX) as stream:
    stream.connect(str(Path(__file__).with_name("job.sock")))
    if stream.recv(1):
        print("background job ready", flush=True)
        stream.sendall(b"1")
        stream.recv(1)
"#,
    )
    .expect("write background job");
    listener
}

#[cfg(unix)]
impl super::Lifeline {
    pub async fn signal_job(&mut self) {
        use tokio::io::AsyncWriteExt;
        self.0
            .write_all(b"?")
            .await
            .expect("probe background process");
        assert!(
            self.pulse().await,
            "background process exited before the probe"
        );
    }
}

#[cfg(unix)]
pub async fn running_job(
    handle: &mut DriverHandle,
    listener: &super::Lifelines,
) -> super::Lifeline {
    let connection = listener.next();
    tokio::pin!(connection);
    let mut job = loop {
        tokio::select! {
            job = &mut connection => break job,
            _ = next(handle) => {}
        }
    };
    job.signal_job().await;
    job
}

#[cfg(unix)]
pub async fn interrupt_job(
    handle: &mut DriverHandle,
    listener: &super::Lifelines,
    output_key: Option<&str>,
) {
    let job = running_job(handle, listener).await;
    let seen = if let Some(expected) = output_key {
        let printed = |event: &DriverEvent| {
            matches!(event, DriverEvent::Tool {
                key, status: s1_protocol::item::ItemStatus::Running,
                body: s1_protocol::item::ItemBody::ExecCommand { output, .. }, ..
            } if key == expected && output.head.contains("background job ready"))
        };
        tokio::time::timeout(super::WAIT, until(handle, printed))
            .await
            .is_ok()
    } else {
        true
    };
    interrupt(handle).await;
    job.ended().await;
    assert!(
        seen,
        "no output on the running command after the turn ended"
    );
    eprintln!("Background process answered before idle interrupt and closed its socket afterward");
}
