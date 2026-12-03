use std::path::{Path, PathBuf};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ClientMsgId, ProjectId, ThreadId, TurnId};
use s1_protocol::item::DelegatedFrom;
use s1_protocol::model::{Actor, AgentInfo, CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{InteractionMode, ProviderOption};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::macros::format_description;

use super::attachments::{AttachmentList, claim_pending};
use super::messaging::output_request_problem;
use super::tasks::{
    Inheritable, Target, effort_of, first_line_title, resolve_agent, resolve_interaction_mode,
    resolve_model, resolve_options, resolve_runtime_mode, truncate_utf16,
};
use super::threads::Status;
use super::{Context, driver_kind, effective_model};
use crate::mcp::args::{Name, Options, RequestKey, Text};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::{thread_link, worktree};
use crate::store::{NewMessage, NewThread};

const MAX_BATCH_THREADS: usize = 20;
const BATCH_TITLE_CHARS: usize = 80;
const ADVERTISED_MODEL_LIMIT: usize = 8;
const SCRATCH_WORDS: usize = 5;
const SCRATCH_SLUG_CHARS: usize = 48;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionArg {
    instance_id: Option<Name>,
    provider: Option<Name>,
    model: Name,
    options: Option<Options>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    pub instance_id: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ProviderOption>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceStrategy {
    Root {
        branch: Option<Name>,
    },
    ExistingWorktree {
        worktree_path: Name,
        branch: Option<Name>,
    },
    Worktree {
        base_ref: Name,
        branch: Option<Name>,
        start_from_origin: Option<bool>,
        repositories: Option<Vec<Value>>,
    },
}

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

fn advertised_hint(agent: &AgentInfo, model: &str) -> String {
    let visible: Vec<&str> = agent
        .models
        .iter()
        .filter(|candidate| !candidate.hidden)
        .map(|candidate| candidate.model_id.as_str())
        .collect();
    let segment = model.rsplit('/').next().unwrap_or(model).to_lowercase();
    let close: Vec<&str> = visible
        .iter()
        .copied()
        .filter(|id| {
            let id = id.to_lowercase();
            id.contains(&segment) || segment.contains(&id)
        })
        .collect();
    if !close.is_empty() {
        return format!("Did you mean {}?", close.join(", "));
    }
    let listed: Vec<&str> = visible
        .iter()
        .copied()
        .take(ADVERTISED_MODEL_LIMIT)
        .collect();
    let more = visible.len() - listed.len();
    let tail = if more > 0 {
        format!(" and {more} more; orchestrator_capabilities with search finds them")
    } else {
        String::new()
    };
    format!("Advertised models: {}{tail}.", listed.join(", "))
}

fn option_problems(agent: &AgentInfo, model: &str, options: &[ProviderOption]) -> Vec<String> {
    let info = agent
        .models
        .iter()
        .find(|candidate| candidate.model_id == model);
    let effort_id = driver_kind(agent).effort_option();
    let supported: Vec<(&str, Vec<String>)> = info
        .map(|info| {
            let mut supported = Vec::new();
            if !info.efforts.is_empty() {
                supported.push((effort_id, info.efforts.clone()));
            }
            if !info.service_tiers.is_empty() {
                supported.push((
                    "serviceTier",
                    info.service_tiers
                        .iter()
                        .map(|tier| tier.id.clone())
                        .collect(),
                ));
            }
            supported
        })
        .unwrap_or_default();
    let mut seen = Vec::new();
    let mut problems = Vec::new();
    for option in options {
        if seen.contains(&option.id) {
            problems.push(format!(
                "Option {} was specified more than once.",
                option.id
            ));
            continue;
        }
        seen.push(option.id.clone());
        match supported.iter().find(|(id, _)| *id == option.id) {
            None => {
                let names: Vec<&str> = supported.iter().map(|(id, _)| *id).collect();
                let names = if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                };
                problems.push(format!(
                    "Unknown option {}; supported options: {names}.",
                    option.id
                ));
            }
            Some((_, values))
                if !option
                    .value
                    .as_str()
                    .is_some_and(|value| values.iter().any(|v| v == value)) =>
            {
                problems.push(format!(
                    "Option {} must be one of: {}.",
                    option.id,
                    values.join(", ")
                ));
            }
            Some(_) => {}
        }
    }
    problems
}

pub(super) fn validate_selection(
    agents: &[AgentInfo],
    selection: ModelSelectionArg,
) -> ToolResult<ModelSelection> {
    let instance = selection
        .instance_id
        .or(selection.provider)
        .map(Name::into_string)
        .ok_or_else(|| ToolError::invalid("modelSelection needs instanceId."))?;
    let model = selection.model.into_string();
    let options = selection
        .options
        .map(|Options(options)| options)
        .unwrap_or_default();
    if let Some(agent) = agents.iter().find(|agent| agent.agent_id == instance) {
        if !agent.models.is_empty()
            && !agent
                .models
                .iter()
                .any(|candidate| candidate.model_id == model)
        {
            return Err(ToolError::new(
                FailureCode::ModelUnavailable,
                format!(
                    "Model {model} is not advertised by provider {instance}. {}",
                    advertised_hint(agent, &model)
                ),
            ));
        }
        let problems = option_problems(agent, &model, &options);
        if !problems.is_empty() {
            return Err(ToolError::invalid(format!(
                "Model {model} on provider {instance} rejected options: {}",
                problems.join(" ")
            )));
        }
    }
    Ok(ModelSelection {
        instance_id: instance,
        model,
        options,
    })
}

pub(super) fn inherited_selection(cx: &Context<'_>, caller: &ThreadSummary) -> ModelSelection {
    let agents = cx.engine.agents();
    let effort_id = agents
        .iter()
        .find(|agent| agent.agent_id == caller.agent_id)
        .map_or("effort", |agent| driver_kind(agent).effort_option());
    ModelSelection {
        instance_id: caller.agent_id.clone(),
        model: effective_model(cx.engine, caller).unwrap_or_default(),
        options: caller
            .effort
            .iter()
            .map(|effort| ProviderOption {
                id: effort_id.to_owned(),
                value: effort.as_str().into(),
            })
            .collect(),
    }
}

fn worktree_hint(error: &LaunchCheck, start_from_origin: bool) -> String {
    match error {
        LaunchCheck::NotRepository => {
            "Use workspaceStrategy: {type: \"root\"}, or pass the projectId of a Git repository."
                .to_owned()
        }
        LaunchCheck::BranchExists => {
            "Pass a branch name that does not exist yet, or omit branch to get a generated name."
                .to_owned()
        }
        LaunchCheck::BranchConflict { branch, .. } => {
            let sibling = branch.replace('/', "-");
            if sibling == *branch {
                "Use a name that does not nest under or contain an existing branch.".to_owned()
            } else {
                format!(
                    "Use a name that does not nest under or contain an existing branch, such as \"{sibling}\"."
                )
            }
        }
        LaunchCheck::BaseRef => {
            let tail = if start_from_origin {
                "; no remote of the project has it either."
            } else {
                ", or set startFromOrigin:true if it exists only on a remote."
            };
            format!("Pass a branch, tag, or commit that exists there{tail}")
        }
    }
}

enum LaunchCheck {
    NotRepository,
    BaseRef,
    BranchExists,
    BranchConflict { branch: String, conflicting: String },
}

impl LaunchCheck {
    fn message(&self, project: &ProjectSummary, base_ref: &str, branch: &str) -> String {
        match self {
            Self::NotRepository => format!(
                "Project \"{}\" ({}) is not a Git repository.",
                project.name, project.workspace_root
            ),
            Self::BaseRef => format!(
                "Base ref \"{base_ref}\" does not resolve to a commit in project \"{}\" ({}).",
                project.name, project.workspace_root
            ),
            Self::BranchExists => format!(
                "Branch \"{branch}\" already exists in project \"{}\".",
                project.name
            ),
            Self::BranchConflict {
                branch,
                conflicting,
            } => format!(
                "Branch \"{branch}\" cannot be created in project \"{}\": branch \"{conflicting}\" exists.",
                project.name
            ),
        }
    }
}

struct PreparedBase {
    start: String,
}

async fn check_worktree_base(
    root: &Path,
    base_ref: &str,
    branch: Option<&str>,
    start_from_origin: bool,
) -> Result<PreparedBase, LaunchCheck> {
    if !worktree::is_repository(root).await {
        return Err(LaunchCheck::NotRepository);
    }
    let lookup = if base_ref == "-" { "@{-1}" } else { base_ref };
    let fetched = if start_from_origin {
        worktree::fetch_remote_base(root, base_ref)
            .await
            .map(|(_, tracking)| tracking)
    } else {
        None
    };
    let start = match fetched {
        Some(tracking) => tracking,
        None if worktree::has_commit(root, lookup).await => lookup.to_owned(),
        None => return Err(LaunchCheck::BaseRef),
    };
    if let Some(branch) = branch {
        let existing = worktree::local_branches(root).await;
        if existing.iter().any(|name| name == branch) {
            return Err(LaunchCheck::BranchExists);
        }
        if let Some(conflicting) = existing.iter().find(|name| {
            name.starts_with(&format!("{branch}/")) || branch.starts_with(&format!("{name}/"))
        }) {
            return Err(LaunchCheck::BranchConflict {
                branch: branch.to_owned(),
                conflicting: conflicting.clone(),
            });
        }
    }
    Ok(PreparedBase { start })
}

fn worktrees_root(cx: &Context<'_>) -> PathBuf {
    let home = cx.engine.home();
    if home.as_os_str().is_empty() {
        std::env::temp_dir().join("s1code-worktrees")
    } else {
        home.join("worktrees")
    }
}

fn scratch_slug(text: &str) -> String {
    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(SCRATCH_WORDS)
        .collect();
    let joined = words.join("-");
    let cut: String = joined.chars().take(SCRATCH_SLUG_CHARS).collect();
    cut.trim_end_matches('-').to_owned()
}

fn ensure_scratch_project(cx: &Context<'_>) -> ToolResult<ProjectSummary> {
    let home = cx.engine.home();
    let root = if home.as_os_str().is_empty() {
        std::env::temp_dir().join("s1code-scratch")
    } else {
        home.join("scratch")
    };
    std::fs::create_dir_all(&root)
        .map_err(|err| ToolError::new(FailureCode::OrchestrationError, err.to_string()))?;
    let root_text = root.to_string_lossy().into_owned();
    if let Some(project) = cx.store().project_by_root(&root_text)? {
        return Ok(project);
    }
    Ok(cx
        .store()
        .create_project(&root_text, "Scratch", None, now_ms())?)
}

fn scratch_folder(root: &Path, seed: &str, thread: &ThreadId) -> ToolResult<PathBuf> {
    let date = OffsetDateTime::now_utc()
        .format(format_description!("[year]-[month]-[day]"))
        .unwrap_or_default();
    let slug = scratch_slug(seed);
    let id: String = thread
        .as_str()
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let short: String = id
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let name = |part: &str| {
        [date.as_str(), slug.as_str(), part]
            .into_iter()
            .filter(|segment| !segment.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    };
    for part in [
        short.clone(),
        id.clone(),
        format!("{id}-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
    ] {
        let folder = root.join(name(&part));
        if std::fs::create_dir(&folder).is_ok() {
            return Ok(folder);
        }
    }
    Err(ToolError::new(
        FailureCode::OrchestrationError,
        "The operation could not be completed.",
    ))
}

pub async fn launch(cx: &Context<'_>, args: LaunchArgs) -> ToolResult<LaunchResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let runtime_mode = resolve_runtime_mode(
        caller.permission_mode,
        args.runtime_mode.map(Inheritable::Value),
    )?;
    let interaction_mode = resolve_interaction_mode(
        caller.interaction_mode,
        args.interaction_mode.map(Inheritable::Value),
    )?;
    let message = args.message.as_deref().unwrap_or_default().to_owned();
    let has_message = !message.trim().is_empty() || !args.attachments.is_empty();
    if args.generate_title && !has_message {
        return Err(ToolError::invalid(
            "Title generation requires a message or attachments. No thread was created.",
        ));
    }
    let output_schema = args.output_schema.map(Value::Object);
    if let Some(schema) = &output_schema {
        let problem = output_request_problem(schema, &message).or_else(|| {
            message
                .trim()
                .is_empty()
                .then_some("outputSchema needs a message that asks for the result.")
        });
        if let Some(problem) = problem {
            return Err(ToolError::invalid(problem));
        }
    }
    if let Some(problem) = attachments_problem(&args.attachments) {
        return Err(problem);
    }
    if args.scratch && (args.project_id.is_some() || args.workspace_strategy.is_some()) {
        return Err(ToolError::invalid(
            "scratch:true picks its own project and folder; omit projectId and workspaceStrategy.",
        ));
    }
    let project = if args.scratch {
        ensure_scratch_project(cx)?
    } else {
        let id = args
            .project_id
            .clone()
            .unwrap_or_else(|| caller.project_id.clone());
        cx.store()
            .project(&id)
            .map_err(|_| ToolError::invalid("The project was not found."))?
    };
    let command = args
        .client_request_id
        .as_ref()
        .map(|key| launch_command(cx, key));
    if let Some(command) = &command
        && let Some(stored) = cx.store().receipt(command)?
    {
        let replay: LaunchResult = serde_json::from_value(stored)?;
        if replay.project_id != project.project_id {
            return Err(ToolError::invalid(
                "A launch retry must use the original project.",
            ));
        }
        return Ok(replay);
    }
    let root = PathBuf::from(&project.workspace_root);
    let strategy = args.workspace_strategy;
    let existing = match &strategy {
        Some(WorkspaceStrategy::ExistingWorktree { worktree_path, .. }) => {
            let wanted = std::fs::canonicalize(worktree_path.as_str())
                .unwrap_or_else(|_| PathBuf::from(worktree_path.as_str()));
            let registered = worktree::worktree_paths(&root)
                .await
                .into_iter()
                .find(|path| {
                    std::fs::canonicalize(path).unwrap_or_else(|_| path.clone()) == wanted
                });
            Some(registered.ok_or_else(|| {
                ToolError::invalid(
                    "worktreePath must be one of the project's git worktrees. s1_worktree_list shows them.",
                )
            })?)
        }
        _ => None,
    };
    let selection = match args.model_selection {
        Some(selection) => validate_selection(&cx.engine.agents(), selection)?,
        None => inherited_selection(cx, &caller),
    };
    let caps = cx
        .engine
        .launcher()
        .capabilities(&selection.instance_id)
        .ok_or_else(|| ToolError::invalid("Unknown provider instance."))?;
    let runtime_mode = super::tasks::supported_modes(
        &caps,
        runtime_mode,
        args.runtime_mode.is_some(),
        interaction_mode,
    )?;
    if args
        .attachments
        .as_slice()
        .iter()
        .any(|item| !caps.attachments.contains(&item.kind))
    {
        return Err(ToolError::invalid(
            "The selected provider does not support this attachment type.",
        ));
    }
    let prepared = match &strategy {
        Some(WorkspaceStrategy::Worktree {
            base_ref,
            branch,
            start_from_origin,
            ..
        }) => {
            let start_from_origin = start_from_origin.unwrap_or(true);
            let checked =
                check_worktree_base(&root, base_ref, branch.as_deref(), start_from_origin).await;
            Some(checked.map_err(|error| {
                ToolError::invalid(format!(
                    "{} No thread was created. {}",
                    error.message(&project, base_ref, branch.as_deref().unwrap_or_default()),
                    worktree_hint(&error, start_from_origin)
                ))
            })?)
        }
        _ => None,
    };
    let at = now_ms();
    let thread = cx.store().create_thread(
        NewThread {
            project_id: project.project_id.clone(),
            parent_thread_id: None,
            title: first_line_title(&args.title).unwrap_or_else(|| args.title.as_str().to_owned()),
            agent_id: selection.instance_id.clone(),
            model_id: Some(selection.model.clone()).filter(|model| !model.is_empty()),
            effort: effort_of(&selection.options),
            permission_mode: runtime_mode,
            interaction_mode,
            created_by: Actor::Agent,
            creation_source: CreationSource::Mcp,
        },
        at,
    )?;
    let claimed = match claim_pending(cx, &thread.thread_id, args.attachments.as_slice()) {
        Ok(claimed) => claimed,
        Err(err) => {
            discard(cx, &thread.thread_id);
            return Err(err);
        }
    };
    let workspace = match (&strategy, existing, prepared) {
        (Some(WorkspaceStrategy::ExistingWorktree { branch, .. }), Some(path), _) => {
            let branch = match branch {
                Some(branch) => Some(branch.as_str().to_owned()),
                None => worktree::current_branch(&path).await,
            };
            Some((path, branch))
        }
        (Some(WorkspaceStrategy::Worktree { branch, .. }), _, Some(prepared)) => {
            let branch = branch
                .as_ref()
                .map_or_else(worktree::temporary_branch, |branch| {
                    branch.as_str().to_owned()
                });
            let common = worktree::common_dir(&root)
                .await
                .unwrap_or_else(|_| root.join(".git"));
            let tree = worktree::Worktree {
                path: worktree::managed_path(&worktrees_root(cx), &root, &common, &branch),
                branch,
            };
            if let Err(err) = worktree::add(&root, &tree, &prepared.start).await {
                discard(cx, &thread.thread_id);
                return Err(ToolError::new(
                    FailureCode::OrchestrationError,
                    format!("Workspace preparation failed during worktree creation: {err}"),
                ));
            }
            Some((tree.path, Some(tree.branch)))
        }
        _ if args.scratch => {
            let seed = if message.trim().is_empty() {
                args.title.as_str()
            } else {
                message.as_str()
            };
            Some((scratch_folder(&root, seed, &thread.thread_id)?, None))
        }
        (
            Some(WorkspaceStrategy::Root {
                branch: Some(branch),
            }),
            _,
            _,
        ) => {
            cx.store()
                .set_branch(&thread.thread_id, Some(branch.as_str()))?;
            None
        }
        _ => {
            cx.store().set_branch(
                &thread.thread_id,
                worktree::current_branch(&root).await.as_deref(),
            )?;
            None
        }
    };
    let thread = match workspace {
        Some((path, branch)) => cx.store().set_worktree(
            &thread.thread_id,
            &path.to_string_lossy(),
            branch.as_deref(),
        )?,
        None => cx.store().thread(&thread.thread_id)?,
    };
    cx.engine.hub().publish_env(&EnvEvent::ThreadUpserted {
        thread: Box::new(thread.clone()),
    });
    if args.generate_title {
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
                message: message.clone(),
                attachments: claimed.clone(),
            }),
        );
    }
    let run_id = if has_message {
        let accepted = cx.engine.send_message(
            &thread.thread_id,
            &ClientMsgId::from_raw(format!("s1-launch:{}", thread.thread_id)),
            NewMessage {
                delegated_from: Some(DelegatedFrom {
                    parent_thread_id: caller.thread_id.clone(),
                    agent_id: caller.agent_id.clone(),
                }),
                output_schema,
                attachments: claimed,
                ..NewMessage::text(message)
            },
        )?;
        cx.store()
            .queued(&thread.thread_id)?
            .into_iter()
            .find(|entry| entry.item_id == accepted.item_id)
            .map(|entry| entry.turn_id)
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
        cx.store()
            .save_receipt(command, &serde_json::to_value(&result)?, now_ms())?;
    }
    Ok(result)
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
        .or_else(|| {
            request
                .prompt
                .as_deref()
                .and_then(|prompt| {
                    prompt
                        .trim()
                        .split(['\r', '\n', '\u{2028}', '\u{2029}'])
                        .next()
                })
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
        });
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
    let key = args
        .client_request_id
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), RequestKey::into_string);
    let agents = cx.engine.agents();
    let mut created = Vec::new();
    for (index, request) in args.threads.iter().enumerate() {
        let command = format!(
            "command:mcp:{}:create-thread:{key}:{index}",
            cx.scope.provider_session_id
        );
        if let Some(stored) = cx.store().receipt(&command)? {
            created.push(serde_json::from_value(stored)?);
            continue;
        }
        let agent = resolve_agent(&agents, &parent, &request.target)?;
        let model = resolve_model(cx.engine, agent, &parent, request.target.model_name())?;
        let options = resolve_options(agent, &parent, &request.target);
        let runtime_mode = resolve_runtime_mode(parent.permission_mode, request.runtime_mode)?;
        let interaction_mode =
            resolve_interaction_mode(parent.interaction_mode, request.interaction_mode)?;
        let runtime_mode = super::tasks::supported_modes(
            &agent.capabilities,
            runtime_mode,
            matches!(request.runtime_mode, Some(Inheritable::Value(_))),
            interaction_mode,
        )?;
        let title = batch_title(&parent, request, index);
        let thread = cx
            .store()
            .create_thread(
                NewThread {
                    project_id: parent.project_id.clone(),
                    parent_thread_id: None,
                    title: title.clone(),
                    agent_id: agent.agent_id.clone(),
                    model_id: model.clone(),
                    effort: effort_of(&options),
                    permission_mode: runtime_mode,
                    interaction_mode,
                    created_by: Actor::Agent,
                    creation_source: CreationSource::Mcp,
                },
                now_ms(),
            )
            .map_err(|err| {
                ToolError::new(
                    FailureCode::OrchestrationError,
                    format!("Unable to create thread {}: {err}", index + 1),
                )
            })?;
        let thread = match &parent.worktree_path {
            Some(path) => {
                cx.store()
                    .set_worktree(&thread.thread_id, path, parent.branch.as_deref())?
            }
            None => {
                cx.store()
                    .set_branch(&thread.thread_id, parent.branch.as_deref())?;
                cx.store().thread(&thread.thread_id)?
            }
        };
        cx.engine.hub().publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(thread.clone()),
        });
        let run_id = match &request.prompt {
            Some(prompt) => {
                let accepted = cx
                    .engine
                    .send_message(
                        &thread.thread_id,
                        &ClientMsgId::from_raw(format!("s1-create:{command}")),
                        NewMessage {
                            delegated_from: Some(DelegatedFrom {
                                parent_thread_id: parent.thread_id.clone(),
                                agent_id: parent.agent_id.clone(),
                            }),
                            ..NewMessage::text(prompt.as_str())
                        },
                    )
                    .map_err(|err| {
                        ToolError::new(
                            FailureCode::OrchestrationError,
                            format!("Unable to start thread {}: {err}", index + 1),
                        )
                    })?;
                cx.store()
                    .queued(&thread.thread_id)?
                    .into_iter()
                    .find(|entry| entry.item_id == accepted.item_id)
                    .map(|entry| entry.turn_id)
            }
            None => None,
        };
        let entry = CreatedThread {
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
            provider_instance_id: agent.agent_id.clone(),
            model: effective_model(cx.engine, &thread).unwrap_or_default(),
            thread_id: thread.thread_id,
        };
        cx.store()
            .save_receipt(&command, &serde_json::to_value(&entry)?, now_ms())?;
        created.push(entry);
    }
    Ok(CreatedThreads { threads: created })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_folder_names_follow_t3() {
        assert_eq!(
            scratch_slug("Fix the Login bug, then ship it today"),
            "fix-the-login-bug-then"
        );
        assert_eq!(scratch_slug("!!!"), "");
    }

    #[test]
    fn worktree_hints_follow_t3() {
        let conflict = LaunchCheck::BranchConflict {
            branch: "feat/x".into(),
            conflicting: "feat".into(),
        };
        assert_eq!(
            worktree_hint(&conflict, false),
            "Use a name that does not nest under or contain an existing branch, such as \"feat-x\"."
        );
        assert_eq!(
            worktree_hint(&LaunchCheck::BaseRef, true),
            "Pass a branch, tag, or commit that exists there; no remote of the project has it either."
        );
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
