use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum HostAction {
    Status,
    ConfirmUnlink { relay: String },
    Link { relay: String, bearer: String },
    Unlink { account: Option<RelayBearer> },
    Policy { required: bool },
    Approve { key: String },
    Deny { key: String },
    Revoke { key: String },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RelayBearer {
    pub relay: String,
    pub token: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TunnelStatus {
    Unlinked,
    Starting,
    Online,
    Recovering,
    Unavailable,
    UnlinkPending,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ConnectDevice {
    pub key: String,
    pub label: Option<String>,
    pub requested_at: i64,
    pub state: Approval,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct HostStatus {
    pub revision: String,
    pub environment_id: String,
    pub cloud_user_id: Option<String>,
    pub relay: Option<String>,
    pub endpoint: Option<String>,
    pub tunnel: TunnelStatus,
    pub require_approval: bool,
    pub devices: Vec<ConnectDevice>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LinkChallenge {
    pub relay: String,
    pub challenge: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub provider_kind: String,
    pub connector_token: String,
    pub tunnel_id: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub cloud_user_id: String,
    pub environment_id: String,
    pub relay_issuer: String,
    pub environment_credential: String,
    pub cloud_mint_public_key: String,
    pub endpoint: Endpoint,
    pub endpoint_runtime: Runtime,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    pub http_base_url: String,
    pub ws_base_url: String,
    pub provider_kind: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedEnvironment {
    pub environment_id: String,
    pub label: String,
    pub endpoint: Endpoint,
    pub linked_at: String,
}

pub const HEALTH: &str = "/api/s1-connect/health";
pub const MINT: &str = "/api/s1-connect/mint-credential";
