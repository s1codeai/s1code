use std::sync::Arc;

use s1_protocol::event::{EnvEvent, StopReason, TurnTrigger};
use s1_protocol::ids::{ClientMsgId, ProjectId, ScheduledRunId, ScheduledTaskId, ThreadId, TurnId};
use s1_protocol::model::{Actor, AgentStatus, CreationSource, ProjectSummary, Timestamp};
use s1_protocol::ops::{ThreadCreateParams, WorkspaceStrategy};
use s1_protocol::schedule::{ScheduledRunStatus, ScheduledTaskRunSummary, ScheduledTaskSummary};
use s1_protocol::{ErrorCode, RpcError};

use crate::engine::Engine;
use crate::store::{NewMessage, NewThread};

pub fn run_client_msg_id(run_id: &ScheduledRunId) -> ClientMsgId {
    ClientMsgId::from_raw(format!("cm_sched_{run_id}"))
}

pub fn publish_task(engine: &Engine, task: ScheduledTaskSummary) {
    engine.hub().publish_env(&EnvEvent::ScheduledTaskUpserted {
        task: Box::new(task),
    });
}

pub use crate::store::stop_reason_to_status;

pub fn error_code_for_run(err: &RpcError) -> String {
    err.params
        .get("reason")
        .and_then(|value| value.as_str())
        .filter(|reason| !reason.is_empty())
        .unwrap_or_else(|| err.code.as_str())
        .to_owned()
}

pub fn on_turn_finished(engine: &Engine, turn_id: &TurnId, stop: StopReason, at: Timestamp) {
    let (status, error) = stop_reason_to_status(stop);
    match engine
        .store()
        .finish_scheduled_run_for_turn(turn_id, status, error, at)
    {
        Ok(Some(task)) => publish_task(engine, task),
        Ok(None) => {}
        Err(err) => tracing::warn!(%turn_id, "scheduled run completion update failed: {err}"),
    }
}

pub async fn dispatch_run(
    engine: &Arc<Engine>,
    task: &ScheduledTaskSummary,
    run: &ScheduledTaskRunSummary,
) -> Result<ThreadId, RpcError> {
    match dispatch_inner(engine, task, run).await {
        Ok(thread_id) => Ok(thread_id),
        Err(err) => {
            let now = engine.clock().now_ms();
            let error_code = error_code_for_run(&err);
            if let Ok(Some(updated)) =
                engine
                    .store()
                    .fail_scheduled_run(&run.run_id, &task.task_id, &error_code, now)
            {
                publish_task(engine, updated);
            }
            Err(err)
        }
    }
}

async fn dispatch_inner(
    engine: &Arc<Engine>,
    task: &ScheduledTaskSummary,
    run: &ScheduledTaskRunSummary,
) -> Result<ThreadId, RpcError> {
    let existing_thread = run.thread_id.as_ref().or(task.thread_id.as_ref());
    let thread_id = match existing_thread {
        Some(id) => {
            let thread = engine.store().thread(id)?;
            if thread.archived || thread.worktree_removed {
                return Err(
                    RpcError::new(ErrorCode::InvalidParams).with("reason", "thread_unavailable")
                );
            }
            id.clone()
        }
        None => create_scheduled_thread(engine, &task.project_id, &task.title).await?,
    };
    let client_msg_id = run_client_msg_id(&run.run_id);
    let message = NewMessage {
        fresh_context: task.fresh_session,
        own_turn: true,
        trigger: TurnTrigger::Scheduled,
        ..NewMessage::text(task.prompt.clone())
    };
    let (_accepted, enqueued) = engine
        .enqueue_for_delivery(&thread_id, &client_msg_id, message)
        .await?;
    let turn_id = match enqueued {
        Some(entry) => entry.turn_id,
        None => engine
            .store()
            .queued_or_delivered_turn(&thread_id, &client_msg_id)?
            .ok_or_else(|| RpcError::internal("scheduled message missing turn_id"))?,
    };
    let now = engine.clock().now_ms();
    let save_thread = task.thread_id.is_none() && task.fresh_session;
    if let Some(updated) = engine.store().update_run_dispatched(
        &run.run_id,
        &task.task_id,
        &thread_id,
        &turn_id,
        save_thread,
        now,
    )? {
        let should_wake = updated
            .last_status
            .is_some_and(|status| !status.is_terminal());
        publish_task(engine, updated);
        if should_wake {
            engine.wake(&thread_id);
        }
    }
    Ok(thread_id)
}

pub async fn sync_or_resume_run(
    engine: &Arc<Engine>,
    task: &ScheduledTaskSummary,
    run: &ScheduledTaskRunSummary,
) -> Result<(), RpcError> {
    if let Some(turn_id) = &run.turn_id
        && let Some((Some(stop), Some(ended_at))) = engine.store().turn_terminal_state(turn_id)?
    {
        let (status, error) = stop_reason_to_status(stop);
        if let Some(updated) =
            engine
                .store()
                .finish_scheduled_run(&run.run_id, status, error, ended_at)?
        {
            publish_task(engine, updated);
        }
        return Ok(());
    }
    let _ = dispatch_run(engine, task, run).await;
    Ok(())
}

async fn create_scheduled_thread(
    engine: &Arc<Engine>,
    project_id: &ProjectId,
    title: &str,
) -> Result<ThreadId, RpcError> {
    let project = engine.store().project(project_id)?;
    let agent_id = resolve_agent_for_project(engine, &project)?;
    let plan = engine.plan_thread(ThreadCreateParams {
        project_id: project.project_id.clone(),
        agent_id,
        title: (!title.trim().is_empty()).then(|| title.to_owned()),
        model_id: None,
        effort: None,
        service_tier: None,
        permission_mode: None,
        interaction_mode: None,
        workspace_strategy: Some(WorkspaceStrategy::Root { branch: None }),
    })?;
    let new = NewThread {
        created_by: Actor::System,
        creation_source: CreationSource::Server,
        ..plan.new
    };
    let (thread, prepared) = engine
        .create_thread_in(&plan.project, &plan.strategy, new)
        .await?;
    let seed = thread.title.clone();
    let settled = engine
        .settle_thread_in(&plan.project, thread, Some(prepared), &seed)
        .await?;
    Ok(settled.thread_id)
}

pub fn resolve_agent_for_project(
    engine: &Engine,
    project: &ProjectSummary,
) -> Result<String, RpcError> {
    let settings = engine.settings();
    let candidates = [
        project.default_agent_id.as_deref(),
        settings.defaults.agent_id.as_deref(),
    ];
    for candidate in candidates.into_iter().flatten() {
        if engine.known_agent(candidate) && engine.launcher().is_enabled(candidate) {
            return Ok(candidate.to_owned());
        }
    }
    let agents = engine.agents();
    if let Some(agent) = agents
        .iter()
        .find(|a| a.enabled && a.status == AgentStatus::Ready)
        .or_else(|| agents.iter().find(|a| a.enabled))
    {
        return Ok(agent.agent_id.clone());
    }
    Err(RpcError::new(ErrorCode::AgentNotFound).with("reason", "no_available_agent"))
}

pub fn remove_queued_run_message(
    engine: &Engine,
    thread_id: &ThreadId,
    run_id: &ScheduledRunId,
) -> Result<(), RpcError> {
    let target_msg_id = run_client_msg_id(run_id);
    for entry in engine.store().queued(thread_id)? {
        if entry.client_msg_id.as_ref() == Some(&target_msg_id) {
            let _ = engine.mutate_queue(
                thread_id,
                crate::store::QueueMutation::Remove(&entry.queue_id),
            )?;
        }
    }
    Ok(())
}

pub fn cancel_missing_task_run(
    engine: &Engine,
    run_id: &ScheduledRunId,
    task_id: &ScheduledTaskId,
) {
    let _ = task_id;
    let now = engine.clock().now_ms();
    let _ = engine
        .store()
        .finish_scheduled_run(run_id, ScheduledRunStatus::Cancelled, None, now);
}
