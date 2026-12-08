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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn capabilities_default_to_absent() {
        let caps: UpdateCapabilities = serde_json::from_str("{}").unwrap();
        assert_eq!(caps, UpdateCapabilities::default());
        assert_eq!(serde_json::to_string(&caps).unwrap(), "{}");
    }
}
