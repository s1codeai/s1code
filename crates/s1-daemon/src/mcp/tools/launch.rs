use s1_protocol::ids::{ClientMsgId, ProjectId, ThreadId, TurnId};
use s1_protocol::model::{Actor, AgentInfo, CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::attachments::{AttachmentList, claim_pending};
use super::status::Status;
use super::target::{
    Inheritable, ModelSelection, ModelSelectionArg, Target, effort_of, inherited_selection,
    resolve_child, resolve_interaction_mode, resolve_runtime_mode, service_tier_of,
    supported_modes, validate_selection,
};
use super::text::output_request_problem;
use super::text::{first_line_title, truncate_utf16};
use super::{Context, delegated_from, effective_model};
use crate::mcp::args::{Name, RequestKey, Text};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::store::{NewMessage, NewThread};
use crate::worktree::{PlacementError, PreparedWorkspace, WorkspaceError};
use s1_protocol::attachment::Attachment;

pub(super) const MAX_BATCH_THREADS: usize = 20;
const BATCH_TITLE_CHARS: usize = 80;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchArgs {
    environment_id: Option<String>,
    project_id: Option<ProjectId>,
    #[serde(default)]
    scratch: bool,
    title: Name,
    #[serde(default)]
    generate_title: bool,
    model_selection: Option<ModelSelectionArg>,
    runtime_mode: Option<PermissionMode>,
    interaction_mode: Option<InteractionMode>,
    workspace_strategy: Option<WorkspaceStrategy>,
    message: Option<Text<120_000>>,
    #[serde(default)]
    attachments: AttachmentList,
    output_schema: Option<Map<String, Value>>,
    client_request_id: Option<RequestKey>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    thread_id: ThreadId,
    link: String,
    project_id: ProjectId,
    model_selection: ModelSelection,
    run_id: Option<TurnId>,
    status: Option<Status>,
}

fn launch_command(cx: &Context<'_>, key: &RequestKey) -> String {
    let payload = Value::Array(vec![
        Value::String(cx.scope.provider_session_id.clone()),
        Value::String(key.as_str().to_owned()),
    ])
    .to_string();
    let digest = Sha256::digest(payload.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("mcp:launch:{hex}")
}

fn attachments_problem(attachments: &AttachmentList) -> Option<ToolError> {
    let pending = attachments
        .as_slice()
        .iter()
        .all(|attachment| crate::attachments::is_pending(&attachment.id));
    (!pending).then(|| ToolError::invalid("A new thread accepts only pending attachment uploads."))
}

fn worktree_hint(error: &WorkspaceError, start_from_origin: bool) -> String {
    match error {
        WorkspaceError::NotRepository => {
            "Use workspaceStrategy: {type: \"root\"}, or pass the projectId of a Git repository."
                .to_owned()
        }
        WorkspaceError::BranchExists => {
            "Pass a branch name that does not exist yet, or omit branch to get a generated name."
                .to_owned()
        }
        WorkspaceError::BranchConflict { branch, .. } => {
            let sibling = branch.replace('/', "-");
            if sibling == *branch {
                "Use a name that does not nest under or contain an existing branch.".to_owned()
            } else {
                format!(
                    "Use a name that does not nest under or contain an existing branch, such as \"{sibling}\"."
                )
            }
        }
        WorkspaceError::BaseRef => {
            let tail = if start_from_origin {
                "; no remote of the project has it either."
            } else {
                ", or set startFromOrigin:true if it exists only on a remote."
            };
            format!("Pass a branch, tag, or commit that exists there{tail}")
        }
        WorkspaceError::SparsePatternsUnavailable(_) => {
            "Choose a starting ref that contains the project's sparse checkout pattern file."
                .to_owned()
        }
        WorkspaceError::Setup(_)
        | WorkspaceError::NoCommits
        | WorkspaceError::Fetch(_)
        | WorkspaceError::FetchRemote
        | WorkspaceError::ExistingWorktree
        | WorkspaceError::InvalidField(_)
        | WorkspaceError::Create(_)
        | WorkspaceError::Store(_)
        | WorkspaceError::Directory(_) => String::new(),
    }
}

fn worktree_problem(
    error: WorkspaceError,
    project: &ProjectSummary,
    strategy: &WorkspaceStrategy,
    start_from_origin_by_default: bool,
) -> ToolError {
    let WorkspaceStrategy::Worktree {
        base_ref,
        branch,
        start_from_origin,
    } = strategy
    else {
        return match error {
            WorkspaceError::ExistingWorktree => ToolError::invalid(
                "worktreePath must be one of the project's git worktrees. s1_worktree_list shows them.",
            ),
            WorkspaceError::Setup(_)
            | WorkspaceError::NotRepository
            | WorkspaceError::BaseRef
            | WorkspaceError::NoCommits
            | WorkspaceError::Fetch(_)
            | WorkspaceError::FetchRemote
            | WorkspaceError::BranchExists
            | WorkspaceError::BranchConflict { .. }
            | WorkspaceError::InvalidField(_)
            | WorkspaceError::SparsePatternsUnavailable(_)
            | WorkspaceError::Create(_)
            | WorkspaceError::Store(_)
            | WorkspaceError::Directory(_) => ToolError::invalid(error.to_string()),
        };
    };
    let branch = branch.as_deref().unwrap_or_default().trim();
    let message = match &error {
        WorkspaceError::NotRepository => format!(
            "Project \"{}\" ({}) is not a Git repository.",
            project.name, project.workspace_root
        ),
        WorkspaceError::BaseRef => format!(
            "Base ref \"{base_ref}\" does not resolve to a commit in project \"{}\" ({}).",
            project.name, project.workspace_root
        ),
        WorkspaceError::BranchExists => format!(
            "Branch \"{branch}\" already exists in project \"{}\".",
            project.name
        ),
        WorkspaceError::BranchConflict {
            branch,
            conflicting,
        } => format!(
            "Branch \"{branch}\" cannot be created in project \"{}\": branch \"{conflicting}\" exists.",
            project.name
        ),
        WorkspaceError::Fetch(err) => format!("Could not fetch the worktree base: {err}"),
        WorkspaceError::FetchRemote => "Could not determine the remote to fetch. Retry with an exact remote ref or set startFromOrigin to false.".into(),
        WorkspaceError::NoCommits => {
            "The repository needs an initial commit before it can create a worktree.".into()
        }
        WorkspaceError::SparsePatternsUnavailable(path) => format!(
            "Sparse checkout pattern file \"{path}\" could not be read from \"{base_ref}\"."
        ),
        WorkspaceError::Create(err) => {
            return ToolError::refused(format!("Workspace preparation failed during worktree creation: {err}"),
            );
        }
        WorkspaceError::Setup(_)
        | WorkspaceError::ExistingWorktree
        | WorkspaceError::InvalidField(_)
        | WorkspaceError::Store(_)
        | WorkspaceError::Directory(_) => return ToolError::invalid(error.to_string()),
    };
    ToolError::invalid(format!(
        "{message} No thread was created. {}",
        worktree_hint(
            &error,
            start_from_origin.unwrap_or(start_from_origin_by_default)
        )
    ))
}

pub async fn launch(cx: &Context<'_>, mut args: LaunchArgs) -> ToolResult<LaunchResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let requested_runtime = args.runtime_mode.map(Inheritable::Value);
    let runtime_mode = resolve_runtime_mode(caller.permission_mode, requested_runtime)?;
    let interaction_mode = resolve_interaction_mode(
        caller.interaction_mode,
        args.interaction_mode.map(Inheritable::Value),
    )?;
    let message = args.message.as_deref().unwrap_or_default().to_owned();
    let has_message = !message.trim().is_empty() || !args.attachments.is_empty();
    let output_schema = args.output_schema.take().map(Value::Object);
    check_launch(&args, &message, has_message, output_schema.as_ref())?;
    let project = launch_project(cx, &caller, &args).await?;
    let command = args
        .client_request_id
        .as_ref()
        .map(|key| launch_command(cx, key));
    let _request = match &command {
        Some(command) => Some(cx.engine.reserve_request(command).await),
        None => None,
    };
    if let Some(replay) = replay_launch(cx, command.as_deref(), &project)? {
        return Ok(replay);
    }
    let strategy = args
        .workspace_strategy
        .take()
        .unwrap_or(WorkspaceStrategy::Root { branch: None });
    let selection = match args.model_selection.take() {
        Some(selection) => validate_selection(&cx.engine.agents(), selection)?,
        None => inherited_selection(cx, &caller),
    };
    let runtime_mode = launch_runtime_mode(
        cx,
        &selection,
        runtime_mode,
        requested_runtime,
        interaction_mode,
        &args.attachments,
    )?;
    let new = NewThread {
        project_id: project.project_id.clone(),
        parent_thread_id: None,
        title: first_line_title(&args.title).unwrap_or_else(|| args.title.as_str().to_owned()),
        agent_id: selection.instance_id.clone(),
        model_id: Some(selection.model.clone()).filter(|model| !model.is_empty()),
        effort: effort_of(&selection.options),
        service_tier: service_tier_of(&selection.options),
        permission_mode: runtime_mode,
        interaction_mode,
        created_by: Actor::Agent,
        creation_source: CreationSource::Mcp,
    };
    let (thread, prepared) = create_launched_thread(cx, &project, &strategy, new).await?;
    let (claimed, prepared) =
        claim_launch_attachments(cx, &thread, prepared, &args.attachments).await?;
    let seed = if message.trim().is_empty() {
        args.title.as_str()
    } else {
        message.as_str()
    };
    let thread = cx
        .engine
        .settle_thread_in(&project, thread, prepared, seed)
        .await
        .map_err(|err| ToolError::refused(err.to_string()))?;
    if args.generate_title {
        start_title_generation(cx, &thread, &message, &claimed);
    }
    let run_id = if has_message {
        let first = NewMessage {
            delegated_from: Some(delegated_from(&caller)),
            output_schema,
            attachments: claimed,
            ..NewMessage::text(message)
        };
        start_first_run(cx, &thread, first)?
    } else {
        None
    };
    let result = LaunchResult {
        thread_id: thread.thread_id.clone(),
        link: thread_link(&thread.thread_id, Some(&thread.title)),
        project_id: project.project_id,
        model_selection: selection,
        status: run_id.as_ref().map(|_| Status::Starting),
        run_id,
    };
    if let Some(command) = &command {
        cx.remember(command, &result)?;
    }
    Ok(result)
}

fn check_launch(
    args: &LaunchArgs,
    message: &str,
    has_message: bool,
    output_schema: Option<&Value>,
) -> ToolResult<()> {
    if let Some(problem) =
        launch_message_problem(args.generate_title, has_message, message, output_schema)
    {
        return Err(ToolError::invalid(problem));
    }
    if let Some(problem) = attachments_problem(&args.attachments) {
        return Err(problem);
    }
    if args.scratch && (args.project_id.is_some() || args.workspace_strategy.is_some()) {
        return Err(ToolError::invalid(
            "scratch:true picks its own project and folder; omit projectId and workspaceStrategy.",
        ));
    }
    Ok(())
}

async fn launch_project(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    args: &LaunchArgs,
) -> ToolResult<ProjectSummary> {
    if args.scratch {
        return cx
            .engine
            .ensure_scratch_project()
            .await
            .map_err(|err| ToolError::refused(err.to_string()));
    }
    cx.store()
        .project(args.project_id.as_ref().unwrap_or(&caller.project_id))
        .map_err(|_| ToolError::invalid("The project was not found."))
}

fn launch_message_problem(
    generate_title: bool,
    has_message: bool,
    message: &str,
    output_schema: Option<&Value>,
) -> Option<&'static str> {
    if generate_title && !has_message {
        return Some("Title generation requires a message or attachments. No thread was created.");
    }
    let schema = output_schema?;
    output_request_problem(schema, message).or_else(|| {
        message
            .trim()
            .is_empty()
            .then_some("outputSchema needs a message that asks for the result.")
    })
}

fn replay_launch(
    cx: &Context<'_>,
    command: Option<&str>,
    project: &ProjectSummary,
) -> ToolResult<Option<LaunchResult>> {
    let Some(command) = command else {
        return Ok(None);
    };
    let Some(replay) = cx.replay::<LaunchResult>(command)? else {
        return Ok(None);
    };
    if replay.project_id != project.project_id {
        return Err(ToolError::invalid(
            "A launch retry must use the original project.",
        ));
    }
    Ok(Some(replay))
}

fn launch_runtime_mode(
    cx: &Context<'_>,
    selection: &ModelSelection,
    runtime_mode: PermissionMode,
    requested_runtime: Option<Inheritable<PermissionMode>>,
    interaction_mode: InteractionMode,
    attachments: &AttachmentList,
) -> ToolResult<PermissionMode> {
    let caps = cx
        .engine
        .launcher()
        .capabilities(&selection.instance_id)
        .ok_or_else(|| ToolError::invalid("Unknown provider instance."))?;
    let runtime_mode = supported_modes(&caps, runtime_mode, requested_runtime, interaction_mode)?;
    if attachments
        .as_slice()
        .iter()
        .any(|item| !caps.attachments.contains(&item.kind))
    {
        return Err(ToolError::invalid(
            "The selected provider does not support this attachment type.",
        ));
    }
    Ok(runtime_mode)
}

async fn create_launched_thread(
    cx: &Context<'_>,
    project: &ProjectSummary,
    strategy: &WorkspaceStrategy,
    new: NewThread,
) -> ToolResult<(ThreadSummary, Option<PreparedWorkspace>)> {
    let problem = |error| {
        worktree_problem(
            error,
            project,
            strategy,
            cx.engine.worktree_start_from_origin(),
        )
    };
    if matches!(strategy, WorkspaceStrategy::Worktree { .. }) && !project.is_scratch() {
        let (_, task) = cx.engine.begin_provision(new, strategy.clone(), None)?;
        let thread = task
            .await
            .map_err(|error| ToolError::invalid(error.to_string()))?
            .map_err(problem)?;
        return Ok((thread, None));
    }
    match cx.engine.create_thread_in(project, strategy, new).await {
        Ok((thread, prepared)) => Ok((thread, Some(prepared))),
        Err(PlacementError::Prepare(error)) => Err(problem(error)),
        Err(PlacementError::Record(error)) => Err(error.into()),
    }
}

async fn claim_launch_attachments(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    prepared: Option<PreparedWorkspace>,
    attachments: &AttachmentList,
) -> ToolResult<(Vec<Attachment>, Option<PreparedWorkspace>)> {
    match claim_pending(cx, &thread.thread_id, attachments.as_slice()) {
        Ok(claimed) => Ok((claimed, prepared)),
        Err(err) => {
            if let Some(prepared) = prepared {
                discard(cx, &thread.thread_id);
                prepared.rollback(cx.engine).await;
            }
            Err(err)
        }
    }
}

fn start_title_generation(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    message: &str,
    claimed: &[Attachment],
) {
    let request_id = format!("s1-launch:{}:title", thread.thread_id);
    cx.engine
        .mcp()
        .titles
        .start(&thread.thread_id, &request_id, now_ms());
    crate::titles::spawn(
        cx.engine.clone(),
        thread.thread_id.clone(),
        request_id,
        crate::titles::Kind::Initial(crate::titles::Context {
            message: message.to_owned(),
            attachments: claimed.to_vec(),
        }),
    );
}

fn start_first_run(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    message: NewMessage,
) -> ToolResult<Option<TurnId>> {
    let (_, entry) = cx.engine.enqueue_message(
        &thread.thread_id,
        &ClientMsgId::from_raw(format!("s1-launch:{}", thread.thread_id)),
        message,
    )?;
    cx.engine.wake(&thread.thread_id);
    Ok(entry.map(|entry| entry.turn_id))
}

fn discard(cx: &Context<'_>, thread: &ThreadId) {
    if let Err(err) = cx.store().delete_thread(thread) {
        tracing::warn!(%thread, "discarding the unprepared thread failed: {err}");
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateThreadRequest {
    prompt: Option<Text<120_000>>,
    title: Option<Text<512>>,
    #[serde(default)]
    target: Target,
    runtime_mode: Option<Inheritable<PermissionMode>>,
    interaction_mode: Option<Inheritable<InteractionMode>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateThreadsArgs {
    threads: Vec<CreateThreadRequest>,
    client_request_id: Option<RequestKey>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedThread {
    thread_id: ThreadId,
    link: String,
    run_id: Option<TurnId>,
    status: Status,
    title: String,
    created_by: Actor,
    creation_source: CreationSource,
    provider_instance_id: String,
    model: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedThreads {
    threads: Vec<CreatedThread>,
}

fn batch_title(parent: &ThreadSummary, request: &CreateThreadRequest, index: usize) -> String {
    let detail = request
        .title
        .as_deref()
        .and_then(first_line_title)
        .or_else(|| request.prompt.as_deref().and_then(first_line_title));
    match detail {
        Some(detail) => truncate_utf16(&detail, BATCH_TITLE_CHARS, BATCH_TITLE_CHARS - 3),
        None => format!("{} thread {}", parent.title, index + 1),
    }
}

pub async fn create_threads(
    cx: &Context<'_>,
    args: CreateThreadsArgs,
) -> ToolResult<CreatedThreads> {
    if args.threads.is_empty() || args.threads.len() > MAX_BATCH_THREADS {
        return Err(ToolError::invalid(format!(
            "threads must contain between 1 and {MAX_BATCH_THREADS} entries."
        )));
    }
    let parent = cx.live_caller().map_err(|_| {
        ToolError::new(
            FailureCode::ParentNotActive,
            "Thread creation requires an active run owned by this MCP provider session.",
        )
    })?;
    cx.engine.thread_workspace(&parent.thread_id)?;
    let key = RequestKey::or_random(args.client_request_id.as_ref());
    let agents = cx.engine.agents();
    let mut created = Vec::new();
    for (index, request) in args.threads.iter().enumerate() {
        let command = format!(
            "command:mcp:{}:create-thread:{key}:{index}",
            cx.scope.provider_session_id
        );
        let _request = cx.engine.reserve_request(&command).await;
        if let Some(stored) = cx.replay(&command)? {
            created.push(stored);
            continue;
        }
        let entry = create_one(cx, &agents, &parent, request, index, &command)?;
        cx.remember(&command, &entry)?;
        created.push(entry);
    }
    Ok(CreatedThreads { threads: created })
}

fn create_one(
    cx: &Context<'_>,
    agents: &[AgentInfo],
    parent: &ThreadSummary,
    request: &CreateThreadRequest,
    index: usize,
    command: &str,
) -> ToolResult<CreatedThread> {
    let child = resolve_child(
        cx.engine,
        agents,
        parent,
        &request.target,
        request.runtime_mode,
        request.interaction_mode,
    )?;
    let title = batch_title(parent, request, index);
    let new = NewThread {
        parent_thread_id: None,
        ..child.new_thread(parent, title.clone())
    };
    let thread = cx.store().create_thread(new, now_ms()).map_err(|err| {
        ToolError::refused(format!("Unable to create thread {}: {err}", index + 1))
    })?;
    let thread = cx.store().inherit_checkout(&thread.thread_id, parent)?;
    cx.engine.hub().thread_upserted(&thread);
    let run_id = match &request.prompt {
        Some(prompt) => start_batch_prompt(cx, parent, &thread, prompt, index, command)?,
        None => None,
    };
    Ok(CreatedThread {
        link: thread_link(&thread.thread_id, Some(&thread.title)),
        status: if run_id.is_some() {
            Status::Starting
        } else {
            Status::Idle
        },
        run_id,
        title,
        created_by: Actor::Agent,
        creation_source: CreationSource::Mcp,
        provider_instance_id: child.agent.agent_id.clone(),
        model: effective_model(cx.engine, &thread).unwrap_or_default(),
        thread_id: thread.thread_id,
    })
}

fn start_batch_prompt(
    cx: &Context<'_>,
    parent: &ThreadSummary,
    thread: &ThreadSummary,
    prompt: &str,
    index: usize,
    command: &str,
) -> ToolResult<Option<TurnId>> {
    let (_, entry) = cx
        .engine
        .enqueue_message(
            &thread.thread_id,
            &ClientMsgId::from_raw(format!("s1-create:{command}")),
            NewMessage {
                delegated_from: Some(delegated_from(parent)),
                ..NewMessage::text(prompt)
            },
        )
        .map_err(|err| {
            ToolError::refused(format!("Unable to start thread {}: {err}", index + 1))
        })?;
    cx.engine.wake(&thread.thread_id);
    Ok(entry.map(|entry| entry.turn_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_hints_follow_t3() {
        let conflict = WorkspaceError::BranchConflict {
            branch: "feat/x".into(),
            conflicting: "feat".into(),
        };
        assert_eq!(
            worktree_hint(&conflict, false),
            "Use a name that does not nest under or contain an existing branch, such as \"feat-x\"."
        );
        assert_eq!(
            worktree_hint(&WorkspaceError::BaseRef, true),
            "Pass a branch, tag, or commit that exists there; no remote of the project has it either."
        );
    }

    #[test]
    fn launch_selection_accepts_advertised_thread_service_tiers() {
        use serde_json::json;

        let agent: AgentInfo = serde_json::from_value(json!({
            "agent_id": "codex", "name": "Codex", "available": true,
            "status": "ready", "kind": "codex",
            "models": [{ "model_id": "gpt", "name": "GPT", "service_tiers": [{ "id": "priority", "name": "Fast" }] }]
        })).unwrap();
        for tier in ["priority", "default", "unsupported"] {
            let args: LaunchArgs = serde_json::from_value(json!({
                "title": "Test launch",
                "modelSelection": {
                    "instanceId": "codex",
                    "model": "gpt",
                    "options": [{"id": "serviceTier", "value": tier}]
                }
            }))
            .unwrap();
            let result =
                validate_selection(std::slice::from_ref(&agent), args.model_selection.unwrap());
            if tier == "unsupported" {
                assert!(result.is_err());
            } else {
                assert_eq!(
                    service_tier_of(&result.unwrap().options).as_deref(),
                    Some(tier)
                );
            }
        }
    }

    #[test]
    fn workspace_strategies_decode_like_t3() {
        let strategy: WorkspaceStrategy = serde_json::from_value(serde_json::json!({
            "type": "worktree", "baseRef": "origin/main", "startFromOrigin": true
        }))
        .unwrap();
        assert!(matches!(
            strategy,
            WorkspaceStrategy::Worktree {
                start_from_origin: Some(true),
                ..
            }
        ));
        let existing: WorkspaceStrategy = serde_json::from_value(serde_json::json!({
            "type": "existing_worktree", "worktreePath": "/w/x"
        }))
        .unwrap();
        assert!(matches!(
            existing,
            WorkspaceStrategy::ExistingWorktree { .. }
        ));
    }
}
