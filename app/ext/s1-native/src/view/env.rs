use nsh_core::prelude::*;
use s1_client_core::{Link, OfflineReason as Offline};
use s1_protocol::model::{AgentInfo, ModelInfo, ProjectSummary};
use s1_protocol::ops::DaemonInfo;
use s1_protocol::project_clone::ProjectCloneSnapshot;
use s1_protocol::settings::{AgentSettings, DEFAULT_BRANCH_NAME_PREFIX, DiffSettings, Settings};
use s1_protocol::{LimitWindow, ServiceTier, UsageLimits};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    AgentKind, AgentStatus, BranchNamingMode, Connection, DefaultPullRequestMergeMethod,
    DiffColorScheme, DiffLayout, EnvironmentKind, FailureCode, FollowUp, LimitWindowKind,
    OfflineReason, PermissionMode, ProjectClonePhase, ProjectCloneStage, ProjectKind,
    ProviderAuthStatus, ProviderState, ProviderStatusMessage, SourceControlWritingStyleMode,
    Transport, WorktreeSubmodules,
};
use crate::worktree::WorktreeCleanupRulesView;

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

view_from!(ServiceTier => TierView { id, name });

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

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AgentView {
    pub capabilities: CapabilityView,
    pub agent_id: String,
    pub name: String,
    pub available: bool,
    pub text_model: Option<String>,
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
    pub state: ProviderState,
    pub installed: bool,
    pub executable: Option<String>,
    pub config_dir: Option<String>,
    pub auth_status: ProviderAuthStatus,
    pub auth_type: String,
    pub auth_label: String,
    pub email: String,
    pub message: Option<ProviderStatusMessage>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LimitWindowView {
    pub kind: LimitWindowKind,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
}

view_from!(LimitWindow => LimitWindowView { kind, used_percent, resets_at });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LimitsView {
    pub plan: Option<String>,
    pub windows: Vec<LimitWindowView>,
    pub updated_at: f64,
}

view_from!(UsageLimits => LimitsView { plan, windows, updated_at });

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
    pub github_app_configured: bool,
    pub usage_price_overrides: Vec<UsagePriceView>,
    pub default_agent_id: String,
    pub default_permission: PermissionMode,
    pub follow_up: FollowUp,
    pub default_follow_up: FollowUp,
    pub keep_awake: bool,
    pub health_check_minutes: u32,
    pub automatic_git_fetch_seconds: f64,
    pub diff: DiffSettingsView,
    pub diff_defaults: DiffSettingsView,
    pub default_auto_pull: bool,
    pub default_merge_method: DefaultPullRequestMergeMethod,
    pub remove_agent_credits_on_merge: bool,
    pub project_repository_defaults: Vec<ProjectRepositoryDefaultsView>,
    pub project_auto_pull_overrides: Vec<ProjectAutoPullOverrideView>,
    pub branch_naming_mode: BranchNamingMode,
    pub branch_name_prefix: String,
    pub branch_name_instructions: String,
    pub default_branch_name_prefix: String,
    pub project_branch_naming_overrides: Vec<ProjectBranchNamingOverrideView>,
    pub worktrees_directory: String,
    pub worktree_cleanup: WorktreeCleanupRulesView,
    pub default_to_worktree: bool,
    pub new_worktrees_start_from_origin: bool,
    pub worktree_submodules: WorktreeSubmodules,
    pub source_control_writing_mode: SourceControlWritingStyleMode,
    pub source_control_custom_instructions: String,
    pub follow_change_request_templates: bool,
    pub source_control_writer_model_selection: Option<ModelSelectionView>,
    pub text_generation_model_selection: Option<ModelSelectionView>,
    pub add_project_base_directory: String,
    pub ghq_clone_layout: bool,
    pub agents: Vec<AgentSettingsView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DiffSettingsView {
    pub layout: DiffLayout,
    pub color_scheme: DiffColorScheme,
    pub ignore_whitespace: bool,
    pub files_collapsed: bool,
    pub wrap_lines: bool,
    pub pull_request_links_open_in_app: bool,
    pub proactive_panels: bool,
}

view_from!(DiffSettings => DiffSettingsView {
    layout,
    color_scheme,
    ignore_whitespace,
    files_collapsed,
    wrap_lines,
    pull_request_links_open_in_app,
    proactive_panels,
});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectRepositoryDefaultsView {
    pub project_id: String,
    pub default_merge_method: Option<DefaultPullRequestMergeMethod>,
    pub remove_agent_credits_on_merge: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectAutoPullOverrideView {
    pub project_id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectBranchNamingOverrideView {
    pub project_id: String,
    pub mode: Option<BranchNamingMode>,
    pub prefix: Option<String>,
    pub instructions: Option<String>,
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
    pub restart_unavailable: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectView {
    pub env_id: String,
    pub project_id: String,
    pub name: String,
    pub workspace_root: String,
    pub kind: ProjectKind,
    pub default_agent_id: Option<String>,
    pub worktree_sparse_patterns_path: Option<String>,
    pub clone_status: Option<ProjectCloneView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectCloneView {
    pub phase: ProjectClonePhase,
    pub stage: ProjectCloneStage,
    pub percent: Option<u32>,
    pub detail: Option<String>,
    pub stalled: bool,
    pub error_detail: Option<String>,
}

fn offline(reason: Offline) -> (OfflineReason, Option<FailureCode>) {
    match reason {
        Offline::DaemonUnreachable => (OfflineReason::DaemonUnreachable, None),
        Offline::DaemonMissing => (OfflineReason::DaemonMissing, None),
        Offline::DaemonStartFailed => (OfflineReason::DaemonStartFailed, None),
        Offline::DaemonStartTimeout => (OfflineReason::DaemonStartTimeout, None),
        Offline::Disconnected => (OfflineReason::Disconnected, None),
        Offline::Rejected(code) => (OfflineReason::Rejected, Some(code.into())),
    }
}

pub fn environment(env_id: &str, link: &Link) -> EnvironmentView {
    let (connection, error, rejection) = match link {
        Link::Connecting => (Connection::Connecting, None, None),
        Link::Online => (Connection::Online, None, None),
        Link::Offline(reason) => {
            let (error, rejection) = offline(*reason);
            (Connection::Offline, Some(error), rejection)
        }
    };
    EnvironmentView {
        env_id: env_id.to_owned(),
        kind: EnvironmentKind::Local,
        connection,
        transport: Transport::Local,
        error,
        rejection,
    }
}

pub fn project(
    env_id: &str,
    p: &ProjectSummary,
    clone_status: Option<&ProjectCloneSnapshot>,
) -> ProjectView {
    ProjectView {
        env_id: env_id.to_owned(),
        project_id: p.project_id.to_string(),
        name: p.name.clone(),
        workspace_root: p.workspace_root.clone(),
        kind: p.kind.into(),
        default_agent_id: p.default_agent_id.clone(),
        worktree_sparse_patterns_path: p.worktree_sparse_patterns_path.clone(),
        clone_status: clone_status.map(|status| ProjectCloneView {
            phase: status.phase.into(),
            stage: status.stage.into(),
            percent: status.percent.map(u32::from),
            detail: status.detail.clone(),
            stalled: status.stalled.unwrap_or(false),
            error_detail: status
                .error
                .as_ref()
                .and_then(|error| error.params.get("detail"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        }),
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
        service_tiers: m.service_tiers.clone().bridge(),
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
            permission_modes: a.capabilities.permission_modes.clone().bridge(),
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
        text_model: a.text_model.clone(),
        status: a.status.into(),
        probe_pending: a.probe_pending,
        version: a.version.clone(),
        enabled: a.enabled,
        kind: a.kind.into(),
        command: a.command.clone().unwrap_or_default(),
        efforts: a.efforts.clone(),
        models: a.models.iter().map(model).collect(),
        checked_at: a.checked_at.bridge(),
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
        limits: a.limits.clone().bridge(),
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

fn usage_price_overrides(s: &Settings) -> Vec<UsagePriceView> {
    s.usage_price_overrides
        .iter()
        .map(|(model, price)| UsagePriceView {
            model: model.clone(),
            input: price.input as f64 / 1e9,
            output: price.output as f64 / 1e9,
            cache_read: price.cache_read.map(|v| v as f64 / 1e9),
            cache_write: price.cache_write.map(|v| v as f64 / 1e9),
        })
        .collect()
}

fn project_repository_defaults(s: &Settings) -> Vec<ProjectRepositoryDefaultsView> {
    s.git
        .project_settings_overrides
        .iter()
        .filter(|(_, patch)| {
            patch.default_merge_method.is_some() || patch.remove_agent_credits_on_merge.is_some()
        })
        .map(|(id, patch)| ProjectRepositoryDefaultsView {
            project_id: id.to_string(),
            default_merge_method: patch.default_merge_method.map(Into::into),
            remove_agent_credits_on_merge: patch.remove_agent_credits_on_merge,
        })
        .collect()
}

pub fn settings(s: &Settings) -> SettingsView {
    SettingsView {
        github_app_configured: s
            .github_app
            .client_id
            .as_ref()
            .is_some_and(|id| !id.trim().is_empty()),
        usage_price_overrides: usage_price_overrides(s),
        default_agent_id: text(&s.defaults.agent_id),
        default_permission: s.permission_mode().into(),
        follow_up: s.follow_up().into(),
        default_follow_up: s1_protocol::settings::FollowUp::default().into(),
        keep_awake: s.maintenance.keep_awake,
        health_check_minutes: s.maintenance.health_check_minutes(),
        automatic_git_fetch_seconds: s.git.automatic_git_fetch_interval.0 as f64 / 1_000.0,
        diff: s.diff.into(),
        diff_defaults: DiffSettings::default().into(),
        default_auto_pull: s.git.default_auto_pull,
        default_merge_method: s.git.default_merge_method.into(),
        remove_agent_credits_on_merge: s.git.remove_agent_credits_on_merge,
        project_repository_defaults: project_repository_defaults(s),
        project_auto_pull_overrides: s
            .git
            .project_settings_overrides
            .iter()
            .filter_map(|(project_id, patch)| {
                Some(ProjectAutoPullOverrideView {
                    project_id: project_id.to_string(),
                    enabled: patch.default_auto_pull?,
                })
            })
            .collect(),
        branch_naming_mode: s.git.branch_naming_mode.into(),
        branch_name_prefix: s.git.branch_name_prefix.clone(),
        branch_name_instructions: s.git.branch_name_instructions.clone(),
        default_branch_name_prefix: DEFAULT_BRANCH_NAME_PREFIX.to_owned(),
        project_branch_naming_overrides: s
            .git
            .project_settings_overrides
            .iter()
            .map(|(id, overrides)| ProjectBranchNamingOverrideView {
                project_id: id.to_string(),
                mode: overrides.branch_naming_mode.map(Into::into),
                prefix: overrides.branch_name_prefix.clone(),
                instructions: overrides.branch_name_instructions.clone(),
            })
            .collect(),
        worktrees_directory: s.worktrees_directory.clone(),
        worktree_cleanup: (&s.worktree_cleanup).into(),
        default_to_worktree: s.worktree_launch.mode
            == Some(s1_protocol::settings::ThreadEnvMode::Worktree),
        new_worktrees_start_from_origin: s.worktree_launch.start_from_origin.unwrap_or(true),
        worktree_submodules: s.worktree_submodules.into(),
        source_control_writing_mode: s.source_control_writing_style.mode.into(),
        source_control_custom_instructions: s
            .source_control_writing_style
            .custom_instructions
            .clone(),
        source_control_writer_model_selection: s
            .source_control_writer_model_selection
            .clone()
            .map(Into::into),
        follow_change_request_templates: s
            .source_control_writing_style
            .follow_change_request_templates,
        text_generation_model_selection: s.text_generation_model_selection.clone().map(Into::into),
        add_project_base_directory: s.add_project_base_directory.clone(),
        ghq_clone_layout: s.ghq_clone_layout,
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
        restart_unavailable: d.restart_unavailable.map(FailureCode::from),
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::ErrorCode;

    use super::*;

    #[test]
    fn links_map_to_connection_reason_and_rejection() {
        let online = environment("local", &Link::Online);
        assert_eq!(online.connection, Connection::Online);
        assert_eq!((online.error, online.rejection), (None, None));
        let connecting = environment("local", &Link::Connecting);
        assert_eq!(connecting.connection, Connection::Connecting);
        let missing = environment("local", &Link::Offline(Offline::DaemonMissing));
        assert_eq!(missing.connection, Connection::Offline);
        assert_eq!(missing.error, Some(OfflineReason::DaemonMissing));
        assert_eq!(missing.rejection, None);
        let rejected = Link::Offline(Offline::Rejected(ErrorCode::ProtocolMismatch));
        let rejected = environment("local", &rejected);
        assert_eq!(rejected.error, Some(OfflineReason::Rejected));
        assert_eq!(rejected.rejection, Some(FailureCode::ProtocolMismatch));
    }
}
