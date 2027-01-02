use std::path::PathBuf;
use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, ProjectTaskId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{ThreadSummary, Timestamp, now_ms};
use s1_protocol::pull_request::PullRequestState;
use s1_protocol::workstream::task::{TaskNews, TaskNewsKind, TaskStage};

use super::{checks_hold, merges_here, page, pictures, words};
use crate::engine::Engine;
use crate::mcp::wake::{
    LEAD_RESULT_CHARS, LEAD_RESULTS_CHARS, clipped, deliver_later, more_to_come,
};
use crate::store::{DoneWake, Passed, QueuedMessage, Reply, Since, Store, StoreResult, TaskRow};
use crate::workstream::folder::Folder;

const DONE_WAKE: &str = "done:";
const STUCK_WAKE: &str = "stuck:";
const NO_RESULT: char = '!';
const SEPARATOR: &str = "\n\n---\n\n";
const LEAST_BODY_CHARS: usize = 120;

fn told_by(id: &ClientMsgId, kind: &str) -> Option<Vec<ProjectTaskId>> {
    let ids = id
        .as_str()
        .strip_prefix(WAKE_CLIENT_PREFIX)?
        .strip_prefix(kind)?
        .split_once(':')?
        .1;
    let names = ids.split(',').map(|id| id.trim_start_matches(NO_RESULT));
    Some(names.map(ProjectTaskId::from_raw).collect())
}

pub(crate) fn tells_of(id: &ClientMsgId) -> Option<Vec<ProjectTaskId>> {
    told_by(id, DONE_WAKE).or_else(|| told_by(id, STUCK_WAKE))
}

pub(crate) fn tells_of_done_work(id: &ClientMsgId) -> bool {
    told_by(id, DONE_WAKE).is_some()
}

pub(crate) fn result_told_at(id: &ClientMsgId, task: &ProjectTaskId) -> Option<Timestamp> {
    let told = id.as_str().strip_prefix(WAKE_CLIENT_PREFIX)?;
    let (at, names) = told.strip_prefix(DONE_WAKE)?.split_once(':')?;
    let with_result = names.split(',').any(|name| name == task.as_str());
    at.parse().ok().filter(|_| with_result)
}

fn unread(store: &Store, project: &ThreadId) -> StoreResult<Option<QueuedMessage>> {
    Ok(store.queued(project)?.into_iter().rfind(|entry| {
        entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| tells_of(id).is_some())
    }))
}

pub(crate) fn lead_has_news(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    let untold = |row: &TaskRow| row.passed == Some(Passed::Untold);
    Ok(store.tasks_with_news(project)?.iter().any(untold) || unread(store, project)?.is_some())
}

struct Subject {
    row: TaskRow,
    news: Option<TaskNewsKind>,
    worker: Option<ThreadSummary>,
}

impl Subject {
    fn of(store: &Store, row: TaskRow) -> StoreResult<Self> {
        let news = match row.stage {
            _ if row.stuck.is_some() => Some(TaskNewsKind::Stuck),
            TaskStage::Ready => Some(TaskNewsKind::Yours),
            TaskStage::Done => store.last_merge(&row.id)?.map(|_| TaskNewsKind::Merged),
            TaskStage::Idea | TaskStage::Queue | TaskStage::Work | TaskStage::Review => None,
        };
        let worker = match store
            .task_runs(&row.id)?
            .iter()
            .rev()
            .find(|run| !run.review)
        {
            Some(run) if store.has_thread(&run.thread_id)? => Some(store.thread(&run.thread_id)?),
            Some(_) | None => None,
        };
        Ok(Self { row, news, worker })
    }

    fn held(&self) -> bool {
        self.news == Some(TaskNewsKind::Yours)
            && self
                .worker
                .as_ref()
                .is_some_and(|worker| checks_hold(worker) || worker.status.is_busy())
    }

    fn pictures(&self, engine: &Engine, project: &ThreadId) -> StoreResult<Vec<String>> {
        if self.news != Some(TaskNewsKind::Yours) {
            return Ok(Vec::new());
        }
        let checks = self.checks(engine.store())?;
        let proofs = checks
            .iter()
            .filter(|check| check.yours)
            .filter_map(|check| check.proof.as_deref());
        let roots: Vec<PathBuf> = self
            .worker
            .iter()
            .filter_map(|worker| engine.thread_workspace(&worker.thread_id).ok())
            .chain([Folder::of(&engine.home(), project).files()])
            .collect();
        Ok(pictures::named_in(proofs, &roots))
    }

    fn checks(&self, store: &Store) -> StoreResult<Vec<s1_protocol::workstream::task::TaskCheck>> {
        let runs = store.task_runs(&self.row.id)?;
        let accepted = self.row.stage == TaskStage::Done;
        Ok(page::checks(&self.row.body, &runs, accepted))
    }

    fn shown(&self, engine: &Engine, project: &ThreadId) -> StoreResult<Option<TaskNews>> {
        let Some(kind) = self.news else {
            return Ok(None);
        };
        let yours = match kind {
            TaskNewsKind::Yours => {
                let mut checks = self.checks(engine.store())?;
                checks.retain(|check| check.yours);
                checks
            }
            TaskNewsKind::Stuck | TaskNewsKind::Merged => Vec::new(),
        };
        let state = match kind {
            TaskNewsKind::Yours => Some(PullRequestState::Open),
            TaskNewsKind::Merged => Some(PullRequestState::Merged),
            TaskNewsKind::Stuck => None,
        };
        let worker = self.worker.as_ref();
        Ok(Some(TaskNews {
            task_id: self.row.id.clone(),
            title: self.row.title.clone(),
            kind,
            summary: self.row.summary.clone(),
            stuck: self.row.stuck.clone(),
            yours,
            files: self.pictures(engine, project)?,
            pull_requests: state
                .map(|state| words::pulls_in(worker, state))
                .unwrap_or_default(),
            merges: worker.is_some_and(|worker| merges_here(&self.row, worker)),
        }))
    }
}

struct HandedIn {
    id: ProjectTaskId,
    done: bool,
    head: String,
    body: String,
    tail: String,
}

impl HandedIn {
    fn of(engine: &Engine, project: &ThreadId, subject: &Subject) -> StoreResult<Self> {
        let store = engine.store();
        let row = &subject.row;
        let told = |done, (head, body, tail)| Self {
            id: row.id.clone(),
            done,
            head,
            body,
            tail,
        };
        if let Some(stuck) = &row.stuck {
            return Ok(told(false, words::stuck(row, stuck)));
        }
        let worker = subject.worker.as_ref();
        if row.passed == Some(Passed::Merged) {
            return Ok(told(false, words::merged(row, worker)));
        }
        let checked = store
            .task_runs(&row.id)?
            .last()
            .is_some_and(|run| run.review);
        let pictures = subject.pictures(engine, project)?;
        Ok(told(
            true,
            (
                words::done(row, worker, checked, subject.news, &pictures),
                words::handed_in(row, &subject.checks(store)?),
                words::found(row, store.notes_heard_until(project, &row.id)?),
            ),
        ))
    }

    fn fixed_chars(&self) -> usize {
        self.head.chars().count() + self.tail.chars().count() + SEPARATOR.len()
    }
}

fn batches(
    engine: &Engine,
    project: &ThreadId,
    subjects: &[Subject],
) -> StoreResult<Vec<Vec<HandedIn>>> {
    let mut batches: Vec<Vec<HandedIn>> = Vec::new();
    let mut left = 0;
    for subject in subjects {
        let result = HandedIn::of(engine, project, subject)?;
        let least = result.fixed_chars() + LEAST_BODY_CHARS;
        match batches.last_mut().filter(|_| least <= left) {
            Some(batch) => batch.push(result),
            None => {
                left = LEAD_RESULTS_CHARS - words::SAY_IT.len();
                batches.push(vec![result]);
            }
        }
        left = left.saturating_sub(least);
    }
    Ok(batches)
}

fn report(batch: &[HandedIn], owed: bool) -> String {
    let fixed: usize = batch.iter().map(HandedIn::fixed_chars).sum();
    let share = LEAD_RESULTS_CHARS.saturating_sub(fixed + words::SAY_IT.len()) / batch.len().max(1);
    let most = LEAD_RESULT_CHARS - words::SAY_IT.len();
    let parts: Vec<String> = batch
        .iter()
        .map(|result| {
            let room = share.min(most.saturating_sub(result.fixed_chars()));
            let body = clipped(&result.body, room, "`read` shows them");
            format!("{}{body}{}", result.head, result.tail)
        })
        .collect();
    let say = if owed { words::SAY_IT } else { "" };
    format!("{}{say}", parts.join(SEPARATOR))
}

fn wait<'a>(
    rows: impl Iterator<Item = &'a TaskRow>,
    more_to_come: bool,
    gather: Duration,
    now: Timestamp,
) -> Duration {
    let oldest = rows.map(|row| row.updated_at).min();
    let waited = oldest.map_or(Duration::MAX, |at| {
        Duration::from_millis(u64::try_from(now - at).unwrap_or_default())
    });
    if more_to_come {
        gather.saturating_sub(waited)
    } else {
        Duration::ZERO
    }
}

pub(super) fn merged(store: &Store, project: &ThreadId, row: &mut TaskRow) -> StoreResult<()> {
    let waits = unread(store, project)?
        .and_then(|entry| tells_of(entry.client_msg_id.as_ref()?))
        .is_some_and(|told| told.contains(&row.id));
    row.passed = Some(match row.passed {
        Some(Passed::Untold) => Passed::Untold,
        Some(Passed::Told) if waits => Passed::Untold,
        Some(Passed::Told | Passed::Merged | Passed::Said) | None => Passed::Merged,
    });
    Ok(())
}

fn answer(store: &Store, project: &ThreadId, subject: &Subject) -> StoreResult<Reply> {
    let id = &subject.row.id;
    let reply = store.lead_reply(project, &Since::Wake(id))?;
    match subject.row.passed {
        Some(Passed::Told) if reply != Reply::Silent => return Ok(reply),
        _ if reply == Reply::Open => return Ok(reply),
        _ => {}
    }
    let merge = store
        .last_merge(id)?
        .filter(|_| subject.news == Some(TaskNewsKind::Merged))
        .filter(|merge| merge.thread_id.as_ref() == Some(project));
    match merge {
        Some(merge) => store.lead_reply(project, &Since::At(merge.at)),
        None => Ok(Reply::Silent),
    }
}

fn knows(
    engine: &Engine,
    project: &ThreadId,
    tasks: &[ProjectTaskId],
    shown: Option<Item>,
) -> StoreResult<()> {
    let store = engine.store();
    if let Some((seq, event)) = store.user_knows(project, tasks, shown, now_ms())? {
        engine.hub().publish_thread(project, seq, &event);
    }
    Ok(())
}

enum Heard {
    Waits,
    Knows,
    Not,
}

fn heard(engine: &Engine, project: &ThreadId, subject: &Subject) -> StoreResult<Heard> {
    let store = engine.store();
    let id = std::slice::from_ref(&subject.row.id);
    let files = || subject.pictures(engine, project);
    let shown = match answer(store, project, subject)? {
        Reply::Open => return Ok(Heard::Waits),
        Reply::Silent if subject.news.is_none() => None,
        Reply::Silent => return Ok(Heard::Not),
        Reply::Asked if !files()?.is_empty() => return Ok(Heard::Not),
        Reply::Asked => None,
        Reply::Said(items) => {
            let texts: Vec<&str> = items.iter().filter_map(|item| item.body.said()).collect();
            let missing = pictures::missing_in(&texts.join("\n"), &files()?);
            items
                .into_iter()
                .next_back()
                .filter(|_| !missing.is_empty())
                .map(|item| with_pictures(item, &missing))
        }
    };
    knows(engine, project, id, shown)?;
    Ok(Heard::Knows)
}

fn with_pictures(mut item: Item, missing: &[String]) -> Item {
    if let ItemBody::AgentMsg { text } | ItemBody::SentMessage { text } = &mut item.body {
        *text = format!("{}\n\n{}", text.trim_end(), missing.join("\n\n"));
    }
    item.updated_at = now_ms();
    item
}

fn show(engine: &Engine, project: &ThreadId, subjects: &[Subject]) -> StoreResult<()> {
    let store = engine.store();
    let mut news = Vec::new();
    for subject in subjects {
        news.extend(subject.shown(engine, project)?);
    }
    if news.is_empty() {
        return Ok(());
    }
    let ids: Vec<ProjectTaskId> = news.iter().map(|news| news.task_id.clone()).collect();
    let at = now_ms();
    let item = Item::new(
        store.latest_turn(project)?,
        ItemStatus::Completed,
        ItemBody::TaskNews { news },
        at,
    );
    knows(engine, project, &ids, Some(item))?;
    store.note_reply(project, at)?;
    engine.hub().thread_upserted(&store.thread(project)?);
    Ok(())
}

pub(super) async fn news(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    if engine.is_stopping() {
        return Ok(());
    }
    let (mut fresh, mut merged, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    for row in store.tasks_with_news(project)? {
        let subject = Subject::of(store, row)?;
        if subject.held() {
            continue;
        }
        match subject.row.passed {
            Some(Passed::Untold) => fresh.push(subject),
            Some(Passed::Told) => {
                if let Heard::Not = heard(engine, project, &subject)? {
                    silent.push(subject);
                }
            }
            Some(Passed::Merged) => {
                if let Heard::Not = heard(engine, project, &subject)? {
                    merged.push(subject);
                }
            }
            Some(Passed::Said) | None => {}
        }
    }
    show(engine, project, &silent)?;
    if fresh.is_empty() && merged.is_empty() {
        return Ok(());
    }
    tell(engine, project, fresh, merged).await
}

async fn tell(
    engine: &Engine,
    project: &ThreadId,
    fresh: Vec<Subject>,
    merged: Vec<Subject>,
) -> StoreResult<()> {
    let store = engine.store();
    let (_, _reservation) = engine.reserve_thread(project).await?;
    let waiting = unread(store, project)?;
    if waiting.is_none() {
        let urgent = fresh.iter().any(|subject| subject.row.stuck.is_some());
        let more = !urgent
            && (!merged.is_empty() || more_to_come(engine, &store.tasks_for_parent(project)?)?);
        let rows = fresh.iter().chain(&merged).map(|subject| &subject.row);
        let left = wait(rows, more, engine.gather(), now_ms());
        if !left.is_zero() {
            deliver_later(engine, project, left);
            return Ok(());
        }
        if fresh.is_empty() {
            return show(engine, project, &merged);
        }
    }
    let unheard = waiting
        .as_ref()
        .and_then(|entry| tells_of(entry.client_msg_id.as_ref()?))
        .unwrap_or_default();
    let mut subjects = Vec::new();
    for row in store.tasks_with_news(project)? {
        if row.passed == Some(Passed::Told) && unheard.contains(&row.id) {
            subjects.push(Subject::of(store, row)?);
        }
    }
    subjects.extend(fresh);
    subjects.extend(merged);
    let at = now_ms();
    let owes = |batch: &[HandedIn]| {
        subjects.iter().any(|subject| {
            subject.news.is_some() && batch.iter().any(|told| told.id == subject.row.id)
        })
    };
    let wakes = batches(engine, project, &subjects)?
        .iter()
        .map(|batch| {
            let names: Vec<String> = batch
                .iter()
                .map(|result| match result.done {
                    true => result.id.to_string(),
                    false => format!("{NO_RESULT}{}", result.id),
                })
                .collect();
            let names = names.join(",");
            let kind = if batch.iter().any(|result| result.done) {
                DONE_WAKE
            } else {
                STUCK_WAKE
            };
            DoneWake {
                tasks: batch.iter().map(|result| result.id.clone()).collect(),
                key: ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{kind}{at}:{names}")),
                text: report(batch, owes(batch)),
            }
        })
        .collect();
    store.tell_passed(project, waiting.as_ref(), wakes, at)?;
    engine.wake(project);
    engine.notices().status_changed();
    Ok(())
}
