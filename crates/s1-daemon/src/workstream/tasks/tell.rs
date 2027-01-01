use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, ProjectTaskId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::model::{Timestamp, now_ms};
use s1_protocol::workstream::task::TaskStage;

use super::{page, words};
use crate::engine::Engine;
use crate::mcp::wake::{
    LEAD_RESULT_CHARS, LEAD_RESULTS_CHARS, clipped, deliver_later, more_to_come,
};
use crate::store::{DoneWake, QueuedMessage, Store, StoreResult, TaskRow};

const DONE_WAKE: &str = "done:";
const SEPARATOR: &str = "\n\n---\n\n";
const GAPS: usize = SEPARATOR.len() + 2;
const LEAST_BODY_CHARS: usize = 120;

fn named(id: &ClientMsgId) -> Option<Vec<ProjectTaskId>> {
    let ids = id
        .as_str()
        .strip_prefix(WAKE_CLIENT_PREFIX)?
        .strip_prefix(DONE_WAKE)?
        .split_once(':')?
        .1;
    Some(ids.split(',').map(ProjectTaskId::from_raw).collect())
}

fn unread(store: &Store, project: &ThreadId) -> StoreResult<Option<QueuedMessage>> {
    Ok(store
        .queued(project)?
        .into_iter()
        .rfind(|entry| entry.client_msg_id.as_ref().is_some_and(tells_of_done_work)))
}

pub(crate) fn tells_of_done_work(id: &ClientMsgId) -> bool {
    named(id).is_some()
}

pub(crate) fn lead_has_news(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    Ok(!store.untold_tasks(project, &[])?.is_empty() || unread(store, project)?.is_some())
}

struct HandedIn {
    id: ProjectTaskId,
    head: String,
    body: String,
}

impl HandedIn {
    fn of(store: &Store, row: &TaskRow) -> StoreResult<Self> {
        let runs = store.task_runs(&row.id)?;
        let worker = match runs.iter().rev().find(|run| !run.review) {
            Some(run) if store.has_thread(&run.thread_id)? => Some(store.thread(&run.thread_id)?),
            Some(_) | None => None,
        };
        let checked = runs.last().is_some_and(|run| run.review);
        let checks = page::checks(&row.body, &runs, row.stage == TaskStage::Done);
        Ok(Self {
            id: row.id.clone(),
            head: words::done(row, worker.as_ref(), checked),
            body: words::handed_in(row, &checks),
        })
    }

    fn fixed_chars(&self) -> usize {
        self.head.chars().count() + GAPS
    }
}

fn batches(store: &Store, rows: &[TaskRow]) -> StoreResult<Vec<Vec<HandedIn>>> {
    let mut batches: Vec<Vec<HandedIn>> = Vec::new();
    let mut left = 0;
    for row in rows {
        let result = HandedIn::of(store, row)?;
        let least = result.fixed_chars() + LEAST_BODY_CHARS;
        match batches.last_mut().filter(|_| least <= left) {
            Some(batch) => batch.push(result),
            None => {
                left = LEAD_RESULTS_CHARS;
                batches.push(vec![result]);
            }
        }
        left = left.saturating_sub(least);
    }
    Ok(batches)
}

fn report(batch: &[HandedIn]) -> String {
    let fixed: usize = batch.iter().map(HandedIn::fixed_chars).sum();
    let share = LEAD_RESULTS_CHARS.saturating_sub(fixed) / batch.len().max(1);
    let parts: Vec<String> = batch
        .iter()
        .map(|result| {
            let room = share.min(LEAD_RESULT_CHARS.saturating_sub(result.fixed_chars()));
            let body = clipped(&result.body, room, "`read` shows them");
            format!("{}\n\n{body}", result.head)
        })
        .collect();
    parts.join(SEPARATOR)
}

fn wait(rows: &[TaskRow], more_to_come: bool, gather: Duration, now: Timestamp) -> Duration {
    let oldest = rows.iter().map(|row| row.updated_at).min();
    let waited = oldest.map_or(Duration::MAX, |at| {
        Duration::from_millis(u64::try_from(now - at).unwrap_or_default())
    });
    if more_to_come {
        gather.saturating_sub(waited)
    } else {
        Duration::ZERO
    }
}

pub(super) async fn passed(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    if engine.is_stopping() || store.untold_tasks(project, &[])?.is_empty() {
        return Ok(());
    }
    let (_, _reservation) = engine.reserve_thread(project).await?;
    let waiting = unread(store, project)?;
    if waiting.is_none() {
        let fresh = store.untold_tasks(project, &[])?;
        let more = more_to_come(engine, &store.tasks_for_parent(project)?)?;
        let left = wait(&fresh, more, engine.gather(), now_ms());
        if !left.is_zero() {
            deliver_later(engine, project, left);
            return Ok(());
        }
    }
    let unheard = waiting
        .as_ref()
        .and_then(|entry| named(entry.client_msg_id.as_ref()?))
        .unwrap_or_default();
    let mut rows = store.untold_tasks(project, &unheard)?;
    rows.sort_by_key(|row| !unheard.contains(&row.id));
    let at = now_ms();
    let wakes = batches(store, &rows)?
        .iter()
        .map(|batch| {
            let names: Vec<&str> = batch.iter().map(|result| result.id.as_str()).collect();
            let names = names.join(",");
            DoneWake {
                tasks: batch.iter().map(|result| result.id.clone()).collect(),
                key: ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{DONE_WAKE}{at}:{names}")),
                text: report(batch),
            }
        })
        .collect();
    store.tell_passed(project, waiting.as_ref(), wakes, at)?;
    engine.wake(project);
    engine.notices().status_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workstream::tasks::fresh;

    #[test]
    fn many_results_share_one_length() {
        let store = Store::open_in_memory().unwrap();
        for (count, most) in [(1, LEAD_RESULT_CHARS), (30, LEAD_RESULTS_CHARS)] {
            let rows: Vec<TaskRow> = (0..count)
                .map(|at| {
                    let mut row = fresh(ProjectTaskId::new(), "标题".repeat(40), at, at);
                    row.stage = TaskStage::Ready;
                    row.summary = Some("结果".repeat(2_000));
                    row
                })
                .collect();
            let batches = batches(&store, &rows).unwrap();
            assert_eq!(batches.len(), 1);
            let text = report(&batches[0]);
            let length = text.chars().count();
            assert!(length <= most && length > most * 4 / 5, "{count}: {length}");
            assert!(rows.iter().all(|row| text.contains(row.id.as_str())));
        }
    }
}
