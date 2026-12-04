use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::checkpoint::{Checkpoint, CheckpointFile, CheckpointStatus};
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::now_ms;
use tokio::sync::{OwnedMutexGuard, watch};

use crate::git::checkpoint::{self as git, CheckpointError};
use crate::store::Store;

pub const REF_PREFIX: &str = "refs/s1/checkpoints";
const BASELINE_BUDGET: Duration = Duration::from_secs(5);
const BASELINE_TIMEOUT_LIMIT: u32 = 2;

pub fn checkpoint_ref(thread: &ThreadId, ordinal: u32) -> String {
    format!("{REF_PREFIX}/{}/ordinal/{ordinal}", thread.as_str())
}

pub struct Checkpoints {
    hub: Option<Arc<crate::hub::Hub>>,
    locks: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    timeouts: Mutex<HashMap<PathBuf, u32>>,
    changes: watch::Sender<u64>,
}

impl Default for Checkpoints {
    fn default() -> Self {
        Self {
            hub: None,
            locks: Mutex::default(),
            timeouts: Mutex::default(),
            changes: watch::Sender::new(0),
        }
    }
}

struct Captured {
    status: CheckpointStatus,
    files: Vec<CheckpointFile>,
}

impl Checkpoints {
    pub fn with_hub(hub: Arc<crate::hub::Hub>) -> Self {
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
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(cwd.to_path_buf())
            .or_default()
            .clone();
        lock.lock_owned().await
    }

    fn note_timeout(&self, cwd: &Path, timed_out: bool) {
        let mut timeouts = self.timeouts.lock().unwrap_or_else(|e| e.into_inner());
        if timed_out {
            *timeouts.entry(cwd.to_path_buf()).or_default() += 1;
        } else {
            timeouts.remove(cwd);
        }
    }

    fn baseline_blocked(&self, cwd: &Path) -> bool {
        self.timeouts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(cwd)
            .is_some_and(|count| *count >= BASELINE_TIMEOUT_LIMIT)
    }

    fn record(&self, store: &Store, checkpoint: Checkpoint) {
        if let Err(err) = store.record_checkpoint(&checkpoint) {
            tracing::warn!(thread = %checkpoint.thread_id, "checkpoint save failed: {err}");
            return;
        }
        let thread = checkpoint.thread_id.clone();
        let event = s1_protocol::event::ThreadEvent::Checkpoint { checkpoint };
        match store.append(&thread, &event, now_ms()) {
            Ok(seq) => {
                if let Some(hub) = &self.hub {
                    hub.publish_thread(&thread, seq, &event);
                }
            }
            Err(err) => tracing::warn!(thread = %thread, "checkpoint event failed: {err}"),
        }
        self.changes.send_modify(|count| *count += 1);
    }

    pub async fn baseline(&self, store: &Store, thread: &ThreadId, cwd: &Path, ordinal: u32) {
        let reference = checkpoint_ref(thread, ordinal);
        let _guard = self.lock(cwd).await;
        match git::has_ref(cwd, &reference).await {
            Ok(true) => return,
            Ok(false) => {}
            Err(CheckpointError::NotARepository) => {}
            Err(err) => {
                tracing::warn!(thread = %thread, "checkpoint baseline lookup failed: {err}");
                return;
            }
        }
        if self.baseline_blocked(cwd) {
            tracing::warn!(thread = %thread, "checkpoint baseline skipped after repeated timeouts");
            return;
        }
        let captured = match tokio::time::timeout(
            BASELINE_BUDGET,
            self.snapshot(cwd, thread, ordinal),
        )
        .await
        {
            Ok(captured) => captured,
            Err(_) => {
                self.note_timeout(cwd, true);
                tracing::warn!(thread = %thread, "checkpoint baseline ran out of time");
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
        let captured = self.snapshot(cwd, &thread, ordinal).await;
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

    async fn snapshot(&self, cwd: &Path, thread: &ThreadId, ordinal: u32) -> Captured {
        let reference = checkpoint_ref(thread, ordinal);
        let previous = ordinal.checked_sub(1).map(|n| checkpoint_ref(thread, n));
        let range = match git::capture(cwd, &reference, previous.as_deref()).await {
            Ok(range) => {
                self.note_timeout(cwd, false);
                range
            }
            Err(CheckpointError::NotARepository) => {
                return Captured {
                    status: CheckpointStatus::Missing,
                    files: Vec::new(),
                };
            }
            Err(err) => {
                self.note_timeout(cwd, err.timed_out());
                tracing::warn!(thread = %thread, ordinal, "checkpoint capture failed: {err}");
                return Captured {
                    status: CheckpointStatus::Error,
                    files: Vec::new(),
                };
            }
        };
        let files = match (&range.from, previous) {
            (Some(_), Some(previous)) if !range.unchanged() => git::changed_files(
                cwd, &previous, &reference,
            )
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(thread = %thread, ordinal, "checkpoint summary failed: {err}");
                Vec::new()
            }),
            _ => Vec::new(),
        };
        Captured {
            status: CheckpointStatus::Ready,
            files,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::checkpoint::tests::{git, repository};
    use crate::store::NewThread;
    use s1_protocol::event::{StopReason, TurnTrigger, Usage};
    use s1_protocol::permission::PermissionMode;

    fn thread(store: &Store, root: &Path) -> ThreadId {
        let project = store
            .create_project(root.to_str().unwrap(), "Repo", None, now_ms())
            .unwrap();
        store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "Thread".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    permission_mode: PermissionMode::ApprovalRequired,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap()
            .thread_id
    }

    fn turn(store: &Store, thread: &ThreadId) -> TurnId {
        let turn = TurnId::new();
        store
            .start_turn(thread, &turn, TurnTrigger::User, now_ms())
            .unwrap();
        store
            .end_turn(&turn, StopReason::EndTurn, Usage::default(), now_ms())
            .unwrap();
        turn
    }

    #[test]
    fn refs_follow_the_thread_ordinal_layout() {
        assert_eq!(
            checkpoint_ref(&ThreadId::from_raw("th_1"), 3),
            "refs/s1/checkpoints/th_1/ordinal/3"
        );
    }

    #[tokio::test]
    async fn turns_capture_a_baseline_once_and_summarize_each_turn() {
        let repo = repository(true).await;
        let cwd = repo.path();
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store, cwd);
        let checkpoints = Checkpoints::default();

        checkpoints.baseline(&store, &thread, cwd, 0).await;
        let first = turn(&store, &thread);
        std::fs::write(cwd.join("kept.txt"), "kept\nmore\n").unwrap();
        std::fs::write(cwd.join("ignored.log"), "noise\n").unwrap();
        checkpoints.capture(&store, &first, cwd).await;
        checkpoints.capture(&store, &first, cwd).await;

        checkpoints.baseline(&store, &thread, cwd, 1).await;
        let second = turn(&store, &thread);
        std::fs::write(cwd.join("added.txt"), "added\n").unwrap();
        checkpoints.capture(&store, &second, cwd).await;

        let saved = store.checkpoints(&thread).unwrap();
        let summary: Vec<_> = saved
            .iter()
            .map(|checkpoint| {
                (
                    checkpoint.ordinal,
                    checkpoint.turn_id.clone(),
                    checkpoint.status,
                    checkpoint
                        .files
                        .iter()
                        .map(|file| file.path.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (0, None, CheckpointStatus::Ready, vec![]),
                (1, Some(first), CheckpointStatus::Ready, vec!["kept.txt"]),
                (2, Some(second), CheckpointStatus::Ready, vec!["added.txt"]),
            ]
        );
        let refs = git(cwd, &["for-each-ref", "--format=%(refname)", REF_PREFIX]).await;
        assert_eq!(refs.lines().count(), 3);
        assert_eq!(*checkpoints.subscribe().borrow(), 3);
    }

    #[tokio::test]
    async fn folders_outside_git_record_missing_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store, dir.path());
        let checkpoints = Checkpoints::default();
        checkpoints.baseline(&store, &thread, dir.path(), 0).await;
        let first = turn(&store, &thread);
        checkpoints.capture(&store, &first, dir.path()).await;
        let statuses: Vec<_> = store
            .checkpoints(&thread)
            .unwrap()
            .iter()
            .map(|checkpoint| checkpoint.status)
            .collect();
        assert_eq!(
            statuses,
            [CheckpointStatus::Missing, CheckpointStatus::Missing]
        );
    }

    #[tokio::test]
    async fn the_latest_turn_without_a_checkpoint_is_found_after_a_restart() {
        let repo = repository(true).await;
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store, repo.path());
        let untracked = turn(&store, &thread);
        assert!(store.turns_missing_checkpoints().unwrap().is_empty());
        Checkpoints::default()
            .capture(&store, &untracked, repo.path())
            .await;
        let lost = turn(&store, &thread);
        assert_eq!(store.turns_missing_checkpoints().unwrap(), [lost]);
    }
}
