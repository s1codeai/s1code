use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use s1_protocol::model::ThreadSummary;
use tokio::time::Instant;

use crate::engine::Engine;
use crate::remote::AuthError;
use crate::rpc::server;
use crate::store::StoreResult;

const CHECK_EVERY: Duration = Duration::from_secs(3);
const MISSES: u32 = 2;
const FIRST_CLIENT_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Uninstalled,
    Quit,
}

pub fn follow(engine: &Arc<Engine>, app: PathBuf) {
    let engine = Arc::downgrade(engine);
    let still_needed = |engine: &Engine| {
        needed(engine).unwrap_or_else(|error| {
            tracing::error!(%error, "could not tell whether the daemon is still needed");
            true
        })
    };
    tokio::spawn(async move {
        let (engine, ended) = loop {
            let ended = watch(&app, || {
                engine.upgrade().is_none_or(|engine| still_needed(&engine))
            })
            .await;
            let Some(engine) = engine.upgrade() else {
                return;
            };
            if ended == Ended::Quit {
                engine.rebuild_database().await;
                if still_needed(&engine) {
                    continue;
                }
            }
            break (engine, ended);
        };
        match engine.request_stop() {
            Ok(()) => tracing::info!(app = %app.display(), ?ended, "the app is gone, stopping"),
            Err(error) => tracing::error!(%error, "could not stop after the app was gone"),
        }
    });
}

async fn watch(app: &Path, needed: impl Fn() -> bool) -> Ended {
    let mut missing = 0;
    let mut unneeded = 0;
    loop {
        let installed = tokio::fs::try_exists(app).await.unwrap_or_else(|error| {
            tracing::warn!(app = %app.display(), %error, "could not check the app");
            true
        });
        missing = if installed { 0 } else { missing + 1 };
        unneeded = if needed() { 0 } else { unneeded + 1 };
        if missing == MISSES {
            return Ended::Uninstalled;
        }
        if unneeded == MISSES {
            return Ended::Quit;
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

fn needed(engine: &Engine) -> Result<bool, AuthError> {
    Ok(engine.local_clients.expected()
        || server::operations_in_flight()
        || match engine.remote.get() {
            Some(origin) => origin.accepts_devices(engine)?,
            None => false,
        }
        || engine.has_work()?)
}

impl Engine {
    pub(crate) fn has_work(&self) -> StoreResult<bool> {
        Ok(self.setup.busy()
            || self.agent_updates.busy()
            || self.project_clones.busy()
            || self.terminals().occupied()
            || self.store().has_queued()?
            || !self.store().open_remote_tasks()?.is_empty()
            || !self.store().unsettled_handoffs()?.is_empty()
            || !self.store().enabled_routines()?.is_empty()
            || self.store().threads()?.iter().any(working))
    }
}

fn working(thread: &ThreadSummary) -> bool {
    !thread.archived
        && (thread.status.is_busy()
            || thread.pending_request.is_some()
            || crate::store::setup_in_progress(thread)
            || !thread.pending_background(false).is_empty()
            || thread.pull_requests.iter().any(|link| {
                link.merge_wait
                    .as_ref()
                    .is_some_and(|w| w.stopped.is_none())
            }))
}

pub(crate) struct LocalClients {
    open: Arc<()>,
    seen: AtomicBool,
    started: Instant,
}

impl Default for LocalClients {
    fn default() -> Self {
        Self {
            open: Arc::default(),
            seen: AtomicBool::new(false),
            started: Instant::now(),
        }
    }
}

impl LocalClients {
    pub(crate) fn attach(&self) -> Arc<()> {
        self.seen.store(true, Ordering::Relaxed);
        self.open.clone()
    }

    pub(crate) fn expected(&self) -> bool {
        Arc::strong_count(&self.open) > 1
            || (!self.seen.load(Ordering::Relaxed) && self.started.elapsed() < FIRST_CLIENT_WAIT)
    }
}

#[cfg(test)]
mod tests;
