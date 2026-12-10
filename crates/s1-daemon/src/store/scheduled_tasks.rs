use rusqlite::{Connection, OptionalExtension, Row, params};
use s1_protocol::event::StopReason;
use s1_protocol::ids::{ClientMsgId, ProjectId, ScheduledRunId, ScheduledTaskId, ThreadId, TurnId};
use s1_protocol::model::Timestamp;
use s1_protocol::schedule::{
    ScheduledRunStatus, ScheduledTaskRunSummary, ScheduledTaskSummary, TaskSchedule,
};

use super::row::RowExt;
use super::{Store, StoreError, StoreResult};
use crate::sync::LockExt;

const TASK_COLUMNS: &str = "task_id, project_id, thread_id, title, prompt, schedule_json, timezone,
    enabled, fresh_session, client_request_id, next_run_at, last_scheduled_for, last_run_at,
    last_status, last_thread_id, last_error, created_at, updated_at";

const RUN_COLUMNS: &str =
    "run_id, task_id, scheduled_for, started_at, ended_at, status, thread_id, turn_id, error";

#[derive(Clone, Debug)]
pub struct NewScheduledTask {
    pub project_id: ProjectId,
    pub thread_id: Option<ThreadId>,
    pub title: String,
    pub prompt: String,
    pub schedule: TaskSchedule,
    pub timezone: String,
    pub enabled: bool,
    pub fresh_session: bool,
    pub client_request_id: Option<String>,
    pub next_run_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Default)]
pub struct ScheduledTaskUpdate {
    pub thread_id: Option<Option<ThreadId>>,
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<TaskSchedule>,
    pub timezone: Option<String>,
    pub enabled: Option<bool>,
    pub fresh_session: Option<bool>,
    pub next_run_at: Option<Option<Timestamp>>,
}

fn read_task(row: &Row<'_>) -> rusqlite::Result<ScheduledTaskSummary> {
    Ok(ScheduledTaskSummary {
        task_id: row.id(0)?,
        project_id: row.id(1)?,
        thread_id: row.id_opt(2)?,
        title: row.get(3)?,
        prompt: row.get(4)?,
        schedule: row.json(5)?,
        timezone: row.get(6)?,
        enabled: row.get(7)?,
        fresh_session: row.get(8)?,
        client_request_id: row.get(9)?,
        next_run_at: row.get(10)?,
        last_scheduled_for: row.get(11)?,
        last_run_at: row.get(12)?,
        last_status: row.parsed_opt(13, ScheduledRunStatus::parse)?,
        last_thread_id: row.id_opt(14)?,
        last_error: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

fn read_run(row: &Row<'_>) -> rusqlite::Result<ScheduledTaskRunSummary> {
    Ok(ScheduledTaskRunSummary {
        run_id: row.id(0)?,
        task_id: row.id(1)?,
        scheduled_for: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        status: row.parsed(5, ScheduledRunStatus::parse)?,
        thread_id: row.id_opt(6)?,
        turn_id: row.id_opt(7)?,
        error: row.get(8)?,
    })
}

fn get_task_in(
    conn: &Connection,
    task_id: &ScheduledTaskId,
) -> StoreResult<Option<ScheduledTaskSummary>> {
    Ok(conn
        .query_row(
            &format!("SELECT {TASK_COLUMNS} FROM scheduled_tasks WHERE task_id = ?1"),
            [task_id.as_str()],
            read_task,
        )
        .optional()?)
}

fn get_by_request_in(
    conn: &Connection,
    project_id: &ProjectId,
    client_request_id: &str,
) -> StoreResult<Option<ScheduledTaskSummary>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {TASK_COLUMNS} FROM scheduled_tasks
                 WHERE project_id = ?1 AND client_request_id = ?2"
            ),
            [project_id.as_str(), client_request_id],
            read_task,
        )
        .optional()?)
}

pub fn stop_reason_to_status(stop: StopReason) -> (ScheduledRunStatus, Option<&'static str>) {
    match stop {
        StopReason::EndTurn
        | StopReason::MaxTokens
        | StopReason::MaxTurnRequests
        | StopReason::Refusal => (ScheduledRunStatus::Succeeded, None),
        StopReason::Cancelled => (ScheduledRunStatus::Cancelled, None),
        StopReason::Failed => (ScheduledRunStatus::Failed, Some("turn_failed")),
    }
}

fn next_available_slot(
    conn: &Connection,
    task_id: &ScheduledTaskId,
    avoid: Option<Timestamp>,
    at: Timestamp,
) -> StoreResult<Timestamp> {
    let mut candidate = at;
    loop {
        let taken: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM scheduled_task_runs WHERE task_id = ?1 AND scheduled_for = ?2)",
            params![task_id.as_str(), candidate],
            |row| row.get(0),
        )?;
        if !taken && avoid != Some(candidate) {
            return Ok(candidate);
        }
        let Some(next) = candidate.checked_add(1) else {
            return Ok(candidate);
        };
        candidate = next;
    }
}

impl Store {
    pub fn scheduled_task(&self, task_id: &ScheduledTaskId) -> StoreResult<ScheduledTaskSummary> {
        get_task_in(&self.conn.locked(), task_id)?.ok_or(StoreError::NotFound("scheduled_task"))
    }

    pub fn scheduled_task_by_client_request(
        &self,
        project_id: &ProjectId,
        client_request_id: &str,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        get_by_request_in(&self.conn.locked(), project_id, client_request_id)
    }

    pub fn scheduled_tasks(
        &self,
        project_id: Option<&ProjectId>,
        thread_id: Option<&ThreadId>,
        task_id: Option<&ScheduledTaskId>,
    ) -> StoreResult<Vec<ScheduledTaskSummary>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {TASK_COLUMNS} FROM scheduled_tasks
                 WHERE (?1 IS NULL OR project_id = ?1)
                   AND (?2 IS NULL OR thread_id = ?2)
                   AND (?3 IS NULL OR task_id = ?3)
                 ORDER BY created_at, rowid"
            ),
            params![
                project_id.map(ProjectId::as_str),
                thread_id.map(ThreadId::as_str),
                task_id.map(ScheduledTaskId::as_str),
            ],
            read_task,
        )
    }

    pub fn enabled_scheduled_tasks(&self) -> StoreResult<Vec<ScheduledTaskSummary>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {TASK_COLUMNS} FROM scheduled_tasks
                 WHERE enabled = 1
                 ORDER BY next_run_at, created_at, rowid"
            ),
            [],
            read_task,
        )
    }

    pub fn due_scheduled_tasks(&self, now: Timestamp) -> StoreResult<Vec<ScheduledTaskSummary>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {TASK_COLUMNS} FROM scheduled_tasks
                 WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?1
                 ORDER BY next_run_at, created_at, rowid"
            ),
            [now],
            read_task,
        )
    }

    pub fn create_scheduled_task(
        &self,
        new: NewScheduledTask,
        at: Timestamp,
    ) -> StoreResult<(ScheduledTaskSummary, bool)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if let Some(req_id) = new.client_request_id.as_deref()
            && let Some(existing) = get_by_request_in(&tx, &new.project_id, req_id)?
        {
            return Ok((existing, false));
        }
        let task = ScheduledTaskSummary {
            task_id: ScheduledTaskId::new(),
            project_id: new.project_id,
            thread_id: new.thread_id,
            title: new.title,
            prompt: new.prompt,
            schedule: new.schedule,
            timezone: new.timezone,
            enabled: new.enabled,
            fresh_session: new.fresh_session,
            client_request_id: new.client_request_id,
            next_run_at: new.next_run_at,
            last_scheduled_for: None,
            last_run_at: None,
            last_status: None,
            last_thread_id: None,
            last_error: None,
            created_at: at,
            updated_at: at,
        };
        tx.execute(
            &format!(
                "INSERT INTO scheduled_tasks ({TASK_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"
            ),
            params![
                task.task_id.as_str(),
                task.project_id.as_str(),
                task.thread_id.as_ref().map(ThreadId::as_str),
                task.title,
                task.prompt,
                serde_json::to_string(&task.schedule)?,
                task.timezone,
                task.enabled,
                task.fresh_session,
                task.client_request_id,
                task.next_run_at,
                task.last_scheduled_for,
                task.last_run_at,
                task.last_status.map(ScheduledRunStatus::as_str),
                task.last_thread_id.as_ref().map(ThreadId::as_str),
                task.last_error,
                task.created_at,
                task.updated_at,
            ],
        )?;
        tx.commit()?;
        Ok((task, true))
    }

    pub fn update_scheduled_task(
        &self,
        task_id: &ScheduledTaskId,
        patch: ScheduledTaskUpdate,
        at: Timestamp,
    ) -> StoreResult<ScheduledTaskSummary> {
        let schedule_json = patch
            .schedule
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE scheduled_tasks SET
                thread_id = CASE WHEN ?2 THEN ?3 ELSE thread_id END,
                title = COALESCE(?4, title),
                prompt = COALESCE(?5, prompt),
                schedule_json = COALESCE(?6, schedule_json),
                timezone = COALESCE(?7, timezone),
                enabled = COALESCE(?8, enabled),
                fresh_session = COALESCE(?9, fresh_session),
                next_run_at = CASE WHEN ?10 THEN ?11 ELSE next_run_at END,
                updated_at = ?12
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                patch.thread_id.is_some(),
                patch
                    .thread_id
                    .as_ref()
                    .and_then(|value| value.as_ref())
                    .map(ThreadId::as_str),
                patch.title,
                patch.prompt,
                schedule_json,
                patch.timezone,
                patch.enabled,
                patch.fresh_session,
                patch.next_run_at.is_some(),
                patch.next_run_at.flatten(),
                at,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("scheduled_task"));
        }
        let updated = get_task_in(&tx, task_id)?.ok_or(StoreError::NotFound("scheduled_task"))?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn delete_scheduled_task(
        &self,
        task_id: &ScheduledTaskId,
        at: Timestamp,
    ) -> StoreResult<(ScheduledTaskSummary, Vec<(ThreadId, ScheduledRunId)>)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let task = get_task_in(&tx, task_id)?.ok_or(StoreError::NotFound("scheduled_task"))?;
        let active_runs: Vec<(ThreadId, ScheduledRunId)> = super::row::list(
            &tx,
            "SELECT thread_id, run_id FROM scheduled_task_runs
             WHERE task_id = ?1 AND status IN ('pending', 'running') AND thread_id IS NOT NULL",
            [task_id.as_str()],
            |row| Ok((row.id(0)?, row.id(1)?)),
        )?;
        tx.execute(
            "UPDATE scheduled_task_runs SET status = 'cancelled', ended_at = ?2
             WHERE task_id = ?1 AND status IN ('pending', 'running')",
            params![task_id.as_str(), at],
        )?;
        tx.execute(
            "DELETE FROM scheduled_tasks WHERE task_id = ?1",
            [task_id.as_str()],
        )?;
        tx.commit()?;
        Ok((task, active_runs))
    }

    pub fn set_scheduled_task_next_run(
        &self,
        task_id: &ScheduledTaskId,
        next_run_at: Option<Timestamp>,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE scheduled_tasks SET next_run_at = ?2, updated_at = ?3
             WHERE task_id = ?1 AND next_run_at IS NOT ?2",
            params![task_id.as_str(), next_run_at, at],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let task = get_task_in(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn set_scheduled_task_next_run_after_rollback(
        &self,
        task_id: &ScheduledTaskId,
        next_run_at: Option<Timestamp>,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let Some(existing) = get_task_in(&tx, task_id)? else {
            return Ok(None);
        };
        let resolved = match (next_run_at, &existing.schedule) {
            (Some(candidate), TaskSchedule::Interval { .. }) => Some(next_available_slot(
                &tx,
                task_id,
                existing.last_scheduled_for,
                candidate,
            )?),
            (other, _) => other,
        };
        if existing.next_run_at == resolved {
            return Ok(None);
        }
        tx.execute(
            "UPDATE scheduled_tasks SET next_run_at = ?2, updated_at = ?3
             WHERE task_id = ?1",
            params![task_id.as_str(), resolved, at],
        )?;
        let task = get_task_in(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn claim_due_run(
        &self,
        task_id: &ScheduledTaskId,
        scheduled_for: Timestamp,
        next_run_at: Option<Timestamp>,
        disable_task: bool,
        at: Timestamp,
    ) -> StoreResult<Option<(ScheduledTaskSummary, ScheduledTaskRunSummary)>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let Some(existing) = get_task_in(&tx, task_id)? else {
            return Ok(None);
        };
        if !existing.enabled {
            return Ok(None);
        }
        let run = ScheduledTaskRunSummary {
            run_id: ScheduledRunId::new(),
            task_id: task_id.clone(),
            scheduled_for,
            started_at: Some(at),
            ended_at: None,
            status: ScheduledRunStatus::Pending,
            thread_id: existing.thread_id.clone(),
            turn_id: None,
            error: None,
        };
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO scheduled_task_runs
                (run_id, task_id, scheduled_for, started_at, status, thread_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                run.run_id.as_str(),
                run.task_id.as_str(),
                run.scheduled_for,
                run.started_at,
                run.status.as_str(),
                run.thread_id.as_ref().map(ThreadId::as_str),
            ],
        )?;
        if inserted == 0 {
            tx.execute(
                "UPDATE scheduled_tasks SET
                    next_run_at = ?2,
                    enabled = CASE WHEN ?3 THEN 0 ELSE enabled END,
                    last_scheduled_for = COALESCE(last_scheduled_for, ?4),
                    updated_at = ?5
                 WHERE task_id = ?1",
                params![
                    task_id.as_str(),
                    next_run_at,
                    disable_task,
                    scheduled_for,
                    at
                ],
            )?;
            tx.commit()?;
            return Ok(None);
        }
        tx.execute(
            "UPDATE scheduled_tasks SET
                next_run_at = ?2,
                enabled = CASE WHEN ?3 THEN 0 ELSE enabled END,
                last_scheduled_for = ?4,
                last_run_at = ?5,
                last_status = ?6,
                last_error = NULL,
                updated_at = ?5
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                next_run_at,
                disable_task,
                scheduled_for,
                at,
                ScheduledRunStatus::Pending.as_str(),
            ],
        )?;
        let updated = get_task_in(&tx, task_id)?.ok_or(StoreError::NotFound("scheduled_task"))?;
        tx.commit()?;
        Ok(Some((updated, run)))
    }

    pub fn record_missed_run(
        &self,
        task_id: &ScheduledTaskId,
        scheduled_for: Timestamp,
        next_run_at: Option<Timestamp>,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let Some(existing) = get_task_in(&tx, task_id)? else {
            return Ok(None);
        };
        if !existing.enabled {
            return Ok(None);
        }
        let run_id = ScheduledRunId::new();
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO scheduled_task_runs
                (run_id, task_id, scheduled_for, started_at, ended_at, status)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
            params![
                run_id.as_str(),
                task_id.as_str(),
                scheduled_for,
                at,
                ScheduledRunStatus::Missed.as_str(),
            ],
        )?;
        if inserted == 0 {
            tx.execute(
                "UPDATE scheduled_tasks SET next_run_at = ?2, updated_at = ?3 WHERE task_id = ?1",
                params![task_id.as_str(), next_run_at, at],
            )?;
            let task = get_task_in(&tx, task_id)?;
            tx.commit()?;
            return Ok(task);
        }
        tx.execute(
            "UPDATE scheduled_tasks SET
                next_run_at = ?2,
                last_scheduled_for = ?3,
                last_status = ?4,
                last_error = NULL,
                updated_at = ?5
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                next_run_at,
                scheduled_for,
                ScheduledRunStatus::Missed.as_str(),
                at,
            ],
        )?;
        let task = get_task_in(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn create_manual_run(
        &self,
        task_id: &ScheduledTaskId,
        at: Timestamp,
    ) -> StoreResult<(ScheduledTaskSummary, ScheduledTaskRunSummary)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let task = get_task_in(&tx, task_id)?.ok_or(StoreError::NotFound("scheduled_task"))?;
        let scheduled_for = next_available_slot(&tx, &task.task_id, task.next_run_at, at)?;
        let run = ScheduledTaskRunSummary {
            run_id: ScheduledRunId::new(),
            task_id: task.task_id.clone(),
            scheduled_for,
            started_at: Some(at),
            ended_at: None,
            status: ScheduledRunStatus::Pending,
            thread_id: task.thread_id.clone(),
            turn_id: None,
            error: None,
        };
        tx.execute(
            "INSERT INTO scheduled_task_runs
                (run_id, task_id, scheduled_for, started_at, status, thread_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                run.run_id.as_str(),
                run.task_id.as_str(),
                run.scheduled_for,
                run.started_at,
                run.status.as_str(),
                run.thread_id.as_ref().map(ThreadId::as_str),
            ],
        )?;
        tx.execute(
            "UPDATE scheduled_tasks SET
                last_run_at = ?2,
                last_status = ?3,
                last_error = NULL,
                updated_at = ?2
             WHERE task_id = ?1",
            params![task_id.as_str(), at, ScheduledRunStatus::Pending.as_str()],
        )?;
        let updated = get_task_in(&tx, task_id)?.ok_or(StoreError::NotFound("scheduled_task"))?;
        tx.commit()?;
        Ok((updated, run))
    }

    pub fn update_run_dispatched(
        &self,
        run_id: &ScheduledRunId,
        task_id: &ScheduledTaskId,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        save_task_thread: bool,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE scheduled_task_runs SET
                status = ?2,
                started_at = COALESCE(started_at, ?3),
                thread_id = ?4,
                turn_id = ?5
             WHERE run_id = ?1 AND status IN ('pending', 'running')",
            params![
                run_id.as_str(),
                ScheduledRunStatus::Running.as_str(),
                at,
                thread_id.as_str(),
                turn_id.as_str(),
            ],
        )?;
        if changed == 0 {
            tx.commit()?;
            return Ok(None);
        }
        let terminal: Option<(Option<StopReason>, Option<Timestamp>)> = tx
            .query_row(
                "SELECT stop_reason, ended_at FROM turns WHERE turn_id = ?1",
                [turn_id.as_str()],
                |r| {
                    Ok((
                        r.parsed_opt(0, StopReason::parse)?,
                        r.get::<_, Option<Timestamp>>(1)?,
                    ))
                },
            )
            .optional()?;
        let (final_status, final_error, final_updated_at) = match terminal {
            Some((stop, Some(ended_at))) => {
                let (status, error) = match stop {
                    Some(stop) => stop_reason_to_status(stop),
                    None => (ScheduledRunStatus::Failed, Some("turn_failed")),
                };
                tx.execute(
                    "UPDATE scheduled_task_runs SET
                        status = ?2,
                        ended_at = ?3,
                        error = ?4
                     WHERE run_id = ?1",
                    params![run_id.as_str(), status.as_str(), ended_at, error],
                )?;
                (status, error, ended_at)
            }
            _ => (ScheduledRunStatus::Running, None, at),
        };
        tx.execute(
            "UPDATE scheduled_tasks SET
                thread_id = CASE WHEN ?2 AND thread_id IS NULL THEN ?3 ELSE thread_id END,
                last_thread_id = ?3,
                last_status = ?4,
                last_error = ?5,
                updated_at = ?6
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                save_task_thread,
                thread_id.as_str(),
                final_status.as_str(),
                final_error,
                final_updated_at,
            ],
        )?;
        let task = get_task_in(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn fail_scheduled_run(
        &self,
        run_id: &ScheduledRunId,
        task_id: &ScheduledTaskId,
        error: &str,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE scheduled_task_runs SET status = ?2, ended_at = ?3, error = ?4
             WHERE run_id = ?1 AND status IN ('pending', 'running')",
            params![
                run_id.as_str(),
                ScheduledRunStatus::Failed.as_str(),
                at,
                error,
            ],
        )?;
        if changed == 0 {
            tx.commit()?;
            return Ok(None);
        }
        tx.execute(
            "UPDATE scheduled_tasks SET last_status = ?2, last_error = ?3, updated_at = ?4
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                ScheduledRunStatus::Failed.as_str(),
                error,
                at,
            ],
        )?;
        let task = get_task_in(&tx, task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn finish_scheduled_run(
        &self,
        run_id: &ScheduledRunId,
        status: ScheduledRunStatus,
        error: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let task_id: Option<ScheduledTaskId> = tx
            .query_row(
                "SELECT task_id FROM scheduled_task_runs
                 WHERE run_id = ?1 AND status IN ('pending', 'running')",
                [run_id.as_str()],
                |row| row.id(0),
            )
            .optional()?;
        let Some(task_id) = task_id else {
            tx.commit()?;
            return Ok(None);
        };
        tx.execute(
            "UPDATE scheduled_task_runs SET status = ?2, ended_at = ?3, error = ?4 WHERE run_id = ?1",
            params![run_id.as_str(), status.as_str(), at, error],
        )?;
        tx.execute(
            "UPDATE scheduled_tasks SET last_status = ?2, last_error = ?3, updated_at = ?4
             WHERE task_id = ?1",
            params![task_id.as_str(), status.as_str(), error, at],
        )?;
        let task = get_task_in(&tx, &task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn finish_scheduled_run_for_turn(
        &self,
        turn_id: &TurnId,
        status: ScheduledRunStatus,
        error: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<Option<ScheduledTaskSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let row: Option<(ScheduledRunId, ScheduledTaskId)> = tx
            .query_row(
                "SELECT run_id, task_id FROM scheduled_task_runs
                 WHERE turn_id = ?1 AND status IN ('pending', 'running')
                 ORDER BY started_at DESC LIMIT 1",
                [turn_id.as_str()],
                |r| Ok((r.id(0)?, r.id(1)?)),
            )
            .optional()?;
        let Some((run_id, task_id)) = row else {
            tx.commit()?;
            return Ok(None);
        };
        tx.execute(
            "UPDATE scheduled_task_runs SET status = ?2, ended_at = ?3, error = ?4 WHERE run_id = ?1",
            params![run_id.as_str(), status.as_str(), at, error],
        )?;
        tx.execute(
            "UPDATE scheduled_tasks SET last_status = ?2, last_error = ?3, updated_at = ?4
             WHERE task_id = ?1",
            params![task_id.as_str(), status.as_str(), error, at],
        )?;
        let task = get_task_in(&tx, &task_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn unfinished_scheduled_runs(&self) -> StoreResult<Vec<ScheduledTaskRunSummary>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {RUN_COLUMNS} FROM scheduled_task_runs
                 WHERE status IN ('pending', 'running')
                 ORDER BY scheduled_for, rowid"
            ),
            [],
            read_run,
        )
    }

    pub fn scheduled_runs(
        &self,
        task_id: Option<&ScheduledTaskId>,
        limit: usize,
    ) -> StoreResult<Vec<ScheduledTaskRunSummary>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {RUN_COLUMNS} FROM scheduled_task_runs
                 WHERE (?1 IS NULL OR task_id = ?1)
                 ORDER BY COALESCE(started_at, scheduled_for) DESC, rowid DESC
                 LIMIT ?2"
            ),
            params![task_id.map(ScheduledTaskId::as_str), limit as i64],
            read_run,
        )
    }

    pub fn turn_terminal_state(
        &self,
        turn_id: &TurnId,
    ) -> StoreResult<Option<(Option<StopReason>, Option<Timestamp>)>> {
        let row = self
            .conn
            .locked()
            .query_row(
                "SELECT stop_reason, ended_at FROM turns WHERE turn_id = ?1",
                [turn_id.as_str()],
                |r| {
                    Ok((
                        r.parsed_opt(0, StopReason::parse)?,
                        r.get::<_, Option<Timestamp>>(1)?,
                    ))
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn queued_or_delivered_turn(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
    ) -> StoreResult<Option<TurnId>> {
        let conn = self.conn.locked();
        let queued: Option<(String, String)> = conn
            .query_row(
                "SELECT queue_id, payload_json FROM thread_queue
                 WHERE thread_id = ?1 AND client_msg_id = ?2",
                params![thread_id.as_str(), client_msg_id.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((queue_id, json)) = queued {
            let value: serde_json::Value = serde_json::from_str(&json)?;
            let turn_id = value
                .get("turn_id")
                .and_then(|v| v.as_str())
                .map(TurnId::from_raw)
                .unwrap_or_else(|| TurnId::from_raw(queue_id));
            return Ok(Some(turn_id));
        }
        let delivered: Option<TurnId> = conn
            .query_row(
                "SELECT turn_id FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
                 AND json_extract(payload_json, '$.client_msg_id') = ?2",
                params![thread_id.as_str(), client_msg_id.as_str()],
                |r| r.id(0),
            )
            .optional()?;
        Ok(delivered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Store, ProjectId, ThreadId) {
        let store = Store::open_in_memory().unwrap();
        let project = store
            .create_project("/tmp/sched", "sched", None, 1)
            .unwrap();
        let thread = store
            .create_thread(
                crate::store::fixtures::new_thread(project.project_id.clone()),
                1,
            )
            .unwrap();
        (store, project.project_id, thread.thread_id)
    }

    #[test]
    fn crud_and_client_request_idempotency() {
        let (store, project_id, thread_id) = setup();
        let new = NewScheduledTask {
            project_id: project_id.clone(),
            thread_id: Some(thread_id.clone()),
            title: "Morning".into(),
            prompt: "Check repo".into(),
            schedule: TaskSchedule::Interval { every_ms: 60_000 },
            timezone: "UTC".into(),
            enabled: true,
            fresh_session: false,
            client_request_id: Some("req-1".into()),
            next_run_at: Some(61_000),
        };
        let (created, is_new) = store.create_scheduled_task(new.clone(), 10).unwrap();
        assert!(is_new);
        let (dup, dup_new) = store.create_scheduled_task(new, 20).unwrap();
        assert!(!dup_new);
        assert_eq!(dup.task_id, created.task_id);

        let updated = store
            .update_scheduled_task(
                &created.task_id,
                ScheduledTaskUpdate {
                    title: Some("Renamed".into()),
                    thread_id: Some(None),
                    ..Default::default()
                },
                30,
            )
            .unwrap();
        assert_eq!(updated.title, "Renamed");
        assert_eq!(updated.thread_id, None);
    }

    #[test]
    fn claim_due_run_deduplicates_identical_slot() {
        let (store, project_id, _) = setup();
        let (task, _) = store
            .create_scheduled_task(
                NewScheduledTask {
                    project_id,
                    thread_id: None,
                    title: "Once".into(),
                    prompt: "Run once".into(),
                    schedule: TaskSchedule::Once { run_at: 5_000 },
                    timezone: "UTC".into(),
                    enabled: true,
                    fresh_session: false,
                    client_request_id: None,
                    next_run_at: Some(5_000),
                },
                1_000,
            )
            .unwrap();
        let first = store
            .claim_due_run(&task.task_id, 5_000, None, true, 5_000)
            .unwrap();
        assert!(first.is_some());
        let after = store.scheduled_task(&task.task_id).unwrap();
        assert!(!after.enabled);
        assert_eq!(after.next_run_at, None);
        assert_eq!(after.last_scheduled_for, Some(5_000));

        store
            .update_scheduled_task(
                &task.task_id,
                ScheduledTaskUpdate {
                    enabled: Some(true),
                    next_run_at: Some(Some(5_000)),
                    ..Default::default()
                },
                5_500,
            )
            .unwrap();
        let second = store
            .claim_due_run(&task.task_id, 5_000, None, true, 5_500)
            .unwrap();
        assert!(second.is_none());
    }

    #[test]
    fn rollback_slot_avoids_existing_runs_and_update_dispatched_syncs_terminal_turn() {
        use s1_protocol::event::TurnTrigger;

        let (store, project_id, thread_id) = setup();
        let (task, _) = store
            .create_scheduled_task(
                NewScheduledTask {
                    project_id,
                    thread_id: Some(thread_id.clone()),
                    title: "Interval".into(),
                    prompt: "Ping".into(),
                    schedule: TaskSchedule::Interval { every_ms: 60_000 },
                    timezone: "UTC".into(),
                    enabled: true,
                    fresh_session: false,
                    client_request_id: None,
                    next_run_at: Some(160_000),
                },
                100_000,
            )
            .unwrap();
        let (_, run1) = store
            .claim_due_run(&task.task_id, 160_000, Some(220_000), false, 160_000)
            .unwrap()
            .unwrap();

        let turn_id = TurnId::new();
        store
            .start_turn(&thread_id, &turn_id, TurnTrigger::Scheduled, 160_000)
            .unwrap();
        store
            .end_turn(&turn_id, StopReason::Failed, Default::default(), 160_050)
            .unwrap();

        let dispatched = store
            .update_run_dispatched(
                &run1.run_id,
                &task.task_id,
                &thread_id,
                &turn_id,
                false,
                160_060,
            )
            .unwrap()
            .unwrap();
        assert_eq!(dispatched.last_status, Some(ScheduledRunStatus::Failed));
        assert_eq!(dispatched.last_error.as_deref(), Some("turn_failed"));
        let runs = store.scheduled_runs(Some(&task.task_id), 10).unwrap();
        assert_eq!(runs[0].status, ScheduledRunStatus::Failed);
        assert_eq!(runs[0].ended_at, Some(160_050));
        assert_eq!(runs[0].error.as_deref(), Some("turn_failed"));

        let (_, _manual) = store.create_manual_run(&task.task_id, 160_001).unwrap();
        let rolled_back = store
            .set_scheduled_task_next_run_after_rollback(&task.task_id, Some(160_000), 170_000)
            .unwrap()
            .unwrap();
        assert_eq!(rolled_back.next_run_at, Some(160_002));
    }
}
