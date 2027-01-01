use s1_protocol::ids::TaskId;
use s1_protocol::item::DelegationStatus;
use s1_protocol::model_selection::ModelSelection;
use s1_protocol::task::Isolation;
use s1_protocol::workstream::{Workstream, WorkstreamChange};

use super::tasks::{COLUMNS, read_task};
use super::threads::read_thread;
use super::workstream_folder::{ChangeKind, NewChange, Writer, record};
use super::*;
use crate::mcp::tools::tasks::Role;

fn selection(model: Option<&ModelSelection>) -> StoreResult<Option<String>> {
    Ok(model.map(serde_json::to_string).transpose()?)
}

pub(super) fn write(conn: &Connection, id: &ThreadId, stream: &Workstream) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO workstreams(thread_id, icon, color, child_model, fallback_model,
            child_permission, child_limit, paused, auto_memory, work_models, goal)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(thread_id) DO UPDATE SET icon=excluded.icon, color=excluded.color,
            child_model=excluded.child_model, fallback_model=excluded.fallback_model,
            child_permission=excluded.child_permission, child_limit=excluded.child_limit,
            paused=excluded.paused, auto_memory=excluded.auto_memory,
            work_models=excluded.work_models, goal=excluded.goal",
        params![
            id.as_str(),
            stream.look.icon,
            stream.look.color.map(|color| color.as_str()),
            selection(stream.child_model.as_ref())?,
            selection(stream.fallback_model.as_ref())?,
            stream.child_permission.as_str(),
            stream.child_limit,
            stream.paused,
            stream.auto_memory,
            serde_json::to_string(&stream.work_models)?,
            stream.goal,
        ],
    )?;
    Ok(())
}

pub(super) fn advance(conn: &Connection, id: &ThreadId) -> StoreResult<u64> {
    conn.query_row(
        "UPDATE workstreams SET revision = revision + 1 WHERE thread_id = ?1 RETURNING revision",
        [id.as_str()],
        |r| r.unsigned(0),
    )
    .optional()?
    .ok_or(StoreError::NotFound("workstream"))
}

pub(super) fn revision(conn: &Connection, id: &ThreadId) -> StoreResult<u64> {
    conn.query_row(
        "SELECT revision FROM workstreams WHERE thread_id = ?1",
        [id.as_str()],
        |r| r.unsigned(0),
    )
    .optional()?
    .ok_or(StoreError::NotFound("workstream"))
}

pub(crate) struct Fallback {
    pub primary: ModelSelection,
    pub until: Option<Timestamp>,
}

#[derive(Default)]
pub(crate) struct Claims {
    pub ready: Vec<DelegatedTask>,
    pub closer: Vec<ThreadId>,
}

impl Store {
    pub(crate) fn change_workstream(
        &self,
        id: &ThreadId,
        change: &WorkstreamChange,
        writer: Writer<'_>,
    ) -> StoreResult<ThreadSummary> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut thread = read_thread(&tx, id)?;
        let stream = thread
            .workstream
            .as_mut()
            .ok_or(StoreError::NotFound("workstream"))?;
        let goal = stream.goal.clone();
        stream.apply(change);
        write(&tx, id, stream)?;
        stream.revision = if stream.goal == goal {
            advance(&tx, id)?
        } else {
            let change = NewChange {
                kind: ChangeKind::Goal,
                path: "",
                text: stream.goal.as_deref().unwrap_or_default(),
                before: goal.as_deref(),
                after: stream.goal.as_deref(),
            };
            record(&tx, id, &change, writer, s1_protocol::model::now_ms())?
        };
        tx.commit()?;
        Ok(thread)
    }

    pub(crate) fn went_on(&self, project: &ThreadId) -> StoreResult<u32> {
        Ok(self.conn.locked().query_row(
            "SELECT went_on FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn goes_on(&self, project: &ThreadId) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET went_on = went_on + 1 WHERE thread_id = ?1",
            [project.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn parents_with_queued_children(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT DISTINCT parent_thread_id FROM delegated_tasks
             WHERE status = 'queued' AND remote_child IS NULL",
            [],
        )
    }

    pub(crate) fn open_local_children(&self, parent: &ThreadId) -> StoreResult<usize> {
        Ok(open_children(&self.conn.locked(), parent)?.len())
    }

    pub(crate) fn claim_ready_children(
        &self,
        parent: &ThreadId,
        strained: bool,
        at: Timestamp,
    ) -> StoreResult<Claims> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let thread = read_thread(&tx, parent)?;
        let Some(stream) = thread.workstream.filter(|stream| !stream.paused) else {
            return Ok(Claims::default());
        };
        let scratch: bool = tx.query_row(
            "SELECT kind = ?2 FROM projects WHERE project_id = ?1",
            params![thread.project_id.as_str(), ProjectKind::Scratch.as_str()],
            |r| r.get(0),
        )?;
        let edits_in_place = |task: &DelegatedTask| {
            (scratch || task.isolation == Isolation::Shared)
                && task.interaction_mode != InteractionMode::Plan
                && !matches!(
                    task.role.as_deref().and_then(Role::parse),
                    Some(Role::Research | Role::Review)
                )
        };
        let (queued, active): (Vec<_>, Vec<_>) = open_children(&tx, parent)?
            .into_iter()
            .partition(DelegatedTask::is_queued);
        let limit = if strained { 1 } else { stream.child_limit };
        let mut room = (limit as usize).saturating_sub(active.len());
        let mut editing = active.iter().any(edits_in_place);
        let mut ready = Vec::new();
        for task in queued {
            if room == 0 {
                break;
            }
            if !task.after.is_empty() && !all_completed(&tx, &task.after)? {
                continue;
            }
            if edits_in_place(&task) {
                if editing {
                    continue;
                }
                editing = true;
            }
            room -= 1;
            ready.push(claim(&tx, task, at)?);
        }
        let closer = row::ids(
            &tx,
            "UPDATE delegated_tasks SET updated_at = ?2
             WHERE parent_thread_id = ?1 AND status = 'queued' AND child_thread_id IS NOT NULL
               AND EXISTS(SELECT 1 FROM delegated_tasks done
                WHERE done.completed_at >= delegated_tasks.updated_at
                  AND done.task_id IN (SELECT value FROM json_each(delegated_tasks.after)))
             RETURNING child_thread_id",
            params![parent.as_str(), at],
        )?;
        tx.commit()?;
        Ok(Claims { ready, closer })
    }

    pub(crate) fn mark_quiet(&self, task: &TaskId, at: Option<Timestamp>) -> StoreResult<bool> {
        Ok(self.conn.locked().execute(
            "UPDATE delegated_tasks SET quiet_at = ?2
             WHERE task_id = ?1 AND (quiet_at IS NULL) != (?2 IS NULL)",
            params![task.as_str(), at],
        )? == 1)
    }

    pub(crate) fn last_event_at(&self, thread: &ThreadId) -> StoreResult<Option<Timestamp>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT created_at FROM thread_events WHERE thread_id = ?1 ORDER BY seq DESC LIMIT 1",
                [thread.as_str()],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub(crate) fn last_context(
        &self,
        thread: &ThreadId,
    ) -> StoreResult<Option<(TurnId, Timestamp, u64)>> {
        let latest: Option<(TurnId, Option<Timestamp>, Option<i64>)> = self
            .conn
            .locked()
            .query_row(
                "SELECT turn_id, ended_at, context_tokens FROM turns
                 WHERE thread_id = ?1 AND rolled_back_at IS NULL
                 ORDER BY started_at DESC, rowid DESC LIMIT 1",
                [thread.as_str()],
                |r| Ok((r.id(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(latest
            .and_then(|(turn, ended, tokens)| Some((turn, ended?, u64::try_from(tokens?).ok()?))))
    }

    pub(crate) fn claim_queued_child(
        &self,
        child: &ThreadId,
        at: Timestamp,
    ) -> StoreResult<Option<DelegatedTask>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let task = tx
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM delegated_tasks WHERE child_thread_id = ?1
                     AND status = 'queued' AND remote_child IS NULL"
                ),
                [child.as_str()],
                read_task,
            )
            .optional()?;
        let claimed = task.map(|task| claim(&tx, task, at)).transpose()?;
        tx.commit()?;
        Ok(claimed)
    }
}

fn open_children(conn: &Connection, parent: &ThreadId) -> StoreResult<Vec<DelegatedTask>> {
    row::list(
        conn,
        &format!(
            "SELECT {COLUMNS} FROM delegated_tasks WHERE parent_thread_id = ?1
             AND completed_at IS NULL AND remote_child IS NULL AND isolation != 'cloud'
             ORDER BY created_at, rowid"
        ),
        [parent.as_str()],
        read_task,
    )
}

fn all_completed(conn: &Connection, tasks: &[TaskId]) -> StoreResult<bool> {
    let ids = serde_json::to_string(tasks)?;
    let completed: i64 = conn.query_row(
        "SELECT count(*) FROM delegated_tasks
         WHERE status = 'completed' AND task_id IN (SELECT value FROM json_each(?1))",
        [ids],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(completed).is_ok_and(|count| count == tasks.len()))
}

fn claim(conn: &Connection, task: DelegatedTask, at: Timestamp) -> StoreResult<DelegatedTask> {
    conn.execute(
        "UPDATE delegated_tasks SET status = 'starting', updated_at = ?2 WHERE task_id = ?1",
        params![task.task_id.as_str(), at],
    )?;
    Ok(DelegatedTask {
        status: DelegationStatus::Starting,
        updated_at: at,
        ..task
    })
}

pub(super) fn root_of(conn: &Connection, thread: &ThreadId) -> StoreResult<Option<ThreadId>> {
    Ok(conn
        .prepare_cached(
            "WITH RECURSIVE above(thread_id, depth) AS (
                SELECT ?1, 0
                UNION SELECT t.parent_thread_id, above.depth + 1
                FROM threads t JOIN above ON t.thread_id = above.thread_id
                WHERE t.parent_thread_id IS NOT NULL AND above.depth < 32)
             SELECT w.thread_id FROM workstreams w JOIN above USING(thread_id)
             ORDER BY above.depth LIMIT 1",
        )?
        .query_row([thread.as_str()], |r| r.id(0))
        .optional()?)
}

impl Store {
    pub(crate) fn workstream_root(&self, thread: &ThreadId) -> StoreResult<Option<ThreadId>> {
        root_of(&self.conn.locked(), thread)
    }

    pub(crate) fn workstream_ids(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT w.thread_id FROM workstreams w JOIN threads t USING(thread_id)
             WHERE t.archived_at IS NULL ORDER BY w.rowid",
            [],
        )
    }

    pub(crate) fn fallback(&self, thread: &ThreadId) -> StoreResult<Option<Fallback>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT selection, until FROM workstream_fallbacks WHERE thread_id = ?1",
                [thread.as_str()],
                |r| {
                    Ok(Fallback {
                        primary: r.json(0)?,
                        until: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub(crate) fn set_fallback(
        &self,
        thread: &ThreadId,
        fallback: Option<&Fallback>,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        match fallback {
            Some(fallback) => conn.execute(
                "INSERT OR REPLACE INTO workstream_fallbacks(thread_id, selection, until)
                 VALUES(?1, ?2, ?3)",
                params![
                    thread.as_str(),
                    serde_json::to_string(&fallback.primary)?,
                    fallback.until
                ],
            )?,
            None => conn.execute(
                "DELETE FROM workstream_fallbacks WHERE thread_id = ?1",
                [thread.as_str()],
            )?,
        };
        Ok(())
    }
}
