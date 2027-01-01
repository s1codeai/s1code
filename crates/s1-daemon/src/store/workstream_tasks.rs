use s1_protocol::ids::{ClientMsgId, PostId, ProjectTaskId};
use s1_protocol::model::Actor;
use s1_protocol::workstream::task::{
    TASKS_DONE_SHOWN, TaskEvent, TaskEventKind, TaskQuestion, TaskStage, TaskStuck,
};
use s1_protocol::workstream::weight::Weight;
use serde::{Deserialize, Serialize};

use super::events::messages_in;
use super::queue::queued_in;
use super::workstreams::advance;
use super::*;

const EVENTS_SHOWN: u32 = 40;
const WITHOUT_THE_USER: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub id: ProjectTaskId,
    pub text: String,
}

s1_protocol::string_enum! {
    pub enum Passed {
        Untold => "untold",
        Told => "told",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TaskRow {
    pub id: ProjectTaskId,
    pub title: String,
    pub stage: TaskStage,
    pub body: String,
    pub said: Vec<String>,
    pub mine: Vec<String>,
    pub area: Vec<String>,
    pub after: Vec<ProjectTaskId>,
    pub weight: Option<Weight>,
    pub reads: bool,
    pub place: i64,
    pub question: Option<TaskQuestion>,
    pub stuck: Option<TaskStuck>,
    pub summary: Option<String>,
    pub written: bool,
    pub note: Option<Note>,
    pub rounds: u32,
    pub passed: Option<Passed>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checked {
    pub text: String,
    pub met: bool,
    pub proof: String,
}

s1_protocol::string_enum! {
    pub enum Outcome {
        Done => "done",
        Stuck => "stuck",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Report {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Checked>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TaskRun {
    pub run_id: i64,
    pub task_id: ProjectTaskId,
    pub thread_id: ThreadId,
    pub review: bool,
    pub nudged: bool,
    pub closed: bool,
    pub head: Option<String>,
    pub report: Report,
}

pub(crate) struct NewEvent {
    pub by: Actor,
    pub kind: TaskEventKind,
    pub text: Option<String>,
    pub thread_id: Option<ThreadId>,
}

impl NewEvent {
    pub(crate) fn user(kind: TaskEventKind) -> Self {
        Self {
            by: Actor::User,
            kind,
            text: None,
            thread_id: None,
        }
    }

    pub(crate) fn agent(kind: TaskEventKind, thread: Option<&ThreadId>) -> Self {
        Self {
            by: Actor::Agent,
            kind,
            text: None,
            thread_id: thread.cloned(),
        }
    }

    pub(crate) fn with(self, text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..self
        }
    }
}

const TASK: &str = "SELECT task_id, title, stage, body, said, mine, area, after, weight, reads,
    place, question, stuck, summary, written, note_id, note_text, rounds, created_at, updated_at, passed
    FROM workstream_tasks";
const RUN: &str = "SELECT run_id, task_id, thread_id, review, nudged, closed, head, report
    FROM workstream_task_runs";

fn read_row(r: &Row<'_>) -> rusqlite::Result<TaskRow> {
    let note: Option<ProjectTaskId> = r.id_opt(15)?;
    let text: Option<String> = r.get(16)?;
    Ok(TaskRow {
        id: r.id(0)?,
        title: r.get(1)?,
        stage: r.parsed(2, TaskStage::parse)?,
        body: r.get(3)?,
        said: r.json(4)?,
        mine: r.json(5)?,
        area: r.json(6)?,
        after: r.json(7)?,
        weight: r.parsed_opt(8, Weight::parse)?,
        reads: r.get(9)?,
        place: r.get(10)?,
        question: r.json_opt(11)?,
        stuck: r.json_opt(12)?,
        summary: r.get(13)?,
        written: r.get(14)?,
        note: note.zip(text).map(|(id, text)| Note { id, text }),
        rounds: r.get(17)?,
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
        passed: r.parsed_opt(20, Passed::parse)?,
    })
}

fn read_run(r: &Row<'_>) -> rusqlite::Result<TaskRun> {
    Ok(TaskRun {
        run_id: r.get(0)?,
        task_id: r.id(1)?,
        thread_id: r.id(2)?,
        review: r.get(3)?,
        nudged: r.get(4)?,
        closed: r.get(5)?,
        head: r.get(6)?,
        report: r.json(7)?,
    })
}

fn json<T: Serialize>(value: Option<&T>) -> StoreResult<Option<String>> {
    Ok(value.map(serde_json::to_string).transpose()?)
}

fn save(conn: &Connection, project: &ThreadId, row: &TaskRow, at: Timestamp) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO workstream_tasks(task_id, workstream_id, title, stage, body, said, mine, area,
            after, weight, reads, place, question, stuck, summary, written, note_id, note_text,
            rounds, created_at, updated_at, passed)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
            ?19, ?20, ?21, ?22)
         ON CONFLICT(task_id) DO UPDATE SET title=excluded.title, stage=excluded.stage,
            body=excluded.body, said=excluded.said, mine=excluded.mine, area=excluded.area,
            after=excluded.after, weight=excluded.weight, reads=excluded.reads,
            place=excluded.place, question=excluded.question, stuck=excluded.stuck,
            summary=excluded.summary, written=excluded.written, note_id=excluded.note_id,
            note_text=excluded.note_text, rounds=excluded.rounds, updated_at=excluded.updated_at,
            passed=excluded.passed",
        params![
            row.id.as_str(),
            project.as_str(),
            row.title,
            row.stage.as_str(),
            row.body,
            serde_json::to_string(&row.said)?,
            serde_json::to_string(&row.mine)?,
            serde_json::to_string(&row.area)?,
            serde_json::to_string(&row.after)?,
            row.weight.map(Weight::as_str),
            row.reads,
            row.place,
            json(row.question.as_ref())?,
            json(row.stuck.as_ref())?,
            row.summary,
            row.written,
            row.note.as_ref().map(|note| note.id.as_str()),
            row.note.as_ref().map(|note| &note.text),
            row.rounds,
            row.created_at,
            at,
            row.passed.map(Passed::as_str),
        ],
    )?;
    Ok(())
}

fn log(
    conn: &Connection,
    task: &ProjectTaskId,
    event: &NewEvent,
    at: Timestamp,
) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO workstream_task_log(task_id, kind, text, thread_id, author, at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            task.as_str(),
            event.kind.as_str(),
            event.text,
            event.thread_id.as_ref().map(ThreadId::as_str),
            event.by.as_str(),
            at,
        ],
    )?;
    Ok(())
}

fn save_all(
    tx: &rusqlite::Transaction<'_>,
    project: &ThreadId,
    changed: &[(TaskRow, Vec<NewEvent>)],
    at: Timestamp,
) -> StoreResult<()> {
    for (row, events) in changed {
        save(tx, project, row, at)?;
        for event in events {
            log(tx, &row.id, event, at)?;
        }
    }
    advance(tx, project)?;
    Ok(())
}

fn write_run(conn: &Connection, project: &ThreadId, run: &TaskRun) -> StoreResult<()> {
    conn.execute(
        "UPDATE workstream_task_runs SET nudged = ?2, closed = ?3, head = ?4, report = ?5
         WHERE run_id = ?1",
        params![
            run.run_id,
            run.nudged,
            run.closed,
            run.head,
            serde_json::to_string(&run.report)?,
        ],
    )?;
    advance(conn, project)?;
    Ok(())
}

fn goes_on_alone(conn: &Connection, project: &ThreadId) -> StoreResult<bool> {
    let mut turns = conn.prepare_cached(
        "SELECT turn_id, trigger, ended_at IS NULL FROM turns
         WHERE thread_id = ?1 AND rolled_back_at IS NULL ORDER BY rowid DESC",
    )?;
    let mut turns = turns.query([project.as_str()])?;
    let mut newest = true;
    while let Some(turn) = turns.next()? {
        let open: bool = turn.get(2)?;
        if std::mem::take(&mut newest) && !open {
            return Ok(false);
        }
        let heard = messages_in(conn, project, &turn.id(0)?)?;
        if heard.iter().any(ItemBody::is_user_authored) {
            return Ok(false);
        }
        let first = heard.first().and_then(|body| match body {
            ItemBody::UserMsg { client_msg_id, .. } => client_msg_id.as_ref(),
            _ => None,
        });
        let continues = match first {
            Some(id) if crate::workstream::tasks::tells_of_done_work(id) => {
                let waiting = queued_in(conn, project)?;
                return Ok(!waiting.iter().any(QueuedMessage::is_user_authored));
            }
            Some(id) => crate::workstream::fallback::takes_over(id),
            None => turn.parsed(1, TurnTrigger::parse)? == TurnTrigger::Restart,
        };
        if !continues {
            return Ok(false);
        }
    }
    Ok(false)
}

fn remove(tx: &Connection, project: &ThreadId, gone: &[ProjectTaskId]) -> StoreResult<()> {
    for id in gone {
        tx.execute(
            "DELETE FROM workstream_tasks WHERE workstream_id = ?1 AND task_id = ?2",
            params![project.as_str(), id.as_str()],
        )?;
    }
    Ok(())
}

pub(crate) struct DoneWake {
    pub tasks: Vec<ProjectTaskId>,
    pub key: ClientMsgId,
    pub text: String,
}

pub(crate) struct TaskList {
    pub rows: Vec<TaskRow>,
    pub done: u32,
}

impl Store {
    pub(crate) fn task_rows(&self, project: &ThreadId) -> StoreResult<TaskList> {
        let conn = self.conn.locked();
        let mut rows = row::list(
            &conn,
            &format!(
                "{TASK} WHERE workstream_id = ?1 AND stage != 'done' ORDER BY place, created_at, rowid"
            ),
            [project.as_str()],
            read_row,
        )?;
        rows.extend(row::list(
            &conn,
            &format!("{TASK} WHERE workstream_id = ?1 AND stage = 'done' ORDER BY updated_at DESC, rowid DESC LIMIT ?2"),
            params![project.as_str(), i64::try_from(TASKS_DONE_SHOWN).unwrap_or(i64::MAX)],
            read_row,
        )?);
        let done = conn.query_row(
            "SELECT count(*) FROM workstream_tasks WHERE workstream_id = ?1 AND stage = 'done'",
            [project.as_str()],
            |r| r.get(0),
        )?;
        Ok(TaskList { rows, done })
    }

    pub(crate) fn task_row(
        &self,
        project: &ThreadId,
        id: &ProjectTaskId,
    ) -> StoreResult<Option<TaskRow>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                &format!("{TASK} WHERE workstream_id = ?1 AND task_id = ?2"),
                params![project.as_str(), id.as_str()],
                read_row,
            )
            .optional()?)
    }

    pub(crate) fn next_task_place(&self, project: &ThreadId) -> StoreResult<i64> {
        Ok(self.conn.locked().query_row(
            "SELECT coalesce(max(place), 0) + 1 FROM workstream_tasks WHERE workstream_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn save_tasks(
        &self,
        project: &ThreadId,
        changed: &[(TaskRow, Vec<NewEvent>)],
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        save_all(&tx, project, changed, at)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn settle_task(
        &self,
        project: &ThreadId,
        run: Option<&TaskRun>,
        change: (TaskRow, Vec<NewEvent>),
        told: Option<(&ClientMsgId, &str)>,
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if let Some(run) = run {
            write_run(&tx, project, run)?;
        }
        save_all(&tx, project, &[change], at)?;
        if let Some((key, text)) = told {
            Self::enqueue_in(&tx, project, key, NewMessage::text(text), at)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn may_start_work(&self, project: &ThreadId) -> StoreResult<bool> {
        let conn = self.conn.locked();
        if !goes_on_alone(&conn, project)? {
            return Ok(true);
        }
        let went_on: u32 = conn.query_row(
            "SELECT went_on FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?;
        Ok(went_on < WITHOUT_THE_USER)
    }

    pub(crate) fn start_work(
        &self,
        project: &ThreadId,
        gone: &[ProjectTaskId],
        changed: &[(TaskRow, Vec<NewEvent>)],
        at: Timestamp,
    ) -> StoreResult<bool> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if goes_on_alone(&tx, project)?
            && tx.execute(
                "UPDATE workstreams SET went_on = went_on + 1
                 WHERE thread_id = ?1 AND went_on < ?2",
                params![project.as_str(), WITHOUT_THE_USER],
            )? == 0
        {
            return Ok(false);
        }
        remove(&tx, project, gone)?;
        save_all(&tx, project, changed, at)?;
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn tell_passed(
        &self,
        project: &ThreadId,
        unread: Option<&QueuedMessage>,
        wakes: Vec<DoneWake>,
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if let Some(entry) = unread {
            tx.execute(
                "DELETE FROM thread_queue WHERE queue_id = ?1",
                [&entry.queue_id],
            )?;
        }
        for wake in wakes {
            let message = NewMessage {
                own_turn: true,
                ..NewMessage::text(wake.text)
            };
            Self::enqueue_in(&tx, project, &wake.key, message, at)?;
            tx.execute(
                "UPDATE workstream_tasks SET passed = ?2
                 WHERE workstream_id = ?1 AND task_id IN (SELECT value FROM json_each(?3))",
                params![
                    project.as_str(),
                    Passed::Told.as_str(),
                    serde_json::to_string(&wake.tasks)?
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn untold_tasks(
        &self,
        project: &ThreadId,
        unheard: &[ProjectTaskId],
    ) -> StoreResult<Vec<TaskRow>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{TASK} WHERE workstream_id = ?1 AND stage IN ('ready', 'done') AND stuck IS NULL
                 AND (passed = ?2 OR (passed = ?3 AND task_id IN (SELECT value FROM json_each(?4))))
                 ORDER BY updated_at, rowid"
            ),
            params![
                project.as_str(),
                Passed::Untold.as_str(),
                Passed::Told.as_str(),
                serde_json::to_string(unheard)?
            ],
            read_row,
        )
    }

    pub(crate) fn replace_tasks(
        &self,
        project: &ThreadId,
        gone: &[ProjectTaskId],
        fresh: &[(TaskRow, Vec<NewEvent>)],
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        remove(&tx, project, gone)?;
        save_all(&tx, project, fresh, at)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn project_task_events(
        &self,
        project: &ThreadId,
    ) -> StoreResult<Vec<(ProjectTaskId, TaskEvent)>> {
        row::list(
            &self.conn.locked(),
            "SELECT task_id, at, author, kind, text, thread_id FROM (
                SELECT l.*, row_number() OVER (PARTITION BY task_id ORDER BY seq DESC) newest
                FROM workstream_task_log l JOIN workstream_tasks t USING(task_id)
                WHERE t.workstream_id = ?1)
             WHERE newest <= ?2 ORDER BY seq",
            params![project.as_str(), EVENTS_SHOWN],
            |r| {
                let event = TaskEvent {
                    at: r.get(1)?,
                    by: r.parsed(2, Actor::parse)?,
                    kind: r.parsed(3, TaskEventKind::parse)?,
                    text: r.get(4)?,
                    thread_id: r.id_opt(5)?,
                };
                Ok((r.id(0)?, event))
            },
        )
    }

    pub(crate) fn project_task_runs(&self, project: &ThreadId) -> StoreResult<Vec<TaskRun>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{RUN} WHERE task_id IN (SELECT task_id FROM workstream_tasks WHERE workstream_id = ?1)
                 ORDER BY run_id"
            ),
            [project.as_str()],
            read_run,
        )
    }

    pub(crate) fn task_runs(&self, task: &ProjectTaskId) -> StoreResult<Vec<TaskRun>> {
        row::list(
            &self.conn.locked(),
            &format!("{RUN} WHERE task_id = ?1 ORDER BY run_id"),
            [task.as_str()],
            read_run,
        )
    }

    pub(crate) fn run_of_chat(&self, thread: &ThreadId) -> StoreResult<Option<TaskRun>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                &format!("{RUN} WHERE thread_id = ?1 ORDER BY run_id DESC LIMIT 1"),
                [thread.as_str()],
                read_run,
            )
            .optional()?)
    }

    pub(crate) fn open_task_run(
        &self,
        task: &ProjectTaskId,
        thread: &ThreadId,
        review: bool,
        head: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_task_runs SET closed = 1 WHERE task_id = ?1",
            [task.as_str()],
        )?;
        conn.execute(
            "INSERT INTO workstream_task_runs(task_id, thread_id, review, head, report, created_at)
             VALUES(?1, ?2, ?3, ?4, '{}', ?5)",
            params![task.as_str(), thread.as_str(), review, head, at],
        )?;
        Ok(())
    }

    pub(crate) fn write_task_run(&self, project: &ThreadId, run: &TaskRun) -> StoreResult<()> {
        write_run(&self.conn.locked(), project, run)
    }

    pub(crate) fn task_asked_by(
        &self,
        project: &ThreadId,
        post: &PostId,
    ) -> StoreResult<Option<ProjectTaskId>> {
        Ok(self
            .task_rows(project)?
            .rows
            .into_iter()
            .find(|row| {
                row.question
                    .as_ref()
                    .is_some_and(|question| question.post_id.as_ref() == Some(post))
            })
            .map(|row| row.id))
    }
}
