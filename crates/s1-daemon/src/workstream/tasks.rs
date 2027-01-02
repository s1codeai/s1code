pub(crate) mod page;
mod pictures;
mod plan;
mod run;
mod tell;
#[cfg(test)]
mod tests;
mod words;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use s1_protocol::ids::{ClientMsgId, PostId, ProjectTaskId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::pull_request::{PullRequestChecksState, PullRequestState, visible_pull_requests};
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::task::{
    ProjectTask, ProjectTasks, TASK_BODY_CHARS, TASK_CONDITIONS, TASK_SAY_CHARS, TASK_TITLE_CHARS,
    TASKS_OPEN, TaskEdit, TaskEditParams, TaskEventKind, TaskQuestion, TaskStage, conditions,
    first_title,
};
use s1_protocol::{ErrorCode, RpcError};

use super::folder::{publish, refused};
use crate::engine::Engine;
use crate::store::{NewEvent, Note, QueueMutation, Store, StoreResult, TaskRow, TaskRun};

pub(crate) use run::{accept, advance, merged_by, page_changed, pick_up, reopen, turn_ended};
pub(crate) use tell::{lead_has_news, result_told_at, tells_of, tells_of_done_work};

const NOTE_WAKE: &str = "note:";

pub(crate) type Change = (TaskRow, Vec<NewEvent>);

pub(crate) async fn reserve(engine: &Engine, project: &ThreadId) -> impl Drop + use<> {
    engine.reserve_request(&format!("tasks/{project}")).await
}

fn merges_here(row: &TaskRow, chat: &ThreadSummary) -> bool {
    !row.reads && chat.worktree_path.is_some() && !chat.worktree_removed
}

pub(super) fn checks_hold(chat: &ThreadSummary) -> bool {
    visible_pull_requests(chat).iter().any(|link| {
        let awaited = link
            .watch
            .as_ref()
            .is_some_and(|watch| watch.checks_pending != Some(false));
        let Some(snapshot) = &link.snapshot else {
            return awaited;
        };
        snapshot.state == PullRequestState::Open
            && match snapshot.checks_state {
                Some(PullRequestChecksState::Failing) => true,
                Some(PullRequestChecksState::Pending) => link.watch.is_some(),
                Some(PullRequestChecksState::Passing) => false,
                None => awaited,
            }
    })
}

fn newest<'a>(runs: &[&'a TaskRun], review: bool) -> Option<&'a TaskRun> {
    runs.iter().rev().copied().find(|run| run.review == review)
}

pub(crate) fn list(store: &Store, project: &ThreadId) -> StoreResult<ProjectTasks> {
    let revision = store.workstream_revision(project)?;
    let kept = store.task_rows(project)?;
    Ok(ProjectTasks {
        revision,
        tasks: shown(store, project, kept.rows)?,
        done: kept.done,
        order: Vec::new(),
    })
}

pub(crate) fn one(
    store: &Store,
    project: &ThreadId,
    id: &ProjectTaskId,
) -> StoreResult<Option<ProjectTask>> {
    let row = store.task_row(project, id)?;
    Ok(shown(store, project, row.into_iter().collect())?.pop())
}

fn shown(store: &Store, project: &ThreadId, rows: Vec<TaskRow>) -> StoreResult<Vec<ProjectTask>> {
    let runs = store.project_task_runs(project)?;
    let mut runs_of: HashMap<&ProjectTaskId, Vec<&TaskRun>> = HashMap::new();
    for run in &runs {
        runs_of.entry(&run.task_id).or_default().push(run);
    }
    let mut events_of: HashMap<ProjectTaskId, Vec<_>> = HashMap::new();
    for (task, event) in store.project_task_events(project)? {
        events_of.entry(task).or_default().push(event);
    }
    let asking: Vec<ThreadId> = store
        .open_asks(project)?
        .into_iter()
        .map(|asked| asked.post.thread_id)
        .collect();
    let mut tasks = Vec::with_capacity(rows.len());
    for row in rows {
        let runs = runs_of.remove(&row.id).unwrap_or_default();
        let chat = newest(&runs, false).map(|run| run.thread_id.clone());
        let reviewer = newest(&runs, true).map(|run| run.thread_id.clone());
        let live = matches!(
            row.stage,
            TaskStage::Work | TaskStage::Review | TaskStage::Ready
        );
        let mut asks = false;
        let mut waits_for_checks = false;
        let mut goes_on = false;
        if live {
            for thread in chat.iter().chain(&reviewer) {
                let thread = store.thread(thread)?;
                asks |= thread.pending_request.is_some() || asking.contains(&thread.thread_id);
                waits_for_checks |= checks_hold(&thread);
                goes_on |= row.stage == TaskStage::Ready && thread.status.is_busy();
            }
        }
        let owned: Vec<TaskRun> = runs.into_iter().cloned().collect();
        tasks.push(ProjectTask {
            checks: page::checks(&row.body, &owned, row.stage == TaskStage::Done),
            events: events_of.remove(&row.id).unwrap_or_default(),
            title: row.title,
            stage: row.stage,
            body: row.body,
            said: row.said,
            question: row.question,
            stuck: row.stuck,
            summary: row.summary,
            found: row.found.into_iter().map(|found| found.text).collect(),
            filling: !row.written,
            asks,
            waits_for_checks,
            goes_on,
            note: row.note.map(|note| note.id),
            after: row.after,
            area: row.area,
            weight: row.weight,
            chat,
            reviewer,
            created_at: row.created_at,
            updated_at: row.updated_at,
            task_id: row.id,
        });
    }
    Ok(tasks)
}

impl Engine {
    pub(crate) fn project_tasks(&self, project: &ThreadId) -> Result<ProjectTasks, RpcError> {
        Ok(list(self.store(), project)?)
    }

    pub(crate) async fn edit_project_task(
        self: &Arc<Self>,
        params: TaskEditParams,
    ) -> Result<ProjectTasks, RpcError> {
        let project = &params.thread_id;
        let guard = reserve(self, project).await;
        edit(self, project, params.edit).await?;
        drop(guard);
        changed(self, project)?;
        Ok(self.project_tasks(project)?.without(&params.known))
    }
}

pub(crate) fn changed(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    publish(engine, project)?;
    engine.notices().slots_changed(project);
    Ok(())
}

pub(crate) fn pull_requests_changed(engine: &Engine, chat: &ThreadId) {
    let moved = || -> StoreResult<()> {
        let store = engine.store();
        if store.run_of_chat(chat)?.is_some()
            && let Some(project) = store.workstream_root(chat)?
        {
            changed(engine, &project)?;
        }
        Ok(())
    };
    if let Err(error) = moved() {
        tracing::warn!(thread = %chat, %error, "a task did not hear of its pull request");
    }
}

pub(crate) fn find(
    engine: &Engine,
    project: &ThreadId,
    id: &ProjectTaskId,
) -> Result<TaskRow, RpcError> {
    engine
        .store()
        .task_row(project, id)?
        .ok_or_else(|| refused(WorkstreamRefusal::TaskMissing))
}

pub(crate) fn checked_body(text: &str) -> Result<String, RpcError> {
    let text = text.trim();
    let fits = text.chars().count() <= TASK_BODY_CHARS && conditions(text).len() <= TASK_CONDITIONS;
    fits.then(|| text.to_owned())
        .ok_or_else(|| refused(WorkstreamRefusal::TaskBody))
}

pub(crate) fn checked_title(text: &str) -> Result<String, RpcError> {
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits = !title.is_empty() && title.chars().count() <= TASK_TITLE_CHARS;
    fits.then_some(title)
        .ok_or_else(|| refused(WorkstreamRefusal::TaskTitle))
}

pub(crate) fn room(engine: &Engine, project: &ThreadId, more: usize) -> Result<(), RpcError> {
    let kept = engine.store().task_rows(project)?.rows;
    let open = kept
        .iter()
        .filter(|row| row.stage != TaskStage::Done)
        .count();
    (open + more <= TASKS_OPEN)
        .then_some(())
        .ok_or_else(|| refused(WorkstreamRefusal::TasksFull))
}

pub(crate) fn fresh(id: ProjectTaskId, title: String, place: i64, at: i64) -> TaskRow {
    TaskRow {
        id,
        title,
        stage: TaskStage::Queue,
        body: String::new(),
        said: Vec::new(),
        mine: Vec::new(),
        area: Vec::new(),
        after: Vec::new(),
        weight: None,
        reads: false,
        place,
        question: None,
        stuck: None,
        summary: None,
        found: Vec::new(),
        written: true,
        note: None,
        rounds: 0,
        passed: None,
        created_at: at,
        updated_at: at,
    }
}

async fn edit(engine: &Arc<Engine>, project: &ThreadId, edit: TaskEdit) -> Result<(), RpcError> {
    let store = engine.store();
    let at = now_ms();
    let save = |row: TaskRow, events: Vec<NewEvent>| -> StoreResult<()> {
        store.save_tasks(project, &[(row, events)], at)
    };
    match edit {
        TaskEdit::Create {
            task_id,
            text,
            start,
        } => {
            if !task_id.is_valid() {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "task_id"));
            }
            if store.task_row(project, &task_id)?.is_some() {
                return Ok(());
            }
            room(engine, project, 1)?;
            let body = checked_body(&text)?;
            let title = first_title(&body);
            if title.is_empty() {
                return Err(refused(WorkstreamRefusal::TaskBody));
            }
            let mut row = fresh(task_id, title, store.next_task_place(project)?, at);
            row.mine = page::lines(&body);
            row.body = body;
            row.written = false;
            row.stage = if start {
                TaskStage::Queue
            } else {
                TaskStage::Idea
            };
            let mut events = vec![NewEvent::user(TaskEventKind::Noted)];
            if start {
                events.push(NewEvent::user(TaskEventKind::Started));
            }
            save(row.clone(), events)?;
            ask_to_fill(engine, project, &row, false)?;
        }
        TaskEdit::Write {
            task_id,
            title,
            body,
        } => {
            let mut row = find(engine, project, &task_id)?;
            if let Some(title) = title {
                row.title = checked_title(&title)?;
            }
            if let Some(body) = body {
                if body.before.trim() != row.body {
                    return Err(refused(WorkstreamRefusal::TaskChanged));
                }
                let text = checked_body(&body.text)?;
                row.mine = page::mine_after(&row.body, &row.mine, &text);
                row.body = text;
            }
            save(row, vec![NewEvent::user(TaskEventKind::Edited)])?;
            run::page_changed(engine, project, &task_id).await?;
        }
        TaskEdit::Start { task_ids } => {
            let started = started(engine, project, &task_ids, NewEvent::user)?;
            store.save_tasks(project, &started, at)?;
        }
        TaskEdit::Shelve { task_id } => {
            let mut row = find(engine, project, &task_id)?;
            run::stop(engine, &task_id)?;
            row.stage = TaskStage::Idea;
            row.stuck = None;
            save(row, vec![NewEvent::user(TaskEventKind::Shelved)])?;
        }
        TaskEdit::First { task_id } => first(engine, project, &task_id)?,
        TaskEdit::Drop { task_id } => drop_task(engine, project, &task_id)?,
        TaskEdit::Answer { task_id, text } => {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > TASK_SAY_CHARS {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "text"));
            }
            answer(engine, project, &task_id, text)?;
        }
        TaskEdit::Join { note } => join(engine, project, &note)?,
        TaskEdit::Accept { task_id } => {
            let row = find(engine, project, &task_id)?;
            accept(engine, project, row, None).await?;
        }
    }
    Ok(())
}

pub(crate) async fn order(engine: &Engine, project: &ThreadId, text: &str) -> Result<(), RpcError> {
    let guard = reserve(engine, project).await;
    room(engine, project, 1)?;
    let store = engine.store();
    let body = checked_body(text)?;
    let id = ProjectTaskId::made_by(&ClientMsgId::new());
    let at = now_ms();
    let mut row = fresh(id, first_title(&body), store.next_task_place(project)?, at);
    row.body = body;
    row.written = false;
    let events = vec![NewEvent::user(TaskEventKind::Started)];
    store.save_tasks(project, &[(row.clone(), events)], at)?;
    ask_to_fill(engine, project, &row, false)?;
    drop(guard);
    Ok(changed(engine, project)?)
}

pub(crate) fn started(
    engine: &Engine,
    project: &ThreadId,
    ids: &[ProjectTaskId],
    event: impl Fn(TaskEventKind) -> NewEvent,
) -> Result<Vec<Change>, RpcError> {
    let mut changes = Vec::new();
    for id in ids {
        let mut row = find(engine, project, id)?;
        if row.stuck.take().is_some() {
            row.rounds = 0;
            if row.stage != TaskStage::Queue {
                row.stage = TaskStage::Work;
            }
        } else if row.stage == TaskStage::Idea && row.question.is_none() {
            row.stage = match run::worked(engine, id)? {
                true => TaskStage::Work,
                false => TaskStage::Queue,
            };
        } else {
            return Err(refused(WorkstreamRefusal::TaskStage));
        }
        row.passed = None;
        changes.push((row, vec![event(TaskEventKind::Started)]));
    }
    Ok(changes)
}

pub(crate) fn first(
    engine: &Engine,
    project: &ThreadId,
    id: &ProjectTaskId,
) -> Result<(), RpcError> {
    let mut row = find(engine, project, id)?;
    let rows = engine.store().task_rows(project)?.rows;
    row.place = rows.iter().map(|row| row.place).min().unwrap_or(1) - 1;
    Ok(engine
        .store()
        .save_tasks(project, &[(row, Vec::new())], now_ms())?)
}

pub(crate) fn drop_task(
    engine: &Engine,
    project: &ThreadId,
    id: &ProjectTaskId,
) -> Result<(), RpcError> {
    let row = find(engine, project, id)?;
    run::stop(engine, id)?;
    close_question(engine, project, &row, None)?;
    Ok(engine
        .store()
        .replace_tasks(project, std::slice::from_ref(id), &[], now_ms())?)
}

fn close_question(
    engine: &Engine,
    project: &ThreadId,
    row: &TaskRow,
    answer: Option<&str>,
) -> StoreResult<()> {
    let Some(post) = row
        .question
        .as_ref()
        .and_then(|asked| asked.post_id.as_ref())
    else {
        return Ok(());
    };
    match answer {
        Some(text) => super::feed::answered(engine, project, post, text),
        None => super::feed::remove(engine, project, post, s1_protocol::model::Actor::System),
    }
}

pub(crate) fn answer(
    engine: &Engine,
    project: &ThreadId,
    id: &ProjectTaskId,
    text: &str,
) -> Result<(), RpcError> {
    let mut row = find(engine, project, id)?;
    let Some(asked) = &row.question else {
        return Err(refused(WorkstreamRefusal::TaskStage));
    };
    let line = format!("{} {text}", asked.title);
    close_question(engine, project, &row, Some(text))?;
    row.question = None;
    row.mine.extend(page::lines(&line));
    row.body = format!("{}\n\n{line}", row.body).trim().to_owned();
    row.written = !conditions(&row.body).is_empty();
    let event = NewEvent::user(TaskEventKind::Answered).with(text);
    engine
        .store()
        .save_tasks(project, &[(row.clone(), vec![event])], now_ms())?;
    if !row.written {
        ask_to_fill(engine, project, &row, true)?;
    }
    Ok(())
}

pub(crate) fn answer_from_post(
    engine: &Engine,
    project: &ThreadId,
    post: &PostId,
    text: &str,
) -> Result<bool, RpcError> {
    let Some(task) = engine.store().task_asked_by(project, post)? else {
        return Ok(false);
    };
    answer(engine, project, &task, text)?;
    changed(engine, project)?;
    Ok(true)
}

fn join(engine: &Engine, project: &ThreadId, note: &ProjectTaskId) -> Result<(), RpcError> {
    let parts: Vec<TaskRow> = engine
        .store()
        .task_rows(project)?
        .rows
        .into_iter()
        .filter(|row| row.note.as_ref().is_some_and(|from| from.id == *note))
        .collect();
    let Some(Note { text, .. }) = parts.first().and_then(|row| row.note.clone()) else {
        return Err(refused(WorkstreamRefusal::TaskMissing));
    };
    if parts.iter().any(|row| row.stage != TaskStage::Idea) {
        return Err(refused(WorkstreamRefusal::TaskStage));
    }
    let at = now_ms();
    let mut row = fresh(note.clone(), first_title(&text), parts[0].place, at);
    row.stage = TaskStage::Idea;
    row.mine = page::lines(&text);
    row.body = text;
    row.written = false;
    let gone: Vec<ProjectTaskId> = parts.into_iter().map(|row| row.id).collect();
    let event = NewEvent::user(TaskEventKind::Joined);
    engine
        .store()
        .replace_tasks(project, &gone, &[(row.clone(), vec![event])], at)?;
    ask_to_fill(engine, project, &row, true)?;
    Ok(())
}

fn ask_to_fill(engine: &Engine, project: &ThreadId, row: &TaskRow, whole: bool) -> StoreResult<()> {
    let store = engine.store();
    let prefix = format!("{WAKE_CLIENT_PREFIX}{NOTE_WAKE}");
    let waiting = store.queued(project)?.into_iter().find(|entry| {
        entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| id.as_str().starts_with(&prefix))
    });
    if let Some(entry) = waiting.filter(|_| !whole) {
        let text = format!(
            "{}\n\n---\n\n{}\n\n{}",
            entry.text,
            row.id,
            words::page(row)
        );
        engine.mutate_queue(project, QueueMutation::Edit(&entry, &text))?;
        return Ok(());
    }
    let at = now_ms();
    let key = ClientMsgId::from_raw(format!("{prefix}{}:{at}", row.id));
    super::tell_lead(
        engine,
        project,
        key.as_str(),
        &words::fill(&[row], whole),
        at,
    )
}

fn note_waits(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    let prefix = format!("{WAKE_CLIENT_PREFIX}{NOTE_WAKE}");
    Ok(store.queued(project)?.iter().any(|entry| {
        entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| id.as_str().starts_with(&prefix))
    }))
}

fn ask_again(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    if note_waits(engine.store(), project)? {
        return Ok(());
    }
    for row in engine.store().task_rows(project)?.rows {
        if !row.written {
            ask_to_fill(engine, project, &row, false)?;
        }
    }
    Ok(())
}

pub(crate) fn notes_heard(engine: &Engine, project: &ThreadId) -> StoreResult<bool> {
    let store = engine.store();
    if note_waits(store, project)? || store.open_turn(project)?.is_some() {
        return Ok(false);
    }
    let left: Vec<Change> = store
        .task_rows(project)?
        .rows
        .into_iter()
        .filter(|row| !row.written)
        .map(|row| {
            (
                TaskRow {
                    written: true,
                    ..row
                },
                Vec::new(),
            )
        })
        .collect();
    if left.is_empty() {
        return Ok(false);
    }
    store.save_tasks(project, &left, now_ms())?;
    Ok(true)
}

pub(crate) fn overview(store: &Store, project: &ThreadId) -> StoreResult<Vec<String>> {
    const NAMED: usize = 12;
    let shown = list(store, project)?;
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    let mut named = Vec::new();
    for task in &shown.tasks {
        let group = task.group();
        *groups.entry(group.as_str()).or_default() += 1;
        if group != s1_protocol::workstream::task::TaskGroup::Done && named.len() < NAMED {
            named.push(format!(
                "- {} “{}”: {}",
                task.task_id,
                task.title,
                standing(task)
            ));
        }
    }
    let open = shown.tasks.len() - groups.get("done").copied().unwrap_or_default();
    if open > named.len() {
        named.push(format!(
            "- and {} more, `read` shows them",
            open - named.len()
        ));
    }
    if shown.done > 0 {
        named.push(format!("- {} done", shown.done));
    }
    Ok(named)
}

pub(crate) fn standing(task: &ProjectTask) -> String {
    let base = match task.stage {
        TaskStage::Idea if task.filling => "note of the user, not completed yet",
        TaskStage::Idea => "idea",
        TaskStage::Queue => "queued",
        TaskStage::Work => "in work",
        TaskStage::Review => "being checked",
        TaskStage::Ready if task.waits_for_checks => "passed, pull request checks are not green",
        TaskStage::Ready if task.goes_on => "passed, its chat works on it again",
        TaskStage::Ready => "passed, waits for the user",
        TaskStage::Done => "done",
    };
    if let Some(stuck) = &task.stuck {
        let why = stuck.text.as_deref().unwrap_or_default();
        return format!("stuck ({}) {why}", stuck.trouble).trim().to_owned();
    }
    if let Some(asked) = &task.question {
        return format!("{base}, waits for the user's answer to “{}”", asked.title);
    }
    if task.asks {
        return format!("{base}, its chat asks the user something");
    }
    base.to_owned()
}

pub(crate) fn put_question(
    engine: &Engine,
    project: &ThreadId,
    stage: TaskStage,
    question: TaskQuestion,
) -> Result<TaskQuestion, RpcError> {
    let options = super::feed::checked_options(&question.options)?;
    let post_id = if stage == TaskStage::Idea {
        None
    } else {
        let draft = super::feed::Draft {
            kind: s1_protocol::workstream::feed::PostKind::Ask,
            title: question.title.clone(),
            body: question.detail.clone(),
            files: Vec::new(),
            pull_request: None,
            options: options.clone(),
            context: Default::default(),
        };
        Some(super::feed::add(engine, project, project, &draft)?)
    };
    let title = s1_protocol::workstream::feed::headline(&question.title)
        .ok_or_else(|| refused(WorkstreamRefusal::PostTitle))?;
    Ok(TaskQuestion {
        title,
        options,
        post_id,
        detail: question.detail,
    })
}
