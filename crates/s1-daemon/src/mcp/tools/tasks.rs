use std::path::PathBuf;
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ClientMsgId, ProjectId, RequestId, TaskId, ThreadId, TurnId};
use s1_protocol::item::{ActionCode, DelegatedFrom, DelegationStatus};
use s1_protocol::model::{Actor, AgentInfo, CreationSource, ThreadStatus, ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{
    CompletionDelivery, CompletionWake, DelegationMode, InteractionMode, Isolation, ProviderOption,
    WorkState,
};
use serde::{Deserialize, Serialize};

use super::{Context, agent_ready, driver_kind, unavailable_reason};
use crate::engine::Engine;
use crate::git::worktree;
use crate::mcp::args::{Name, Options, Prompt, RequestKey, Title, json_or_text};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::mcp::{thread_link, wake};
use crate::store::{DelegatedTask, NewMessage, NewThread, StoreResult, TaskUpdate};
use crate::workspace::PreparedWorkspace;

pub const RUNNING_TASK_NEXT: &str = "Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.";
const DEFAULT_WAIT: Duration = Duration::from_secs(30);
const MAX_WAIT: Duration = Duration::from_secs(45);
const SUBAGENT_TITLE_MAX: usize = 72;
const SUBAGENT_TITLE_KEEP: usize = 69;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Implementation,
    Research,
    Review,
    Design,
    Test,
    General,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Implementation => "implementation",
            Self::Research => "research",
            Self::Review => "review",
            Self::Design => "design",
            Self::Test => "test",
            Self::General => "general",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Inheritable<T> {
    Inherit(InheritKeyword),
    Value(T),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InheritKeyword {
    Inherit,
}

impl<T: Copy> Inheritable<T> {
    fn resolve(option: Option<Self>, inherited: T) -> T {
        match option {
            None | Some(Self::Inherit(_)) => inherited,
            Some(Self::Value(value)) => value,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target {
    provider_instance_id: Option<Name>,
    driver_kind: Option<Name>,
    model: Option<Name>,
    options: Option<Options>,
    environment_id: Option<String>,
    project_id: Option<ProjectId>,
}

impl Target {
    pub(super) fn model_name(&self) -> Option<&str> {
        self.model.as_deref()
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
    #[serde(default)]
    isolation: Option<Isolation>,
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

pub fn first_line_title(text: &str) -> Option<String> {
    text.split(['\r', '\n', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

pub fn truncate_utf16(text: &str, max: usize, keep: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text.to_owned();
    }
    let mut units = 0;
    let kept: String = text
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= keep
        })
        .collect();
    format!("{kept}...")
}

pub fn subagent_title(
    parent_title: &str,
    title: Option<&str>,
    prompt: &str,
    ordinal: usize,
) -> String {
    let detail = title
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .or_else(|| Some(prompt.trim()).filter(|prompt| !prompt.is_empty()));
    match detail {
        Some(detail) => truncate_utf16(detail, SUBAGENT_TITLE_MAX, SUBAGENT_TITLE_KEEP),
        None => format!("{parent_title} subagent {ordinal}"),
    }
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

pub(super) fn resolve_agent<'a>(
    agents: &'a [AgentInfo],
    parent: &ThreadSummary,
    target: &Target,
) -> ToolResult<&'a AgentInfo> {
    let found = match (&target.provider_instance_id, &target.driver_kind) {
        (Some(id), _) => agents.iter().find(|agent| agent.agent_id == id.as_str()),
        (None, Some(kind)) => agents.iter().find(|agent| {
            driver_kind(agent).as_str() == kind.as_str() || agent.kind.as_str() == kind.as_str()
        }),
        (None, None) => agents
            .iter()
            .find(|agent| agent.agent_id == parent.agent_id),
    };
    let requested = target
        .provider_instance_id
        .as_deref()
        .or(target.driver_kind.as_deref())
        .unwrap_or(&parent.agent_id);
    let agent = found.ok_or_else(|| {
        ToolError::new(
            FailureCode::ProviderUnavailable,
            format!(
                "Provider {requested} is not configured here. Call orchestrator_capabilities to see the providers."
            ),
        )
    })?;
    if !agent.enabled || !agent_ready(agent) {
        return Err(ToolError::new(
            FailureCode::ProviderUnavailable,
            format!(
                "{}. Tell the user; do not run its CLI yourself.",
                unavailable_reason(agent)
            ),
        ));
    }
    Ok(agent)
}

pub(super) fn resolve_model(
    engine: &Engine,
    agent: &AgentInfo,
    parent: &ThreadSummary,
    requested: Option<&str>,
) -> ToolResult<Option<String>> {
    let Some(requested) = requested else {
        return Ok(if agent.agent_id == parent.agent_id {
            parent.model_id.clone()
        } else {
            engine
                .settings()
                .agent_or_default(&agent.agent_id)
                .default_model
        });
    };
    let found = agent.models.iter().find(|model| {
        model.model_id.eq_ignore_ascii_case(requested) || model.name.eq_ignore_ascii_case(requested)
    });
    match found {
        Some(model) => Ok(Some(model.model_id.clone())),
        None if agent.models.is_empty() => Ok(Some(requested.to_owned())),
        None => Err(ToolError::new(
            FailureCode::ModelUnavailable,
            format!(
                "Model {requested} is not available for {}. Available: {}.",
                agent.name,
                agent
                    .models
                    .iter()
                    .filter(|model| !model.hidden)
                    .map(|model| model.model_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn narrowed<T>(
    parent: T,
    requested: Option<Inheritable<T>>,
    label: &str,
    code: FailureCode,
) -> ToolResult<T>
where
    T: Copy + Ord + std::fmt::Display,
{
    let mode = Inheritable::resolve(requested, parent);
    if mode > parent {
        return Err(ToolError::new(
            code,
            format!("Child {label} mode {mode} is broader than parent mode {parent}."),
        ));
    }
    Ok(mode)
}

pub fn resolve_runtime_mode(
    parent: PermissionMode,
    requested: Option<Inheritable<PermissionMode>>,
) -> ToolResult<PermissionMode> {
    narrowed(
        parent,
        requested,
        "runtime",
        FailureCode::RuntimeModeEscalationDenied,
    )
}

pub(super) fn supported_modes(
    caps: &s1_protocol::model::Capabilities,
    runtime: PermissionMode,
    explicit: bool,
    interaction: InteractionMode,
) -> ToolResult<PermissionMode> {
    if explicit && !caps.permission_modes.contains(&runtime) {
        return Err(ToolError::invalid(
            "The selected provider does not support that permission mode.",
        ));
    }
    if interaction == InteractionMode::Plan && !caps.plan {
        return Err(ToolError::invalid(
            "The selected provider does not support plan mode.",
        ));
    }
    Ok(caps.narrow(runtime))
}

pub fn resolve_interaction_mode(
    parent: InteractionMode,
    requested: Option<Inheritable<InteractionMode>>,
) -> ToolResult<InteractionMode> {
    narrowed(
        parent,
        requested,
        "interaction",
        FailureCode::InteractionModeEscalationDenied,
    )
}

pub(super) fn resolve_options(
    agent: &AgentInfo,
    parent: &ThreadSummary,
    target: &Target,
    model_id: Option<&str>,
) -> Vec<ProviderOption> {
    let mut options = match &target.options {
        Some(Options(options)) => options.clone(),
        None if agent.agent_id == parent.agent_id => {
            thread_options(parent, driver_kind(agent).effort_option())
        }
        None => Vec::new(),
    };
    let model = agent
        .models
        .iter()
        .find(|model| Some(model.model_id.as_str()) == model_id);
    options.retain(|option| {
        option.id != "serviceTier"
            || ((target.options.is_some() || model_id == parent.model_id.as_deref())
                && option
                    .value
                    .as_str()
                    .is_some_and(|tier| model.is_some_and(|model| model.supports_tier(tier))))
    });
    options
}

pub(super) fn thread_options(thread: &ThreadSummary, effort_id: &str) -> Vec<ProviderOption> {
    [
        (effort_id, &thread.effort),
        ("serviceTier", &thread.service_tier),
    ]
    .into_iter()
    .filter_map(|(id, value)| {
        Some(ProviderOption {
            id: id.to_owned(),
            value: value.as_deref()?.into(),
        })
    })
    .collect()
}

pub(super) fn service_tier_of(options: &[ProviderOption]) -> Option<String> {
    options
        .iter()
        .find(|option| option.id == "serviceTier")
        .and_then(|option| option.value.as_str())
        .map(str::to_owned)
}

pub(super) fn effort_of(options: &[ProviderOption]) -> Option<String> {
    options
        .iter()
        .find(|option| matches!(option.id.as_str(), "effort" | "reasoningEffort"))
        .and_then(|option| option.value.as_str())
        .map(str::to_owned)
}

async fn child_worktree_strategy(
    engine: &Engine,
    parent: &ThreadSummary,
) -> ToolResult<s1_protocol::ops::WorkspaceStrategy> {
    let project = engine.store().project(&parent.project_id)?;
    let root = PathBuf::from(&project.workspace_root);
    let parent_cwd = parent
        .worktree_path
        .as_ref()
        .map_or_else(|| root.clone(), PathBuf::from);
    let base = worktree::head(&parent_cwd)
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
    let target = args.target.unwrap_or_default();
    if target.environment_id.is_some() {
        return Err(ToolError::invalid(
            "Linked environments are not enabled here; say to enable Settings → Labs → Linked environments.",
        ));
    }
    let (_, reservation) = cx.engine.reserve_thread(&cx.scope.thread_id).await?;
    let parent = cx.caller()?;
    cx.engine.thread_workspace(&parent.thread_id)?;
    if target
        .project_id
        .as_ref()
        .is_some_and(|project| *project != parent.project_id)
    {
        return Err(ToolError::invalid(
            "A local task runs in this thread's project. Omit target.projectId, or pass target.environmentId to run it in that environment's project.",
        ));
    }
    let parent_run = cx
        .store()
        .runs(&parent.thread_id)?
        .pop()
        .filter(|run| run.ended_at.is_none())
        .ok_or_else(|| {
            ToolError::new(
                FailureCode::ParentNotActive,
                "Delegated tasks require an active run owned by this MCP provider session.",
            )
        })?;
    if let Some(key) = &args.client_request_id
        && let Some(existing) = cx.store().task_for_request(&parent.thread_id, key)?
    {
        return Ok(respond(cx.engine, &existing, false)?);
    }
    let agents = cx.engine.agents();
    let agent = resolve_agent(&agents, &parent, &target)?;
    let model = resolve_model(cx.engine, agent, &parent, target.model.as_deref())?;
    let options = resolve_options(agent, &parent, &target, model.as_deref());
    let runtime_mode = resolve_runtime_mode(parent.permission_mode, args.runtime_mode)?;
    let interaction_mode =
        resolve_interaction_mode(parent.interaction_mode, args.interaction_mode)?;
    let runtime_mode = supported_modes(
        &agent.capabilities,
        runtime_mode,
        matches!(args.runtime_mode, Some(Inheritable::Value(_))),
        interaction_mode,
    )?;
    let isolation = args.isolation.unwrap_or(Isolation::Shared);
    let mode = args.mode.unwrap_or(DelegationMode::Async);
    let ordinal = cx.store().tasks_for_parent(&parent.thread_id)?.len() + 1;
    let title = subagent_title(
        &parent.title,
        args.title.as_deref().and_then(first_line_title).as_deref(),
        &args.task,
        ordinal,
    );
    let at = now_ms();
    let project = cx.store().project(&parent.project_id)?;
    let reservation =
        (isolation == Isolation::Shared || project.is_scratch()).then_some(reservation);
    let new = NewThread {
        project_id: parent.project_id.clone(),
        parent_thread_id: Some(parent.thread_id.clone()),
        title: title.clone(),
        agent_id: agent.agent_id.clone(),
        model_id: model.clone(),
        effort: effort_of(&options),
        service_tier: service_tier_of(&options),
        permission_mode: runtime_mode,
        interaction_mode,
        created_by: Actor::Agent,
        creation_source: CreationSource::Mcp,
    };
    let child = if isolation == Isolation::Worktree && !project.is_scratch() {
        let strategy = child_worktree_strategy(cx.engine, &parent).await?;
        let (_, task) = cx.engine.begin_provision(new, strategy, None)?;
        task.await
            .map_err(|error| ToolError::invalid(error.to_string()))?
            .map_err(|err| ToolError::new(FailureCode::OrchestrationError, err.to_string()))?
    } else {
        let workspace = match parent
            .worktree_path
            .as_ref()
            .filter(|_| project.is_scratch())
        {
            Some(path) => PreparedWorkspace::Existing {
                path: PathBuf::from(path),
                branch: None,
                _reservation: None,
            },
            None => PreparedWorkspace::Root(None),
        };
        workspace.record(cx.engine, new, at)?
    };
    cx.engine.hub().publish_env(&EnvEvent::ThreadUpserted {
        thread: Box::new(child.clone()),
    });
    let task = DelegatedTask {
        task_id: task_id_for(&child.thread_id),
        parent_thread_id: parent.thread_id.clone(),
        parent_run_id: Some(parent_run.turn_id),
        child_thread_id: Some(child.thread_id.clone()),
        title,
        task: args.task.as_str().to_owned(),
        role: args.role.map(|role| role.as_str().to_owned()),
        isolation,
        mode,
        provider_instance_id: agent.agent_id.clone(),
        model,
        options,
        runtime_mode,
        interaction_mode,
        status: DelegationStatus::Starting,
        completion_wake: mode.completion_wake(),
        completion_delivery: None,
        summary: None,
        client_request_id: args.client_request_id.map(RequestKey::into_string),
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    cx.store().insert_task(&task)?;
    cx.engine.send_message(
        &child.thread_id,
        &ClientMsgId::from_raw(format!("s1-task:{}", task.task_id)),
        NewMessage {
            delegated_from: Some(DelegatedFrom {
                parent_thread_id: parent.thread_id.clone(),
                agent_id: parent.agent_id.clone(),
            }),
            ..NewMessage::text(task_prompt(&task.task, args.role))
        },
    )?;
    drop(reservation);
    match mode {
        DelegationMode::Async => Ok(respond(cx.engine, &task, false)?),
        DelegationMode::Wait => {
            let timeout = args
                .timeout_ms
                .filter(|ms| ms.is_finite())
                .map_or(DEFAULT_WAIT, |ms| Duration::from_millis(ms.max(1.0) as u64))
                .min(MAX_WAIT);
            await_settled(cx.engine, &task.task_id, timeout).await
        }
    }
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
    let mut changes = engine.notices().subscribe();
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        changes.borrow_and_update();
        let task = load(engine, task_id)?;
        let current = view(engine, &task, false)?;
        if current.status.is_terminal() || current.status == DelegationStatus::Waiting {
            return Ok(respond(engine, &task, false)?);
        }
        match tokio::time::timeout_at(deadline, changes.changed()).await {
            Ok(Ok(())) => continue,
            Ok(Err(_)) | Err(_) => break,
        }
    }
    engine
        .store()
        .update_task(task_id, TaskUpdate::wake(CompletionWake::Always), now_ms())?;
    let task = load(engine, task_id)?;
    if task.status.is_terminal() {
        wake::deliver(engine, &task.parent_thread_id).await?;
    }
    Ok(view(engine, &load(engine, task_id)?, true)?)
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
        _ => task.status,
    })
}

fn view(engine: &Engine, task: &DelegatedTask, wait_timed_out: bool) -> StoreResult<TaskView> {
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
    let child_run_id = runs.last().map(|run| run.turn_id.clone());
    let pending_approval = match child {
        Some(child) => engine
            .store()
            .pending_permissions()?
            .into_iter()
            .find(|permission| permission.thread_id == *child)
            .map(|permission| PendingApproval {
                request_id: permission.request_id,
                kind: permission.action,
                run_id: child_run_id.clone(),
            }),
        None => None,
    };
    let summary = terminal.then(|| task.summary.clone()).flatten();
    Ok(TaskView {
        task_id: task.task_id.clone(),
        child_thread_id: child.cloned(),
        link: child.map(|id| {
            let title = engine.store().thread(id).ok().map(|thread| thread.title);
            thread_link(id, title.as_deref())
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
            .find(|run| run.ended_at.is_some())
            .map(|run| run.turn_id.clone()),
        latest_terminal_status: terminal.then_some(status),
        latest_terminal_summary: summary.clone(),
        latest_terminal_result_context_transfer_id: None,
        provider_instance_id: task.provider_instance_id.clone(),
        model: task.model.clone(),
        executed_model: None,
        options: task.options.clone(),
        summary,
        result_context_transfer_id: None,
        has_pending_question: child
            .is_some_and(|child| super::queue::has_pending_question(engine, child)),
        pending_approval,
        wait_timed_out,
        next: (!terminal && task.completion_wake == CompletionWake::Always)
            .then_some(RUNNING_TASK_NEXT),
    })
}

fn respond(engine: &Engine, task: &DelegatedTask, wait_timed_out: bool) -> StoreResult<TaskView> {
    let result = view(engine, task, wait_timed_out)?;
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
    Ok(respond(cx.engine, &task, false)?)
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

pub fn stop_task(
    engine: &Engine,
    task: &DelegatedTask,
    outcome: DelegationStatus,
) -> StoreResult<()> {
    let Some(child) = &task.child_thread_id else {
        return Ok(());
    };
    engine.mutate_queue(child, crate::store::QueueMutation::Clear)?;
    engine.interrupt(child);
    stop_children(engine, child, DelegationStatus::Interrupted)?;
    let busy = engine.store().thread(child)?.status.is_busy();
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
        crate::mcp::wake::publish_result(engine, child)?;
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn runtime_mode_never_widens() {
        use PermissionMode::*;
        assert_eq!(resolve_runtime_mode(Auto, None).unwrap(), Auto);
        let inherit: Inheritable<PermissionMode> =
            serde_json::from_value(json!("inherit")).unwrap();
        assert_eq!(resolve_runtime_mode(Auto, Some(inherit)).unwrap(), Auto);
        assert_eq!(
            resolve_runtime_mode(FullAccess, Some(Inheritable::Value(ApprovalRequired))).unwrap(),
            ApprovalRequired
        );
        assert_eq!(
            resolve_runtime_mode(AutoAcceptEdits, Some(Inheritable::Value(FullAccess)))
                .unwrap_err()
                .code,
            FailureCode::RuntimeModeEscalationDenied
        );
    }

    #[test]
    fn plan_children_stay_in_plan() {
        use InteractionMode::*;
        assert_eq!(resolve_interaction_mode(Plan, None).unwrap(), Plan);
        assert_eq!(
            resolve_interaction_mode(Default, Some(Inheritable::Value(Plan))).unwrap(),
            Plan
        );
        let denied = resolve_interaction_mode(Plan, Some(Inheritable::Value(Default))).unwrap_err();
        assert_eq!(denied.code, FailureCode::InteractionModeEscalationDenied);
        assert_eq!(
            denied.message,
            "Child interaction mode default is broader than parent mode plan."
        );
    }

    #[test]
    fn titles_and_prompts_follow_t3() {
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
    fn arguments_decode_like_t3() {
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
    }

    #[test]
    fn cancel_status_serializes_like_t3() {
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
