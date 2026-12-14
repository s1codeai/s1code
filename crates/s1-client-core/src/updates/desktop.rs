use std::future::Future;

use futures::{FutureExt, Stream, StreamExt, pin_mut, select_biased};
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

pub enum DesktopUpdateWait<'a> {
    Phase(DesktopUpdatePhase),
    Version(&'a str),
}

pub async fn wait_for_desktop_update(
    changes: impl Stream<Item = (Handshake, Option<DesktopUpdateState>)>,
    timeout: impl Future<Output = ()>,
    previous: u64,
    id: &DesktopUpdateId,
    until: DesktopUpdateWait<'_>,
) -> Result<(), Problem> {
    pin_mut!(changes);
    let timeout = timeout.fuse();
    pin_mut!(timeout);
    loop {
        let (connection, state) = select_biased! {
            next = changes.next().fuse() => next.ok_or(Problem::Desktop(DesktopUpdateFailure::Interrupted))?,
            () = timeout => return Err(Problem::Desktop(DesktopUpdateFailure::Timeout)),
        };
        if !connection.online {
            continue;
        }
        let reconnected = connection.epoch != previous;
        if reconnected
            && let DesktopUpdateWait::Version(version) = until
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
            if matches!(until, DesktopUpdateWait::Phase(phase) if state.phase == phase) {
                return Ok(());
            }
        } else if reconnected {
            return Err(match until {
                DesktopUpdateWait::Version(_) => Problem::WrongVersion,
                DesktopUpdateWait::Phase(_) => Problem::Desktop(DesktopUpdateFailure::Interrupted),
            });
        }
    }
}
