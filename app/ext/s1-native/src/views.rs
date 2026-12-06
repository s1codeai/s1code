use nsh_core::prelude::*;
use s1_client_core::TurnState;
use s1_protocol::item::{CommandOutput, Item, ItemBody};
use s1_protocol::model::{AgentInfo, ModelInfo, PendingPermission, ProjectSummary, ThreadSummary};
use s1_protocol::ops::DaemonInfo;
use s1_protocol::settings::{AgentSettings, Settings};

use crate::codes::{
    ActionCode, AgentKind, AgentStatus, Connection, ContextResetReason, CreationSource,
    DelegationStatus, EnvironmentKind, FollowUp, ItemKind, ItemStatus, ItemUpdateKind,
    LimitWindowKind, OfflineReason, PermissionMode, PlanEntryStatus, ProjectKind, SystemCode,
    TerminalChunkKind, ThreadStatus, Transport,
};
use crate::failure::FailureCode;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EnvironmentView {
    pub env_id: String,
    pub kind: EnvironmentKind,
    pub connection: Connection,
    pub transport: Transport,
    pub error: Option<OfflineReason>,
    pub rejection: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TierView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EffortView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ModelView {
    pub model_id: String,
    pub name: String,
    pub efforts: Vec<String>,
    pub effort_names: Vec<EffortView>,
    pub default_effort: Option<String>,
    pub service_tiers: Vec<TierView>,
    pub is_default: bool,
    pub custom: bool,
    pub hidden: bool,
    pub more: bool,
    pub legacy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ModelSelectionView {
    pub agent_id: String,
    pub model_id: String,
    pub effort: String,
    pub service_tier: String,
}

impl From<s1_protocol::model_selection::ModelSelection> for ModelSelectionView {
    fn from(selection: s1_protocol::model_selection::ModelSelection) -> Self {
        Self {
            agent_id: selection.agent_id,
            model_id: selection.model_id,
            effort: selection.options.effort.unwrap_or_default(),
            service_tier: selection.options.service_tier.unwrap_or_default(),
        }
    }
}

impl From<ModelSelectionView> for s1_protocol::model_selection::ModelSelection {
    fn from(selection: ModelSelectionView) -> Self {
        Self {
            agent_id: selection.agent_id,
            model_id: selection.model_id,
            options: s1_protocol::model_selection::ModelOptions {
                effort: Some(selection.effort).filter(|value| !value.is_empty()),
                service_tier: Some(selection.service_tier).filter(|value| !value.is_empty()),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CapabilityView {
    pub permission_modes: Vec<PermissionMode>,
    pub plan: bool,
    pub steer: bool,
    pub attachments: bool,
    pub rollback: bool,
    pub compact: bool,
    pub auto_compact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum WorkspaceMode {
    Root,
    Worktree,
    ExistingWorktree,
}

#[derive(Debug, Clone, JsObject)]
pub struct WorkspaceRequest {
    pub mode: WorkspaceMode,
    pub path: Option<String>,
    pub branch: Option<String>,
    pub base_ref: Option<GitRefView>,
    pub start_from_origin: Option<bool>,
}

impl From<WorkspaceRequest> for s1_protocol::ops::WorkspaceStrategy {
    fn from(workspace: WorkspaceRequest) -> Self {
        let WorkspaceRequest {
            mode,
            path,
            branch,
            base_ref,
            start_from_origin,
        } = workspace;
        match mode {
            WorkspaceMode::Root => Self::Root { branch },
            WorkspaceMode::Worktree => Self::Worktree {
                base_ref: base_ref.map_or_else(
                    || "".into(),
                    |base| {
                        use s1_protocol::worktree::{ExactWorktreeBase, WorktreeBaseRef};
                        WorktreeBaseRef::Exact(if base.remote {
                            ExactWorktreeBase::Remote {
                                ref_name: format!("refs/remotes/{}", base.name),
                            }
                        } else {
                            ExactWorktreeBase::Local {
                                ref_name: format!("refs/heads/{}", base.name),
                            }
                        })
                    },
                ),
                branch,
                start_from_origin,
            },
            WorkspaceMode::ExistingWorktree => Self::ExistingWorktree {
                worktree_path: path.unwrap_or_default(),
                branch,
            },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorktreeOptionsView {
    pub repository: bool,
    pub has_remote: bool,
    pub prefer_worktree: bool,
    pub start_from_origin: bool,
    pub base_ref: Option<GitRefView>,
    pub branches: Vec<GitRefView>,
    pub previous_path: Option<String>,
    pub previous_branch: Option<String>,
}

#[derive(Debug, Clone, JsObject)]
pub struct ThreadOptions {
    pub initial_message: Option<String>,
    pub workspace: Option<WorkspaceRequest>,
    pub permission_mode: PermissionMode,
    pub interaction_mode: crate::codes::InteractionMode,
    pub model: String,
    pub effort: String,
    pub service_tier: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AgentView {
    pub capabilities: CapabilityView,
    pub agent_id: String,
    pub name: String,
    pub available: bool,
    pub status: AgentStatus,
    pub probe_pending: bool,
    pub version: Option<String>,
    pub enabled: bool,
    pub kind: AgentKind,
    pub command: String,
    pub efforts: Vec<String>,
    pub models: Vec<ModelView>,
    pub checked_at: Option<f64>,
    pub health: Option<ProviderHealthView>,
    pub removable: bool,
    pub limits: Option<LimitsView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProviderHealthView {
    pub state: crate::codes::ProviderState,
    pub installed: bool,
    pub executable: Option<String>,
    pub config_dir: Option<String>,
    pub auth_status: crate::codes::ProviderAuthStatus,
    pub auth_type: String,
    pub auth_label: String,
    pub email: String,
    pub message: Option<crate::codes::ProviderStatusMessage>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LimitWindowView {
    pub kind: LimitWindowKind,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LimitsView {
    pub plan: Option<String>,
    pub windows: Vec<LimitWindowView>,
    pub updated_at: f64,
}

fn limits(l: &s1_protocol::model::UsageLimits) -> LimitsView {
    LimitsView {
        plan: l.plan.clone(),
        windows: l
            .windows
            .iter()
            .map(|w| LimitWindowView {
                kind: w.kind.into(),
                used_percent: f64::from(w.used_percent),
                resets_at: w.resets_at.map(|at| at as f64),
            })
            .collect(),
        updated_at: l.updated_at as f64,
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct EnvVarView {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AgentSettingsView {
    pub agent_id: String,
    pub display_name: String,
    pub shadow_home_path: String,
    pub registry_agent_id: String,
    pub enabled: bool,
    pub binary_path: String,
    pub home_dir: String,
    pub launch_args: String,
    pub env: Vec<EnvVarView>,
    pub custom_models: Vec<String>,
    pub hidden_models: Vec<String>,
    pub more_models: Vec<String>,
    pub favorite_models: Vec<String>,
    pub model_order: Vec<String>,
    pub custom_model_names: Vec<CustomModelNameView>,
    pub default_model: String,
    pub default_effort: String,
    pub auto_compact: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsagePriceView {
    pub model: String,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CustomModelNameView {
    pub model_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SettingsView {
    pub usage_price_overrides: Vec<UsagePriceView>,
    pub default_agent_id: String,
    pub default_permission: PermissionMode,
    pub follow_up: FollowUp,
    pub default_follow_up: FollowUp,
    pub keep_awake: bool,
    pub health_check_minutes: u32,
    pub worktrees_directory: String,
    pub worktree_cleanup: crate::worktree::WorktreeCleanupRulesView,
    pub default_to_worktree: bool,
    pub new_worktrees_start_from_origin: bool,
    pub agents: Vec<AgentSettingsView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct DaemonInfoView {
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

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectView {
    pub env_id: String,
    pub project_id: String,
    pub name: String,
    pub workspace_root: String,
    pub kind: ProjectKind,
    pub default_agent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitStatusView {
    pub branch: Option<String>,
    pub dirty_files: u32,
    pub ahead: u32,
    pub behind: u32,
    pub has_upstream: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DelegationResultView {
    pub status: DelegationStatus,
    pub preview: Option<String>,
    pub completed_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadView {
    pub env_id: String,
    pub thread_id: String,
    pub project_id: String,
    pub parent_thread_id: Option<String>,
    pub delegation_result: Option<DelegationResultView>,
    pub title: String,
    pub agent_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
    pub permission_mode: PermissionMode,
    pub interaction_mode: crate::codes::InteractionMode,
    pub status: ThreadStatus,
    pub busy: bool,
    pub has_activity: bool,
    pub worktree_path: Option<String>,
    pub worktree_members: u32,
    pub worktree_removed: bool,
    pub worktree_setup: Option<crate::codes::WorktreeSetup>,
    pub worktree_recovery: Option<crate::codes::WorktreeRecovery>,
    pub branch: Option<String>,
    pub git_status: Option<GitStatusView>,
    pub context_updated_at: Option<f64>,
    pub pending_request: Option<crate::codes::PendingRequestKind>,
    pub archived: bool,
    pub pinned: bool,
    pub pinned_at: Option<f64>,
    pub creation_source: CreationSource,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ApprovalView {
    pub env_id: String,
    pub request_id: String,
    pub thread_id: String,
    pub item_id: Option<String>,
    pub action: ActionCode,
    pub title: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub cwd: Option<String>,
    pub offers_session: bool,
    pub scope_label: Option<String>,
    pub created_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TurnView {
    pub turn_id: String,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub context_tokens: Option<f64>,
    pub context_window: Option<f64>,
    pub output_tokens: Option<f64>,
    pub stream_ms: Option<f64>,
    pub checkpoint_files: Option<Vec<CheckpointFileView>>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct CheckpointFileView {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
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

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PlanEntryView {
    pub content: String,
    pub status: PlanEntryStatus,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct QuestionOptionView {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct QuestionView {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<QuestionOptionView>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AnswerView {
    pub question_id: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachmentView {
    pub kind: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ImageView {
    pub mime_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WebResultView {
    pub title: Option<String>,
    pub url: Option<String>,
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct FileTextView {
    pub path: String,
    pub text: String,
    pub size_bytes: f64,
    pub binary: bool,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TerminalView {
    pub terminal_id: String,
    pub thread_id: String,
    pub cwd: String,
    pub process: Option<String>,
    pub exited: Option<f64>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TerminalListView {
    pub terminals: Vec<TerminalView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TerminalChunk {
    pub kind: TerminalChunkKind,
    pub data: String,
    pub code: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SelectionContextView {
    pub context_id: String,
    pub title: String,
    pub range: String,
    pub excerpt: String,
    pub offsets: Vec<u32>,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
}

impl From<&s1_protocol::context::ContextRecord> for SelectionContextView {
    fn from(record: &s1_protocol::context::ContextRecord) -> Self {
        use s1_protocol::context::ContextRecord;
        let (title, range, excerpt, line_start, line_end) = match record {
            ContextRecord::Terminal {
                terminal_label,
                line_start,
                line_end,
                text,
                ..
            } => (
                terminal_label.clone(),
                String::new(),
                text.clone(),
                Some(*line_start),
                Some(*line_end),
            ),
            ContextRecord::ReviewComment {
                file_path,
                range_label,
                diff,
                ..
            } => (
                file_path.clone(),
                range_label.clone(),
                diff.clone(),
                None,
                None,
            ),
            ContextRecord::Mention { path, .. } => {
                (path.clone(), String::new(), String::new(), None, None)
            }
        };
        Self {
            context_id: record.context_id().to_owned(),
            title,
            range,
            excerpt,
            line_start,
            line_end,
            offsets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemView {
    pub item_id: String,
    pub turn_id: String,
    pub kind: ItemKind,
    pub action: Option<ActionCode>,
    pub status: ItemStatus,
    pub text: String,
    pub target: String,
    pub path: String,
    pub new_path: Option<String>,
    pub locations: Vec<LocationView>,
    pub lines: Option<u32>,
    pub matches: Option<u32>,
    pub files: Option<u32>,
    pub preview: String,
    pub tool: String,
    pub images: Vec<ImageView>,
    pub viewed_image: Option<String>,
    pub web_results: Vec<WebResultView>,
    pub web_search: bool,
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
    pub task_status: Option<DelegationStatus>,
    pub child_thread_id: Option<String>,
    pub conclusion: Option<String>,
    pub delegated_by: Option<String>,
    pub wake: bool,
    pub request_id: String,
    pub questions: Vec<QuestionView>,
    pub answers: Vec<AnswerView>,
    pub attachments: Vec<AttachmentView>,
    pub selection_context: Vec<SelectionContextView>,
    pub system_code: Option<SystemCode>,
    pub system_detail: Option<String>,
    pub reset_reason: Option<ContextResetReason>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemUpdate {
    pub kind: ItemUpdateKind,
    pub item: Option<ItemView>,
    pub text: String,
}

pub fn project(env_id: &str, p: &ProjectSummary) -> ProjectView {
    ProjectView {
        env_id: env_id.to_owned(),
        project_id: p.project_id.to_string(),
        name: p.name.clone(),
        workspace_root: p.workspace_root.clone(),
        kind: p.kind.into(),
        default_agent_id: p.default_agent_id.clone(),
    }
}

fn model(m: &ModelInfo) -> ModelView {
    ModelView {
        model_id: m.model_id.clone(),
        name: m.name.clone(),
        efforts: m.efforts.clone(),
        effort_names: m
            .effort_names
            .iter()
            .map(|(id, name)| EffortView {
                id: id.clone(),
                name: name.clone(),
            })
            .collect(),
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
        more: m.more,
        legacy: m.legacy,
    }
}

pub fn agent(a: &AgentInfo) -> AgentView {
    AgentView {
        capabilities: CapabilityView {
            permission_modes: a
                .capabilities
                .permission_modes
                .iter()
                .copied()
                .map(Into::into)
                .collect(),
            plan: a.capabilities.plan,
            steer: a.capabilities.steer,
            attachments: !a.capabilities.attachments.is_empty(),
            rollback: a.capabilities.rollback,
            compact: a.capabilities.compact,
            auto_compact: a.capabilities.auto_compact,
        },
        agent_id: a.agent_id.clone(),
        name: a.name.clone(),
        available: a.available,
        status: a.status.into(),
        probe_pending: a.probe_pending,
        version: a.version.clone(),
        enabled: a.enabled,
        kind: a.kind.into(),
        command: a.command.clone().unwrap_or_default(),
        efforts: a.efforts.clone(),
        models: a.models.iter().map(model).collect(),
        checked_at: a.checked_at.map(|at| at as f64),
        removable: a.removable,
        health: a.health.as_ref().map(|health| ProviderHealthView {
            state: health.state.into(),
            installed: health.installed,
            executable: health.executable.clone(),
            config_dir: health.config_dir.clone(),
            auth_status: health.auth.status.into(),
            auth_type: text(&health.auth.kind),
            auth_label: text(&health.auth.label),
            email: text(&health.auth.email),
            message: health.message.map(Into::into),
        }),
        limits: a.limits.as_ref().map(limits),
    }
}

fn text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

fn agent_settings(a: &AgentSettings, settings: &Settings) -> AgentSettingsView {
    let provider = settings.provider_instances.get(&a.agent_id);
    AgentSettingsView {
        agent_id: a.agent_id.clone(),
        display_name: provider.map(|p| text(&p.display_name)).unwrap_or_default(),
        shadow_home_path: provider
            .map(|p| text(&p.config.shadow_home_path))
            .unwrap_or_default(),
        registry_agent_id: provider
            .and_then(|p| p.acp_registry.as_ref())
            .map(|registry| registry.target.agent_id.clone())
            .unwrap_or_default(),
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
        more_models: a.more_models.clone(),
        favorite_models: a.favorite_models.clone(),
        model_order: a.model_order.clone(),
        custom_model_names: a
            .custom_model_names
            .iter()
            .map(|(model_id, name)| CustomModelNameView {
                model_id: model_id.clone(),
                name: name.clone(),
            })
            .collect(),
        default_model: text(&a.default_model),
        default_effort: text(&a.default_effort),
        auto_compact: a.auto_compact,
    }
}

pub fn settings(s: &Settings) -> SettingsView {
    SettingsView {
        usage_price_overrides: s
            .usage_price_overrides
            .iter()
            .map(|(model, price)| UsagePriceView {
                model: model.clone(),
                input: price.input as f64 / 1e9,
                output: price.output as f64 / 1e9,
                cache_read: price.cache_read.map(|v| v as f64 / 1e9),
                cache_write: price.cache_write.map(|v| v as f64 / 1e9),
            })
            .collect(),
        default_agent_id: text(&s.defaults.agent_id),
        default_permission: s.permission_mode().into(),
        follow_up: s.follow_up().into(),
        default_follow_up: s1_protocol::settings::FollowUp::default().into(),
        keep_awake: s.maintenance.keep_awake,
        health_check_minutes: s.maintenance.health_check_minutes(),
        worktrees_directory: s.worktrees_directory.clone(),
        worktree_cleanup: (&s.worktree_cleanup).into(),
        default_to_worktree: s.worktree_launch.mode
            == Some(s1_protocol::settings::ThreadEnvMode::Worktree),
        new_worktrees_start_from_origin: s.worktree_launch.start_from_origin.unwrap_or(true),
        agents: s
            .agents
            .iter()
            .map(|agent| agent.agent_id.as_str())
            .chain(
                s.provider_instances
                    .keys()
                    .filter(|id| s.agent(id).is_none())
                    .map(String::as_str),
            )
            .map(|id| agent_settings(&s.agent_or_default(id), s))
            .collect(),
    }
}

pub fn daemon_info(d: &DaemonInfo) -> DaemonInfoView {
    DaemonInfoView {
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

pub fn thread(
    env_id: &str,
    t: &ThreadSummary,
    status: s1_protocol::model::ThreadStatus,
    worktree_members: u32,
) -> ThreadView {
    ThreadView {
        env_id: env_id.to_owned(),
        thread_id: t.thread_id.to_string(),
        project_id: t.project_id.to_string(),
        parent_thread_id: t.parent_thread_id.as_ref().map(ToString::to_string),
        delegation_result: t
            .delegation_result
            .as_ref()
            .map(|result| DelegationResultView {
                status: result.status.into(),
                preview: result.preview.clone(),
                completed_at: result.completed_at as f64,
            }),
        title: s1_protocol::context::plain_context_text(&t.title).into_owned(),
        agent_id: t.agent_id.clone(),
        model_id: t.model_id.clone(),
        effort: t.effort.clone(),
        service_tier: t.service_tier.clone(),
        permission_mode: t.permission_mode.into(),
        interaction_mode: t.interaction_mode.into(),
        status: status.into(),
        busy: status.is_busy(),
        has_activity: t.last_seq > 0,
        worktree_path: t.worktree_path.clone().filter(|path| !path.is_empty()),
        worktree_members,
        worktree_removed: t.worktree_removed,
        worktree_setup: t.worktree_setup.map(Into::into),
        worktree_recovery: s1_client_core::workspace::worktree_recovery(t).map(Into::into),
        branch: t.branch.clone(),
        git_status: t.git_status.as_ref().map(|git| GitStatusView {
            branch: git.branch.clone(),
            dirty_files: git.dirty_files,
            ahead: git.ahead,
            behind: git.behind,
            has_upstream: git.has_upstream,
        }),
        context_updated_at: t.context_updated_at.map(|at| at as f64),
        pending_request: t
            .pending_request
            .as_ref()
            .map(|request| request.kind.into()),
        archived: t.archived,
        pinned: t.organization.pinned_at.is_some(),
        pinned_at: t.organization.pinned_at.map(|at| at as f64),
        creation_source: t.creation_source.into(),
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
        action: p.action.into(),
        title: p.title.clone(),
        command: p.command.clone(),
        path: p.path.clone(),
        cwd: p.cwd.clone(),
        offers_session: p.scope.is_some(),
        scope_label: p.scope.as_ref().and_then(|s| s.label.clone()),
        created_at: p.created_at as f64,
    }
}

pub fn turn(t: &TurnState) -> TurnView {
    TurnView {
        turn_id: t.turn_id.to_string(),
        started_at: t.started_at as f64,
        ended_at: t.ended_at.map(|at| at as f64),
        context_tokens: t.context_tokens.map(|v| v as f64),
        context_window: t.context_window.map(|v| v as f64),
        output_tokens: t.output_tokens.map(|v| v as f64),
        stream_ms: t.stream_ms.map(|v| v as f64),
        checkpoint_files: t.checkpoint_files.as_ref().map(|files| {
            files
                .iter()
                .map(|file| CheckpointFileView {
                    path: file.path.clone(),
                    additions: file.additions,
                    deletions: file.deletions,
                })
                .collect()
        }),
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
        kind: ItemKind::from(&i.body),
        action: i.body.action().map(ActionCode::from),
        status: i.status.into(),
        text: String::new(),
        target: String::new(),
        path: String::new(),
        new_path: None,
        locations: Vec::new(),
        lines: None,
        matches: None,
        files: None,
        preview: String::new(),
        tool: String::new(),
        images: Vec::new(),
        viewed_image: (i.status == s1_protocol::item::ItemStatus::Completed)
            .then_some(i.body.viewed_image_path())
            .flatten()
            .filter(|path| s1_protocol::attachment::workspace_image_mime(path).is_some())
            .map(str::to_owned),
        web_results: Vec::new(),
        web_search: false,
        added: 0,
        removed: 0,
        hunks: Vec::new(),
        command: String::new(),
        cwd: None,
        exit_code: None,
        duration_ms: None,
        output_head: String::new(),
        output_tail: String::new(),
        omitted_bytes: 0.0,
        entries: Vec::new(),
        agent_id: String::new(),
        task_status: None,
        child_thread_id: None,
        conclusion: None,
        delegated_by: None,
        wake: false,
        request_id: String::new(),
        questions: Vec::new(),
        answers: Vec::new(),
        attachments: Vec::new(),
        selection_context: Vec::new(),
        system_code: None,
        system_detail: None,
        reset_reason: None,
        created_at: i.created_at as f64,
        updated_at: i.updated_at as f64,
    };
    match &i.body {
        ItemBody::UserMsg {
            text,
            delegated_from,
            client_msg_id,
            attachments,
            context,
        } => {
            if let Some(context) = context {
                view.selection_context = context
                    .records
                    .iter()
                    .map(SelectionContextView::from)
                    .collect();
                for (record, offset) in context.reference_offsets(text) {
                    if let Some(view) = view
                        .selection_context
                        .iter_mut()
                        .find(|view| view.context_id == record.context_id())
                    {
                        view.offsets.push(offset);
                    }
                }
            }
            view.text = text.clone();
            view.attachments = attachments
                .iter()
                .map(|a| AttachmentView {
                    kind: a.kind.as_str().to_owned(),
                    name: a.name.clone(),
                    mime_type: a.mime_type.clone(),
                    size_bytes: a.size_bytes as f64,
                })
                .collect();
            view.delegated_by = delegated_from.as_ref().map(|d| d.agent_id.clone());
            view.wake = client_msg_id
                .as_ref()
                .is_some_and(|id| id.as_str().starts_with("s1-wake:"));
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
                    status: e.status.into(),
                })
                .collect();
        }
        ItemBody::ProposedPlan { text } => view.text = text.clone(),
        ItemBody::Question {
            request_id,
            questions,
            answers,
        } => {
            view.request_id = request_id.to_string();
            view.questions = questions
                .iter()
                .map(|q| QuestionView {
                    id: q.id.clone(),
                    header: q.header.clone(),
                    question: q.question.clone(),
                    options: q
                        .options
                        .iter()
                        .map(|o| QuestionOptionView {
                            label: o.label.clone(),
                            description: o.description.clone(),
                        })
                        .collect(),
                    multi_select: q.multi_select,
                })
                .collect();
            view.answers = answers
                .iter()
                .flatten()
                .map(|(question_id, values)| AnswerView {
                    question_id: question_id.clone(),
                    values: values.clone(),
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
            view.task_status = Some((*task_status).into());
            view.child_thread_id = child_thread_id.as_ref().map(ToString::to_string);
            view.conclusion = conclusion.clone();
        }
        ItemBody::Generic {
            tool,
            target,
            result,
            ..
        } => {
            if let Some(result) = result {
                view.web_results = s1_protocol::item::WebResult::from_array(&result["web_results"])
                    .into_iter()
                    .map(|result| WebResultView {
                        title: result.title,
                        url: result.url,
                        snippet: result.snippet,
                    })
                    .collect();
                if view.web_results.is_empty() {
                    view.preview = generic_preview(result);
                }
                view.images = result_images(result);
            }
            view.web_search = s1_protocol::item::is_web_search_tool(tool);
            if view.web_search && view.action == Some(ActionCode::Fetch) {
                view.action = Some(ActionCode::Search);
            }
            view.tool = tool.clone();
            view.target = target.clone().unwrap_or_else(|| tool.clone());
        }
        ItemBody::ContextReset { reason } => view.reset_reason = Some((*reason).into()),
        ItemBody::System { code, params } => {
            view.system_code = Some(
                match (
                    code,
                    params.get("error").and_then(serde_json::Value::as_str),
                ) {
                    (s1_protocol::item::SystemCode::AgentError, Some("agent_disabled")) => {
                        SystemCode::AgentDisabled
                    }
                    (s1_protocol::item::SystemCode::AgentError, Some("agent_not_found"))
                        if params.contains_key("detail") =>
                    {
                        SystemCode::AgentNotInstalled
                    }
                    (s1_protocol::item::SystemCode::AgentError, Some("agent_not_found")) => {
                        SystemCode::AgentNotFound
                    }
                    _ => (*code).into(),
                },
            );
            view.system_detail = params
                .get("detail")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|detail| !detail.is_empty())
                .map(str::to_owned);
        }
    }
    view
}

fn result_images(result: &serde_json::Value) -> Vec<ImageView> {
    s1_protocol::attachment::tool_output_images(result)
        .map(|(mime_type, _)| ImageView {
            mime_type: mime_type.to_ascii_lowercase(),
        })
        .collect()
}

fn pretty_json(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn readable_text(text: &str) -> String {
    let trimmed = text.trim();
    let structured = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    match structured
        .then(|| serde_json::from_str::<serde_json::Value>(trimmed).ok())
        .flatten()
    {
        Some(value) => readable_value(&value),
        None => text.to_owned(),
    }
}

fn readable_value(value: &serde_json::Value) -> String {
    let wrapped = value
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| {
            let (key, inner) = object.iter().next()?;
            matches!(
                key.as_str(),
                "text" | "output" | "message" | "result" | "content"
            )
            .then(|| inner.as_str())
            .flatten()
        });
    match wrapped {
        Some(text) => text.to_owned(),
        None => pretty_json(value),
    }
}

fn generic_preview(result: &serde_json::Value) -> String {
    if let Some(text) = result.as_str() {
        return readable_text(text);
    }
    if let Some(blocks) = result.get("content").unwrap_or(result).as_array() {
        let texts: Vec<&str> = blocks
            .iter()
            .filter_map(|block| block.get("text")?.as_str())
            .collect();
        let structured = result
            .get("structuredContent")
            .filter(|value| !value.is_null());
        let text_is_json = texts.iter().any(|text| {
            serde_json::from_str::<serde_json::Value>(text.trim()).is_ok_and(|v| !v.is_string())
        });
        if let Some(structured) = structured
            && (texts.is_empty() || text_is_json)
        {
            return readable_value(structured);
        }
        let text = texts
            .iter()
            .map(|text| readable_text(text))
            .collect::<Vec<_>>()
            .join("\n");
        return [Some(text), structured.map(readable_value)]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    match result.get("text").and_then(serde_json::Value::as_str) {
        Some(text) => readable_text(text),
        None if result.is_null() => String::new(),
        None => readable_value(result),
    }
}

#[cfg(test)]
mod trace_tests {
    use super::*;

    #[test]
    fn recorded_tools_expose_their_result_details() {
        for (recording, expected) in [
            (
                include_str!("../tests/fixtures/claude-fetch.json"),
                "Example Domain",
            ),
            (
                include_str!("../tests/fixtures/codex-exit-seven.json"),
                "expected failure",
            ),
        ] {
            let events: Vec<s1_protocol::ThreadEvent> = serde_json::from_str(recording).unwrap();
            let mut state = s1_client_core::ThreadState::default();
            let mut requested = false;
            for (index, event) in events.into_iter().enumerate() {
                state.apply(index as u64 + 1, event);
                if let Some(pending) = state.pending_permissions().first() {
                    let view = approval("local", pending);
                    assert!(view.offers_session);
                    assert!(view.scope_label.is_none());
                    requested = true;
                }
            }
            assert!(requested);
            assert!(state.pending_permissions().is_empty());
            assert!(state.turns()[0].ended_at.is_some());
            assert_eq!(state.item_ids().len(), 1);
            let last = item(state.items().next().unwrap());
            assert!(last.preview.contains(expected) || last.output_head.contains(expected));
        }
    }

    fn generic(result: serde_json::Value) -> ItemView {
        let item: Item = serde_json::from_value(serde_json::json!({
            "item_id": "itm_01M8RK9Z13DTFD912W65JE08KG",
            "turn_id": "trn_01M8RK9QGGYRRZPM245V44WFTP",
            "status": "completed",
            "kind": "generic",
            "action": "call",
            "tool": "lookup",
            "target": "docs",
            "result": result,
            "created_at": 0,
            "updated_at": 0
        }))
        .unwrap();
        super::item(&item)
    }

    #[test]
    fn image_and_web_tool_details_use_bounded_structured_views() {
        let mut blocks =
            vec![serde_json::json!({"type":"image","mimeType":"image/svg+xml","data":"AAAA"})];
        blocks.extend(std::iter::repeat_n(
            serde_json::json!({"type":"image","mimeType":"image/png","data":"AAAA"}),
            10,
        ));
        let images = generic(serde_json::json!({"content":blocks}));
        assert_eq!(images.images.len(), 8);
        assert!(
            images
                .images
                .iter()
                .all(|image| image.mime_type == "image/png")
        );

        let search = generic(serde_json::json!({"web_results":[
            {"title":"Parser", "url":"https://example.com", "snippet":"Convert a line"},
            {"title":44}
        ]}));
        assert_eq!(search.web_results.len(), 1);
        assert_eq!(search.web_results[0].title.as_deref(), Some("Parser"));
        assert!(search.preview.is_empty());

        let mut result: Item = serde_json::from_value(serde_json::json!({
            "item_id":"image","turn_id":"turn","status":"running","kind":"generic",
            "action":"read","tool":"view_image","target":"mockup.png","viewed_image_path":"mockup.png",
            "created_at":0,"updated_at":0
        })).unwrap();
        assert_eq!(item(&result).viewed_image, None);
        result.status = s1_protocol::item::ItemStatus::Completed;
        assert_eq!(item(&result).viewed_image.as_deref(), Some("mockup.png"));
        result.status = s1_protocol::item::ItemStatus::Failed;
        assert_eq!(item(&result).viewed_image, None);
    }

    #[test]
    fn generic_results_keep_their_tool_and_readable_payload() {
        let fetched = generic(serde_json::json!({"status": 200, "text": "Parser reference"}));
        assert_eq!(fetched.preview, "Parser reference");
        assert_eq!(fetched.tool, "lookup");
        assert_eq!(fetched.target, "docs");
        let combined = generic(serde_json::json!({
            "content": [{"type": "text", "text": "Two matches"}],
            "structuredContent": {"results": [{"path": "src/parser.rs"}]}
        }));
        assert!(
            combined.preview.contains("Two matches") && combined.preview.contains("src/parser.rs")
        );
        let structured = generic(serde_json::json!({
            "content": [{"type": "image", "mimeType": "image/png", "data": "AAAA"}],
            "structuredContent": {"results": [{"path": "src/parser.rs"}]}
        }));
        assert!(structured.preview.contains("src/parser.rs"));
        assert!(!structured.preview.contains("AAAA"));
        let image = generic(serde_json::json!({"content": [{"type": "image", "data": "AAAA"}]}));
        assert_eq!(image.preview, "");
        let object = generic(serde_json::json!({"rows": 3}));
        assert!(object.preview.contains("\"rows\": 3"));
        let mcp = generic(serde_json::json!({
            "content": [{"type": "text", "text": "{\"taskId\":\"t1\",\"status\":\"running\"}"}],
            "structuredContent": {"taskId": "t1", "status": "running"}
        }));
        assert_eq!(
            mcp.preview,
            "{\n  \"status\": \"running\",\n  \"taskId\": \"t1\"\n}"
        );
        let json_text = generic(serde_json::json!("{\"ok\":true,\"n\":2}"));
        assert!(json_text.preview.contains("\"ok\": true"));
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct DiffStatView {
    pub files: u32,
    pub additions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitSummaryView {
    pub repo: bool,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub base_ref: Option<String>,
    pub against_base: DiffStatView,
    pub uncommitted: DiffStatView,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitDiffOptions {
    pub scope: crate::codes::DiffScope,
    pub base: Option<String>,
    pub commit: Option<String>,
    pub turn_id: Option<String>,
    pub ignore_whitespace: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitDiffFileView {
    pub path: String,
    pub old_path: Option<String>,
    pub status: crate::codes::GitFileStatus,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    pub too_large: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitDiffView {
    pub base_ref: Option<String>,
    pub files: Vec<GitDiffFileView>,
    pub patch: String,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct RollbackView {
    pub prompt: Option<String>,
    pub reason: Option<crate::codes::RollbackReason>,
    pub backup: Option<String>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitRefView {
    pub name: String,
    pub remote: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitRefsView {
    pub default_base: Option<String>,
    pub branches: Vec<GitRefView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitCommitView {
    pub sha: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub time_ms: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitCommitsView {
    pub commits: Vec<GitCommitView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceEntryView {
    pub name: String,
    pub path: String,
    pub kind: crate::codes::EntryKind,
    pub ignored: bool,
    pub git: Option<crate::codes::GitFileStatus>,
    pub changed_inside: bool,
    pub size_bytes: Option<f64>,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextSliceView {
    pub kind: crate::codes::ContextKind,
    pub tokens: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextToolView {
    pub name: String,
    pub server: Option<String>,
    pub tokens: f64,
    pub loaded: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextFileView {
    pub path: String,
    pub tokens: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct UsageBucketView {
    pub agent_id: String,
    pub model_id: Option<String>,
    pub hour: f64,
    pub start: Option<f64>,
    pub turns: f64,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub stream_ms: f64,
    pub stream_tokens: f64,
    pub cost_usd: Option<f64>,
    pub priced_turns: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
    pub timed_turns: f64,
    pub cache_savings_usd: Option<f64>,
    pub unrated_cache_reads: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageDayView {
    pub day: f64,
    pub start: Option<f64>,
    pub tokens: f64,
    pub turns: f64,
    pub cost_usd: Option<f64>,
    pub priced_turns: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageSessionsView {
    pub agent_id: String,
    pub count: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct UsageSummaryView {
    pub buckets: Vec<UsageBucketView>,
    pub history: Vec<UsageDayView>,
    pub sessions: Vec<UsageSessionsView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ContextReportView {
    pub available: bool,
    pub used: f64,
    pub window: f64,
    pub model: Option<String>,
    pub slices: Vec<ContextSliceView>,
    pub mcp_tools: Vec<ContextToolView>,
    pub memory_files: Vec<ContextFileView>,
    pub updated_at: f64,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceEntriesView {
    pub root: String,
    pub dir: String,
    pub entries: Vec<WorkspaceEntryView>,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SearchHitView {
    pub path: String,
    pub kind: crate::codes::EntryKind,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceSearchView {
    pub entries: Vec<SearchHitView>,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SlashCommandView {
    pub name: String,
    pub description: Option<String>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProviderSkillView {
    pub name: String,
    pub description: Option<String>,
    pub scope: Option<crate::codes::SkillScope>,
    pub invoke: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceCatalogView {
    pub agent_id: String,
    pub cwd: String,
    pub commands: Vec<SlashCommandView>,
    pub skills: Vec<ProviderSkillView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EditorView {
    pub id: String,
    pub kind: crate::codes::EditorKind,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct EditorsView {
    pub editors: Vec<EditorView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitActionInfoView {
    pub can_commit: bool,
    pub can_push: bool,
    pub repo: bool,
    pub action: crate::codes::GitQuickAction,
    pub branch: Option<String>,
    pub is_default_branch: bool,
    pub can_generate: bool,
    pub merging: bool,
    pub unresolved_conflicts: bool,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitCommitOptions {
    pub message: String,
    pub file_paths: Vec<String>,
    pub expected_branch: Option<String>,
    pub confirm_default: bool,
    pub feature_branch: bool,
}

#[derive(Debug, Clone, Default, JsObject)]
pub struct GitActionView {
    pub remote_ref: Option<String>,
    pub upstream_branch: Option<String>,
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub reason: Option<String>,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub message: Option<String>,
    pub stdout: String,
    pub stderr: String,
}
