use s1_protocol::ids::RoutineId;
use s1_protocol::workstream::routine::{
    RoutineRun, RoutineRunStatus, RoutineSchedule, WorkstreamRoutine, WorkstreamRoutines,
};

use super::workstreams::{advance, revision};
use super::*;

const RUNS_SHOWN: u32 = 20;

pub(crate) struct NewRoutine<'a> {
    pub name: &'a str,
    pub prompt: &'a str,
    pub schedule: &'a RoutineSchedule,
    pub enabled: bool,
    pub quiet: bool,
    pub next_at: Option<Timestamp>,
}

pub(crate) struct DueRoutine {
    pub project: ThreadId,
    pub routine: WorkstreamRoutine,
}

pub(crate) struct OpenRun {
    pub run_id: i64,
    pub item: ItemId,
}

const ROUTINE: &str = "SELECT routine_id, name, prompt, schedule, enabled, quiet, r.thread_id,
    next_at, workstream_id FROM workstream_routines r";

fn read_routine(r: &Row<'_>) -> rusqlite::Result<WorkstreamRoutine> {
    Ok(WorkstreamRoutine {
        routine_id: r.id(0)?,
        name: r.get(1)?,
        prompt: r.get(2)?,
        schedule: r.json(3)?,
        enabled: r.get(4)?,
        quiet: r.get(5)?,
        thread_id: r.id_opt(6)?,
        next_at: r.get(7)?,
        runs: Vec::new(),
    })
}

fn runs(conn: &Connection, routine: &RoutineId) -> StoreResult<Vec<RoutineRun>> {
    row::list(
        conn,
        "SELECT at, status, summary FROM workstream_runs WHERE routine_id = ?1
         ORDER BY run_id DESC LIMIT ?2",
        params![routine.as_str(), RUNS_SHOWN],
        |r| {
            Ok(RoutineRun {
                at: r.get(0)?,
                status: r.parsed(1, RoutineRunStatus::parse)?,
                summary: r.get(2)?,
            })
        },
    )
}

impl Store {
    pub(crate) fn routines(&self, project: &ThreadId) -> StoreResult<WorkstreamRoutines> {
        let conn = self.conn.locked();
        let mut routines = row::list(
            &conn,
            &format!("{ROUTINE} WHERE workstream_id = ?1 ORDER BY created_at, rowid"),
            [project.as_str()],
            read_routine,
        )?;
        for routine in &mut routines {
            routine.runs = runs(&conn, &routine.routine_id)?;
        }
        Ok(WorkstreamRoutines {
            revision: revision(&conn, project)?,
            routines,
        })
    }

    pub(crate) fn routine(
        &self,
        project: &ThreadId,
        id: &RoutineId,
    ) -> StoreResult<WorkstreamRoutine> {
        self.conn
            .locked()
            .query_row(
                &format!("{ROUTINE} WHERE workstream_id = ?1 AND routine_id = ?2"),
                params![project.as_str(), id.as_str()],
                read_routine,
            )
            .optional()?
            .ok_or(StoreError::NotFound("routine"))
    }

    pub(crate) fn write_routine(
        &self,
        project: &ThreadId,
        id: &RoutineId,
        new: &NewRoutine<'_>,
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO workstream_routines(routine_id, workstream_id, name, prompt, schedule,
                enabled, quiet, next_at, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(routine_id) DO UPDATE SET name=excluded.name, prompt=excluded.prompt,
                schedule=excluded.schedule, enabled=excluded.enabled, quiet=excluded.quiet,
                next_at=excluded.next_at",
            params![
                id.as_str(),
                project.as_str(),
                new.name,
                new.prompt,
                serde_json::to_string(new.schedule)?,
                new.enabled,
                new.quiet,
                new.next_at,
                at,
            ],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_routine(&self, project: &ThreadId, id: &RoutineId) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "DELETE FROM workstream_routines WHERE workstream_id = ?1 AND routine_id = ?2",
            params![project.as_str(), id.as_str()],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn enabled_routines(&self) -> StoreResult<Vec<DueRoutine>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{ROUTINE} JOIN workstreams w ON w.thread_id = r.workstream_id
                 JOIN threads t ON t.thread_id = r.workstream_id
                 WHERE r.enabled AND NOT w.paused AND t.archived_at IS NULL
                 ORDER BY next_at"
            ),
            [],
            |r| {
                Ok(DueRoutine {
                    project: r.id(8)?,
                    routine: read_routine(r)?,
                })
            },
        )
    }

    pub(crate) fn schedule_routine(
        &self,
        id: &RoutineId,
        next_at: Option<Timestamp>,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstream_routines SET next_at = ?2 WHERE routine_id = ?1",
            params![id.as_str(), next_at],
        )?;
        Ok(())
    }

    pub(crate) fn give_routine_chat(&self, id: &RoutineId, thread: &ThreadId) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstream_routines SET thread_id = ?2 WHERE routine_id = ?1",
            params![id.as_str(), thread.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn add_run(
        &self,
        project: &ThreadId,
        id: &RoutineId,
        status: RoutineRunStatus,
        item: Option<&ItemId>,
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO workstream_runs(routine_id, item_id, status, at) VALUES(?1, ?2, ?3, ?4)",
            params![id.as_str(), item.map(ItemId::as_str), status.as_str(), at],
        )?;
        tx.execute(
            "DELETE FROM workstream_runs WHERE routine_id = ?1 AND run_id <= (
                SELECT run_id FROM workstream_runs WHERE routine_id = ?1
                ORDER BY run_id DESC LIMIT 1 OFFSET ?2)",
            params![id.as_str(), RUNS_SHOWN],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn quiet_routine_chat(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM workstream_routines WHERE thread_id = ?1 AND quiet)",
            [thread.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn open_runs(&self, thread: &ThreadId) -> StoreResult<Vec<OpenRun>> {
        row::list(
            &self.conn.locked(),
            "SELECT run_id, item_id FROM workstream_runs JOIN workstream_routines USING(routine_id)
             WHERE thread_id = ?1 AND status = 'running' AND item_id IS NOT NULL ORDER BY run_id",
            [thread.as_str()],
            |r| {
                Ok(OpenRun {
                    run_id: r.get(0)?,
                    item: r.id(1)?,
                })
            },
        )
    }

    pub(crate) fn finish_run(
        &self,
        project: &ThreadId,
        run: i64,
        status: RoutineRunStatus,
        summary: Option<&str>,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_runs SET status = ?2, summary = ?3 WHERE run_id = ?1",
            params![run, status.as_str(), summary],
        )?;
        advance(&conn, project)?;
        Ok(())
    }
}
