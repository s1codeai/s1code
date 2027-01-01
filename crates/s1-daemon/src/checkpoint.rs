pub mod rollback;
pub mod snapshot;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::checkpoint::{Checkpoint, CheckpointFile, CheckpointStatus};
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::now_ms;
use tokio::sync::{OwnedMutexGuard, watch};
use tokio::task::JoinHandle;

use s1_protocol::event::ThreadEvent;
use snapshot::{self as git, CheckpointError};

use crate::store::{Store, StoreResult};
use crate::sync::LockExt;

pub const REF_PREFIX: &str = "refs/s1/checkpoints";
const BASELINE_BUDGET: Duration = Duration::from_secs(5);
const BASELINE_TIMEOUT_LIMIT: u32 = 2;

fn owns(ordinal: u32, owner: Option<&TurnId>, found: Option<&str>) -> bool {
    match (ordinal, owner, found) {
        (0, _, found) => found.is_none(),
        (_, Some(owner), Some(found)) => owner.as_str() == found,
        _ => false,
    }
}

pub fn checkpoint_ref(thread: &ThreadId, ordinal: u32) -> String {
    format!("{}{ordinal}", ordinal_prefix(thread))
}

fn ordinal_prefix(thread: &ThreadId) -> String {
    format!("{REF_PREFIX}/{}/ordinal/", thread.as_str())
}

async fn ordinal_refs(
    cwd: &Path,
    thread: &ThreadId,
) -> Result<Option<Vec<String>>, CheckpointError> {
    match git::refs_under(cwd, &ordinal_prefix(thread)).await {
        Ok(refs) => Ok(Some(refs)),
        Err(CheckpointError::NotARepository) => Ok(None),
        Err(err) => Err(err),
    }
}

pub struct Checkpoints {
    hub: Option<Arc<crate::rpc::hub::Hub>>,
    locks: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    timeouts: Mutex<HashMap<PathBuf, u32>>,
    pending: Mutex<HashMap<ThreadId, Pending>>,
    cleaning: tokio::sync::Mutex<()>,
    changes: watch::Sender<u64>,
}

impl Default for Checkpoints {
    fn default() -> Self {
        Self {
            hub: None,
            locks: Mutex::default(),
            timeouts: Mutex::default(),
            pending: Mutex::default(),
            cleaning: tokio::sync::Mutex::default(),
            changes: watch::Sender::new(0),
        }
    }
}

type Pending = (Vec<TurnId>, JoinHandle<()>);

pub struct Restored {
    backup: String,
    index: git::SavedIndex,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RestoreFailure {
    Unavailable,
    PutBack,
    Stranded(String),
}

struct Chained(JoinHandle<()>);

impl Drop for Chained {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Captured {
    status: CheckpointStatus,
    files: Vec<CheckpointFile>,
}

impl Captured {
    fn empty(status: CheckpointStatus) -> Self {
        Self {
            status,
            files: Vec::new(),
        }
    }
}

impl Checkpoints {
    pub fn with_hub(hub: Arc<crate::rpc::hub::Hub>) -> Self {
        Self {
            hub: Some(hub),
            ..Self::default()
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    async fn lock(&self, cwd: &Path) -> OwnedMutexGuard<()> {
        let lock = self
            .locks
            .locked()
            .entry(cwd.to_path_buf())
            .or_default()
            .clone();
        lock.lock_owned().await
    }

    fn note_timeout(&self, cwd: &Path) {
        *self.timeouts.locked().entry(cwd.to_path_buf()).or_default() += 1;
    }

    fn clear_timeouts(&self, cwd: &Path) {
        self.timeouts.locked().remove(cwd);
    }

    fn baseline_blocked(&self, cwd: &Path) -> bool {
        self.timeouts
            .locked()
            .get(cwd)
            .is_some_and(|count| *count >= BASELINE_TIMEOUT_LIMIT)
    }

    fn take_pending(&self, thread: &ThreadId) -> Option<Pending> {
        self.pending.locked().remove(thread)
    }

    fn record(&self, store: &Store, checkpoint: Checkpoint) {
        let saved = store.record_checkpoint_event(&checkpoint, now_ms());
        self.publish(&checkpoint.thread_id, saved);
    }

    fn publish(&self, thread: &ThreadId, saved: StoreResult<Option<(u64, ThreadEvent)>>) {
        match saved {
            Ok(Some((seq, event))) => {
                if let Some(hub) = &self.hub {
                    hub.publish_thread(thread, seq, &event);
                }
                self.changes.send_modify(|count| *count += 1);
            }
            Ok(None) => {}
            Err(err) => tracing::warn!(thread = %thread, "checkpoint save failed: {err}"),
        }
    }

    pub async fn settle(&self, thread: &ThreadId) {
        if let Some((_, capture)) = self.take_pending(thread) {
            let _ = capture.await;
        }
    }

    pub(crate) async fn same_files(
        &self,
        cwd: &Path,
        thread: &ThreadId,
        before: u32,
        after: u32,
    ) -> bool {
        let before = git::resolve_ref(cwd, &checkpoint_ref(thread, before)).await;
        let after = git::resolve_ref(cwd, &checkpoint_ref(thread, after)).await;
        matches!((before, after), (Ok(Some(before)), Ok(Some(after))) if before.tree == after.tree)
    }

    pub async fn restore(
        &self,
        store: &Store,
        thread: &ThreadId,
        cwd: &Path,
        ordinal: u32,
    ) -> Result<Restored, RestoreFailure> {
        let ready = store
            .checkpoint(thread, ordinal)
            .ok()
            .flatten()
            .is_some_and(|checkpoint| checkpoint.status == CheckpointStatus::Ready);
        let target = checkpoint_ref(thread, ordinal);
        if !ready || !matches!(git::has_ref(cwd, &target).await, Ok(true)) {
            return Err(RestoreFailure::Unavailable);
        }
        let _guard = self.lock(cwd).await;
        if !matches!(git::sparse(cwd).await, Ok(false)) {
            tracing::warn!(thread = %thread, "sparse checkouts are not restored");
            return Err(RestoreFailure::Unavailable);
        }
        let index = git::SavedIndex::take(cwd).await.map_err(|err| {
            tracing::warn!(thread = %thread, "user index could not be saved: {err}");
            RestoreFailure::Unavailable
        })?;
        let backup = format!(
            "{REF_PREFIX}/{}/backup/{}",
            thread.as_str(),
            uuid::Uuid::new_v4().simple()
        );
        if let Err(err) = git::backup(cwd, &backup).await {
            tracing::warn!(thread = %thread, "rollback backup failed: {err}");
            return Err(RestoreFailure::Unavailable);
        }
        let restored = Restored { backup, index };
        match git::restore(cwd, &target).await {
            Ok(()) => Ok(restored),
            Err(err) => {
                tracing::warn!(thread = %thread, "checkpoint restore failed: {err}");
                Err(self.put_back(cwd, thread, restored).await)
            }
        }
    }

    pub async fn undo(&self, cwd: &Path, thread: &ThreadId, restored: Restored) -> RestoreFailure {
        let _guard = self.lock(cwd).await;
        self.put_back(cwd, thread, restored).await
    }

    async fn put_back(&self, cwd: &Path, thread: &ThreadId, restored: Restored) -> RestoreFailure {
        match restored.index.put_back(cwd, &restored.backup).await {
            Ok(()) => {
                self.drop_backup(cwd, thread, &restored.backup).await;
                RestoreFailure::PutBack
            }
            Err(err) => {
                tracing::error!(thread = %thread, backup = %restored.backup, "workspace could not be put back: {err}");
                RestoreFailure::Stranded(restored.backup)
            }
        }
    }

    pub async fn finish(&self, cwd: &Path, thread: &ThreadId, restored: Restored) {
        self.drop_backup(cwd, thread, &restored.backup).await;
    }

    async fn drop_backup(&self, cwd: &Path, thread: &ThreadId, backup: &str) {
        if let Err(err) = git::delete_refs(cwd, &[backup.to_owned()]).await {
            tracing::warn!(thread = %thread, "rollback backup ref was not removed: {err}");
        }
    }

    pub async fn forget_after(&self, cwd: &Path, thread: &ThreadId, ordinal: u32) {
        let refs = match ordinal_refs(cwd, thread).await {
            Ok(Some(refs)) => refs,
            Ok(None) => return,
            Err(err) => {
                tracing::warn!(thread = %thread, "checkpoint refs could not be listed: {err}");
                return;
            }
        };
        let prefix = ordinal_prefix(thread);
        let stale: Vec<String> = refs
            .into_iter()
            .filter(|name| {
                name.strip_prefix(&prefix)
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_some_and(|n| n > ordinal)
            })
            .collect();
        if let Err(err) = git::delete_refs(cwd, &stale).await {
            tracing::warn!(thread = %thread, "rolled back checkpoint refs were not removed: {err}");
        }
    }

    pub async fn clean_up(&self, store: &Store) {
        let _cleaning = self.cleaning.lock().await;
        let cleanups = match store.checkpoint_cleanups() {
            Ok(cleanups) => cleanups,
            Err(err) => {
                tracing::warn!("checkpoint cleanups could not be read: {err}");
                return;
            }
        };
        for cleanup in cleanups {
            let thread = &cleanup.thread_id;
            let root = PathBuf::from(&cleanup.workspace_root);
            let cwd = match cleanup.worktree_path.map(PathBuf::from) {
                Some(worktree)
                    if worktree.is_dir()
                        && matches!(git::is_repository(&root).await, Ok(false)) =>
                {
                    worktree
                }
                _ => root,
            };
            if self.forget_thread(&cwd, thread).await
                && let Err(err) = store.finish_checkpoint_cleanup(thread)
            {
                tracing::warn!(thread = %thread, "checkpoint cleanup could not be closed: {err}");
            }
        }
        self.changes.send_modify(|count| *count += 1);
    }

    async fn forget_thread(&self, cwd: &Path, thread: &ThreadId) -> bool {
        if let Some((_, capture)) = self.take_pending(thread) {
            capture.abort();
            let _ = capture.await;
        }
        if !cwd.is_dir() {
            return true;
        }
        let _guard = self.lock(cwd).await;
        let refs = match ordinal_refs(cwd, thread).await {
            Ok(Some(refs)) => refs,
            Ok(None) => return true,
            Err(err) => {
                tracing::warn!(thread = %thread, "checkpoint refs could not be listed: {err}");
                return false;
            }
        };
        match git::delete_refs(cwd, &refs).await {
            Ok(()) => true,
            Err(err) => {
                tracing::warn!(thread = %thread, "checkpoint refs of a deleted thread were kept: {err}");
                false
            }
        }
    }

    pub fn spawn_capture(self: &Arc<Self>, store: Arc<Store>, turn: TurnId, cwd: PathBuf) {
        let thread = match store.turn_ordinal(&turn) {
            Ok((thread, _)) => thread,
            Err(err) => {
                tracing::warn!(turn = %turn, "checkpoint turn lookup failed: {err}");
                return;
            }
        };
        let mut pending = self.pending.locked();
        pending.retain(|_, (_, capture)| !capture.is_finished());
        let (mut turns, previous) = match pending.remove(&thread) {
            Some((turns, previous)) => (turns, Some(Chained(previous))),
            None => (Vec::new(), None),
        };
        let checkpoints = Arc::clone(self);
        let captured = turn.clone();
        let capture = tokio::spawn(async move {
            if let Some(mut previous) = previous {
                let _ = (&mut previous.0).await;
            }
            checkpoints.capture(&store, &captured, &cwd).await;
        });
        turns.push(turn);
        pending.insert(thread, (turns, capture));
    }

    pub async fn baseline(&self, store: &Store, thread: &ThreadId, cwd: &Path, ordinal: u32) {
        let deadline = tokio::time::Instant::now() + BASELINE_BUDGET;
        if let Some((turns, mut previous)) = self.take_pending(thread)
            && tokio::time::timeout_at(deadline, &mut previous)
                .await
                .is_err()
        {
            previous.abort();
            if previous.await.is_err_and(|err| err.is_cancelled()) {
                tracing::warn!(thread = %thread, "checkpoint capture abandoned before the next turn");
                for turn in &turns {
                    self.abandon(store, turn);
                }
            }
            return;
        }
        if self.baseline_blocked(cwd) {
            tracing::warn!(thread = %thread, "checkpoint baseline skipped after repeated timeouts");
            return;
        }
        let work = async {
            let _guard = self.lock(cwd).await;
            let saved = store.checkpoint(thread, ordinal).ok().flatten();
            let reference = checkpoint_ref(thread, ordinal);
            let owner = self.owner(store, thread, ordinal);
            let captured = match git::has_ref(cwd, &reference).await {
                Ok(true) => match git::ref_turn(cwd, &reference).await {
                    Ok(found) if owns(ordinal, owner.as_ref(), found.as_deref()) => {
                        if saved.is_some() {
                            return;
                        }
                        self.adopt(cwd, thread, ordinal).await
                    }
                    Err(_) if saved.is_some() => return,
                    _ => self.snapshot(cwd, thread, ordinal, owner.as_ref()).await,
                },
                Err(CheckpointError::NotARepository) if saved.is_some() => return,
                Ok(false) | Err(CheckpointError::NotARepository) => {
                    self.snapshot(cwd, thread, ordinal, owner.as_ref()).await
                }
                Err(err) => {
                    tracing::warn!(thread = %thread, "checkpoint baseline lookup failed: {err}");
                    return;
                }
            };
            self.record(
                store,
                Checkpoint {
                    thread_id: thread.clone(),
                    ordinal,
                    turn_id: None,
                    status: captured.status,
                    files: captured.files,
                    captured_at: now_ms(),
                },
            );
        };
        if tokio::time::timeout_at(deadline, work).await.is_err() {
            self.note_timeout(cwd);
            tracing::warn!(thread = %thread, "checkpoint baseline ran out of time");
        }
    }

    fn owner(&self, store: &Store, thread: &ThreadId, ordinal: u32) -> Option<TurnId> {
        let index = usize::try_from(ordinal.checked_sub(1)?).ok()?;
        let turns = store.live_turns(thread).ok()?;
        turns.into_iter().nth(index).map(|turn| turn.turn_id)
    }

    fn abandon(&self, store: &Store, turn: &TurnId) {
        let Ok((thread, ordinal)) = store.turn_ordinal(turn) else {
            return;
        };
        let checkpoint = Checkpoint {
            thread_id: thread,
            ordinal,
            turn_id: Some(turn.clone()),
            status: CheckpointStatus::Error,
            files: Vec::new(),
            captured_at: now_ms(),
        };
        let saved = store.abandon_checkpoint(&checkpoint, now_ms());
        self.publish(&checkpoint.thread_id, saved);
    }

    pub async fn capture(&self, store: &Store, turn: &TurnId, cwd: &Path) {
        let (thread, ordinal) = match store.turn_ordinal(turn) {
            Ok(found) => found,
            Err(err) => {
                tracing::warn!(turn = %turn, "checkpoint turn lookup failed: {err}");
                return;
            }
        };
        let _guard = self.lock(cwd).await;
        if store
            .checkpoint(&thread, ordinal)
            .ok()
            .flatten()
            .is_some_and(|existing| existing.turn_id.as_ref() == Some(turn))
        {
            return;
        }
        let reference = checkpoint_ref(&thread, ordinal);
        let written = git::ref_turn(cwd, &reference).await.ok().flatten();
        let captured = if written.as_deref() == Some(turn.as_str()) {
            self.adopt(cwd, &thread, ordinal).await
        } else {
            self.snapshot(cwd, &thread, ordinal, Some(turn)).await
        };
        self.record(
            store,
            Checkpoint {
                thread_id: thread,
                ordinal,
                turn_id: Some(turn.clone()),
                status: captured.status,
                files: captured.files,
                captured_at: now_ms(),
            },
        );
    }

    async fn adopt(&self, cwd: &Path, thread: &ThreadId, ordinal: u32) -> Captured {
        let files = match ordinal.checked_sub(1).map(|n| checkpoint_ref(thread, n)) {
            Some(previous) if matches!(git::has_ref(cwd, &previous).await, Ok(true)) => {
                self.files(cwd, thread, ordinal, &previous).await
            }
            _ => Vec::new(),
        };
        Captured {
            status: CheckpointStatus::Ready,
            files,
        }
    }

    async fn files(
        &self,
        cwd: &Path,
        thread: &ThreadId,
        ordinal: u32,
        previous: &str,
    ) -> Vec<CheckpointFile> {
        git::changed_files(cwd, previous, &checkpoint_ref(thread, ordinal))
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(thread = %thread, ordinal, "checkpoint summary failed: {err}");
                Vec::new()
            })
    }

    async fn snapshot(
        &self,
        cwd: &Path,
        thread: &ThreadId,
        ordinal: u32,
        turn: Option<&TurnId>,
    ) -> Captured {
        let reference = checkpoint_ref(thread, ordinal);
        let previous = ordinal.checked_sub(1).map(|n| checkpoint_ref(thread, n));
        let range = match git::capture(
            cwd,
            &reference,
            previous.as_deref(),
            turn.map(TurnId::as_str),
        )
        .await
        {
            Ok(range) => {
                self.clear_timeouts(cwd);
                range
            }
            Err(CheckpointError::NotARepository) => {
                return Captured::empty(CheckpointStatus::Missing);
            }
            Err(err) => {
                if err.timed_out() {
                    self.note_timeout(cwd);
                } else {
                    self.clear_timeouts(cwd);
                }
                tracing::warn!(thread = %thread, ordinal, "checkpoint capture failed: {err}");
                return Captured::empty(CheckpointStatus::Error);
            }
        };
        let files = match (&range.from, previous) {
            (Some(_), Some(previous)) if !range.unchanged() => {
                self.files(cwd, thread, ordinal, &previous).await
            }
            _ => Vec::new(),
        };
        Captured {
            status: CheckpointStatus::Ready,
            files,
        }
    }
}

#[cfg(test)]
mod tests;
