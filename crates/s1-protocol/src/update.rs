use serde::{Deserialize, Serialize};

use crate::model::{AgentInfo, Timestamp};

pub const VERSION: &str = match option_env!("S1_DAEMON_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

crate::string_enum! {
    pub enum ReleaseChannel {
        Stable => "stable",
        Nightly => "nightly",
    }
}

crate::string_enum! {
    pub enum VersionStatus {
        Unknown => "unknown",
        Current => "current",
        BehindLatest => "behind_latest",
    }
}

crate::string_enum! {
    pub enum InstallMethod {
        Native => "native",
        Npm => "npm",
        Pnpm => "pnpm",
        Bun => "bun",
        Yarn => "yarn",
        Volta => "volta",
        Homebrew => "homebrew",
        Mise => "mise",
        Nix => "nix",
        MacPorts => "macports",
        Unknown => "unknown",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionAdvisory {
    pub status: VersionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    pub install_method: InstallMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_command: Option<String>,
    pub can_update: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<Timestamp>,
}

crate::string_enum! {
    pub enum AgentUpdateStatus {
        Idle => "idle",
        Queued => "queued",
        Running => "running",
        Succeeded => "succeeded",
        Failed => "failed",
        Unchanged => "unchanged",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum AgentUpdateFailure {
    NotUpdatable,
    InstallationChanged,
    CommandFailed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    StillOutdated,
    Interrupted,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUpdateState {
    pub status: AgentUpdateStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<AgentUpdateFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUpdateParams {
    pub agent_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentUpdateResult {
    pub agents: Vec<AgentInfo>,
}

crate::string_enum! {
    pub enum DaemonInstallation {
        Service => "service",
        AppBundled => "app_bundled",
        Foreground => "foreground",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonReleaseQuery {
    pub channel: ReleaseChannel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonRelease {
    pub version: String,
    pub channel: ReleaseChannel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonUpdateParams {
    pub target_version: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stage_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<ReleaseChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonUpdateAccepted {
    pub target_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub staged_only: bool,
}

crate::string_enum! {
    pub enum DaemonUpdatePhase {
        Downloading => "downloading",
        Verifying => "verifying",
        Preflight => "preflight",
        Staged => "staged",
        Restarting => "restarting",
        Failed => "failed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum DaemonUpdateFailure {
    NotSupported { installation: DaemonInstallation },
    NotNewer,
    ReleaseNotFound,
    DownloadFailed,
    ChecksumMismatch,
    SignatureInvalid,
    PreflightFailed,
    DatabaseAhead,
    InsufficientDisk,
    AlreadyUpdating,
    LauncherRejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonUpdateState {
    pub target_version: String,
    pub phase: DaemonUpdatePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<DaemonUpdateFailure>,
}

pub const DESKTOP_PREPARE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20 * 60);
pub const DESKTOP_READY_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);
pub const DESKTOP_INSTALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2 * 60);

crate::string_enum! {
    pub enum DesktopUpdateCapability {
        Available => "available",
        Disabled => "disabled",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateRegistration {
    pub capability: DesktopUpdateCapability,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateTarget {
    pub target_version: String,
    pub channel: ReleaseChannel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateId {
    pub update_id: String,
}

crate::string_enum! {
    pub enum DesktopUpdateFailure {
        NotSupported => "not_supported",
        NotNewer => "not_newer",
        AlreadyUpdating => "already_updating",
        ReleaseNotFound => "release_not_found",
        WrongVersion => "wrong_version",
        NotApplied => "not_applied",
        CheckFailed => "check_failed",
        DownloadFailed => "download_failed",
        InstallFailed => "install_failed",
        SignatureInvalid => "signature_invalid",
        ChecksumMismatch => "checksum_mismatch",
        Interrupted => "interrupted",
        Timeout => "timeout",
        PreparationExpired => "preparation_expired",
    }
}

crate::string_enum! {
    pub enum DesktopUpdatePhase {
        Checking => "checking",
        Downloading => "downloading",
        Ready => "ready",
        Installing => "installing",
        Relaunching => "relaunching",
        Failed => "failed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateState {
    pub update_id: String,
    #[serde(flatten)]
    pub target: DesktopUpdateTarget,
    pub phase: DesktopUpdatePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<DesktopUpdateFailure>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<DesktopUpdateCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<DesktopUpdateState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum DesktopUpdateReportPhase {
    Downloading { progress_percent: Option<u8> },
    Ready,
    Relaunching,
    Failed { failure: DesktopUpdateFailure },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopUpdateReport {
    pub update_id: String,
    #[serde(flatten)]
    pub state: DesktopUpdateReportPhase,
}

crate::string_enum! {
    pub enum UpdateOutcomeStatus {
        Committed => "committed",
        RolledBack => "rolled_back",
        Failed => "failed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum RollbackReason {
    CandidateExited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    PreparedTimeout,
    InvalidPrepared,
    DatabaseBackupFailed,
    CandidateStartFailed,
    TargetRuntimeMissing,
    RollbackInterrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateOutcome {
    pub id: String,
    pub from_version: String,
    pub target_version: String,
    pub status: UpdateOutcomeStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RollbackReason>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_update: Option<DesktopUpdateCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation: Option<DaemonInstallation>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub self_update: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub staging: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_update: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_update_denied: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub daemon_update_denied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<ReleaseChannel>,
}

impl UpdateCapabilities {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolMismatchData {
    pub daemon_version: String,
    pub protocol_version: crate::ProtocolVersion,
    pub update: UpdateCapabilities,
}

impl ProtocolMismatchData {
    pub fn add_to_error(
        &self,
        mut error: crate::RpcError,
    ) -> Result<crate::RpcError, serde_json::Error> {
        let fields = serde_json::to_value(self)
            .and_then(serde_json::from_value::<serde_json::Map<String, serde_json::Value>>)?;
        error.params.extend(fields);
        Ok(error)
    }

    pub fn from_error(error: crate::RpcError) -> Result<Self, serde_json::Error> {
        serde_json::from_value(serde_json::Value::Object(error.params))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{
        DaemonInfoGet, DaemonReleaseGet, DaemonRestart, DaemonStop, DaemonUpdate, Hello,
        HelloResult,
    };
    use crate::remote::{Ticket, UpgradeQuery};
    use crate::{ErrorCode, Op, ProtocolVersion, RpcError};
    use serde_json::{Value, json};

    fn round_trip<T: Serialize + serde::de::DeserializeOwned>(value: Value) -> T {
        let decoded: T = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), value);
        decoded
    }

    #[test]
    fn maintenance_transport_and_recovery_rpc_shapes_are_frozen() {
        assert_eq!(Hello::NAME, "hello");
        round_trip::<<Hello as Op>::Params>(json!({
            "version":{"major":2,"minor":0},"client_name":"s1code","client_version":"2.1.0"
        }));
        assert_eq!(DaemonStop::NAME, "daemon.stop");
        round_trip::<<DaemonStop as Op>::Params>(json!({}));
        round_trip::<<DaemonStop as Op>::Output>(json!({}));
        assert_eq!(
            serde_json::to_value(ErrorCode::StopUnsupported).unwrap(),
            "stop_unsupported"
        );
        assert_eq!(DaemonRestart::NAME, "daemon.restart");
        round_trip::<<DaemonRestart as Op>::Params>(json!({}));
        round_trip::<<DaemonRestart as Op>::Output>(json!({}));
        round_trip::<Ticket>(json!({"ticket":"ticket", "expiresAt":"2026-01-01T00:00:00Z"}));
        for query in [
            json!({"wsTicket":"normal"}),
            json!({
                "wsTicket":"recovery", "protocolMajor":2, "environmentId":"host",
                "dpop":"proof", "maintenance":true
            }),
        ] {
            round_trip::<UpgradeQuery>(query);
        }
        assert_eq!(DaemonInfoGet::NAME, "daemon.info");
        round_trip::<<DaemonInfoGet as Op>::Params>(json!({}));
        round_trip::<<DaemonInfoGet as Op>::Output>(json!({
            "daemon_name":"host", "daemon_version":"1.2.0", "protocol":{"major":1,"minor":3},
            "pid":900, "started_at":70, "home":"/tmp/home", "socket":"/tmp/daemon.sock",
            "settings_path":"/tmp/settings.json", "database_path":"/tmp/s1.db",
            "log_path":"/tmp/daemon.log", "shell_path":"/bin/sh", "restart_unavailable":"restart_unsupported"
        }));
        assert_eq!(DaemonReleaseGet::NAME, "daemon.release");
        round_trip::<<DaemonReleaseGet as Op>::Params>(json!({"channel":"nightly"}));
        round_trip::<<DaemonReleaseGet as Op>::Output>(Value::Null);
        round_trip::<<DaemonReleaseGet as Op>::Output>(
            json!({"version":"2.0.0", "channel":"stable"}),
        );
        assert_eq!(DaemonUpdate::NAME, "daemon.update");
        round_trip::<<DaemonUpdate as Op>::Params>(json!({"target_version":"2.0.0"}));
        round_trip::<<DaemonUpdate as Op>::Params>(
            json!({"target_version":"2.0.0", "stage_only":true, "channel":"stable"}),
        );
        round_trip::<<DaemonUpdate as Op>::Output>(
            json!({"target_version":"2.0.0", "staged_only":true}),
        );
        round_trip::<<DaemonUpdate as Op>::Output>(
            json!({"target_version":"2.0.0", "update_id":"attempt"}),
        );
        let failure = round_trip::<RpcError>(
            json!({"code":"update_failed", "params":{"failure":{"code":"preflight_failed"}}}),
        );
        round_trip::<DaemonUpdateFailure>(failure.params["failure"].clone());
    }

    #[test]
    fn maintenance_hello_error_and_outcome_shapes_are_frozen() {
        let version = ProtocolVersion { major: 1, minor: 3 };
        let error: RpcError = round_trip(json!({
            "code":"protocol_mismatch",
            "params":{
                "local_major":1, "peer_major":2, "daemon_version":"1.2.0",
                "protocol_version":{"major":1,"minor":3},
                "update":{
                    "installation":"service", "self_update":true, "staging":true,
                    "channel":"stable", "agent_update":true, "agent_update_denied":true,
                    "daemon_update_denied":true
                }
            }
        }));
        let data = ProtocolMismatchData::from_error(error.clone()).unwrap();
        assert_eq!(data.protocol_version, version);
        assert_eq!(data.daemon_version, "1.2.0");
        assert!(data.update.daemon_update_denied);
        let rejected = version
            .negotiate(ProtocolVersion { major: 2, minor: 0 })
            .unwrap_err();
        assert_eq!(rejected.code, ErrorCode::ProtocolMismatch);
        assert_eq!(data.add_to_error(rejected).unwrap(), error);
        let update_outcome = json!({"id":"attempt", "from_version":"1.2.0", "target_version":"2.0.0", "status":"committed"});
        round_trip::<UpdateOutcome>(update_outcome.clone());
        let result: HelloResult = serde_json::from_value(json!({
            "version":{"major":2,"minor":0}, "daemon_name":"host", "daemon_version":"2.0.0", "update_outcome":update_outcome
        })).unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap()["update_outcome"],
            update_outcome
        );
        round_trip::<UpdateOutcome>(json!({
            "id":"attempt", "from_version":"1.2.0", "target_version":"2.0.0", "status":"rolled_back",
            "reason":{"code":"candidate_exited", "exit_code":1}
        }));
    }

    #[test]
    fn failures_serialize_as_typed_codes() {
        let failure = AgentUpdateFailure::CommandFailed { exit_code: Some(1) };
        assert_eq!(
            serde_json::to_value(&failure).unwrap(),
            serde_json::json!({"code": "command_failed", "exit_code": 1})
        );
        let reason = RollbackReason::PreparedTimeout;
        assert_eq!(
            serde_json::to_value(&reason).unwrap(),
            serde_json::json!({"code": "prepared_timeout"})
        );
    }

    #[test]
    fn desktop_update_status_round_trips_without_changing_the_legacy_event() {
        let update = json!({
            "type": "daemon_update_changed",
            "update": null,
            "desktop": {
                "capability": "available",
                "update": {
                    "update_id": "attempt",
                    "target_version": "2.0.0",
                    "channel": "stable",
                    "phase": "downloading",
                    "progress_percent": 42
                }
            }
        });
        round_trip::<crate::EnvEvent>(update);
        round_trip::<crate::EnvEvent>(json!({"type":"daemon_update_changed","update":null}));
        round_trip::<DesktopUpdateReport>(
            json!({"update_id":"attempt","phase":"failed","failure":"interrupted"}),
        );
    }

    #[test]
    fn capabilities_default_to_absent() {
        let caps: UpdateCapabilities = serde_json::from_str("{}").unwrap();
        assert_eq!(caps, UpdateCapabilities::default());
        assert_eq!(serde_json::to_string(&caps).unwrap(), "{}");
    }
}
