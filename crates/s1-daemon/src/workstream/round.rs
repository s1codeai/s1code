use std::sync::Arc;

use s1_protocol::ids::{ClientMsgId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::{DelegationStatus, ItemBody};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::wake::{child_place, heading};

use crate::engine::Engine;
use crate::store::{DelegatedTask, StoreResult};

const MINUTE: Timestamp = 60 * 1000;
const QUIET: Timestamp = 20 * MINUTE;
const NAP_AFTER: Timestamp = 4 * MINUTE;
const NAP_BEFORE: Timestamp = 55 * MINUTE;
const NAP_TOKENS: u64 = 80_000;
const NAP: &str = "nap:";
const COMPACT: &str = "/compact";

impl Engine {
    pub async fn look_after_projects(self: &Arc<Self>, now: Timestamp) -> StoreResult<bool> {
        let mut again = false;
        for project in self.store().workstream_ids()? {
            super::start_ready(self, &project).await?;
            again |= mind_chats(self, &project, now)?;
            again |= rest(self, &project, now)?;
        }
        Ok(again)
    }
}

fn mind_chats(engine: &Engine, project: &ThreadId, now: Timestamp) -> StoreResult<bool> {
    let store = engine.store();
    let mut open = false;
    for task in store.tasks_for_parent(project)? {
        let Some(child) = task.child_thread_id.as_ref() else {
            continue;
        };
        if task.status.is_terminal() || !store.has_thread(child)? {
            continue;
        }
        open = true;
        let chat = store.thread(child)?;
        let last = store.last_event_at(child)?.unwrap_or(task.updated_at);
        let quiet = !task.is_queued()
            && chat.status.is_busy()
            && chat.pending_request.is_none()
            && now - last >= QUIET;
        if quiet && super::tasks::lead_has_news(store, project)? {
            continue;
        }
        if !store.mark_quiet(&task.task_id, quiet.then_some(now))? {
            continue;
        }
        engine.hub().thread_upserted(&store.thread(child)?);
        if quiet {
            tell_quiet(engine, &task, child, last, now)?;
        }
    }
    Ok(open)
}

fn tell_quiet(
    engine: &Engine,
    task: &DelegatedTask,
    child: &ThreadId,
    last: Timestamp,
    now: Timestamp,
) -> StoreResult<()> {
    let text = format!(
        "{}:\nNo output for {} minutes. Look with s1_thread_read whether it waits for something slow or is stuck. Leave it alone when it only waits, otherwise redirect or stop it.",
        heading(
            &task.task_id,
            &task.title,
            &child_place(child),
            DelegationStatus::Running
        ),
        (now - last) / MINUTE,
    );
    let key = format!("{WAKE_CLIENT_PREFIX}quiet:{}:{last}", task.task_id);
    super::tell_lead(engine, &task.parent_thread_id, &key, &text, now)
}

fn may_rest(engine: &Engine, project: &ThreadSummary) -> StoreResult<bool> {
    let store = engine.store();
    Ok(!project.archived
        && !project.status.is_busy()
        && project.pending_request.is_none()
        && engine
            .launcher()
            .capabilities(&project.agent_id)
            .is_some_and(|caps| caps.compact)
        && store.queue_len(&project.thread_id)? == 0
        && !super::tasks::lead_has_news(store, &project.thread_id)?
        && store.open_turn(&project.thread_id)?.is_none())
}

fn rest(engine: &Engine, id: &ThreadId, now: Timestamp) -> StoreResult<bool> {
    let store = engine.store();
    let project = store.thread(id)?;
    let Some((turn, ended, tokens)) = store.last_context(id)? else {
        return Ok(false);
    };
    let idle = now - ended;
    if tokens < NAP_TOKENS || idle >= NAP_BEFORE || !may_rest(engine, &project)? {
        return Ok(false);
    }
    let rested = store
        .read_timeline(|reader| reader.turn_items(id, &turn))?
        .iter()
        .any(|item| {
            matches!(&item.body, ItemBody::UserMsg { client_msg_id: Some(id), .. }
                if id.as_str().strip_prefix(WAKE_CLIENT_PREFIX).is_some_and(|key| key.starts_with(NAP)))
        });
    if rested {
        return Ok(false);
    }
    if idle >= NAP_AFTER {
        let key = ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{NAP}{turn}"));
        store.enqueue_message(id, &key, COMPACT, now)?;
        engine.wake(id);
    }
    Ok(true)
}
