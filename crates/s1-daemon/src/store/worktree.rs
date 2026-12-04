use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;

use crate::git::worktree::Worktree;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::ThreadSummary;
use s1_protocol::worktree::{WorktreeCleanupReport, WorktreeCleanupTrigger, WorktreeRecovery};

use super::{Store, StoreResult, json_column};

pub(crate) struct DeletedWorktree {
    pub path: String,
    pub project_id: ProjectId,
    pub thread_id: ThreadId,
    pub title: String,
}

pub(crate) struct WorktreeProvision {
    pub identity: String,
    pub base_oid: Option<String>,
    pub published_ref: Option<String>,
    pub removal_incomplete: bool,
}

impl Store {
    pub(crate) fn record_worktree_provision(&self, tree: &Worktree) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO provisioned_worktrees(path, identity, base_oid)
             SELECT path, lock_reason, base_oid FROM worktree_claims WHERE path = ?1 AND lock_reason = ?2
             ON CONFLICT(path) DO UPDATE SET identity = excluded.identity, base_oid = excluded.base_oid",
            rusqlite::params![tree.path.to_string_lossy(), tree.lock_reason],
        )?;
        Ok(())
    }

    pub(crate) fn worktree_provision(&self, path: &Path) -> StoreResult<Option<WorktreeProvision>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT identity, base_oid, published_ref, removal_incomplete FROM provisioned_worktrees WHERE path = ?1",
                [path.to_string_lossy()],
                |row| Ok(WorktreeProvision {
                    identity: row.get(0)?,
                    base_oid: row.get(1)?,
                    published_ref: row.get(2)?,
                    removal_incomplete: row.get(3)?,
                }),
            )
            .optional()?)
    }

    pub(crate) fn begin_worktree_removal(&self, path: &Path) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE provisioned_worktrees SET removal_incomplete = 1 WHERE path = ?1",
            [path.to_string_lossy()],
        )?;
        Ok(())
    }

    pub(crate) fn record_worktree_publish(&self, path: &Path, reference: &str) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE provisioned_worktrees SET published_ref = ?2 WHERE path = ?1",
            rusqlite::params![path.to_string_lossy(), reference],
        )?;
        Ok(())
    }

    pub(crate) fn set_worktree_recovery(
        &self,
        path: &str,
        status: Option<WorktreeRecovery>,
    ) -> StoreResult<Vec<ThreadSummary>> {
        let value = status
            .map(|status| serde_json::to_string(&status))
            .transpose()?;
        let conn = self.lock();
        let mut statement = conn.prepare(
            "UPDATE threads SET worktree_recovery = ?2, worktree_removed = ?3, git_status = NULL
             WHERE worktree_path = ?1 AND (worktree_recovery IS NOT ?2 OR worktree_removed IS NOT ?3)
             RETURNING thread_id",
        )?;
        let ids = statement
            .query_map(rusqlite::params![path, value, status.is_some()], |row| {
                row.get::<_, String>(0).map(ThreadId::from_raw)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        drop(conn);
        ids.iter().map(|id| self.thread(id)).collect()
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
                "UPDATE threads SET worktree_removed = 1, git_status = NULL, name_worktree_branch = 0,
                    worktree_recovery = '\"restorable\"'
                 WHERE worktree_path = ?1 AND (worktree_removed = 0 OR worktree_recovery IS NOT '\"restorable\"')
                 RETURNING thread_id",
            )?;
            let rows = statement.query_map([path], |row| {
                row.get::<_, String>(0).map(ThreadId::from_raw)
            })?;
            ids.extend(rows.collect::<Result<Vec<_>, _>>()?);
            tx.execute("DELETE FROM deleted_worktrees WHERE path = ?1", [path])?;
            tx.execute(
                "UPDATE provisioned_worktrees SET removal_incomplete = 0 WHERE path = ?1",
                [path],
            )?;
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

    pub(crate) fn last_automatic_worktree_cleanup(
        &self,
    ) -> StoreResult<Option<WorktreeCleanupReport>> {
        let payload = self
            .lock()
            .query_row(
                "SELECT payload FROM worktree_automatic_report WHERE id = 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(json_column(0, payload)?)
    }

    pub(crate) fn save_worktree_cleanup(&self, report: &WorktreeCleanupReport) -> StoreResult<()> {
        let payload = serde_json::to_string(report)?;
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        if report.trigger == WorktreeCleanupTrigger::Automatic {
            tx.execute(
                "INSERT INTO worktree_automatic_report(id, payload) VALUES (1, ?1)
                 ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
                [&payload],
            )?;
        }
        tx.execute(
            "INSERT INTO worktree_cleanup_report(id, payload) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET payload = excluded.payload
             WHERE json_extract(worktree_cleanup_report.payload, '$.trigger') != 'manual'
                OR json_extract(excluded.payload, '$.trigger') = 'manual'",
            [payload],
        )?;
        tx.commit()?;
        Ok(())
    }
}

pub(crate) struct WorktreeClaim {
    pub repository: PathBuf,
    pub tree: Worktree,
    pub interrupted: bool,
    pub branch_oid: Option<String>,
    pub rollback_failed: bool,
}

impl Store {
    pub(crate) fn claim_worktree(
        &self,
        repository: &Path,
        tree: &Worktree,
        base_oid: &str,
        branch_oid: &str,
    ) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO worktree_claims(path, repository, branch, lock_reason, base_oid, branch_oid)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                tree.path.to_string_lossy(),
                repository.to_string_lossy(),
                tree.branch,
                tree.lock_reason,
                base_oid,
                branch_oid
            ],
        )?;
        Ok(())
    }

    pub(crate) fn worktree_claims(&self) -> StoreResult<Vec<WorktreeClaim>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT path, repository, branch, lock_reason, interrupted, branch_oid, rollback_failed FROM worktree_claims ORDER BY path",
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
                branch_oid: row.get(5)?,
                rollback_failed: row.get(6)?,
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

    pub(crate) fn mark_worktree_claim_interrupted(
        &self,
        tree: &Worktree,
        rollback_failed: bool,
    ) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE worktree_claims SET interrupted = 1, rollback_failed = ?3 WHERE path = ?1 AND lock_reason = ?2",
            rusqlite::params![tree.path.to_string_lossy(), tree.lock_reason, rollback_failed],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_automatic_pass_does_not_replace_a_manual_report() {
        let store = Store::open_in_memory().unwrap();
        let mut report = WorktreeCleanupReport {
            trigger: WorktreeCleanupTrigger::Manual,
            at: 1,
            removed: 1,
            kept: 0,
            failed: 0,
            omitted_count: 0,
            recovered_bytes: 0,
            duration_ms: 0,
            caches: Default::default(),
            budget: None,
            entries: Vec::new(),
        };
        store.save_worktree_cleanup(&report).unwrap();
        let manual = report.clone();
        report.trigger = WorktreeCleanupTrigger::Automatic;
        report.at = 2;
        report.removed = 0;
        store.save_worktree_cleanup(&report).unwrap();
        assert_eq!(store.last_worktree_cleanup().unwrap(), Some(manual));
    }
}
