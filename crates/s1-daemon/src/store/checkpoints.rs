use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::checkpoint::{Checkpoint, CheckpointStatus};
use s1_protocol::ids::{ThreadId, TurnId};

use s1_protocol::event::ThreadEvent;

use super::{Store, StoreError, StoreResult, bump_thread, insert_event, next_seq, parsed};

const SELECT: &str =
    "SELECT thread_id, ordinal, turn_id, status, files_json, captured_at FROM checkpoints";

fn checkpoint_from_row(r: &Row<'_>) -> rusqlite::Result<(Checkpoint, String)> {
    Ok((
        Checkpoint {
            thread_id: ThreadId::from_raw(r.get::<_, String>(0)?),
            ordinal: r.get(1)?,
            turn_id: r.get::<_, Option<String>>(2)?.map(TurnId::from_raw),
            status: parsed(r, 3, CheckpointStatus::parse)?,
            files: Vec::new(),
            captured_at: r.get(5)?,
        },
        r.get(4)?,
    ))
}

fn upsert(conn: &rusqlite::Connection, checkpoint: &Checkpoint) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO checkpoints
         (thread_id, ordinal, turn_id, status, files_json, captured_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (thread_id, ordinal) DO UPDATE SET
           turn_id = COALESCE(excluded.turn_id, checkpoints.turn_id),
           status = excluded.status,
           files_json = excluded.files_json,
           captured_at = excluded.captured_at",
        params![
            checkpoint.thread_id.as_str(),
            checkpoint.ordinal,
            checkpoint.turn_id.as_ref().map(TurnId::as_str),
            checkpoint.status.as_str(),
            serde_json::to_string(&checkpoint.files)?,
            checkpoint.captured_at,
        ],
    )?;
    Ok(())
}

pub(super) fn queue_cleanups(
    tx: &rusqlite::Transaction<'_>,
    filter: &str,
    key: &str,
) -> StoreResult<()> {
    tx.execute(
        &format!(
            "INSERT OR REPLACE INTO checkpoint_cleanups (thread_id, worktree_path, workspace_root)
             SELECT t.thread_id, t.worktree_path, p.workspace_root
             FROM threads t JOIN projects p ON p.project_id = t.project_id
             WHERE {filter}
               AND EXISTS (SELECT 1 FROM checkpoints c WHERE c.thread_id = t.thread_id)"
        ),
        [key],
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointCleanup {
    pub thread_id: ThreadId,
    pub worktree_path: Option<String>,
    pub workspace_root: String,
}

fn with_files((mut checkpoint, files): (Checkpoint, String)) -> StoreResult<Checkpoint> {
    checkpoint.files = serde_json::from_str(&files)?;
    Ok(checkpoint)
}

impl Store {
    pub fn record_checkpoint(&self, checkpoint: &Checkpoint) -> StoreResult<()> {
        upsert(&self.lock(), checkpoint)
    }

    pub fn record_checkpoint_event(
        &self,
        checkpoint: &Checkpoint,
        at: s1_protocol::model::Timestamp,
    ) -> StoreResult<Option<(u64, ThreadEvent)>> {
        self.save_checkpoint_event(checkpoint, at, false)
    }

    pub fn abandon_checkpoint(
        &self,
        checkpoint: &Checkpoint,
        at: s1_protocol::model::Timestamp,
    ) -> StoreResult<Option<(u64, ThreadEvent)>> {
        self.save_checkpoint_event(checkpoint, at, true)
    }

    fn save_checkpoint_event(
        &self,
        checkpoint: &Checkpoint,
        at: s1_protocol::model::Timestamp,
        keep_ready: bool,
    ) -> StoreResult<Option<(u64, ThreadEvent)>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let query = format!("{SELECT} WHERE thread_id = ?1 AND ordinal = ?2");
        let key = params![checkpoint.thread_id.as_str(), checkpoint.ordinal];
        if keep_ready
            && tx
                .query_row(&query, key, checkpoint_from_row)
                .optional()?
                .is_some_and(|(saved, _)| {
                    saved.status == CheckpointStatus::Ready && saved.turn_id == checkpoint.turn_id
                })
        {
            return Ok(None);
        }
        upsert(&tx, checkpoint)?;
        let saved = tx.query_row(&query, key, checkpoint_from_row)?;
        let event = ThreadEvent::Checkpoint {
            checkpoint: with_files(saved)?,
        };
        let seq = next_seq(&tx, &checkpoint.thread_id)?;
        insert_event(&tx, &checkpoint.thread_id, seq, &event, at)?;
        bump_thread(&tx, &checkpoint.thread_id, seq, at)?;
        tx.commit()?;
        Ok(Some((seq, event)))
    }

    pub fn checkpoint(&self, thread: &ThreadId, ordinal: u32) -> StoreResult<Option<Checkpoint>> {
        self.lock()
            .query_row(
                &format!("{SELECT} WHERE thread_id = ?1 AND ordinal = ?2"),
                params![thread.as_str(), ordinal],
                checkpoint_from_row,
            )
            .optional()?
            .map(with_files)
            .transpose()
    }

    pub fn checkpoints(&self, thread: &ThreadId) -> StoreResult<Vec<Checkpoint>> {
        let rows: Vec<(Checkpoint, String)> = {
            let conn = self.lock();
            let mut stmt =
                conn.prepare(&format!("{SELECT} WHERE thread_id = ?1 ORDER BY ordinal"))?;
            stmt.query_map([thread.as_str()], checkpoint_from_row)?
                .collect::<Result<_, _>>()?
        };
        rows.into_iter().map(with_files).collect()
    }

    pub fn checkpoint_cleanups(&self) -> StoreResult<Vec<CheckpointCleanup>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT thread_id, worktree_path, workspace_root FROM checkpoint_cleanups
             ORDER BY thread_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CheckpointCleanup {
                thread_id: ThreadId::from_raw(r.get::<_, String>(0)?),
                worktree_path: r.get(1)?,
                workspace_root: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn finish_checkpoint_cleanup(&self, thread: &ThreadId) -> StoreResult<()> {
        self.lock().execute(
            "DELETE FROM checkpoint_cleanups WHERE thread_id = ?1",
            [thread.as_str()],
        )?;
        Ok(())
    }

    pub fn turn_ordinal(&self, turn: &TurnId) -> StoreResult<(ThreadId, u32)> {
        self.lock()
            .query_row(
                "SELECT t.thread_id,
                    (SELECT COUNT(*) FROM turns o
                     WHERE o.thread_id = t.thread_id AND o.rowid <= t.rowid
                       AND o.rolled_back_at IS NULL)
                 FROM turns t WHERE t.turn_id = ?1",
                [turn.as_str()],
                |r| Ok((ThreadId::from_raw(r.get::<_, String>(0)?), r.get(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound("turn"))
    }

    pub fn turns_missing_checkpoints(&self) -> StoreResult<Vec<TurnId>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT t.turn_id FROM turns t
             WHERE t.ended_at IS NOT NULL
               AND t.rolled_back_at IS NULL
               AND t.rowid = (SELECT MAX(rowid) FROM turns
                              WHERE thread_id = t.thread_id AND rolled_back_at IS NULL)
               AND EXISTS (SELECT 1 FROM checkpoints c WHERE c.thread_id = t.thread_id)
               AND NOT EXISTS (SELECT 1 FROM checkpoints c
                               WHERE c.thread_id = t.thread_id AND c.turn_id = t.turn_id)",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .map(|r| r.map(TurnId::from_raw))
            .collect::<Result<_, _>>()?)
    }
}
