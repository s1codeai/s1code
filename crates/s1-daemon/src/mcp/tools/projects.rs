use s1_protocol::ids::ProjectId;
use s1_protocol::model::{ProjectKind, ProjectSummary};
use serde::{Deserialize, Serialize};

use super::Context;
use crate::mcp::args::Limit;
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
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
    let total = projects.len();
    let page: Vec<Project> = projects
        .into_iter()
        .skip(args.cursor)
        .take(Limit::or(args.limit, DEFAULT_LIMIT))
        .map(Project::from)
        .collect();
    let end = args.cursor + page.len();
    Ok(ProjectList {
        projects: page,
        next_cursor: (end < total).then_some(end),
    })
}

pub fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<Project> {
    ensure_local(args.environment_id.as_deref())?;
    cx.store()
        .project(&args.project_id)
        .map(Project::from)
        .map_err(|_| ToolError::invalid(format!("Project {} not found.", args.project_id)))
}
