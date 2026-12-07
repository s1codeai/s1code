use s1_protocol::ids::ProjectId;
use s1_protocol::model::{ProjectKind, ProjectSummary};
use s1_protocol::project_clone::{ProjectCloneToolInput, ProjectCloneToolResult};
use serde::{Deserialize, Serialize};

use super::Context;
use crate::mcp::args::{Limit, page};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    instance_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    id: ProjectId,
    title: String,
    workspace_root: String,
    kind: ProjectKind,
    default_model_selection: Option<ModelSelection>,
    scripts: Vec<serde_json::Value>,
    created_at: IsoTime,
    updated_at: IsoTime,
}

impl From<ProjectSummary> for Project {
    fn from(project: ProjectSummary) -> Self {
        Self {
            id: project.project_id,
            title: project.name,
            workspace_root: project.workspace_root,
            kind: project.kind,
            default_model_selection: project
                .default_agent_id
                .map(|instance_id| ModelSelection { instance_id }),
            scripts: Vec::new(),
            created_at: IsoTime(project.created_at),
            updated_at: IsoTime(project.updated_at),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectList {
    projects: Vec<Project>,
    next_cursor: Option<usize>,
}

pub fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<ProjectList> {
    ensure_local(args.environment_id.as_deref())?;
    let projects = cx.store().projects()?;
    let limit = Limit::or(args.limit, DEFAULT_LIMIT);
    let (projects, next_cursor) = page(projects, args.cursor, limit);
    Ok(ProjectList {
        projects: projects.into_iter().map(Project::from).collect(),
        next_cursor,
    })
}

pub fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    cx.store()
        .project(&args.project_id)
        .map(Project::from)
        .map_err(|_| ToolError::invalid(format!("Project {} not found.", args.project_id)))
}

pub async fn clone(
    cx: &Context<'_>,
    input: ProjectCloneToolInput,
) -> ToolResult<ProjectCloneToolResult> {
    ensure_local(input.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    if !crate::engine::Engine::may_clone_for_agent(&caller) {
        return Err(clone_permission_denied());
    }
    cx.engine
        .clone_for_agent(&caller.thread_id, input)
        .await
        .map_err(clone_failure)
}

fn clone_permission_denied() -> ToolError {
    ToolError::new(
        FailureCode::RuntimeModeEscalationDenied,
        "Changing projects or environment settings needs a live full-access/default calling thread or a full-access client.",
    )
}

fn clone_failure(error: s1_protocol::RpcError) -> ToolError {
    use serde_json::Value;
    let reason = error.params.get("reason").and_then(Value::as_str);
    let message = match reason {
        Some("clone_requires_full_access") => return clone_permission_denied(),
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
