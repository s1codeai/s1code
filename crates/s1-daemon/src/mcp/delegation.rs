use s1_protocol::ids::ThreadId;
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::now_ms;
use s1_protocol::task::CompletionDelivery;

use crate::engine::Engine;
use crate::store::{DelegatedTask, StoreResult, TaskUpdate};

pub fn stop_task(
    engine: &Engine,
    task: &DelegatedTask,
    outcome: DelegationStatus,
) -> StoreResult<()> {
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
        crate::mcp::wake::publish_result(engine, task)?;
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
