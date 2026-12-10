use s1_protocol::Op;
use s1_protocol::context::MessageContext;
use s1_protocol::ids::{ClientMsgId, ProjectId, ScheduledTaskId, ThreadId};
use s1_protocol::ops::{
    DaemonInfoGet, DaemonRestart, Empty, MessageSend, MessageSendParams, ProjectCreate,
    ProjectCreateParams, ProjectUpdate, ProjectUpdateParams, ScheduleDelete, ScheduleRunNow,
    ScheduleUpsert, SettingsUpdate, ThreadCreate, ThreadCreateParams, ThreadDelete, ThreadFork,
    ThreadProvision, ThreadProvisionParams, ThreadUpdate, ThreadUpdateParams, WorkspaceStrategy,
};
use s1_protocol::schedule::{ScheduleDeleteParams, ScheduleRunNowParams, ScheduleUpsertParams};
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workbench::ThreadForkParams;

use crate::bridge::ActionResult;
use crate::codes::FailureCode;
use crate::live;
use crate::rpc::{self, Failure, thread_ref};
use crate::view::env::{self, DaemonInfoView};
use crate::view::schedule::{self, ScheduleRunNowResultView};
use crate::view::thread::ThreadOptions;

pub fn failed(failure: Failure) -> ActionResult {
    let mut result = ActionResult::failed(failure.code);
    let detail = if matches!(
        failure.code,
        FailureCode::WorktreeFetchFailed | FailureCode::WorktreeCreateFailed
    ) {
        failure.text("detail")
    } else if failure.code == FailureCode::ScratchInsideCheckout {
        failure.text("repository")
    } else {
        None
    };
    result.detail = detail.map(str::to_owned);
    result
}

pub fn done<T>(result: Result<T, Failure>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(failure) => failed(failure),
    }
}

pub fn done_without_detail<T>(result: Result<T, impl Into<Failure>>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(failure) => ActionResult::failed(failure.into().code),
    }
}

pub fn created(result: Result<String, Failure>) -> ActionResult {
    match result {
        Ok(id) => ActionResult::with_id(id),
        Err(failure) => failed(failure),
    }
}

pub async fn perform<O: Op>(env_id: &str, params: &O::Params) -> ActionResult {
    done(rpc::call::<O>(env_id, params).await)
}

pub fn thread_patch(thread_id: String) -> ThreadUpdateParams {
    ThreadUpdateParams::new(ThreadId::from_raw(thread_id))
}

fn optional(value: String) -> Option<String> {
    Some(value).filter(|v| !v.trim().is_empty())
}

pub async fn update_settings(env_id: &str, patch: &str) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    let params: SettingsUpdateParams =
        serde_json::from_str(patch).map_err(|_| FailureCode::InvalidParams)?;
    rpc::call::<SettingsUpdate>(env_id, &params).await?;
    Ok(())
}

pub async fn create_project(env_id: &str, workspace_root: String) -> Result<String, Failure> {
    rpc::environment(env_id)?;
    if workspace_root.trim().is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ProjectCreateParams {
        workspace_root,
        name: None,
        default_agent_id: None,
    };
    let project = rpc::call::<ProjectCreate>(env_id, &params).await?;
    Ok(project.project_id.to_string())
}

pub async fn rename_project(env_id: &str, project_id: String, name: String) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    if name.trim().is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ProjectUpdateParams {
        project_id: ProjectId::from_raw(project_id),
        name: Some(name),
        default_agent_id: None,
        worktree_sparse_patterns_path: None,
    };
    rpc::call::<ProjectUpdate>(env_id, &params).await?;
    Ok(())
}

pub async fn create_thread(
    env_id: &str,
    project_id: String,
    agent_id: String,
    options: ThreadOptions,
) -> Result<String, Failure> {
    let params = ThreadCreateParams {
        workspace_strategy: options
            .workspace
            .map(WorkspaceStrategy::try_from)
            .transpose()?,
        project_id: ProjectId::from_raw(project_id),
        agent_id,
        title: optional(options.title),
        permission_mode: Some(options.permission_mode.into()),
        model_id: optional(options.model),
        effort: if options.service_tier.is_some() {
            Some(options.effort)
        } else {
            optional(options.effort)
        },
        service_tier: options.service_tier.and_then(optional),
        interaction_mode: Some(options.interaction_mode.into()),
    };
    let thread = if matches!(
        params.workspace_strategy,
        Some(WorkspaceStrategy::Worktree { .. })
    ) {
        let params = ThreadProvisionParams {
            create: params,
            initial_message: options.initial_message,
        };
        rpc::call::<ThreadProvision>(env_id, &params).await?
    } else {
        rpc::call::<ThreadCreate>(env_id, &params).await?
    };
    Ok(thread.thread_id.to_string())
}

pub async fn rename_thread(env_id: &str, thread_id: String, title: String) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    let title = title.trim().to_owned();
    if title.is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ThreadUpdateParams {
        title: Some(title),
        ..thread_patch(thread_id)
    };
    rpc::call::<ThreadUpdate>(env_id, &params).await?;
    Ok(())
}

pub async fn delete_thread(env_id: &str, thread_id: String) -> ActionResult {
    match rpc::call::<ThreadDelete>(env_id, &thread_ref(thread_id)).await {
        Ok(deleted) => deleted
            .worktree_path
            .map_or_else(ActionResult::ok, ActionResult::with_id),
        Err(failure) => failed(failure),
    }
}

pub async fn fork_thread(
    env_id: &str,
    parent_thread_id: String,
    title: Option<String>,
) -> Result<String, Failure> {
    let params = ThreadForkParams {
        parent_thread_id: ThreadId::from_raw(parent_thread_id),
        title: title.and_then(optional),
    };
    let thread = rpc::call::<ThreadFork>(env_id, &params).await?;
    Ok(thread.thread_id.to_string())
}

pub async fn send_message(
    env_id: &str,
    thread_id: String,
    text: String,
    fresh_context: bool,
    draft_context: Option<String>,
) -> Result<String, Failure> {
    if text.trim().is_empty() {
        rpc::environment(env_id)?;
        return Err(FailureCode::EmptyMessage.into());
    }
    let context = draft_context
        .map(|json| serde_json::from_str::<MessageContext>(&json))
        .transpose()
        .map_err(|_| FailureCode::InvalidParams)?;
    let session = rpc::session(env_id)?;
    let params = MessageSendParams {
        thread_id: ThreadId::from_raw(thread_id),
        client_msg_id: live::client_msg_id(&session),
        text,
        fresh_context,
        context,
    };
    let accepted = session.request::<MessageSend>(&params).await?;
    Ok(accepted.item_id.to_string())
}

pub async fn send_initial_message(
    env_id: &str,
    thread_id: String,
    text: String,
) -> Result<String, Failure> {
    if text.trim().is_empty() {
        return Err(FailureCode::EmptyMessage.into());
    }
    let thread_id = ThreadId::from_raw(thread_id);
    let params = MessageSendParams {
        client_msg_id: ClientMsgId::initial(&thread_id),
        thread_id,
        text,
        fresh_context: false,
        context: None,
    };
    let accepted = rpc::call::<MessageSend>(env_id, &params).await?;
    Ok(accepted.item_id.to_string())
}

pub async fn daemon_info(env_id: &str) -> Option<DaemonInfoView> {
    let info = rpc::call::<DaemonInfoGet>(env_id, &Empty {}).await.ok()?;
    Some(env::daemon_info(&info))
}

pub async fn restart_daemon(env_id: &str) -> ActionResult {
    match rpc::call::<DaemonRestart>(env_id, &Empty {}).await {
        Ok(_) => ActionResult::ok(),
        Err(failure) => failed(failure),
    }
}

pub async fn set_scheduled_task_enabled(
    env_id: &str,
    task_id: String,
    enabled: bool,
) -> ActionResult {
    if let Err(failure) = rpc::environment(env_id) {
        return failed(failure);
    }
    let trimmed = task_id.trim();
    if trimmed.is_empty() {
        return ActionResult::failed(FailureCode::InvalidParams);
    }
    let params = ScheduleUpsertParams {
        task_id: Some(ScheduledTaskId::from_raw(trimmed)),
        enabled: Some(enabled),
        ..ScheduleUpsertParams::default()
    };
    perform::<ScheduleUpsert>(env_id, &params).await
}

pub async fn run_scheduled_task_now(env_id: &str, task_id: String) -> ScheduleRunNowResultView {
    if let Err(failure) = rpc::environment(env_id) {
        return schedule::run_now_err(failure);
    }
    let trimmed = task_id.trim();
    if trimmed.is_empty() {
        return schedule::run_now_err(FailureCode::InvalidParams.into());
    }
    let params = ScheduleRunNowParams {
        task_id: ScheduledTaskId::from_raw(trimmed),
    };
    match rpc::call::<ScheduleRunNow>(env_id, &params).await {
        Ok(result) => schedule::run_now_ok(result),
        Err(failure) => schedule::run_now_err(failure),
    }
}

pub async fn delete_scheduled_task(env_id: &str, task_id: String) -> ActionResult {
    if let Err(failure) = rpc::environment(env_id) {
        return failed(failure);
    }
    let trimmed = task_id.trim();
    if trimmed.is_empty() {
        return ActionResult::failed(FailureCode::InvalidParams);
    }
    let params = ScheduleDeleteParams {
        task_id: ScheduledTaskId::from_raw(trimmed),
    };
    perform::<ScheduleDelete>(env_id, &params).await
}

#[cfg(test)]
mod tests {
    use s1_protocol::{ErrorCode, RpcError};

    use super::*;

    fn failure(code: ErrorCode) -> Failure {
        RpcError::new(code)
            .with("detail", "fatal: no such ref")
            .into()
    }

    #[test]
    fn worktree_and_scratch_failures_carry_their_detail() {
        let fetch = failed(failure(ErrorCode::WorktreeFetchFailed));
        assert_eq!(fetch.code, Some(FailureCode::WorktreeFetchFailed));
        assert_eq!(fetch.detail.as_deref(), Some("fatal: no such ref"));
        let create = done::<()>(Err(failure(ErrorCode::WorktreeCreateFailed)));
        assert_eq!(create.detail.as_deref(), Some("fatal: no such ref"));
        assert_eq!(failed(failure(ErrorCode::Internal)).detail, None);
        let plain = done_without_detail::<()>(Err(failure(ErrorCode::WorktreeFetchFailed)));
        assert_eq!(plain.code, Some(FailureCode::WorktreeFetchFailed));
        assert_eq!(plain.detail, None);
        let scratch = failed(
            RpcError::new(ErrorCode::ScratchInsideCheckout)
                .with("repository", "/Users/me")
                .into(),
        );
        assert_eq!(scratch.code, Some(FailureCode::ScratchInsideCheckout));
        assert_eq!(scratch.detail.as_deref(), Some("/Users/me"));
    }

    #[test]
    fn created_results_carry_the_new_id() {
        let created = created(Ok("thr_1".into()));
        assert!(created.ok);
        assert_eq!(created.id.as_deref(), Some("thr_1"));
        assert_eq!(done(Ok(())), ActionResult::ok());
    }
}
