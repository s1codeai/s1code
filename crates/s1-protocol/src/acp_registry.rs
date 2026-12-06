use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcpRegistryDistribution {
    Binary,
    Npx,
    Uvx,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryTarget {
    pub agent_id: String,
    pub version: String,
    pub distribution: AcpRegistryDistribution,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryInstance {
    #[serde(flatten)]
    pub target: AcpRegistryTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_method_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<AcpRegistryLaunch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryLaunch {
    pub executable: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcpRegistryAvailability {
    Installed,
    NeedsInstall,
    RunnerUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryAgent {
    pub target: AcpRegistryTarget,
    pub name: String,
    pub description: String,
    pub authors: Vec<String>,
    pub about_url: Option<String>,
    pub availability: AcpRegistryAvailability,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryCatalog {
    pub agents: Vec<AcpRegistryAgent>,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpRegistryPrepareParams {
    pub target: AcpRegistryTarget,
    pub install: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcpRegistryFailure {
    RegistryUnavailable,
    CatalogChanged,
    ConfirmationRequired,
    RunnerUnavailable,
    DownloadFailed,
    ChecksumMismatch,
    ArchiveInvalid,
    InstallFailed,
}

pub type AcpRegistryResult<T> = Result<T, AcpRegistryFailure>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_instance_round_trips_with_optional_authentication() {
        let value = serde_json::json!({
            "agent_id": "fast-agent",
            "version": "0.10.66",
            "distribution": "uvx",
            "auth_method_id": "api-key"
        });
        let instance: AcpRegistryInstance = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(instance.target.distribution, AcpRegistryDistribution::Uvx);
        assert_eq!(serde_json::to_value(instance).unwrap(), value);
    }
}
