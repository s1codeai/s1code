use s1_protocol::ids::{TaskId, ThreadId, TurnId};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::model_selection::ModelSelection;
use s1_protocol::task::{
    CompletionDelivery, CompletionWake, DelegationMode, Isolation, ProviderOption,
};

use super::tools::messaging::is_provider_subagent;
use super::tools::text::subagent_title;
use crate::engine::Engine;
use crate::store::{DelegatedTask, QueuedMessage, StoreResult, TaskUpdate};
use crate::workstream::weight::{self, Choice};

pub(crate) struct Raised {
    pub choice: Choice,
    pub options: Vec<ProviderOption>,
}

impl Raised {
    fn keep_on(&self, engine: &Engine, task: &TaskId) -> StoreResult<()> {
        engine.store().reassign_task(
            task,
            &self.choice.selection,
            &self.options,
            self.choice.work,
            now_ms(),
        )
    }
}

pub(crate) fn follow_up(
    engine: &Engine,
    child: &ThreadSummary,
    entry: &QueuedMessage,
    raised: Option<&Raised>,
) -> StoreResult<Option<TaskId>> {
    let Some(parent) = &child.parent_thread_id else {
        return Ok(None);
    };
    let current = ModelSelection::from(child);
    let (options, work) = match engine.store().task_for_child(&child.thread_id)? {
        Some(last) if last.status.is_terminal() => {
            let work = weight::given(engine, &last, &current)?;
            (last.options, work)
        }
        None if is_provider_subagent(child) => (Vec::new(), None),
        Some(last) => {
            if let Some(raised) = raised {
                raised.keep_on(engine, &last.task_id)?;
            }
            return Ok(None);
        }
        None => return Ok(None),
    };
    if engine.store().thread(parent)?.archived {
        return Ok(None);
    }
    let parent_run = engine.store().runs(parent)?.pop().map(|run| run.turn_id);
    let at = now_ms();
    let task = DelegatedTask {
        remote_child: None,
        remote_stop: None,
        after: Vec::new(),
        work,
        task_id: TaskId::from_raw(format!(
            "{}{}",
            TaskId::PREFIX,
            entry.turn_id.as_str().trim_start_matches(TurnId::PREFIX)
        )),
        parent_thread_id: parent.clone(),
        parent_run_id: parent_run,
        child_thread_id: Some(child.thread_id.clone()),
        title: subagent_title(&child.title, None, &entry.text, 1),
        task: entry.text.clone(),
        role: None,
        isolation: Isolation::Shared,
        mode: DelegationMode::Async,
        provider_instance_id: child.agent_id.clone(),
        model: child.model_id.clone(),
        options,
        runtime_mode: child.permission_mode,
        interaction_mode: child.interaction_mode,
        status: DelegationStatus::Running,
        completion_wake: if engine.store().run_of_chat(&child.thread_id)?.is_some() {
            CompletionWake::SettledOnly
        } else {
            CompletionWake::Always
        },
        completion_delivery: None,
        summary: None,
        client_request_id: None,
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    engine.store().insert_task(&task)?;
    if let Some(raised) = raised {
        raised.keep_on(engine, &task.task_id)?;
    }
    engine.publish_background(parent);
    Ok(Some(task.task_id))
}

pub fn stop_task(
    engine: &Engine,
    task: &DelegatedTask,
    outcome: DelegationStatus,
) -> StoreResult<()> {
    if task.remote_child.is_some() {
        engine
            .store()
            .request_remote_stop(&task.task_id, outcome, now_ms())?;
        if let Some(origin) = engine.remote.get() {
            origin.peers.changes.send_replace(());
        }
        engine.notices().status_changed();
        return Ok(());
    }
    let busy = if let Some(child) = &task.child_thread_id {
        engine.mutate_queue(child, crate::store::QueueMutation::Clear)?;
        engine.interrupt(child);
        stop_children(engine, child, DelegationStatus::Interrupted)?;
        engine.store().thread(child)?.status.is_busy()
    } else {
        false
    };
    let settles_now = !busy || outcome == DelegationStatus::Interrupted;
    engine.store().update_task(
        &task.task_id,
        TaskUpdate {
            status: settles_now.then_some(outcome),
            completion_delivery: Some(CompletionDelivery::Disposed),
            ..TaskUpdate::default()
        },
        now_ms(),
    )?;
    if settles_now {
        crate::workstream::abandon_setup(engine, task)?;
        crate::mcp::wake::publish_result(engine, task)?;
        engine.notices().slots_changed(&task.parent_thread_id);
    }
    engine.notices().status_changed();
    Ok(())
}

pub fn stop_children(
    engine: &Engine,
    parent: &ThreadId,
    outcome: DelegationStatus,
) -> StoreResult<()> {
    let mut first = None;
    for task in engine.store().tasks_for_parent(parent)? {
        if task.status.is_terminal() {
            continue;
        }
        if let Err(err) = stop_task(engine, &task, outcome) {
            first.get_or_insert(err);
        }
    }
    first.map_or(Ok(()), Err)
}
