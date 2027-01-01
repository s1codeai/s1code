use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, ProjectTaskId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{Timestamp, now_ms};
use s1_protocol::workstream::task::TaskStage;

use super::{page, words};
use crate::engine::Engine;
use crate::mcp::wake::{
    LEAD_RESULT_CHARS, LEAD_RESULTS_CHARS, clipped, deliver_later, more_to_come,
};
use crate::store::{QueuedMessage, Store, StoreResult, TaskRow};

const DONE_WAKE: &str = "done:";
const SEPARATOR: &str = "\n\n---\n\n";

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
    Ok(store.queued(project)?.into_iter().find(|entry| {
        entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| named(id).is_some())
    }))
}

pub(crate) fn started_by_done_work(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    let Some(turn) = store.open_turn(project)? else {
        return Ok(false);
    };
    let heard = store.messages_of_turn(project, &turn.id)?;
    let done = |body: &ItemBody| matches!(body, ItemBody::UserMsg { client_msg_id: Some(id), .. } if named(id).is_some());
    Ok(!heard.iter().any(ItemBody::is_user_authored) && heard.first().is_some_and(done))
}

pub(crate) fn lead_has_news(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    Ok(!store.untold_tasks(project, &[])?.is_empty() || unread(store, project)?.is_some())
}

fn handed_in(store: &Store, row: &TaskRow, room: usize) -> StoreResult<String> {
    let runs = store.task_runs(&row.id)?;
    let worker = match runs.iter().rev().find(|run| !run.review) {
        Some(run) if store.has_thread(&run.thread_id)? => Some(store.thread(&run.thread_id)?),
        Some(_) | None => None,
    };
    let checked = runs.last().is_some_and(|run| run.review);
    let head = words::done(row, worker.as_ref(), checked);
    let room = room.saturating_sub(head.chars().count() + SEPARATOR.len());
    let checks = page::checks(&row.body, &runs, row.stage == TaskStage::Done);
    let body = words::handed_in(row, &checks);
    Ok(format!(
        "{head}\n\n{}",
        clipped(&body, room, "`read` shows them")
    ))
}

fn report(store: &Store, rows: &[TaskRow]) -> StoreResult<String> {
    let each = LEAD_RESULT_CHARS.min(LEAD_RESULTS_CHARS / rows.len().max(1));
    let parts = rows
        .iter()
        .map(|row| handed_in(store, row, each))
        .collect::<StoreResult<Vec<_>>>()?;
    Ok(parts.join(SEPARATOR))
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
    let rows = store.untold_tasks(project, &unheard)?;
    let text = report(store, &rows)?;
    let ids: Vec<ProjectTaskId> = rows.into_iter().map(|row| row.id).collect();
    let names: Vec<&str> = ids.iter().map(ProjectTaskId::as_str).collect();
    let at = now_ms();
    let key = ClientMsgId::from_raw(format!(
        "{WAKE_CLIENT_PREFIX}{DONE_WAKE}{at}:{}",
        names.join(",")
    ));
    store.tell_passed(project, &ids, waiting.as_ref(), &key, &text, at)?;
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
            let text = report(&store, &rows).unwrap();
            let length = text.chars().count();
            assert!(length <= most && length > most * 4 / 5, "{count}: {length}");
            assert!(rows.iter().all(|row| text.contains(row.id.as_str())));
        }
    }
}
