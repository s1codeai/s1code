use nsh_core::prelude::*;
use s1_client_core::{Link, OfflineReason as Offline};
use s1_protocol::model::{AgentInfo, ModelInfo, ProjectSummary, ProjectTrackedFolder};
use s1_protocol::ops::DaemonInfo;
use s1_protocol::project_clone::ProjectCloneSnapshot;
use s1_protocol::settings::{AgentSettings, DEFAULT_BRANCH_NAME_PREFIX, DiffSettings, Settings};
use s1_protocol::{LimitWindow, ServiceTier, UsageLimits};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    AgentKind, AgentStatus, BranchNamingMode, Connection, DefaultPullRequestMergeMethod,
    DiffColorScheme, DiffLayout, EnvironmentKind, FailureCode, FollowUp, LimitWindowKind,
    OfflineReason, PermissionMode, ProjectClonePhase, ProjectCloneStage, ProjectKind,
    ProviderAuthStatus, ProviderState, ProviderStatusMessage, RouteNetwork,
    SourceControlWritingStyleMode, Transport, WorktreeSubmodules,
};
use crate::worktree::WorktreeCleanupRulesView;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ConnectionPermissionsView {
    pub level: Option<crate::codes::AccessLevel>,
    pub settings_write: bool,
    pub providers_manage: bool,
    pub maintain: bool,
    pub operate: bool,
    pub browser: bool,
    pub preview_forward: bool,
    pub host_browser: bool,
    pub access_read: bool,
    pub access_write: bool,
    pub relay_read: bool,
    pub terminal_operate: bool,
    pub files_read: bool,
    pub diagnostics: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EnvironmentView {
    pub permissions: Option<ConnectionPermissionsView>,
    pub restore_error: Option<FailureCode>,
    pub diagnosis: Option<ConnectionDiagnosis>,
    pub rename_blocked: Option<RenameBlocked>,
    pub machine_id: Option<String>,
    pub thread_handoff: bool,
    pub manage_links: bool,
    pub source_control_write: bool,
    pub watch_pull_requests: bool,
    pub pinned: bool,
    pub advertised_label: String,
    pub enabled: bool,
    pub server_version: Option<String>,
    pub ssh_alias: Option<String>,
    pub ssh_targets: Vec<SshTargetView>,
    pub env_id: String,
    pub label: String,
    pub routes: Vec<RouteView>,
    pub active_route: Option<String>,
    pub attempt: u32,
    pub retry_at: Option<f64>,
    pub phase: EnvironmentPhase,
    pub failure: Option<RemoteFailure>,
    pub kind: EnvironmentKind,
    pub connection: Connection,
    pub transport: Transport,
    pub error: Option<OfflineReason>,
    pub rejection: Option<FailureCode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum RenameBlocked {
    NotConnected,
    HostTooOld,
    NoSettingsWrite,
}

pub fn rename_blocked(access: s1_client_core::net::remote::RenameAccess) -> Option<RenameBlocked> {
    use s1_client_core::net::remote::RenameAccess;
    match access {
        RenameAccess::Allowed => None,
        RenameAccess::NotConnected => Some(RenameBlocked::NotConnected),
        RenameAccess::HostTooOld => Some(RenameBlocked::HostTooOld),
        RenameAccess::NoSettingsWrite => Some(RenameBlocked::NoSettingsWrite),
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RouteView {
    pub connect: bool,
    pub sign_in_refused: bool,
    pub last_outcome: Option<RouteOutcomeView>,
    pub learned: bool,
    pub in_use: bool,
    pub switching: bool,
    pub stopped: bool,
    pub id: String,
    pub origin: String,
    pub network: RouteNetwork,
    pub carrier: Option<RouteNetwork>,
}
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RouteOutcomeView {
    pub hop: ConnectionHop,
    pub cause: Option<RemoteFailure>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum ConnectionHop {
    Discovery,
    Ticket,
    Socket,
    Hello,
    Snapshot,
    Live,
    Storage,
}
impl From<s1_client_core::net::remote::Hop> for ConnectionHop {
    fn from(value: s1_client_core::net::remote::Hop) -> Self {
        use s1_client_core::net::remote::Hop;
        match value {
            Hop::Discovery => Self::Discovery,
            Hop::Ticket => Self::Ticket,
            Hop::Socket => Self::Socket,
            Hop::Hello => Self::Hello,
            Hop::Snapshot => Self::Snapshot,
            Hop::Live => Self::Live,
            Hop::Storage => Self::Storage,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum RecoveryStep {
    CheckHost,
    PairAgain,
    CheckPermissions,
    UpdateClient,
    CheckClock,
    CheckStorage,
}
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ConnectionDiagnosis {
    pub headline: EnvironmentPhase,
    pub failed_hop: Option<ConnectionHop>,
    pub cause: Option<RemoteFailure>,
    pub retry_at: Option<f64>,
    pub step: Option<RecoveryStep>,
}
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SshTargetView {
    pub kind: SshKind,
    pub host: String,
    pub username: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum SshKind {
    Mdns,
    Tailscale,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum EnvironmentPhase {
    Available,
    Offline,
    Connecting,
    Backoff,
    Connected,
    Blocked,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum RemoteFailure {
    Permission,
    InvalidLink,
    Authentication,
    Unsupported,
    DaemonUpdateRequired,
    ClientUpdateRequired,
    IdentityMismatch,
    EndpointUnavailable,
    Storage,
    ClockSkew,
    RelayError,
    ApprovalPending,
    RequestDenied,
    DeviceRemoved,
    SharingOff,
    TunnelDown,
    OriginUnreachable,
    Dns,
    Tls,
    Refused,
    Timeout,
    InvalidResponse,
    Unknown,
    NotLinked,
    TunnelPending,
    TunnelNotEnabled,
    TunnelLimit,
    SshTarget,
    SshMissing,
    SshAuthentication,
    SshHostUnknown,
    SshHostChanged,
    SshPlatform,
    SshDownload,
    SshSetup,
}

fn recovery(failure: Option<s1_client_core::net::remote::Failure>) -> Option<RecoveryStep> {
    use s1_client_core::net::remote::Failure;
    match failure {
        Some(Failure::Authentication | Failure::IdentityMismatch | Failure::InvalidLink) => {
            Some(RecoveryStep::PairAgain)
        }
        Some(Failure::Permission | Failure::TunnelLimit) => Some(RecoveryStep::CheckPermissions),
        Some(Failure::Unsupported) => Some(RecoveryStep::UpdateClient),
        Some(Failure::ClockSkew) => Some(RecoveryStep::CheckClock),
        Some(Failure::Storage) => Some(RecoveryStep::CheckStorage),
        Some(
            Failure::Dns
            | Failure::Tls
            | Failure::Timeout
            | Failure::EndpointUnavailable
            | Failure::OriginUnreachable
            | Failure::TunnelDown
            | Failure::Refused
            | Failure::Unknown
            | Failure::InvalidResponse,
        ) => Some(RecoveryStep::CheckHost),
        None
        | Some(
            Failure::DaemonUpdateRequired
            | Failure::ClientUpdateRequired
            | Failure::ApprovalPending
            | Failure::RequestDenied
            | Failure::DeviceRemoved
            | Failure::SharingOff
            | Failure::TunnelPending
            | Failure::TunnelNotEnabled
            | Failure::NotLinked
            | Failure::RelayError
            | Failure::SshTarget
            | Failure::SshMissing
            | Failure::SshAuthentication
            | Failure::SshHostUnknown
            | Failure::SshHostChanged
            | Failure::SshPlatform
            | Failure::SshDownload
            | Failure::SshSetup,
        ) => None,
    }
}
fn connection_permissions(
    status: &s1_client_core::net::remote::Status,
) -> Option<ConnectionPermissionsView> {
    status
        .hello
        .as_ref()
        .filter(|_| status.phase == s1_client_core::net::remote::Phase::Connected)
        .map(|hello| {
            let session = hello.session_access;
            ConnectionPermissionsView {
                level: session.map(|value| value.level.into()),
                settings_write: hello.settings_write,
                providers_manage: !hello.update.agent_update_denied,
                maintain: !hello.update.daemon_update_denied,
                operate: hello.forge_access.is_some_and(|value| value.manage_links),
                browser: hello.capabilities.agent_browser,
                preview_forward: hello.capabilities.preview_forward,
                host_browser: status.host_browser,
                access_read: session.is_none_or(|value| value.access_read),
                access_write: session.is_some_and(|value| value.access_write),
                relay_read: session.is_none_or(|value| value.relay_read),
                terminal_operate: session.is_none_or(|value| value.terminal_operate),
                files_read: session.is_none_or(|value| value.files_read),
                diagnostics: session.is_none_or(|value| value.diagnostics),
            }
        })
}

pub fn remote_environment(id: &str, entry: &crate::live::remote::Entry) -> EnvironmentView {
    use s1_client_core::net::remote::{Failure, Phase};
    let status = &entry.status;
    let access = status.hello.as_ref().and_then(|hello| hello.forge_access);
    let (phase, connection) = match status.phase {
        Phase::Available => (EnvironmentPhase::Available, Connection::Available),
        Phase::Offline => (EnvironmentPhase::Offline, Connection::Offline),
        Phase::Connecting => (EnvironmentPhase::Connecting, Connection::Connecting),
        Phase::Connected => (EnvironmentPhase::Connected, Connection::Online),
        Phase::Backoff if status.server_version.is_none() => {
            (EnvironmentPhase::Backoff, Connection::Connecting)
        }
        Phase::Backoff => (EnvironmentPhase::Backoff, Connection::Reconnecting),
        Phase::Blocked => (EnvironmentPhase::Blocked, Connection::Blocked),
    };
    let failure = status.failure.map(failure_view);

    EnvironmentView {
        permissions: connection_permissions(status),
        restore_error: None,
        diagnosis: Some(ConnectionDiagnosis {
            headline: phase,
            failed_hop: status.failed_hop.map(Into::into),
            cause: failure,
            retry_at: status.retry_at.map(|v| v as f64),
            step: recovery(status.failure),
        }),
        env_id: id.into(),
        rename_blocked: rename_blocked(status.rename_access()),
        machine_id: Some(id.to_owned()),
        thread_handoff: status
            .hello
            .as_ref()
            .is_some_and(|hello| hello.capabilities.thread_handoff),
        manage_links: access.is_none_or(|value| value.manage_links),
        source_control_write: access.is_none_or(|value| value.source_control),
        watch_pull_requests: access.is_some_and(|value| value.manage_links),
        pinned: entry.pinned,
        advertised_label: status.advertised_label.clone(),
        enabled: status.preferences.enabled,
        server_version: status.server_version.clone(),
        ssh_alias: status.preferences.ssh_alias.clone(),
        ssh_targets: status
            .ssh_targets
            .iter()
            .map(|t| SshTargetView {
                kind: match t.kind {
                    s1_protocol::remote::SshKind::Mdns => SshKind::Mdns,
                    s1_protocol::remote::SshKind::Tailscale => SshKind::Tailscale,
                },
                host: t.host.clone(),
                username: t.username.clone(),
            })
            .collect(),
        kind: EnvironmentKind::Remote,
        transport: if status
            .routes
            .iter()
            .any(|r| r.connect && status.active_route.as_ref() == Some(&r.id))
        {
            Transport::Connect
        } else {
            Transport::WebSocket
        },
        label: entry.label.clone(),
        phase,
        connection,
        error: None,
        rejection: None,
        failure,
        active_route: status.active_route.clone(),
        attempt: status.attempt,
        retry_at: status.retry_at.map(|n| n as f64),
        routes: status
            .routes
            .iter()
            .map(|r| RouteView {
                connect: r.connect,
                id: r.id.clone(),
                sign_in_refused: status
                    .outcomes
                    .get(&r.id)
                    .is_some_and(|v| v.failure == Some(Failure::Authentication)),
                last_outcome: status.outcomes.get(&r.id).map(|o| RouteOutcomeView {
                    hop: o.hop.into(),
                    cause: o.failure.map(failure_view),
                }),
                learned: r.learned,
                in_use: status.active_route.as_ref() == Some(&r.id),
                switching: status.switching.as_ref() == Some(&r.id),
                stopped: status.preferences.stops(&status.routes, r),
                carrier: r.carrier(&status.routes).map(Into::into),
                origin: r.origin.clone(),
                network: r.network.into(),
            })
            .collect(),
    }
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
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ModelView {
    pub model_id: String,
    pub name: String,
    pub description: Option<String>,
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
    pub file_attachments: bool,
    pub rollback: bool,
    pub compact: bool,
    pub auto_compact: bool,
    pub stop_subagent: bool,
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
pub struct LimitBudgetView {
    pub id: String,
    pub shared: bool,
    pub most_used: bool,
}

view_from!(s1_protocol::model::LimitBudget => LimitBudgetView { id, shared, most_used });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LimitWindowView {
    pub kind: LimitWindowKind,
    pub duration_minutes: Option<u32>,
    pub budget: Option<LimitBudgetView>,
    pub scope: Option<String>,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
}

view_from!(LimitWindow => LimitWindowView { kind, duration_minutes, budget, scope, used_percent, resets_at });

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
    pub continue_after_restart: bool,
    pub project_chat_defaults: Vec<ProjectChatDefaultsView>,
    pub keep_awake: bool,
    pub health_check_minutes: u32,
    pub agent_update_checks: bool,
    pub sidebar_auto_done_on_merge: bool,
    pub sidebar_auto_done_after_days: Option<u32>,
    pub archive_after_days: Option<u32>,
    pub delete_after_days: Option<u32>,
    pub automatic_git_fetch_seconds: f64,
    pub browser: crate::browser::BrowserSettingsView,
    pub browser_defaults: crate::browser::BrowserSettingsView,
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
    pub work_models: Vec<crate::workstream::WorkModelView>,
    pub review_guides_enabled: bool,
    pub text_generation_model_selection: Option<ModelSelectionView>,
    pub add_project_base_directory: String,
    pub ghq_clone_layout: bool,
    pub agents: Vec<AgentSettingsView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectChatDefaultsView {
    pub project_id: String,
    pub permission_mode: Option<PermissionMode>,
    pub follow_up: Option<FollowUp>,
    pub continue_after_restart: Option<bool>,
    pub default_to_worktree: Option<bool>,
    pub start_from_origin: Option<bool>,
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
    pub stop_unavailable: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectView {
    pub env_id: String,
    pub project_id: String,
    pub name: String,
    pub workspace_root: String,
    pub kind: ProjectKind,
    pub repository_identity: Option<RepositoryIdentityView>,
    pub default_agent_id: Option<String>,
    pub worktree_sparse_patterns_path: Option<String>,
    pub tracked_folders: Vec<TrackedFolderView>,
    pub clone_status: Option<ProjectCloneView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TrackedFolderView {
    pub path: String,
    pub name: String,
}

impl TrackedFolderView {
    pub(crate) fn of(folders: &[ProjectTrackedFolder]) -> Vec<Self> {
        folders
            .iter()
            .map(|folder| Self {
                path: folder.path.clone(),
                name: folder.name.clone(),
            })
            .collect()
    }

    pub(crate) fn into_folders(folders: Vec<Self>) -> Vec<ProjectTrackedFolder> {
        folders
            .into_iter()
            .map(|folder| ProjectTrackedFolder {
                path: folder.path,
                name: folder.name,
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RepositoryIdentityView {
    pub canonical_key: String,
    pub origin_key: Option<String>,
    pub root_path: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectGroupView {
    pub key: String,
    pub name: String,
    pub representative: ProjectView,
    pub members: Vec<ProjectView>,
    pub targets: Vec<ProjectView>,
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

pub(crate) fn offline(reason: Offline) -> (OfflineReason, Option<FailureCode>) {
    match reason {
        Offline::DaemonUnreachable => (OfflineReason::DaemonUnreachable, None),
        Offline::DaemonBusy => (OfflineReason::DaemonBusy, None),
        Offline::DaemonMissing => (OfflineReason::DaemonMissing, None),
        Offline::DaemonStartFailed => (OfflineReason::DaemonStartFailed, None),
        Offline::DaemonStartTimeout => (OfflineReason::DaemonStartTimeout, None),
        Offline::Disconnected => (OfflineReason::Disconnected, None),
        Offline::DaemonUpdateRequired => (
            OfflineReason::Rejected,
            Some(FailureCode::DaemonUpdateRequired),
        ),
        Offline::ClientUpdateRequired => (
            OfflineReason::Rejected,
            Some(FailureCode::ClientUpdateRequired),
        ),
        Offline::Rejected(code) => (OfflineReason::Rejected, Some(code.into())),
    }
}

pub fn environment(env_id: &str, link: &Link) -> EnvironmentView {
    let (connection, error, rejection) = match link {
        Link::Connecting => (Connection::Connecting, None, None),
        Link::Online => (Connection::Online, None, None),
        Link::Offline(Offline::Disconnected) => (
            Connection::Reconnecting,
            Some(OfflineReason::Disconnected),
            None,
        ),
        Link::Offline(reason) => {
            let (error, rejection) = offline(*reason);
            (Connection::Offline, Some(error), rejection)
        }
    };
    EnvironmentView {
        permissions: None,
        env_id: env_id.to_owned(),
        rename_blocked: Some(RenameBlocked::NotConnected),
        machine_id: None,
        thread_handoff: false,
        manage_links: true,
        source_control_write: true,
        watch_pull_requests: false,
        pinned: false,
        advertised_label: env_id.into(),
        enabled: true,
        server_version: None,
        ssh_alias: None,
        ssh_targets: vec![],
        restore_error: None,
        diagnosis: None,
        kind: EnvironmentKind::Local,
        label: env_id.into(),
        routes: vec![],
        active_route: None,
        attempt: 0,
        retry_at: None,
        failure: None,
        phase: match link {
            Link::Connecting => EnvironmentPhase::Connecting,
            Link::Online => EnvironmentPhase::Connected,
            Link::Offline(_) => EnvironmentPhase::Offline,
        },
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
        repository_identity: p.repository_identity.as_ref().map(|identity| {
            RepositoryIdentityView {
                canonical_key: identity.canonical_key.clone(),
                origin_key: identity.origin_key.clone(),
                root_path: identity.root_path.clone(),
            }
        }),
        default_agent_id: p.default_agent_id.clone(),
        worktree_sparse_patterns_path: p.worktree_sparse_patterns_path.clone(),
        tracked_folders: TrackedFolderView::of(&p.tracked_folders),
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
        description: m.description.clone(),
        efforts: m.efforts.clone(),
        effort_names: m
            .efforts
            .iter()
            .filter(|id| {
                m.effort_names.contains_key(*id) || m.effort_descriptions.contains_key(*id)
            })
            .map(|id| EffortView {
                id: id.clone(),
                name: m.effort_names.get(id).cloned().unwrap_or_default(),
                description: m.effort_descriptions.get(id).cloned(),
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
            file_attachments: a
                .capabilities
                .attachments
                .contains(&s1_protocol::attachment::AttachmentKind::File),
            rollback: a.capabilities.rollback,
            compact: a.capabilities.compact,
            auto_compact: a.capabilities.auto_compact,
            stop_subagent: a.capabilities.stop_subagent,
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

fn project_auto_pull_overrides(s: &Settings) -> Vec<ProjectAutoPullOverrideView> {
    s.git
        .project_settings_overrides
        .iter()
        .filter_map(|(project_id, patch)| {
            Some(ProjectAutoPullOverrideView {
                project_id: project_id.to_string(),
                enabled: patch.default_auto_pull?,
            })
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
        continue_after_restart: s.continue_after_restart(),
        work_models: crate::workstream::work_models(&s.work_models),
        default_follow_up: s1_protocol::settings::FollowUp::default().into(),
        project_chat_defaults: s
            .project_chat_defaults
            .iter()
            .map(|(project_id, defaults)| ProjectChatDefaultsView {
                project_id: project_id.to_string(),
                permission_mode: defaults.permission_mode.map(Into::into),
                follow_up: defaults.follow_up.map(Into::into),
                continue_after_restart: defaults.continue_after_restart,
                default_to_worktree: defaults
                    .worktree_launch
                    .mode
                    .map(|mode| mode == s1_protocol::settings::ThreadEnvMode::Worktree),
                start_from_origin: defaults.worktree_launch.start_from_origin,
            })
            .collect(),
        keep_awake: s.maintenance.keep_awake,
        health_check_minutes: s.maintenance.health_check_minutes(),
        agent_update_checks: s.maintenance.agent_update_checks(),
        sidebar_auto_done_on_merge: s.sidebar_auto_done_on_merge,
        sidebar_auto_done_after_days: s.sidebar_auto_done_after_days.map(|days| days.get()),
        archive_after_days: s.chat_retention.archive_after_days,
        delete_after_days: s.chat_retention.delete_after_days,
        automatic_git_fetch_seconds: s.git.automatic_git_fetch_interval.0 as f64 / 1_000.0,
        diff: s.diff.into(),
        browser: s.browser.clone().into(),
        browser_defaults: s1_protocol::browser::BrowserSettings::default().into(),
        diff_defaults: DiffSettings::default().into(),
        default_auto_pull: s.git.default_auto_pull,
        default_merge_method: s.git.default_merge_method.into(),
        remove_agent_credits_on_merge: s.git.remove_agent_credits_on_merge,
        project_repository_defaults: project_repository_defaults(s),
        project_auto_pull_overrides: project_auto_pull_overrides(s),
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
        review_guides_enabled: s.review_guides_enabled,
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
        stop_unavailable: d.stop_unavailable.map(FailureCode::from),
    }
}

fn failure_view(f: s1_client_core::net::remote::Failure) -> RemoteFailure {
    use s1_client_core::net::remote::Failure;
    match f {
        Failure::InvalidLink => RemoteFailure::InvalidLink,
        Failure::Permission => RemoteFailure::Permission,
        Failure::Authentication => RemoteFailure::Authentication,
        Failure::Unsupported => RemoteFailure::Unsupported,
        Failure::DaemonUpdateRequired => RemoteFailure::DaemonUpdateRequired,
        Failure::ClientUpdateRequired => RemoteFailure::ClientUpdateRequired,
        Failure::IdentityMismatch => RemoteFailure::IdentityMismatch,
        Failure::EndpointUnavailable => RemoteFailure::EndpointUnavailable,
        Failure::Storage => RemoteFailure::Storage,
        Failure::ClockSkew => RemoteFailure::ClockSkew,
        Failure::RelayError => RemoteFailure::RelayError,
        Failure::ApprovalPending => RemoteFailure::ApprovalPending,
        Failure::RequestDenied => RemoteFailure::RequestDenied,
        Failure::DeviceRemoved => RemoteFailure::DeviceRemoved,
        Failure::SharingOff => RemoteFailure::SharingOff,
        Failure::TunnelDown => RemoteFailure::TunnelDown,
        Failure::OriginUnreachable => RemoteFailure::OriginUnreachable,
        Failure::Dns => RemoteFailure::Dns,
        Failure::Tls => RemoteFailure::Tls,
        Failure::Refused => RemoteFailure::Refused,
        Failure::Timeout => RemoteFailure::Timeout,
        Failure::InvalidResponse => RemoteFailure::InvalidResponse,
        Failure::Unknown => RemoteFailure::Unknown,
        Failure::NotLinked => RemoteFailure::NotLinked,
        Failure::TunnelPending => RemoteFailure::TunnelPending,
        Failure::TunnelNotEnabled => RemoteFailure::TunnelNotEnabled,
        Failure::TunnelLimit => RemoteFailure::TunnelLimit,
        Failure::SshTarget => RemoteFailure::SshTarget,
        Failure::SshMissing => RemoteFailure::SshMissing,
        Failure::SshAuthentication => RemoteFailure::SshAuthentication,
        Failure::SshHostUnknown => RemoteFailure::SshHostUnknown,
        Failure::SshHostChanged => RemoteFailure::SshHostChanged,
        Failure::SshPlatform => RemoteFailure::SshPlatform,
        Failure::SshDownload => RemoteFailure::SshDownload,
        Failure::SshSetup => RemoteFailure::SshSetup,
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
