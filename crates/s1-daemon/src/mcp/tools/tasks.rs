pub(crate) mod remote;
use std::path::PathBuf;
use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, RequestId, TaskId, ThreadId, TurnId};
use s1_protocol::item::{ActionCode, DelegationStatus};
use s1_protocol::model::{
    AgentInfo, CloudRun, ProjectSummary, ThreadStatus, ThreadSummary, Timestamp, now_ms,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{
    CompletionDelivery, CompletionWake, DelegationMode, InteractionMode, Isolation, ProviderOption,
    WorkState,
};
use s1_protocol::workstream::weight::{Weight, WorkPick, WorkRow};
use serde::{Deserialize, Serialize};

use super::target::{Inheritable, Target, resolve_child, weigh};
use super::text::{first_line_title, subagent_title};
use super::{Context, active_run, delegated_from, pending_permissions_for};
use crate::engine::Engine;
use crate::git::repo;
use crate::mcp::args::{Prompt, RequestKey, Title, json_or_text, wait_budget};
use crate::mcp::delegation::stop_task;
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::mcp::{thread_link, wake};
use crate::store::{DelegatedTask, NewMessage, NewThread, RunRow, StoreResult, TaskUpdate};
use crate::workstream::weight::Table;
use crate::worktree::PreparedWorkspace;

pub const RUNNING_TASK_NEXT: &str = "Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.";

s1_protocol::string_enum! {
    pub enum Role {
        Implementation => "implementation",
        Research => "research",
        Review => "review",
        Design => "design",
        Test => "test",
        General => "general",
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegateArgs {
    task: Prompt,
    #[serde(default, deserialize_with = "json_or_text")]
    target: Option<Target>,
    title: Option<Title>,
    role: Option<Role>,
    weight: Option<Weight>,
    #[serde(default)]
    isolation: Option<Isolation>,
    #[serde(default)]
    after: Vec<TaskId>,
    #[serde(default)]
    mode: Option<DelegationMode>,
    timeout_ms: Option<f64>,
    client_request_id: Option<RequestKey>,
    runtime_mode: Option<Inheritable<PermissionMode>>,
    interaction_mode: Option<Inheritable<InteractionMode>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusArgs {
    task_id: TaskId,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelArgs {
    task_id: TaskId,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingApproval {
    request_id: RequestId,
    kind: ActionCode,
    run_id: Option<TurnId>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    task_id: TaskId,
    child_thread_id: Option<ThreadId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_child: Option<crate::store::RemoteChild>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    child_run_id: Option<TurnId>,
    child_node_id: TaskId,
    pub status: DelegationStatus,
    work_state: WorkState,
    has_pending_child_runs: bool,
    latest_terminal_run_id: Option<TurnId>,
    latest_terminal_status: Option<DelegationStatus>,
    latest_terminal_summary: Option<String>,
    latest_terminal_result_context_transfer_id: Option<String>,
    provider_instance_id: String,
    model: Option<String>,
    executed_model: Option<String>,
    options: Vec<ProviderOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<WorkPick>,
    summary: Option<String>,
    result_context_transfer_id: Option<String>,
    has_pending_question: bool,
    pending_approval: Option<PendingApproval>,
    wait_timed_out: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelPending {
    CancelRequested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum CancelStatus {
    Pending(CancelPending),
    Settled(DelegationStatus),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelResult {
    task_id: TaskId,
    status: CancelStatus,
}

pub fn task_prompt(task: &str, role: Option<Role>) -> String {
    match role {
        None | Some(Role::General) => task.to_owned(),
        Some(role) => format!(
            "Act as the {} sub-agent for this task.\n\n{task}",
            role.as_str()
        ),
    }
}

pub(crate) async fn child_worktree_strategy(
    engine: &Engine,
    parent: &ThreadSummary,
) -> ToolResult<s1_protocol::ops::WorkspaceStrategy> {
    let project = engine.store().project(&parent.project_id)?;
    let root = PathBuf::from(&project.workspace_root);
    let parent_cwd = parent
        .worktree_path
        .as_ref()
        .map_or_else(|| root.clone(), PathBuf::from);
    let base = repo::head(&parent_cwd)
        .await
        .map_err(|_| ToolError::invalid("Unable to resolve the parent checkout commit."))?;
    Ok(s1_protocol::ops::WorkspaceStrategy::Worktree {
        base_ref: base.into(),
        branch: None,
        start_from_origin: Some(false),
    })
}

fn task_id_for(child: &ThreadId) -> TaskId {
    let suffix = child
        .as_str()
        .strip_prefix(ThreadId::PREFIX)
        .unwrap_or(child.as_str());
    TaskId::from_raw(format!("{}{suffix}", TaskId::PREFIX))
}

pub async fn delegate(cx: &Context<'_>, args: DelegateArgs) -> ToolResult<TaskView> {
    let mut args = args;
    let mut target = args.target.take().unwrap_or_default();
    if let Some(environment) = target
        .environment_id
        .take()
        .filter(|id| id != crate::mcp::LOCAL_ENVIRONMENT)
    {
        return remote::delegate(cx, args, target, &environment).await;
    }
    let (_, reservation) = cx.engine.reserve_thread(&cx.scope.thread_id).await?;
    let (parent, parent_run) = delegating_parent(cx, &target)?;
    if let Some(key) = &args.client_request_id
        && let Some(existing) = cx.store().task_for_request(&parent.thread_id, key)?
    {
        return Ok(respond(cx.engine, &existing)?);
    }
    let isolation = args.isolation.unwrap_or(Isolation::Shared);
    let mode = args.mode.unwrap_or(DelegationMode::Async);
    let title = child_title(cx, &parent, &args)?;
    let scratch = cx.store().project(&parent.project_id)?.is_scratch();
    let reservation = (isolation != Isolation::Worktree || scratch).then_some(reservation);
    let after = predecessors(
        cx,
        &parent,
        queues(&parent, isolation),
        std::mem::take(&mut args.after),
    )?;
    let sending = Sending {
        parent: &parent,
        parent_run: Some(parent_run.turn_id),
        place: &parent,
        target,
        task: args.task.as_str().to_owned(),
        title,
        role: args.role,
        weight: args.weight,
        isolation,
        mode,
        wake: mode.completion_wake(),
        after,
        client_request_id: args.client_request_id.map(RequestKey::into_string),
        runtime_mode: args.runtime_mode,
        interaction_mode: args.interaction_mode,
    };
    let task = send_out(cx.engine, sending).await?;
    drop(reservation);
    if task.is_queued() {
        cx.engine.notices().slots_changed(&parent.thread_id);
    }
    match mode {
        DelegationMode::Async => Ok(respond(cx.engine, &task)?),
        DelegationMode::Wait => {
            await_settled(cx.engine, &task.task_id, wait_budget(args.timeout_ms)).await
        }
    }
}

fn queues(parent: &ThreadSummary, isolation: Isolation) -> bool {
    parent.workstream.is_some() && isolation != Isolation::Cloud
}

pub(crate) struct Sending<'a> {
    pub parent: &'a ThreadSummary,
    pub parent_run: Option<TurnId>,
    pub place: &'a ThreadSummary,
    pub target: Target,
    pub task: String,
    pub title: String,
    pub role: Option<Role>,
    pub weight: Option<Weight>,
    pub isolation: Isolation,
    pub mode: DelegationMode,
    pub wake: CompletionWake,
    pub after: Vec<TaskId>,
    pub client_request_id: Option<String>,
    pub runtime_mode: Option<Inheritable<PermissionMode>>,
    pub interaction_mode: Option<Inheritable<InteractionMode>>,
}

pub(crate) async fn send_out(
    engine: &std::sync::Arc<Engine>,
    sending: Sending<'_>,
) -> ToolResult<DelegatedTask> {
    let Sending {
        parent,
        isolation,
        mut target,
        ..
    } = sending;
    let agents = engine.agents();
    let work = weigh_child(
        engine,
        &agents,
        parent,
        &mut target,
        sending.role,
        sending.weight,
        isolation,
    )?;
    let mut child = resolve_child(
        engine,
        &agents,
        parent,
        &target,
        sending.runtime_mode,
        sending.interaction_mode,
    )?;
    if isolation == Isolation::Cloud {
        child.move_to_cloud()?;
    }
    let at = now_ms();
    let project = engine.store().project(&parent.project_id)?;
    let new = child.new_thread(parent, sending.title.clone());
    let thread = create_child_thread(engine, sending.place, &project, isolation, new, at).await?;
    engine.hub().thread_upserted(&thread);
    let task = DelegatedTask {
        remote_child: None,
        remote_stop: None,
        after: sending.after,
        work,
        task_id: task_id_for(&thread.thread_id),
        parent_thread_id: parent.thread_id.clone(),
        parent_run_id: sending.parent_run,
        child_thread_id: Some(thread.thread_id.clone()),
        title: sending.title,
        task: sending.task,
        role: sending.role.map(|role| role.as_str().to_owned()),
        isolation,
        mode: sending.mode,
        provider_instance_id: child.agent.agent_id.clone(),
        model: child.model,
        options: child.options,
        runtime_mode: child.runtime_mode,
        interaction_mode: child.interaction_mode,
        status: if queues(parent, isolation) {
            DelegationStatus::Queued
        } else {
            DelegationStatus::Starting
        },
        completion_wake: sending.wake,
        completion_delivery: None,
        summary: None,
        client_request_id: sending.client_request_id,
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    engine.store().insert_task(&task)?;
    engine.publish_background(&task.parent_thread_id);
    engine.send_message(
        &thread.thread_id,
        &ClientMsgId::from_raw(format!("s1-task:{}", task.task_id)),
        NewMessage {
            delegated_from: Some(delegated_from(parent)),
            ..NewMessage::text(task_prompt(&task.task, sending.role))
        },
    )?;
    Ok(task)
}

fn weigh_child(
    engine: &Engine,
    agents: &[AgentInfo],
    project: &ThreadSummary,
    target: &mut Target,
    role: Option<Role>,
    weight: Option<Weight>,
    isolation: Isolation,
) -> ToolResult<Option<WorkPick>> {
    if project.workstream.is_none() {
        return Ok(None);
    }
    let table = Table {
        engine,
        agents,
        project,
    };
    weigh(&table, target, work_row(role, weight), isolation).map(Some)
}

fn child_title(
    cx: &Context<'_>,
    parent: &ThreadSummary,
    args: &DelegateArgs,
) -> ToolResult<String> {
    let ordinal = cx.store().tasks_for_parent(&parent.thread_id)?.len() + 1;
    Ok(subagent_title(
        &parent.title,
        args.title.as_deref().and_then(first_line_title).as_deref(),
        &args.task,
        ordinal,
    ))
}

fn work_row(role: Option<Role>, weight: Option<Weight>) -> WorkRow {
    match role {
        Some(Role::Review) => WorkRow::Review,
        Some(Role::Implementation | Role::Research | Role::Design | Role::Test | Role::General)
        | None => weight.unwrap_or(Weight::Standard).into(),
    }
}

fn predecessors(
    cx: &Context<'_>,
    parent: &ThreadSummary,
    queues: bool,
    mut after: Vec<TaskId>,
) -> ToolResult<Vec<TaskId>> {
    if after.is_empty() {
        return Ok(after);
    }
    if !queues {
        return Err(ToolError::invalid(
            "`after` works only for local chats a Project's chat sends out.",
        ));
    }
    let known = cx.store().tasks_for_parent(&parent.thread_id)?;
    after.dedup();
    match after
        .iter()
        .find(|id| !known.iter().any(|task| task.task_id == **id))
    {
        Some(id) => Err(ToolError::invalid(format!(
            "`after` names {id}, which is not a task this chat sent out. Use the taskId that delegate_task or s1_thread_send returned."
        ))),
        None => Ok(after),
    }
}

fn delegating_parent(cx: &Context<'_>, target: &Target) -> ToolResult<(ThreadSummary, RunRow)> {
    let parent = cx.caller()?;
    cx.engine.thread_workspace(&parent.thread_id)?;
    target.require_parent_workspace(&parent)?;
    let parent_run = active_run(cx.store(), &parent.thread_id)?.ok_or_else(|| {
        ToolError::new(
            FailureCode::ParentNotActive,
            "Delegated tasks require an active run owned by this MCP provider session.",
        )
    })?;
    Ok((parent, parent_run))
}

async fn create_child_thread(
    engine: &std::sync::Arc<Engine>,
    parent: &ThreadSummary,
    project: &ProjectSummary,
    isolation: Isolation,
    new: NewThread,
    at: Timestamp,
) -> ToolResult<ThreadSummary> {
    if isolation == Isolation::Worktree && !project.is_scratch() {
        let strategy = child_worktree_strategy(engine, parent).await?;
        if engine.store().workstream_root(&parent.thread_id)?.is_some() {
            return Ok(crate::workstream::plan_worktree_child(
                engine, new, &strategy, at,
            )?);
        }
        let (_, task) = engine.begin_provision(new, strategy, None)?;
        return task
            .await
            .map_err(|error| ToolError::invalid(error.to_string()))?
            .map_err(|err| ToolError::refused(err.to_string()));
    }
    let workspace = match parent
        .worktree_path
        .as_ref()
        .filter(|path| !path.is_empty())
    {
        Some(path) => PreparedWorkspace::Existing {
            path: PathBuf::from(path),
            branch: parent.branch.clone(),
            _reservation: None,
        },
        None => PreparedWorkspace::Root(None),
    };
    let thread = workspace.record(engine, new, at, Default::default())?;
    if isolation == Isolation::Cloud {
        return Ok(engine
            .store()
            .set_cloud(&thread.thread_id, &CloudRun::default())?);
    }
    Ok(thread)
}

fn load(engine: &Engine, task_id: &TaskId) -> ToolResult<DelegatedTask> {
    engine.store().task(task_id)?.ok_or_else(|| {
        ToolError::new(
            FailureCode::TaskNotFound,
            format!("Task {task_id} no longer exists."),
        )
    })
}

async fn await_settled(
    engine: &Engine,
    task_id: &TaskId,
    timeout: Duration,
) -> ToolResult<TaskView> {
    let deadline = tokio::time::Instant::now() + timeout;
    let settled = engine
        .notices()
        .settle(deadline, || {
            let task = load(engine, task_id)?;
            let current = view(engine, &task)?;
            if current.status.is_terminal() || current.status == DelegationStatus::Waiting {
                return Ok(Some(respond(engine, &task)?));
            }
            Ok::<_, ToolError>(None)
        })
        .await?;
    if let Some(settled) = settled {
        return Ok(settled);
    }
    engine
        .store()
        .update_task(task_id, TaskUpdate::wake(CompletionWake::Always), now_ms())?;
    let task = load(engine, task_id)?;
    if task.status.is_terminal() {
        wake::deliver(engine, &task.parent_thread_id).await?;
    }
    Ok(timed_out_view(engine, &load(engine, task_id)?)?)
}

fn live_status(engine: &Engine, task: &DelegatedTask) -> StoreResult<DelegationStatus> {
    if task.status.is_terminal() {
        return Ok(task.status);
    }
    let Some(child) = &task.child_thread_id else {
        return Ok(task.status);
    };
    Ok(match engine.store().thread(child)?.status {
        ThreadStatus::WaitingApproval => DelegationStatus::Waiting,
        ThreadStatus::Running => DelegationStatus::Running,
        ThreadStatus::Idle
        | ThreadStatus::Completed
        | ThreadStatus::Failed
        | ThreadStatus::Cancelled
        | ThreadStatus::Interrupted => task.status,
    })
}

fn timed_out_view(engine: &Engine, task: &DelegatedTask) -> StoreResult<TaskView> {
    Ok(TaskView {
        wait_timed_out: true,
        ..view(engine, task)?
    })
}

fn view(engine: &Engine, task: &DelegatedTask) -> StoreResult<TaskView> {
    let status = live_status(engine, task)?;
    let terminal = status.is_terminal();
    let child = task.child_thread_id.as_ref();
    let runs = match child {
        Some(child) => engine.store().runs(child)?,
        None => Vec::new(),
    };
    let has_pending_child_runs = match child {
        Some(child) => engine
            .store()
            .tasks_for_parent(child)?
            .iter()
            .any(|grandchild| !grandchild.status.is_terminal()),
        None => false,
    };
    let remote = task.remote_child.as_ref();
    let child_run_id = runs
        .last()
        .map(|run| run.turn_id.clone())
        .or_else(|| remote.map(|r| r.run_id.clone()));
    let pending_approval = match child {
        Some(child) => pending_permissions_for(engine.store(), child)?
            .into_iter()
            .next()
            .map(|permission| PendingApproval {
                request_id: permission.request_id,
                kind: permission.action,
                run_id: child_run_id.clone(),
            }),
        None => None,
    };
    let summary = terminal
        .then(|| crate::mcp::wake::result_of(engine, task))
        .flatten();
    Ok(TaskView {
        task_id: task.task_id.clone(),
        remote_child: remote.cloned(),
        child_thread_id: child
            .cloned()
            .or_else(|| remote.map(|r| r.thread_id.clone())),
        link: remote
            .map(|r| {
                crate::mcp::environment_thread_link(
                    &r.environment_id,
                    &r.thread_id,
                    Some(&task.title),
                )
            })
            .or_else(|| {
                child.map(|id| {
                    let title = engine.store().thread(id).ok().map(|thread| thread.title);
                    thread_link(id, title.as_deref())
                })
            }),
        child_run_id,
        child_node_id: task.task_id.clone(),
        status,
        work_state: match (terminal, has_pending_child_runs) {
            (false, _) => WorkState::Working,
            (true, true) => WorkState::WaitingForChildren,
            (true, false) => WorkState::ResultAvailable,
        },
        has_pending_child_runs,
        latest_terminal_run_id: runs
            .iter()
            .rev()
            .find(|run| !run.is_active())
            .map(|run| run.turn_id.clone())
            .or_else(|| remote.filter(|_| terminal).map(|r| r.run_id.clone())),
        latest_terminal_status: terminal.then_some(status),
        latest_terminal_summary: summary.clone(),
        latest_terminal_result_context_transfer_id: None,
        provider_instance_id: task.provider_instance_id.clone(),
        model: task.model.clone(),
        executed_model: None,
        options: task.options.clone(),
        work: task.work,
        summary,
        result_context_transfer_id: None,
        has_pending_question: match child {
            Some(child) => engine.store().has_pending_question(child)?,
            None => remote.is_some_and(|r| !r.questions.is_empty()),
        },
        pending_approval,
        wait_timed_out: false,
        next: (!terminal && task.completion_wake == CompletionWake::Always)
            .then_some(RUNNING_TASK_NEXT),
    })
}

fn respond(engine: &Engine, task: &DelegatedTask) -> StoreResult<TaskView> {
    let result = view(engine, task)?;
    let claimable = !matches!(
        task.completion_delivery,
        Some(CompletionDelivery::Delivered | CompletionDelivery::Disposed)
    );
    if result.status.is_terminal() && claimable {
        engine.store().update_task(
            &task.task_id,
            TaskUpdate::delivery(CompletionDelivery::Delivered),
            now_ms(),
        )?;
    }
    Ok(result)
}

fn own_task(cx: &Context<'_>, task_id: &TaskId) -> ToolResult<DelegatedTask> {
    cx.store()
        .task(task_id)?
        .filter(|task| task.parent_thread_id == cx.scope.thread_id)
        .ok_or_else(|| {
            ToolError::new(
                FailureCode::TaskNotFound,
                format!("Task {task_id} was not started by this thread."),
            )
        })
}

pub fn status(cx: &Context<'_>, args: StatusArgs) -> ToolResult<TaskView> {
    let task = own_task(cx, &args.task_id)?;
    Ok(respond(cx.engine, &task)?)
}

pub fn cancel(cx: &Context<'_>, args: CancelArgs) -> ToolResult<CancelResult> {
    let task = own_task(cx, &args.task_id)?;
    if !task.status.is_terminal() {
        stop_task(cx.engine, &task, DelegationStatus::Cancelled)?;
    }
    let settled = load(cx.engine, &task.task_id)?.status;
    Ok(CancelResult {
        task_id: task.task_id,
        status: if settled.is_terminal() {
            CancelStatus::Settled(settled)
        } else {
            CancelStatus::Pending(CancelPending::CancelRequested)
        },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn titles_and_prompts_come_from_the_task() {
        assert_eq!(
            first_line_title("\n  Review the auth flow\nmore").as_deref(),
            Some("Review the auth flow")
        );
        assert_eq!(first_line_title(" \n "), None);
        assert_eq!(
            subagent_title(
                "Parent",
                None,
                "  Review the auth flow\nReport findings.  ",
                1
            ),
            "Review the auth flow\nReport findings."
        );
        assert_eq!(subagent_title("Parent", None, " ", 3), "Parent subagent 3");
        let long = "x".repeat(80);
        assert_eq!(
            subagent_title("P", Some(&long), "", 1),
            format!("{}...", "x".repeat(69))
        );
        assert_eq!(
            task_prompt("Do it", Some(Role::Review)),
            "Act as the review sub-agent for this task.\n\nDo it"
        );
        assert_eq!(task_prompt("Do it", Some(Role::General)), "Do it");
        assert_eq!(
            task_id_for(&ThreadId::from_raw("thr_ABC")).as_str(),
            "tsk_ABC"
        );
    }

    #[test]
    fn arguments_decode() {
        let args: DelegateArgs = serde_json::from_value(json!({
            "task": "Review",
            "target": "{\"providerInstanceId\":\"codex\",\"options\":[{\"id\":\"reasoningEffort\",\"value\":\"low\"}]}",
            "mode": "wait",
            "runtimeMode": "inherit",
        }))
        .unwrap();
        let target = args.target.unwrap();
        assert_eq!(target.provider_instance_id.as_deref(), Some("codex"));
        assert_eq!(target.options.unwrap().0[0].id, "reasoningEffort");
        assert_eq!(args.mode, Some(DelegationMode::Wait));
        assert!(
            serde_json::from_value::<DelegateArgs>(json!({ "task": "x", "role": "boss" })).is_err()
        );
        assert!(serde_json::from_value::<DelegateArgs>(json!({ "task": " " })).is_err());
        for target in [
            json!({"environment_id": "peer"}),
            json!({"machineId": "peer"}),
        ] {
            assert!(
                serde_json::from_value::<DelegateArgs>(
                    json!({"task":"list files","target":target})
                )
                .is_err()
            );
        }
    }

    #[test]
    fn cancel_status_serializes() {
        assert_eq!(
            serde_json::to_value(CancelStatus::Pending(CancelPending::CancelRequested)).unwrap(),
            "cancel_requested"
        );
        assert_eq!(
            serde_json::to_value(CancelStatus::Settled(DelegationStatus::Cancelled)).unwrap(),
            "cancelled"
        );
    }
}
