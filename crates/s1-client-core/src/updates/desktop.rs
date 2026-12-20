use std::future::Future;

use futures::{FutureExt, Stream, StreamExt, future::Fuse, pin_mut, select_biased};
use s1_protocol::update::{
    DesktopUpdateFailure, DesktopUpdateId, DesktopUpdatePhase, DesktopUpdateState,
};

use super::{Handshake, Problem, Progress};

pub fn observed_desktop_progress(update: &DesktopUpdateState) -> Progress {
    match update.phase {
        DesktopUpdatePhase::Checking | DesktopUpdatePhase::Downloading => Progress::Downloading,
        DesktopUpdatePhase::Ready => Progress::Waiting,
        DesktopUpdatePhase::Installing | DesktopUpdatePhase::Relaunching => Progress::Restarting,
        DesktopUpdatePhase::Failed => Progress::Failed,
    }
}

type Observation = (Handshake, Option<DesktopUpdateState>);

pub async fn wait_for_desktop_phase(
    changes: impl Stream<Item = Observation>,
    timeout: impl Future<Output = ()>,
    previous: u64,
    id: &DesktopUpdateId,
    phase: DesktopUpdatePhase,
) -> Result<(), Problem> {
    let settle = std::future::pending::<()>;
    wait(changes, timeout, settle, previous, id, Goal::Phase(phase)).await
}

pub async fn wait_for_desktop_version<Settled: Future<Output = ()>>(
    changes: impl Stream<Item = Observation>,
    timeout: impl Future<Output = ()>,
    settle: impl FnOnce() -> Settled,
    previous: u64,
    id: &DesktopUpdateId,
    version: &str,
) -> Result<(), Problem> {
    let goal = Goal::Version(version);
    wait(changes, timeout, settle, previous, id, goal).await
}

#[derive(Clone, Copy)]
enum Goal<'a> {
    Phase(DesktopUpdatePhase),
    Version(&'a str),
}

async fn wait<Settled: Future<Output = ()>>(
    changes: impl Stream<Item = Observation>,
    timeout: impl Future<Output = ()>,
    settle: impl FnOnce() -> Settled,
    previous: u64,
    id: &DesktopUpdateId,
    goal: Goal<'_>,
) -> Result<(), Problem> {
    pin_mut!(changes);
    let timeout = timeout.fuse();
    let stale = Fuse::terminated();
    pin_mut!(timeout, stale);
    let mut settle = Some(settle);
    loop {
        let (connection, state) = select_biased! {
            next = changes.next().fuse() => next.ok_or(Problem::Desktop(DesktopUpdateFailure::Interrupted))?,
            () = timeout => return Err(Problem::Desktop(DesktopUpdateFailure::Timeout)),
            () = stale => return Err(Problem::WrongVersion),
        };
        if !connection.online {
            continue;
        }
        let reconnected = connection.epoch != previous;
        if reconnected
            && let Goal::Version(version) = goal
            && connection
                .hello
                .as_ref()
                .is_some_and(|hello| hello.daemon_version == version)
        {
            return Ok(());
        }
        if let Some(state) = state.filter(|state| state.update_id == id.update_id) {
            if let Some(failure) = state.failure {
                return Err(Problem::Desktop(failure));
            }
            if matches!(goal, Goal::Phase(phase) if phase == state.phase) {
                return Ok(());
            }
        } else if reconnected {
            match goal {
                Goal::Phase(_) => {
                    return Err(Problem::Desktop(DesktopUpdateFailure::Interrupted));
                }
                Goal::Version(_) => {
                    if let Some(settle) = settle.take() {
                        stale.set(settle().fuse());
                    }
                }
            }
        }
    }
}
