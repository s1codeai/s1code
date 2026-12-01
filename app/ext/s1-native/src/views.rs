use nsh_core::prelude::*;
use s1_client_core::TurnState;
use s1_protocol::ErrorCode;
use s1_protocol::item::{CommandOutput, Item, ItemBody};
use s1_protocol::model::{AgentInfo, ModelInfo, PendingPermission, ProjectSummary, ThreadSummary};
use s1_protocol::ops::DaemonInfo;
use s1_protocol::settings::{AgentSettings, Settings};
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
pub struct TierView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ModelView {
    pub model_id: String,
    pub name: String,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    pub service_tiers: Vec<TierView>,
    pub is_default: bool,
    pub custom: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AgentView {
    pub agent_id: String,
    pub name: String,
    pub available: bool,
    pub status: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub kind: String,
    pub command: String,
    pub efforts: Vec<String>,
    pub models: Vec<ModelView>,
    pub checked_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct EnvVarView {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AgentSettingsView {
    pub agent_id: String,
    pub enabled: bool,
    pub binary_path: String,
    pub home_dir: String,
    pub launch_args: String,
    pub env: Vec<EnvVarView>,
    pub custom_models: Vec<String>,
    pub hidden_models: Vec<String>,
    pub default_model: String,
    pub default_effort: String,
    pub service_tier: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SettingsView {
    pub default_agent_id: String,
    pub default_permission: String,
    pub follow_up: String,
    pub keep_awake: bool,
    pub health_check_minutes: u32,
    pub agents: Vec<AgentSettingsView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct DaemonInfoView {
    pub daemon_name: String,
    pub daemon_version: String,
    pub protocol: String,
    pub pid: u32,
    pub started_at: f64,
    pub home: String,
    pub socket: String,
    pub settings_path: String,
    pub database_path: String,
    pub log_path: String,
    pub shell_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ProjectView {
    pub env_id: String,
    pub project_id: String,
    pub name: String,
    pub workspace_root: String,
    pub default_agent_id: Option<String>,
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
    pub effort: Option<String>,
    pub permission_mode: String,
    pub orchestration_enabled: bool,
    pub status: String,
    pub archived: bool,
    pub pinned: bool,
    pub pinned_at: Option<f64>,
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
    pub context_tokens: Option<f64>,
    pub context_window: Option<f64>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum FailureCode {
    ProtocolMismatch,
    HandshakeRequired,
    InvalidRequest,
    UnknownOp,
    InvalidParams,
    NotFound,
    AlreadyExists,
    ThreadBusy,
    ThreadReadOnly,
    AlreadyResolved,
    PermissionExpired,
    Unauthorized,
    AgentNotFound,
    AgentDisabled,
    AgentStartFailed,
    AgentAuthRequired,
    AgentCrashed,
    AgentError,
    LimitExceeded,
    Disconnected,
    Cancelled,
    Internal,
    EmptyMessage,
    HomeUnknown,
    LiveUnavailable,
    PermissionNotPending,
    RestartFailed,
    SceneReadOnly,
    SceneRecordsApproval,
    SceneUnreadable,
    SessionStartFailed,
    UnknownDecision,
    UnknownEnvironment,
    UnknownPermissionMode,
    UnknownScene,
    UnknownThread,
}

impl From<ErrorCode> for FailureCode {
    fn from(code: ErrorCode) -> Self {
        match code {
            ErrorCode::ProtocolMismatch => Self::ProtocolMismatch,
            ErrorCode::HandshakeRequired => Self::HandshakeRequired,
            ErrorCode::InvalidRequest => Self::InvalidRequest,
            ErrorCode::UnknownOp => Self::UnknownOp,
            ErrorCode::InvalidParams => Self::InvalidParams,
            ErrorCode::NotFound => Self::NotFound,
            ErrorCode::AlreadyExists => Self::AlreadyExists,
            ErrorCode::ThreadBusy => Self::ThreadBusy,
            ErrorCode::ThreadReadOnly => Self::ThreadReadOnly,
            ErrorCode::AlreadyResolved => Self::AlreadyResolved,
            ErrorCode::PermissionExpired => Self::PermissionExpired,
            ErrorCode::Unauthorized => Self::Unauthorized,
            ErrorCode::AgentNotFound => Self::AgentNotFound,
            ErrorCode::AgentDisabled => Self::AgentDisabled,
            ErrorCode::AgentStartFailed => Self::AgentStartFailed,
            ErrorCode::AgentAuthRequired => Self::AgentAuthRequired,
            ErrorCode::AgentCrashed => Self::AgentCrashed,
            ErrorCode::AgentError => Self::AgentError,
            ErrorCode::LimitExceeded => Self::LimitExceeded,
            ErrorCode::Disconnected => Self::Disconnected,
            ErrorCode::Cancelled => Self::Cancelled,
            ErrorCode::Internal => Self::Internal,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ActionResult {
    pub ok: bool,
    pub code: Option<FailureCode>,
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

    pub fn failed(code: impl Into<FailureCode>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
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
        default_agent_id: p.default_agent_id.clone(),
    }
}

fn model(m: &ModelInfo) -> ModelView {
    ModelView {
        model_id: m.model_id.clone(),
        name: m.name.clone(),
        efforts: m.efforts.clone(),
        default_effort: m.default_effort.clone(),
        service_tiers: m
            .service_tiers
            .iter()
            .map(|t| TierView {
                id: t.id.clone(),
                name: t.name.clone(),
            })
            .collect(),
        is_default: m.is_default,
        custom: m.custom,
        hidden: m.hidden,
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
        enabled: a.enabled,
        kind: a.kind.clone().unwrap_or_default(),
        command: a.command.clone().unwrap_or_default(),
        efforts: a.efforts.clone(),
        models: a.models.iter().map(model).collect(),
        checked_at: a.checked_at.map(|at| at as f64),
    }
}

fn text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

fn agent_settings(a: &AgentSettings) -> AgentSettingsView {
    AgentSettingsView {
        agent_id: a.agent_id.clone(),
        enabled: a.enabled,
        binary_path: text(&a.binary_path),
        home_dir: text(&a.home_dir),
        launch_args: text(&a.launch_args),
        env: a
            .env
            .iter()
            .map(|(key, value)| EnvVarView {
                key: key.clone(),
                value: value.clone(),
            })
            .collect(),
        custom_models: a.custom_models.clone(),
        hidden_models: a.hidden_models.clone(),
        default_model: text(&a.default_model),
        default_effort: text(&a.default_effort),
        service_tier: text(&a.service_tier),
    }
}

pub fn settings(s: &Settings) -> SettingsView {
    SettingsView {
        default_agent_id: text(&s.defaults.agent_id),
        default_permission: s.permission_mode().as_str().to_owned(),
        follow_up: s.follow_up().as_str().to_owned(),
        keep_awake: s.maintenance.keep_awake,
        health_check_minutes: s.maintenance.health_check_minutes(),
        agents: s.agents.iter().map(agent_settings).collect(),
    }
}

pub fn daemon_info(d: &DaemonInfo) -> DaemonInfoView {
    DaemonInfoView {
        daemon_name: d.daemon_name.clone(),
        daemon_version: d.daemon_version.clone(),
        protocol: d.protocol.to_string(),
        pid: d.pid,
        started_at: d.started_at as f64,
        home: d.home.clone(),
        socket: d.socket.clone(),
        settings_path: d.settings_path.clone(),
        database_path: d.database_path.clone(),
        log_path: text(&d.log_path),
        shell_path: text(&d.shell_path),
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
        effort: t.effort.clone(),
        permission_mode: t.permission_mode.as_str().to_owned(),
        orchestration_enabled: t.orchestration_enabled,
        status: t.status.as_str().to_owned(),
        archived: t.archived,
        pinned: t.pinned_at.is_some(),
        pinned_at: t.pinned_at.map(|at| at as f64),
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
        context_tokens: t.context_tokens.map(|v| v as f64),
        context_window: t.context_window.map(|v| v as f64),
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
