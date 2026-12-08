use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::model::now_ms;
use s1_protocol::settings::GitFetchInterval;
use sha2::{Digest, Sha256};
use tokio::sync::{OwnedMutexGuard, watch};
use tokio::time::Instant;

use crate::runtime::Shared;
use crate::sync::LockExt;

use super::process::GitProcessError;
use super::thread_status::{self, CheckoutHead};
use super::{Git, LISTING_MAX_OUTPUT_BYTES};

const CACHE_CAPACITY: usize = 64;

pub(crate) struct Fetches {
    interval: watch::Sender<GitFetchInterval>,
    attempts: Mutex<HashMap<FetchKey, Attempt>>,
    revision: AtomicU64,
}

impl Fetches {
    pub(crate) fn new(interval: GitFetchInterval) -> Self {
        Self {
            interval: watch::channel(interval).0,
            attempts: Mutex::default(),
            revision: AtomicU64::new(u64::try_from(now_ms()).unwrap_or(0)),
        }
    }

    pub(crate) fn set_interval(&self, interval: GitFetchInterval) {
        self.interval.send_if_modified(|current| {
            if *current == interval {
                return false;
            }
            *current = interval;
            true
        });
    }

    fn store(&self, key: FetchKey, attempt: Attempt) {
        let mut attempts = self.attempts.locked();
        if attempts.len() >= CACHE_CAPACITY
            && !attempts.contains_key(&key)
            && let Some(oldest) = attempts
                .iter()
                .min_by_key(|(_, attempt)| attempt.finished)
                .map(|(key, _)| key.clone())
        {
            attempts.remove(&oldest);
        }
        attempts.insert(key, attempt);
    }

    pub(super) fn next_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::Relaxed)
    }

    fn revision_for(&self, common: &Path) -> Option<u64> {
        self.attempts
            .locked()
            .iter()
            .filter(|(key, _)| key.common == common)
            .filter_map(|(_, attempt)| attempt.revision)
            .max()
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct FetchKey {
    common: PathBuf,
    remote: String,
}

#[derive(Clone, Copy)]
struct Attempt {
    finished: Instant,
    failures: u32,
    digest: Option<[u8; 32]>,
    revision: Option<u64>,
}

impl Attempt {
    fn remaining(self, interval: Duration) -> Duration {
        retry_delay(interval, self.failures).saturating_sub(self.finished.elapsed())
    }
}

fn retry_delay(interval: Duration, failures: u32) -> Duration {
    if failures == 0 {
        return interval;
    }
    let backoff = Duration::from_secs((30 * (1_u64 << failures.saturating_sub(1).min(5))).min(900));
    interval.max(backoff)
}

pub(super) async fn run(shared: &Shared, root: &Path, git: &Git) {
    let mut settings = shared.fetches.interval.subscribe();
    loop {
        let interval = Duration::from_millis(settings.borrow_and_update().0);
        if interval.is_zero() {
            if settings.changed().await.is_err() {
                return;
            }
            continue;
        }
        let remaining = tokio::select! {
            delay = poll_checkout(shared, root, git, interval) => delay,
            change = settings.changed() => {
                if change.is_err() {
                    return;
                }
                continue;
            }
        };
        tokio::select! {
            () = tokio::time::sleep(remaining) => {}
            change = settings.changed() => {
                if change.is_err() {
                    return;
                }
            }
        }
    }
}

pub(super) async fn poll_checkout(
    shared: &Shared,
    root: &Path,
    git: &Git,
    interval: Duration,
) -> Duration {
    let checkout = shared.reserve_remote_checkout(root).await;
    match fetch_target(git).await {
        Ok(Some((key, branch))) => poll_remote(shared, git, key, branch, interval, checkout).await,
        Ok(None) => interval,
        Err(error) => {
            tracing::warn!(path = %root.display(), %error, "could not resolve background fetch target");
            interval
        }
    }
}

async fn fetch_target(git: &Git) -> Result<Option<(FetchKey, String)>, RpcError> {
    if git.ref_worktree_root().await?.is_none() {
        return Ok(None);
    }
    let Some(branch) = git.checked_out_branch().await? else {
        return Ok(None);
    };
    let Some(remote) = git.upstream_remote(&branch).await? else {
        return Ok(None);
    };
    let common = git.ref_common_dir().await?;
    Ok(Some((FetchKey { common, remote }, branch)))
}

async fn poll_remote(
    shared: &Shared,
    git: &Git,
    key: FetchKey,
    branch: String,
    interval: Duration,
    checkout: OwnedMutexGuard<()>,
) -> Duration {
    let remote = shared.reserve_fetch_remote(&key.common, &key.remote).await;
    let previous = shared.fetches.attempts.locked().get(&key).copied();
    if let Some(attempt) = previous
        && !attempt.remaining(interval).is_zero()
    {
        drop(remote);
        reconcile_status(shared, git, &key, branch, attempt).await;
        return attempt.remaining(interval);
    }
    let shared = shared.clone();
    let git = Git::new(&git.root, git.path_env.as_deref());
    if shared.fetches.interval.borrow().0 == 0 {
        return interval;
    }
    let writer = tokio::spawn(async move {
        let _checkout = checkout;
        let attempt = fetch(&shared, &git, &key, previous, interval).await;
        drop(remote);
        reconcile_status(&shared, &git, &key, branch, attempt).await;
        attempt.remaining(interval)
    });
    match writer.await {
        Ok(delay) => delay,
        Err(error) => {
            tracing::warn!(%error, "background Git fetch task stopped");
            interval
        }
    }
}

async fn reconcile_status(
    shared: &Shared,
    git: &Git,
    key: &FetchKey,
    branch: String,
    attempt: Attempt,
) {
    let pulled = if attempt.failures == 0 {
        match super::auto_pull::maybe_pull(shared, git, &branch, &key.remote).await {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!(path = %git.root.display(), %error, "automatic project pull failed");
                None
            }
        }
    } else {
        None
    };
    let revision = shared.fetches.revision_for(&key.common);
    let head = CheckoutHead::Repository(Some(branch));
    if let Err(error) =
        thread_status::refresh_checkout(shared, &git.root, git, &head, revision).await
    {
        tracing::warn!(path = %git.root.display(), %error, "could not refresh Git status after fetch");
    }
    if let Some((project_id, result)) = pulled {
        shared
            .hub
            .publish_env(&EnvEvent::GitAutoPulled { project_id, result });
    }
}

async fn fetch(
    shared: &Shared,
    git: &Git,
    key: &FetchKey,
    previous: Option<Attempt>,
    interval: Duration,
) -> Attempt {
    let before = match previous.and_then(|entry| entry.digest) {
        Some(digest) => Some(digest),
        None => git.remote_refs_digest().await,
    };
    let failures = match git.fetch_for_status(&key.remote).await {
        Ok(()) => 0,
        Err(error) => {
            let failures = previous.map_or(1, |attempt| attempt.failures.saturating_add(1));
            tracing::warn!(path = %key.common.display(), remote = %key.remote,
                %error, failures, delay_secs = retry_delay(interval, failures).as_secs(),
                "background Git fetch failed");
            failures
        }
    };
    let after = git.remote_refs_digest().await;
    let revision = if after.is_some() && after != before {
        if let Some(engine) = shared.engine.upgrade() {
            engine.ref_snapshots.invalidate(&key.common);
        }
        Some(shared.fetches.next_revision())
    } else {
        previous.and_then(|attempt| attempt.revision)
    };
    let attempt = Attempt {
        finished: Instant::now(),
        failures,
        digest: after.or(before),
        revision,
    };
    shared.fetches.store(key.clone(), attempt);
    attempt
}

#[derive(Debug, thiserror::Error)]
enum FetchFailure {
    #[error("authentication_failed")]
    Authentication,
    #[error("fetch_failed")]
    Command,
    #[error(transparent)]
    Process(#[from] GitProcessError),
}

impl Git {
    pub(super) async fn upstream_remote(&self, branch: &str) -> Result<Option<String>, RpcError> {
        let full = format!("refs/heads/{branch}");
        let output = self
            .stdout(&[
                "for-each-ref",
                "--format=%(refname)%09%(upstream:remotename)",
                &full,
            ])
            .await?;
        Ok(String::from_utf8_lossy(&output).lines().find_map(|line| {
            let (name, remote) = line.split_once('\t')?;
            (name == full && !remote.is_empty() && remote != ".").then(|| remote.to_owned())
        }))
    }

    async fn remote_refs_digest(&self) -> Option<[u8; 32]> {
        let args = [
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname)%09%(objectname)%09%(symref)",
            "refs/remotes",
        ];
        match self
            .run(
                &args,
                self.command(&args)
                    .max_output_bytes(LISTING_MAX_OUTPUT_BYTES),
            )
            .await
        {
            Ok(output) if !output.stdout_truncated => Some(Sha256::digest(output.stdout).into()),
            other => {
                tracing::debug!(path = %self.root.display(), failed = other.is_err(), "could not obtain Git remote ref digest");
                None
            }
        }
    }

    async fn fetch_for_status(&self, remote: &str) -> Result<(), FetchFailure> {
        let output = self
            .command(&[
                "fetch",
                "--quiet",
                "--atomic",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                remote,
            ])
            .without_credential_prompts()
            .env("SSH_ASKPASS_REQUIRE", "never")
            .allow_non_zero_exit()
            .run()
            .await?;
        if output.success() {
            Ok(())
        } else if output.stderr_text().lines().any(|line| {
            line.starts_with("fatal: Authentication failed")
                || line.starts_with("fatal: could not read Username")
                || line.starts_with("fatal: could not read Password")
                || line.contains("Permission denied (publickey")
        }) {
            Err(FetchFailure::Authentication)
        } else {
            Err(FetchFailure::Command)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_failures_double_to_fifteen_minutes_and_respect_the_configured_interval() {
        let interval = Duration::from_secs(5);
        let actual: Vec<_> = (0..=7)
            .map(|count| retry_delay(interval, count).as_secs())
            .collect();
        assert_eq!(actual, [5, 30, 60, 120, 240, 480, 900, 900]);
        let slow = Duration::from_secs(1_000);
        assert_eq!(retry_delay(slow, u32::MAX), slow);
    }
}
