use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;

use crate::git::worktree::Worktree;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::ThreadSummary;
use s1_protocol::worktree::WorktreeCleanupReport;

use super::{Store, StoreResult, json_column};

pub(crate) struct DeletedWorktree {
    pub path: String,
    pub project_id: ProjectId,
    pub thread_id: ThreadId,
    pub title: String,
}

impl Store {
    pub(crate) fn record_worktree_provision(&self, tree: &Worktree) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO provisioned_worktrees(path, identity) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET identity = excluded.identity",
            rusqlite::params![tree.path.to_string_lossy(), tree.lock_reason],
        )?;
        Ok(())
    }

    pub(crate) fn worktree_provision(&self, path: &Path) -> StoreResult<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT identity FROM provisioned_worktrees WHERE path = ?1",
                [path.to_string_lossy()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub(crate) fn deleted_worktrees(&self) -> StoreResult<Vec<DeletedWorktree>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT path, project_id, thread_id, title FROM deleted_worktrees ORDER BY path",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(DeletedWorktree {
                path: row.get(0)?,
                project_id: ProjectId::from_raw(row.get::<_, String>(1)?),
                thread_id: ThreadId::from_raw(row.get::<_, String>(2)?),
                title: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn worktree_removed(&self, paths: &[String]) -> StoreResult<Vec<ThreadSummary>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut ids = Vec::new();
        for path in paths {
            let mut statement = tx.prepare(
                "UPDATE threads SET worktree_removed = 1, git_status = NULL, name_worktree_branch = 0
                 WHERE worktree_path = ?1 AND worktree_removed = 0 RETURNING thread_id",
            )?;
            let rows = statement.query_map([path], |row| {
                row.get::<_, String>(0).map(ThreadId::from_raw)
            })?;
            ids.extend(rows.collect::<Result<Vec<_>, _>>()?);
            tx.execute("DELETE FROM deleted_worktrees WHERE path = ?1", [path])?;
        }
        tx.commit()?;
        drop(conn);
        ids.iter().map(|id| self.thread(id)).collect()
    }

    pub(crate) fn last_worktree_cleanup(&self) -> StoreResult<Option<WorktreeCleanupReport>> {
        let conn = self.lock();
        let payload = conn
            .query_row(
                "SELECT payload FROM worktree_cleanup_report WHERE id = 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(json_column(0, payload)?)
    }

    pub(crate) fn save_worktree_cleanup(&self, report: &WorktreeCleanupReport) -> StoreResult<()> {
        let payload = serde_json::to_string(report)?;
        self.lock().execute(
            "INSERT INTO worktree_cleanup_report(id, payload) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
            [payload],
        )?;
        Ok(())
    }
}

pub(crate) struct WorktreeClaim {
    pub repository: PathBuf,
    pub tree: Worktree,
    pub interrupted: bool,
}

impl Store {
    pub(crate) fn claim_worktree(&self, repository: &Path, tree: &Worktree) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO worktree_claims(path, repository, branch, lock_reason, interrupted)
             VALUES (?1, ?2, ?3, ?4, 0)
             ON CONFLICT(path) DO UPDATE SET repository = excluded.repository, branch = excluded.branch,
                 lock_reason = excluded.lock_reason, interrupted = 0",
            rusqlite::params![tree.path.to_string_lossy(), repository.to_string_lossy(), tree.branch, tree.lock_reason],
        )?;
        Ok(())
    }

    pub(crate) fn worktree_claims(&self) -> StoreResult<Vec<WorktreeClaim>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT path, repository, branch, lock_reason, interrupted FROM worktree_claims ORDER BY path",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(WorktreeClaim {
                repository: PathBuf::from(row.get::<_, String>(1)?),
                tree: Worktree {
                    path: PathBuf::from(row.get::<_, String>(0)?),
                    branch: row.get(2)?,
                    lock_reason: row.get(3)?,
                },
                interrupted: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn finish_worktree_claim(&self, tree: &Worktree) -> StoreResult<()> {
        self.lock().execute(
            "DELETE FROM worktree_claims WHERE path = ?1 AND lock_reason = ?2",
            rusqlite::params![tree.path.to_string_lossy(), tree.lock_reason],
        )?;
        Ok(())
    }

    pub(crate) fn mark_worktree_claim_interrupted(&self, tree: &Worktree) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE worktree_claims SET interrupted = 1 WHERE path = ?1 AND lock_reason = ?2",
            rusqlite::params![tree.path.to_string_lossy(), tree.lock_reason],
        )?;
        Ok(())
    }
}
