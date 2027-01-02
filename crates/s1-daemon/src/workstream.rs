pub(crate) mod asks;
pub(crate) mod chats;
pub(crate) mod checks;
pub(crate) mod clock;
pub(crate) mod digest;
pub(crate) mod events;
pub(crate) mod fallback;
pub(crate) mod feed;
pub(crate) mod findings;
pub(crate) mod folder;
pub(crate) mod learn;
pub(crate) mod memory;
pub(crate) mod model;
pub(crate) mod on_disk;
pub(crate) mod opening;
pub(crate) mod outside;
pub(crate) mod page;
pub(crate) mod prompt;
pub(crate) mod round;
pub(crate) mod routines;
pub(crate) mod tasks;
pub(crate) mod weight;

use std::sync::Arc;

use s1_protocol::RpcError;
use s1_protocol::event::StopReason;
use s1_protocol::host::HostPressureLevel;
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId};
use s1_protocol::item::{DelegationStatus, ItemBody};
use s1_protocol::model::{Actor, CreationSource, ThreadSummary, Timestamp, now_ms};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::task::CompletionDelivery;
use s1_protocol::workstream::weight::WorkRow;
use s1_protocol::worktree::WorktreeSetup;

use crate::engine::Engine;
use crate::mcp::delegation::stop_task;
use crate::mcp::wake;
use crate::store::worktree::SetupCheckout;
use crate::store::{
    BranchName, DelegatedTask, NewThread, QueueMutation, StoreResult, TaskUpdate,
    ThreadInitialization,
};
use crate::sync::LockExt;

pub(crate) const NIGHT_HOUR: i8 = 3;

pub(crate) fn chat_in(engine: &Engine, project: &ThreadSummary, title: &str) -> NewThread {
    let mut new = NewThread {
        title: title.to_owned(),
        ..NewThread::child_of(project, Actor::User, CreationSource::default())
    };
    if let Some(stream) = &project.workstream {
        new.permission_mode = stream.child_permission;
        if let Some((model, _)) = weight::set(engine, project, WorkRow::Standard) {
            new.agent_id.clone_from(&model.agent_id);
            new.model_id = Some(model.model_id.clone()).filter(|id| !id.is_empty());
            new.effort = model.options.effort;
            new.service_tier = model.options.service_tier;
        }
    }
    if let Some(caps) = engine.launcher().capabilities(&new.agent_id) {
        new.permission_mode = caps.narrow(new.permission_mode);
    }
    new
}

pub(crate) fn open_chat(
    engine: &Engine,
    project: &ThreadSummary,
    title: &str,
) -> StoreResult<ThreadSummary> {
    let chat = engine
        .store()
        .create_thread(chat_in(engine, project, title), now_ms())?;
    engine.hub().thread_upserted(&chat);
    Ok(chat)
}

pub(crate) fn turn_ended(
    engine: &Arc<Engine>,
    thread: &ThreadId,
    stop: StopReason,
) -> StoreResult<()> {
    let Some(project) = engine.store().workstream_root(thread)? else {
        return Ok(());
    };
    if stop == StopReason::Failed {
        match fallback::take_over(engine, &project, thread) {
            Ok(true) => return Ok(()),
            Ok(false) => (),
            Err(error) => {
                tracing::warn!(%thread, ?error, "switching to the fallback model failed");
            }
        }
    }
    settle(engine, &project, thread)?;
    engine.workstream_alarm.notify_one();
    digest::turn_ended(engine, &project, thread, stop)
}

pub(crate) fn tell_lead(
    engine: &Engine,
    lead: &ThreadId,
    key: &str,
    text: &str,
    at: Timestamp,
) -> StoreResult<()> {
    engine
        .store()
        .enqueue_message(lead, &ClientMsgId::from_raw(key), text, at)?;
    engine.wake(lead);
    engine.notices().status_changed();
    Ok(())
}

pub(crate) struct Outcome {
    pub failed: bool,
    pub text: Option<String>,
}

pub(crate) fn outcome(
    engine: &Engine,
    thread: &ThreadId,
    message: &ItemId,
) -> StoreResult<Option<Outcome>> {
    let store = engine.store();
    let Some(message) = store.item(thread, message)? else {
        return Ok(None);
    };
    let Some(mut run) = store.finished_run(&message.turn_id)? else {
        return Ok(None);
    };
    if run.stop_reason == Some(StopReason::Failed)
        && store.fallback(thread)?.is_some()
        && let Some(later) = store.latest_run(thread, true)?
    {
        run = later;
    }
    let text = store
        .latest_agent_message(thread, &run.turn_id)?
        .and_then(|item| match item.body {
            ItemBody::AgentMsg { text } => Some(text),
            _ => None,
        });
    Ok(Some(Outcome {
        failed: matches!(
            run.stop_reason,
            None | Some(StopReason::Failed | StopReason::Cancelled)
        ),
        text,
    }))
}

pub(crate) fn settle(engine: &Engine, project: &ThreadId, thread: &ThreadId) -> StoreResult<()> {
    if routines::settle(engine, project, thread)? {
        folder::publish(engine, project)?;
    }
    Ok(())
}

pub(crate) fn settle_all(engine: &Engine) -> StoreResult<()> {
    for thread in engine.store().threads_awaiting_an_end()? {
        if let Some(project) = engine.store().workstream_root(&thread)? {
            settle(engine, &project, &thread)?;
        }
    }
    Ok(())
}

pub(crate) fn plan_worktree_child(
    engine: &Engine,
    new: NewThread,
    strategy: &WorkspaceStrategy,
    at: Timestamp,
) -> StoreResult<ThreadSummary> {
    engine.store().create_thread_at(
        new,
        at,
        None,
        None,
        BranchName::Final,
        ThreadInitialization {
            strategy: Some(strategy),
            ..Default::default()
        },
    )
}

pub(crate) async fn resume(engine: &Arc<Engine>) -> StoreResult<()> {
    for project in engine.store().workstream_ids()? {
        tasks::pick_up(engine, &project).await?;
        tasks::advance(engine, &project).await?;
    }
    for parent in engine.store().parents_with_queued_children()? {
        start_ready(engine, &parent).await?;
    }
    Ok(())
}

async fn start_ready(engine: &Arc<Engine>, parent: &ThreadId) -> StoreResult<()> {
    let ready = claim_ready(engine, parent)?;
    start_all(engine, &ready).await
}

pub(crate) async fn slots_changed(engine: &Arc<Engine>, parent: &ThreadId) -> StoreResult<()> {
    if !engine.store().has_thread(parent)? {
        return Ok(());
    }
    tasks::advance(engine, parent).await?;
    let ready = claim_ready(engine, parent)?;
    let told = wake::deliver(engine, parent).await;
    start_all(engine, &ready).await?;
    told
}

fn claim_ready(engine: &Engine, parent: &ThreadId) -> StoreResult<Vec<DelegatedTask>> {
    let strained = {
        let pressure = engine.host_pressure.locked();
        [pressure.cpu, pressure.memory].contains(&HostPressureLevel::Severe)
    };
    let claims = engine
        .store()
        .claim_ready_children(parent, strained, now_ms())?;
    for chat in &claims.closer {
        engine.hub().thread_upserted(&engine.store().thread(chat)?);
    }
    Ok(claims.ready)
}

async fn start_all(engine: &Arc<Engine>, ready: &[DelegatedTask]) -> StoreResult<()> {
    for task in ready {
        start(engine, task).await?;
    }
    Ok(())
}

pub(crate) async fn start_now(engine: &Arc<Engine>, child: &ThreadId) -> StoreResult<()> {
    match engine.store().claim_queued_child(child, now_ms())? {
        Some(task) => start(engine, &task).await,
        None => Ok(()),
    }
}

async fn start(engine: &Arc<Engine>, task: &DelegatedTask) -> StoreResult<()> {
    let Some(child) = &task.child_thread_id else {
        return Ok(());
    };
    hand_over(engine, task, child)?;
    engine.workstream_alarm.notify_one();
    engine.publish_background(&task.parent_thread_id);
    let thread = engine.publish_setup(child)?;
    engine.notices().status_changed();
    if thread.worktree_setup.is_none() {
        engine.wake(child);
        return Ok(());
    }
    let origin = origin_of(engine, task)?;
    let strategy = match crate::mcp::tools::tasks::child_worktree_strategy(engine, &origin).await {
        Ok(strategy) => strategy,
        Err(_) => engine.store().setup_strategy(child)?,
    };
    if settled(engine, task)? {
        return Ok(());
    }
    let setup = match engine.start_setup(child, strategy) {
        Ok(setup) => setup,
        Err(error) => return setup_failed(engine, task, &error.to_string()).await,
    };
    let (engine, task) = (engine.clone(), task.clone());
    tokio::spawn(async move {
        let failure = match setup.await {
            Ok(Ok(_)) => return,
            Ok(Err(error)) => error.to_string(),
            Err(error) => error.to_string(),
        };
        if let Err(error) = setup_failed(&engine, &task, &failure).await {
            tracing::warn!(task = %task.task_id, %error, "reporting a failed worktree failed");
        }
    });
    Ok(())
}

fn hand_over(engine: &Engine, task: &DelegatedTask, child: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    let mut before = Vec::new();
    for id in &task.after {
        if let Some(done) = store.task(id)?.filter(|task| task.status.is_terminal()) {
            before.push(DelegatedTask {
                summary: wake::result_of(engine, &done),
                ..done
            });
        }
    }
    let Some(entry) = store.queued(child)?.into_iter().next() else {
        return Ok(());
    };
    if before.is_empty() {
        return Ok(());
    }
    let text = format!(
        "{}\n\n## Results it builds on\n\n{}",
        entry.text,
        wake::lead_text(&before)
    );
    engine.mutate_queue(child, QueueMutation::Edit(&entry, &text))?;
    Ok(())
}

fn origin_of(engine: &Engine, task: &DelegatedTask) -> StoreResult<ThreadSummary> {
    let store = engine.store();
    if let [only] = task.after.as_slice()
        && let Some(done) = store.task(only)?
        && let Some(child) = &done.child_thread_id
        && store.has_thread(child)?
    {
        let chat = store.thread(child)?;
        if chat.worktree_path.is_some() && !chat.worktree_removed {
            return Ok(chat);
        }
    }
    store.thread(&task.parent_thread_id)
}

fn settled(engine: &Engine, task: &DelegatedTask) -> StoreResult<bool> {
    Ok(engine
        .store()
        .task(&task.task_id)?
        .is_none_or(|task| task.status.is_terminal()))
}

async fn setup_failed(
    engine: &Arc<Engine>,
    task: &DelegatedTask,
    failure: &str,
) -> StoreResult<()> {
    if settled(engine, task)? {
        return Ok(());
    }
    let cancelled = match &task.child_thread_id {
        Some(child) => {
            engine.store().thread(child)?.worktree_setup == Some(WorktreeSetup::Cancelled)
        }
        None => false,
    };
    engine.store().update_task(
        &task.task_id,
        TaskUpdate {
            status: Some(if cancelled {
                DelegationStatus::Cancelled
            } else {
                DelegationStatus::Failed
            }),
            summary: Some(format!("Its worktree could not be prepared: {failure}")),
            completion_delivery: Some(CompletionDelivery::Pending),
            ..TaskUpdate::default()
        },
        now_ms(),
    )?;
    wake::publish_result(engine, task)?;
    engine.notices().slots_changed(&task.parent_thread_id);
    Ok(())
}

pub(crate) fn abandon_setup(engine: &Engine, task: &DelegatedTask) -> StoreResult<()> {
    let Some(child) = &task.child_thread_id else {
        return Ok(());
    };
    let preparing = engine
        .store()
        .thread(child)?
        .worktree_setup
        .is_some_and(|stage| !stage.is_stopped());
    if preparing && engine.cancel_setup(child).is_err() {
        engine.store().set_setup(
            child,
            Some(WorktreeSetup::Cancelled),
            SetupCheckout::Detached,
        )?;
        engine.publish_setup(child)?;
    }
    Ok(())
}

pub(crate) fn stop_queued(engine: &Engine, child: &ThreadId) -> Result<bool, RpcError> {
    let Some(task) = engine
        .store()
        .task_for_child(child)?
        .filter(DelegatedTask::is_queued)
    else {
        return Ok(false);
    };
    engine.mutate_queue(child, QueueMutation::Clear)?;
    engine.store().update_task(
        &task.task_id,
        TaskUpdate {
            status: Some(DelegationStatus::Cancelled),
            completion_delivery: Some(CompletionDelivery::Pending),
            ..TaskUpdate::default()
        },
        now_ms(),
    )?;
    abandon_setup(engine, &task)?;
    wake::publish_result(engine, &task)?;
    engine.notices().slots_changed(&task.parent_thread_id);
    engine.notices().status_changed();
    Ok(true)
}

pub(crate) fn drop_queued(engine: &Engine, thread: &ThreadId) -> Result<(), RpcError> {
    stop_queued(engine, thread)?;
    for task in engine.store().tasks_for_parent(thread)? {
        if task.is_queued() {
            stop_task(engine, &task, DelegationStatus::Cancelled)?;
        }
    }
    Ok(())
}
