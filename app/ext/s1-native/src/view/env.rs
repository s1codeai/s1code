use nsh_core::prelude::*;
use s1_client_core::{Link, OfflineReason as Offline};
use s1_protocol::model::{AgentInfo, ModelInfo, ProjectSummary};
use s1_protocol::ops::DaemonInfo;
use s1_protocol::settings::{AgentSettings, Settings};
use s1_protocol::{LimitWindow, ServiceTier, UsageLimits};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    AgentKind, AgentStatus, Connection, EnvironmentKind, FailureCode, FollowUp, LimitWindowKind,
    OfflineReason, PermissionMode, ProjectKind, ProviderAuthStatus, ProviderState,
    ProviderStatusMessage, Transport,
};
use crate::worktree::WorktreeCleanupRulesView;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EnvironmentView {
    pub restore_error: Option<FailureCode>,
    pub diagnosis: Option<ConnectionDiagnosis>,
    pub rename_blocked: Option<RenameBlocked>,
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
    pub id: String,
    pub origin: String,
    pub network: RouteNetwork,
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
    Retry,
    CheckHost,
    CheckNetwork,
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
    pub steps: Vec<RecoveryStep>,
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
pub enum RouteNetwork {
    Vpn,
    Loopback,
    Public,
    Lan,
    Tailnet,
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
    IdentityMismatch,
    EndpointUnavailable,
    Storage,
    ClockSkew,
    RelayError,
    ApprovalPending,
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
}

fn recovery(failure: Option<s1_client_core::net::remote::Failure>) -> Vec<RecoveryStep> {
    use s1_client_core::net::remote::Failure;
    match failure {
        Some(Failure::Authentication | Failure::IdentityMismatch | Failure::InvalidLink) => {
            vec![RecoveryStep::PairAgain]
        }
        Some(Failure::Permission) => vec![RecoveryStep::CheckPermissions],
        Some(Failure::Unsupported) => vec![RecoveryStep::UpdateClient],
        Some(Failure::ClockSkew) => vec![RecoveryStep::CheckClock],
        Some(Failure::Storage) => vec![RecoveryStep::CheckStorage, RecoveryStep::Retry],
        Some(
            Failure::Dns
            | Failure::Tls
            | Failure::Timeout
            | Failure::EndpointUnavailable
            | Failure::OriginUnreachable
            | Failure::TunnelDown
            | Failure::TunnelNotEnabled
            | Failure::RelayError
            | Failure::Refused
            | Failure::ApprovalPending
            | Failure::TunnelPending
            | Failure::NotLinked
            | Failure::Unknown
            | Failure::InvalidResponse,
        ) => vec![
            RecoveryStep::CheckHost,
            RecoveryStep::CheckNetwork,
            RecoveryStep::Retry,
        ],
        None => vec![],
    }
}
pub fn remote_environment(id: &str, entry: &crate::live::remote::Entry) -> EnvironmentView {
    use s1_client_core::net::remote::{Failure, Phase};
    let status = &entry.status;
    let (phase, connection) = match status.phase {
        Phase::Available => (EnvironmentPhase::Available, Connection::Available),
        Phase::Offline => (EnvironmentPhase::Offline, Connection::Offline),
        Phase::Connecting => (EnvironmentPhase::Connecting, Connection::Connecting),
        Phase::Connected => (EnvironmentPhase::Connected, Connection::Online),
        Phase::Backoff => (EnvironmentPhase::Backoff, Connection::Reconnecting),
        Phase::Blocked => (EnvironmentPhase::Blocked, Connection::Blocked),
    };
    let failure = status.failure.map(failure_view);

    EnvironmentView {
        restore_error: None,
        diagnosis: Some(ConnectionDiagnosis {
            headline: phase,
            failed_hop: status.failed_hop.map(Into::into),
            cause: failure,
            retry_at: status.retry_at.map(|v| v as f64),
            steps: recovery(status.failure),
        }),
        env_id: id.into(),
        rename_blocked: rename_blocked(status.rename_access()),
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
                origin: r.origin.clone(),
                network: match r.network {
                    s1_client_core::net::remote::RouteNetwork::Loopback => RouteNetwork::Loopback,
                    s1_client_core::net::remote::RouteNetwork::Vpn => RouteNetwork::Vpn,
                    s1_client_core::net::remote::RouteNetwork::Public => RouteNetwork::Public,
                    s1_client_core::net::remote::RouteNetwork::Lan => RouteNetwork::Lan,
                    s1_client_core::net::remote::RouteNetwork::Tailnet => RouteNetwork::Tailnet,
                },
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
    pub usage_price_overrides: Vec<UsagePriceView>,
    pub default_agent_id: String,
    pub default_permission: PermissionMode,
    pub follow_up: FollowUp,
    pub default_follow_up: FollowUp,
    pub keep_awake: bool,
    pub health_check_minutes: u32,
    pub worktrees_directory: String,
    pub worktree_cleanup: WorktreeCleanupRulesView,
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
        rename_blocked: Some(RenameBlocked::NotConnected),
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
        restart_unavailable: d.restart_unavailable.map(FailureCode::from),
    }
}

fn failure_view(f: s1_client_core::net::remote::Failure) -> RemoteFailure {
    use s1_client_core::net::remote::Failure;
    match f {
        Failure::InvalidLink => RemoteFailure::InvalidLink,
        Failure::Permission => RemoteFailure::Permission,
        Failure::Authentication => RemoteFailure::Authentication,
        Failure::Unsupported => RemoteFailure::Unsupported,
        Failure::IdentityMismatch => RemoteFailure::IdentityMismatch,
        Failure::EndpointUnavailable => RemoteFailure::EndpointUnavailable,
        Failure::Storage => RemoteFailure::Storage,
        Failure::ClockSkew => RemoteFailure::ClockSkew,
        Failure::RelayError => RemoteFailure::RelayError,
        Failure::ApprovalPending => RemoteFailure::ApprovalPending,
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
