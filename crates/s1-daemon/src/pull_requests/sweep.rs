use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use s1_protocol::pull_request::ThreadPullRequestKey;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::engine::Engine;
use crate::forge::Error;
use crate::store::StoreResult;

const FAILURE_LIMIT: u8 = 8;

pub(super) trait Sweep: Default + Send + 'static {
    const EVERY: Duration;
    const SUBJECT: &'static str;

    fn poll(&mut self, engine: &Arc<Engine>) -> impl Future<Output = StoreResult<bool>> + Send;
}

#[derive(Default)]
pub(super) struct Poller {
    notify: Arc<Notify>,
    started: AtomicBool,
}

impl Poller {
    pub(super) fn refresh(&self) {
        self.notify.notify_one();
    }

    pub(super) fn spawn<S: Sweep>(&self, engine: &Arc<Engine>) {
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        tokio::spawn(run::<S>(
            Arc::downgrade(engine),
            self.notify.clone(),
            engine.closing(),
        ));
    }
}

async fn run<S: Sweep>(
    engine: Weak<Engine>,
    notify: Arc<Notify>,
    mut closing: tokio::sync::watch::Receiver<bool>,
) {
    let mut sweep = S::default();
    let mut next = Some(Instant::now());
    loop {
        tokio::select! {
            _ = closing.changed() => break,
            _ = next_sweep(next) => {},
            _ = notify.notified() => {},
        }
        let Some(engine) = engine.upgrade() else {
            break;
        };
        next = tokio::select! {
            _ = closing.changed() => break,
            result = sweep.poll(&engine) => match result {
                Ok(active) => active.then(|| Instant::now() + S::EVERY),
                Err(error) => {
                    tracing::warn!(%error, subject = S::SUBJECT, "could not sweep pull requests");
                    Some(Instant::now() + S::EVERY)
                }
            },
        };
    }
}

async fn next_sweep(when: Option<Instant>) {
    match when {
        Some(when) => tokio::time::sleep_until(when).await,
        None => std::future::pending().await,
    }
}

struct Cooldown {
    retries: u8,
    retry_at: Instant,
}

pub(super) struct Cooldowns {
    every: Duration,
    entries: HashMap<ThreadPullRequestKey, Cooldown>,
}

pub(super) enum Failed {
    Retry(u8),
    GiveUp(u8),
}

impl Cooldowns {
    pub(super) fn new(every: Duration) -> Self {
        Self {
            every,
            entries: HashMap::new(),
        }
    }

    pub(super) fn retain(&mut self, active: impl Fn(&ThreadPullRequestKey) -> bool) {
        self.entries.retain(|key, _| active(key));
    }

    pub(super) fn cooling(&self, key: &ThreadPullRequestKey) -> bool {
        self.entries
            .get(key)
            .is_some_and(|state| state.retry_at > Instant::now())
    }

    pub(super) fn clear(&mut self, key: &ThreadPullRequestKey) {
        self.entries.remove(key);
    }

    pub(super) fn failed(
        &mut self,
        engine: &Engine,
        key: ThreadPullRequestKey,
        error: Error,
    ) -> Failed {
        let previous = self.entries.get(&key).map_or(0, |state| state.retries);
        let (retries, delay) = match error {
            Error::RateLimited { retry_at } => (
                previous,
                Duration::from_millis(
                    retry_at.saturating_sub(engine.clock().now_ms()).max(0) as u64
                )
                .clamp(self.every, Duration::from_secs(24 * 60 * 60)),
            ),
            Error::Authentication
            | Error::CliMissing
            | Error::CliUnauthenticated
            | Error::Invalid
            | Error::IssueStatusesUnavailable
            | Error::Forbidden
            | Error::NotFound
            | Error::Unreachable => (
                previous.saturating_add(1),
                self.every.saturating_mul(1 << previous.min(4)),
            ),
        };
        if retries >= FAILURE_LIMIT {
            self.entries.remove(&key);
            return Failed::GiveUp(retries);
        }
        self.entries.insert(
            key,
            Cooldown {
                retries,
                retry_at: Instant::now() + delay,
            },
        );
        Failed::Retry(retries)
    }
}

pub(super) fn folded(key: &ThreadPullRequestKey) -> ThreadPullRequestKey {
    ThreadPullRequestKey {
        host: key.host.to_ascii_lowercase(),
        repository: key.repository.to_ascii_lowercase(),
        number: key.number,
    }
}
