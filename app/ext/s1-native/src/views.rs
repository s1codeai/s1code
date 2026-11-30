use nsh_core::prelude::*;
use s1_client_core::TurnState;
use s1_protocol::item::{CommandOutput, Item, ItemBody};
use s1_protocol::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct EnvironmentView {
    pub env_id: String,
    pub kind: String,
    pub name: String,
    pub connection: String,
    pub transport: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AgentView {
    pub agent_id: String,
    pub name: String,
    pub available: bool,
    pub status: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ProjectView {
    pub env_id: String,
    pub project_id: String,
    pub name: String,
    pub workspace_root: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ThreadView {
    pub env_id: String,
    pub thread_id: String,
    pub project_id: String,
    pub parent_thread_id: Option<String>,
    pub title: String,
    pub agent_id: String,
    pub model_id: Option<String>,
    pub permission_mode: String,
    pub orchestration_enabled: bool,
    pub status: String,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ApprovalView {
    pub env_id: String,
    pub request_id: String,
    pub thread_id: String,
    pub item_id: Option<String>,
    pub action: String,
    pub title: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub cwd: Option<String>,
    pub scope_key: Option<String>,
    pub scope_label: Option<String>,
    pub created_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TurnView {
    pub turn_id: String,
    pub trigger: String,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct LocationView {
    pub path: String,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct HunkView {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PlanEntryView {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ItemView {
    pub item_id: String,
    pub turn_id: String,
    pub kind: String,
    pub action: String,
    pub status: String,
    pub text: String,
    pub target: String,
    pub path: String,
    pub new_path: Option<String>,
    pub locations: Vec<LocationView>,
    pub lines: Option<u32>,
    pub matches: Option<u32>,
    pub files: Option<u32>,
    pub preview: String,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<HunkView>,
    pub command: String,
    pub cwd: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<f64>,
    pub output_head: String,
    pub output_tail: String,
    pub omitted_bytes: f64,
    pub entries: Vec<PlanEntryView>,
    pub agent_id: String,
    pub task_status: String,
    pub child_thread_id: Option<String>,
    pub conclusion: Option<String>,
    pub delegated_by: Option<String>,
    pub tool: String,
    pub code: String,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ItemUpdate {
    pub kind: String,
    pub item: Option<ItemView>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SceneView {
    pub name: String,
    pub mode: String,
    pub frame: u32,
    pub frames: u32,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub finished: bool,
    pub held: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ActionResult {
    pub ok: bool,
    pub code: Option<String>,
    pub id: Option<String>,
}

impl ActionResult {
    pub fn ok() -> Self {
        Self {
            ok: true,
            code: None,
            id: None,
        }
    }

    pub fn with_id(id: String) -> Self {
        Self {
            ok: true,
            code: None,
            id: Some(id),
        }
    }

    pub fn failed(code: &str) -> Self {
        Self {
            ok: false,
            code: Some(code.to_owned()),
            id: None,
        }
    }
}

fn wire<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

pub fn project(env_id: &str, p: &ProjectSummary) -> ProjectView {
    ProjectView {
        env_id: env_id.to_owned(),
        project_id: p.project_id.to_string(),
        name: p.name.clone(),
        workspace_root: p.workspace_root.clone(),
    }
}

pub fn agent(a: &AgentInfo) -> AgentView {
    AgentView {
        agent_id: a.agent_id.clone(),
        name: a.name.clone(),
        available: a.available,
        status: a.status.clone().unwrap_or_else(|| {
            if a.available {
                "ready"
            } else {
                "not_installed"
            }
            .to_owned()
        }),
        version: a.version.clone(),
    }
}

pub fn thread(env_id: &str, t: &ThreadSummary) -> ThreadView {
    ThreadView {
        env_id: env_id.to_owned(),
        thread_id: t.thread_id.to_string(),
        project_id: t.project_id.to_string(),
        parent_thread_id: t.parent_thread_id.as_ref().map(ToString::to_string),
        title: t.title.clone(),
        agent_id: t.agent_id.clone(),
        model_id: t.model_id.clone(),
        permission_mode: t.permission_mode.as_str().to_owned(),
        orchestration_enabled: t.orchestration_enabled,
        status: t.status.as_str().to_owned(),
        created_at: t.created_at as f64,
        updated_at: t.updated_at as f64,
    }
}

pub fn approval(env_id: &str, p: &PendingPermission) -> ApprovalView {
    ApprovalView {
        env_id: env_id.to_owned(),
        request_id: p.request_id.to_string(),
        thread_id: p.thread_id.to_string(),
        item_id: p.item_id.as_ref().map(ToString::to_string),
        action: p.action.as_str().to_owned(),
        title: p.title.clone(),
        command: p.command.clone(),
        path: p.path.clone(),
        cwd: p.cwd.clone(),
        scope_key: p.scope.as_ref().map(|s| s.key.clone()),
        scope_label: p.scope.as_ref().and_then(|s| s.label.clone()),
        created_at: p.created_at as f64,
    }
}

pub fn turn(t: &TurnState) -> TurnView {
    TurnView {
        turn_id: t.turn_id.to_string(),
        trigger: t.trigger.as_str().to_owned(),
        started_at: t.started_at as f64,
        ended_at: t.ended_at.map(|at| at as f64),
        stop_reason: t.stop_reason.map(|r| r.as_str().to_owned()),
    }
}

fn output(view: &mut ItemView, output: &CommandOutput) {
    view.output_head = output.head.clone();
    view.output_tail = output.tail.clone();
    view.omitted_bytes = output.omitted_bytes as f64;
}

pub fn item(i: &Item) -> ItemView {
    let mut view = ItemView {
        item_id: i.item_id.to_string(),
        turn_id: i.turn_id.to_string(),
        kind: i.kind().to_owned(),
        action: i
            .body
            .action()
            .map(|a| a.as_str().to_owned())
            .unwrap_or_default(),
        status: wire(&i.status),
        created_at: i.created_at as f64,
        updated_at: i.updated_at as f64,
        ..ItemView::default()
    };
    match &i.body {
        ItemBody::UserMsg {
            text,
            delegated_from,
            ..
        } => {
            view.text = text.clone();
            view.delegated_by = delegated_from.as_ref().map(|d| d.agent_id.clone());
        }
        ItemBody::AgentMsg { text } => view.text = text.clone(),
        ItemBody::Thought { text, duration_ms } => {
            view.text = text.clone();
            view.duration_ms = duration_ms.map(|d| d as f64);
        }
        ItemBody::Plan { entries } => {
            view.entries = entries
                .iter()
                .map(|e| PlanEntryView {
                    content: e.content.clone(),
                    status: wire(&e.status),
                })
                .collect();
        }
        ItemBody::ReadSearch {
            target,
            locations,
            lines,
            matches,
            files,
            preview,
            ..
        } => {
            view.target = target.clone();
            view.locations = locations
                .iter()
                .map(|l| LocationView {
                    path: l.path.clone(),
                    line: l.line,
                })
                .collect();
            view.lines = *lines;
            view.matches = *matches;
            view.files = *files;
            view.preview = preview.clone().unwrap_or_default();
        }
        ItemBody::EditDiff {
            path,
            new_path,
            added,
            removed,
            hunks,
            ..
        } => {
            view.path = path.clone();
            view.target = path.clone();
            view.new_path = new_path.clone();
            view.added = *added;
            view.removed = *removed;
            view.hunks = hunks
                .iter()
                .map(|h| HunkView {
                    old_start: h.old_start,
                    old_lines: h.old_lines,
                    new_start: h.new_start,
                    new_lines: h.new_lines,
                    lines: h.lines.clone(),
                })
                .collect();
        }
        ItemBody::ExecCommand {
            command,
            cwd,
            exit_code,
            duration_ms,
            output: out,
        } => {
            view.command = command.clone();
            view.target = command.clone();
            view.cwd = cwd.clone();
            view.exit_code = *exit_code;
            view.duration_ms = duration_ms.map(|d| d as f64);
            output(&mut view, out);
        }
        ItemBody::Delegation {
            child_thread_id,
            agent_id,
            task,
            task_status,
            conclusion,
            ..
        } => {
            view.target = task.clone();
            view.agent_id = agent_id.clone();
            view.task_status = wire(task_status);
            view.child_thread_id = child_thread_id.as_ref().map(ToString::to_string);
            view.conclusion = conclusion.clone();
        }
        ItemBody::Generic { tool, target, .. } => {
            view.tool = tool.clone();
            view.target = target.clone().unwrap_or_else(|| tool.clone());
        }
        ItemBody::ContextReset { reason } => view.code = wire(reason),
        ItemBody::System { code, .. } => view.code = wire(code),
    }
    view
}
