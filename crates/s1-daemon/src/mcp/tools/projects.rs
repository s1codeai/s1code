use s1_protocol::ids::ProjectId;
use s1_protocol::model::{ProjectKind, ProjectSummary, ProjectTrackedFolder};
use s1_protocol::ops::{ProjectCreateNewParams, ProjectCreateParams, ProjectUpdateParams};
use s1_protocol::project_clone::{ProjectCloneToolInput, ProjectCloneToolResult};
use s1_protocol::settings::{
    ChatDefaultsUpdate, ProjectAutoPullUpdate, Settings, SettingsUpdateParams, ThreadEnvMode,
};
use s1_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Context;
use crate::mcp::args::{Limit, Name, nullable, page};
use crate::mcp::error::{ToolError, ToolResult, ensure_local, rpc_detail};
use crate::mcp::time::IsoTime;

const DEFAULT_LIMIT: usize = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    environment_id: Option<String>,
    #[serde(default)]
    cursor: usize,
    limit: Option<Limit<100>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadArgs {
    environment_id: Option<String>,
    project_id: ProjectId,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSelection {
    instance_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    id: ProjectId,
    title: String,
    workspace_root: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository_identity: Option<Repository>,
    kind: ProjectKind,
    default_model_selection: Option<ModelSelection>,
    default_thread_env_mode: Option<ThreadEnvMode>,
    auto_pull: bool,
    scripts: Vec<Value>,
    tracked_folders: Vec<ProjectTrackedFolder>,
    created_at: IsoTime,
    updated_at: IsoTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit_error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    canonical_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_key: Option<String>,
}

impl Project {
    fn new(project: ProjectSummary, settings: &Settings) -> Self {
        Self {
            default_thread_env_mode: settings
                .project_chat_defaults
                .get(&project.project_id)
                .and_then(|defaults| defaults.worktree_launch.mode),
            auto_pull: settings.git.auto_pull(&project.project_id),
            id: project.project_id,
            title: project.name,
            repository_identity: project.repository_identity.map(|repo| Repository {
                canonical_key: repo.canonical_key,
                origin_key: repo.origin_key,
            }),
            workspace_root: project.workspace_root,
            kind: project.kind,
            default_model_selection: project
                .default_agent_id
                .map(|instance_id| ModelSelection { instance_id }),
            scripts: Vec::new(),
            tracked_folders: project.tracked_folders,
            created_at: IsoTime(project.created_at),
            updated_at: IsoTime(project.updated_at),
            commit_error: None,
        }
    }

    fn of(cx: &Context<'_>, project: ProjectSummary) -> Self {
        Self::new(project, &cx.engine.settings())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectList {
    projects: Vec<Project>,
    next_cursor: Option<usize>,
}

pub async fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<ProjectList> {
    ensure_local(args.environment_id.as_deref())?;
    let projects = cx.store().projects()?;
    let limit = Limit::or(args.limit, DEFAULT_LIMIT);
    let (mut projects, next_cursor) = page(projects, args.cursor, limit);
    cx.engine.resolve_repositories(&mut projects).await?;
    let settings = cx.engine.settings();
    Ok(ProjectList {
        projects: projects
            .into_iter()
            .map(|project| Project::new(project, &settings))
            .collect(),
        next_cursor,
    })
}

pub async fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    let mut project = cx
        .store()
        .project(&args.project_id)
        .map_err(|_| ToolError::invalid(format!("Project {} not found.", args.project_id)))?;
    cx.engine
        .resolve_repositories(std::slice::from_mut(&mut project))
        .await?;
    Ok(Project::of(cx, project))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateArgs {
    environment_id: Option<String>,
    title: Name,
    workspace_root: Option<Name>,
    default_model_selection: Option<ModelSelection>,
    #[serde(default)]
    tracked_folders: Vec<ProjectTrackedFolder>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateArgs {
    environment_id: Option<String>,
    project_id: ProjectId,
    title: Option<Name>,
    #[serde(default, deserialize_with = "nullable")]
    default_model_selection: Option<Option<ModelSelection>>,
    auto_pull: Option<bool>,
    tracked_folders: Option<Vec<ProjectTrackedFolder>>,
    #[serde(default, deserialize_with = "nullable")]
    default_thread_env_mode: Option<Option<ThreadEnvMode>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteArgs {
    environment_id: Option<String>,
    project_id: ProjectId,
    #[serde(default)]
    force: bool,
}

const NOT_FOUND: &str = "The project was not found.";

pub async fn create(cx: &Context<'_>, args: CreateArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    cx.environment_writer()?;
    if args.default_model_selection.is_some() {
        return Err(ToolError::invalid(
            "Creating a project does not set its default model; set defaultModelSelection afterwards with s1_workspace_update.",
        ));
    }
    let Some(root) = args.workspace_root else {
        let created = cx
            .engine
            .create_named_project(ProjectCreateNewParams {
                name: args.title.into_string(),
                path: None,
                tracked_folders: args.tracked_folders,
            })
            .await
            .map_err(ToolError::from)?;
        let mut project = Project::of(cx, cx.store().project(&created.project_id)?);
        project.commit_error = created.commit_error.as_ref().map(rpc_detail);
        return Ok(project);
    };
    let project = cx
        .engine
        .create_project(
            ProjectCreateParams {
                workspace_root: root.as_str().to_owned(),
                name: Some(args.title.into_string()),
                default_agent_id: None,
                tracked_folders: args.tracked_folders,
            },
            None,
        )
        .await
        .map_err(|error| project_failure(error, Some(root.as_str())))?;
    Ok(Project::of(cx, project))
}

pub async fn update(cx: &Context<'_>, args: UpdateArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    cx.environment_writer()?;
    let existing = cx
        .store()
        .project(&args.project_id)
        .map_err(|_| ToolError::invalid(NOT_FOUND))?;
    let settings_change = args.auto_pull.is_some() || args.default_thread_env_mode.is_some();
    if existing.is_scratch()
        && (args.title.is_some() || settings_change || args.tracked_folders.is_some())
    {
        return Err(scratch_settings_refused());
    }
    if args.title.is_some()
        || args.default_model_selection.is_some()
        || args.tracked_folders.is_some()
    {
        cx.engine
            .update_project(ProjectUpdateParams {
                project_id: args.project_id.clone(),
                name: args.title.map(Name::into_string),
                default_agent_id: args
                    .default_model_selection
                    .map(|selection| selection.map(|s| s.instance_id).unwrap_or_default()),
                worktree_sparse_patterns_path: None,
                tracked_folders: args.tracked_folders,
            })
            .map_err(|error| project_failure(error, None))?;
    }
    if settings_change {
        cx.engine
            .update_settings(SettingsUpdateParams {
                project_auto_pull: args.auto_pull.map(|enabled| ProjectAutoPullUpdate {
                    project_id: args.project_id.clone(),
                    enabled: Some(enabled),
                }),
                chat_defaults: args.default_thread_env_mode.map(|mode| ChatDefaultsUpdate {
                    project_id: Some(args.project_id.clone()),
                    mode: Some(mode),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .await
            .map_err(|error| project_failure(error, None))?;
    }
    let project = cx
        .store()
        .project(&args.project_id)
        .map_err(|_| ToolError::invalid(NOT_FOUND))?;
    Ok(Project::of(cx, project))
}

pub async fn delete(cx: &Context<'_>, args: DeleteArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    cx.environment_writer()?;
    let project = cx
        .engine
        .delete_project(&args.project_id, args.force)
        .await
        .map_err(|error| project_failure(error, None))?;
    Ok(Project::new(project, &cx.engine.settings()))
}

fn scratch_settings_refused() -> ToolError {
    ToolError::invalid(
        "\"No project\" is the built-in scratch project; only its defaultModelSelection can be changed.",
    )
}

fn project_failure(error: RpcError, workspace_root: Option<&str>) -> ToolError {
    let reason = error.params.get("reason").and_then(Value::as_str);
    if error.params.get("field").and_then(Value::as_str) == Some("trackedFolders") {
        return ToolError::from(error);
    }
    if let Some(root) = workspace_root
        && (error.code == ErrorCode::NotFound || error.code == ErrorCode::InvalidParams)
    {
        return ToolError::invalid(format!("'{root}' is not a folder on this machine."));
    }
    if reason == Some("project_not_empty") {
        ToolError::invalid("The project is not empty; force=true is required to delete it.")
    } else if reason == Some("scratch_project") {
        ToolError::invalid(
            "\"No project\" is the built-in scratch project and cannot be deleted through MCP. The user can remove it in Settings.",
        )
    } else if error.code == ErrorCode::NotFound {
        ToolError::invalid(NOT_FOUND)
    } else if error.code == ErrorCode::AlreadyExists {
        ToolError::invalid("The workspace is already registered to a project.")
    } else if error.code == ErrorCode::AgentNotFound {
        ToolError::invalid("defaultModelSelection names a provider instance that does not exist.")
    } else if error.code == ErrorCode::ThreadBusy {
        ToolError::refused(
            "A thread in the project is still preparing its worktree. Try again when it is ready.",
        )
    } else {
        ToolError::from(error)
    }
}

pub async fn clone(
    cx: &Context<'_>,
    input: ProjectCloneToolInput,
) -> ToolResult<ProjectCloneToolResult> {
    ensure_local(input.environment_id.as_deref())?;
    let caller = cx.environment_writer()?;
    cx.engine
        .clone_for_agent(&caller.thread_id, input)
        .await
        .map_err(|error| clone_failure(cx, error))
}

fn clone_failure(cx: &Context<'_>, error: RpcError) -> ToolError {
    let reason = error.params.get("reason").and_then(Value::as_str);
    if error.params.get("field").and_then(Value::as_str) == Some("trackedFolders") {
        return ToolError::from(error);
    }
    let message = match reason {
        Some("environment_write_denied") => {
            return cx
                .environment_writer()
                .err()
                .unwrap_or_else(|| ToolError::from(error));
        }
        Some("invalid_clone_url") => "Enter a repository path or clone URL before cloning.",
        Some("clone_destination_not_empty") => "Destination path already exists and is not empty.",
        Some("clone_destination_unavailable") => "The clone destination could not be inspected.",
        Some("clone_project_exists") => "A project is already registered at this destination.",
        Some("project_cloning") => "A clone into this destination is already in progress.",
        Some("clone_cancelled") => "The clone was cancelled.",
        Some("git_missing") => "Git is not installed.",
        reason => error
            .params
            .get("detail")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .or(reason)
            .unwrap_or("The repository could not be cloned."),
    };
    ToolError::refused(message)
}
