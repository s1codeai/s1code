use rusqlite::{OptionalExtension, params};
use s1_protocol::checkpoint::CheckpointRollbackResult;
use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::model::Timestamp;

use super::{Store, StoreResult, bump_thread, insert_event, next_seq};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveTurn {
    pub turn_id: TurnId,
    pub agent_id: Option<String>,
    pub native_turn_id: Option<String>,
    pub fresh_context: bool,
    pub ended: bool,
}

impl Store {
    pub fn live_turns(&self, thread: &ThreadId) -> StoreResult<Vec<LiveTurn>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT turn_id, agent_id, native_turn_id, fresh_context, ended_at IS NOT NULL
             FROM turns WHERE thread_id = ?1 AND rolled_back_at IS NULL ORDER BY rowid",
        )?;
        let rows = stmt.query_map([thread.as_str()], |r| {
            Ok(LiveTurn {
                turn_id: TurnId::from_raw(r.get::<_, String>(0)?),
                agent_id: r.get(1)?,
                native_turn_id: r.get(2)?,
                fresh_context: r.get(3)?,
                ended: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_turn_cursor(&self, turn: &TurnId, native_id: &str) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE turns SET native_turn_id = ?2 WHERE turn_id = ?1",
            params![turn.as_str(), native_id],
        )?;
        Ok(())
    }

    pub fn resume_at(&self, thread: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT resume_at FROM threads WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_resume_at(&self, thread: &ThreadId, cursor: Option<&str>) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE threads SET resume_at = ?2 WHERE thread_id = ?1",
            params![thread.as_str(), cursor],
        )?;
        Ok(())
    }

    pub fn other_workspaces(&self, thread: &ThreadId) -> StoreResult<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT COALESCE(t.worktree_path, p.workspace_root)
             FROM threads t JOIN projects p ON p.project_id = t.project_id
             WHERE t.thread_id != ?1 AND t.archived_at IS NULL",
        )?;
        let rows = stmt.query_map([thread.as_str()], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn turn_prompt(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<CheckpointRollbackResult> {
        let payload: Option<String> = self
            .lock()
            .query_row(
                "SELECT payload_json FROM thread_items
                 WHERE thread_id = ?1 AND turn_id = ?2 AND kind = 'user_msg'
                 ORDER BY first_seq LIMIT 1",
                params![thread.as_str(), turn.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(payload) = payload else {
            return Ok(CheckpointRollbackResult::default());
        };
        let item: Item = serde_json::from_str(&payload)?;
        Ok(match item.body {
            ItemBody::UserMsg {
                text,
                attachments,
                context,
                ..
            } => CheckpointRollbackResult {
                prompt: Some(text),
                attachments,
                context,
            },
            _ => CheckpointRollbackResult::default(),
        })
    }

    pub fn roll_back(
        &self,
        thread: &ThreadId,
        keep: u32,
        cursor: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<(Vec<TurnId>, u64, ThreadEvent)> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        match cursor {
            Some(cursor) => tx.execute(
                "UPDATE threads SET resume_at = ?2 WHERE thread_id = ?1",
                params![thread.as_str(), cursor],
            )?,
            None => tx.execute(
                "UPDATE threads SET resume_at = NULL, agent_session_id = NULL WHERE thread_id = ?1",
                [thread.as_str()],
            )?,
        };
        let dropped: Vec<TurnId> = {
            let mut stmt = tx.prepare(
                "SELECT turn_id FROM turns WHERE thread_id = ?1 AND rolled_back_at IS NULL
                 ORDER BY rowid LIMIT -1 OFFSET ?2",
            )?;
            let rows = stmt.query_map(params![thread.as_str(), keep], |r| {
                r.get::<_, String>(0).map(TurnId::from_raw)
            })?;
            rows.collect::<Result<_, _>>()?
        };
        for turn in &dropped {
            tx.execute(
                "UPDATE turns SET rolled_back_at = ?2 WHERE turn_id = ?1",
                params![turn.as_str(), at],
            )?;
            tx.execute(
                "DELETE FROM thread_items WHERE thread_id = ?1 AND turn_id = ?2",
                params![thread.as_str(), turn.as_str()],
            )?;
        }
        tx.execute(
            "DELETE FROM checkpoints WHERE thread_id = ?1 AND ordinal > ?2",
            params![thread.as_str(), keep],
        )?;
        let event = ThreadEvent::RolledBack {
            turn_ids: dropped.clone(),
        };
        let seq = next_seq(&tx, thread)?;
        insert_event(&tx, thread, seq, &event, at)?;
        bump_thread(&tx, thread, seq, at)?;
        tx.commit()?;
        Ok((dropped, seq, event))
    }
}
