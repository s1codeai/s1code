pub mod host_request;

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
    pub can_link: bool,
    pub can_manage_devices: bool,
    pub can_change_policy: bool,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remote_revoked: bool,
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

#[cfg(any(debug_assertions, target_arch = "wasm32"))]
pub const BUILT_IN_RELAY: &str = "https://relay-dev-owner.s1code.dev";
#[cfg(any(debug_assertions, target_arch = "wasm32"))]
pub const BUILT_IN_CLERK: &str = "https://unbiased-raptor-7301.clerk.accounts.dev";
#[cfg(any(debug_assertions, target_arch = "wasm32"))]
pub const BUILT_IN_CLIENT_ID: &str = "BWKQg36ZPUOToRK4";
#[cfg(not(any(debug_assertions, target_arch = "wasm32")))]
pub const BUILT_IN_RELAY: &str = "https://relay.s1code.dev";
#[cfg(not(any(debug_assertions, target_arch = "wasm32")))]
pub const BUILT_IN_CLERK: &str = "https://clerk.s1code.dev";
#[cfg(not(any(debug_assertions, target_arch = "wasm32")))]
pub const BUILT_IN_CLIENT_ID: &str = "d81CgNpaHB9alEnz";

pub const MANAGED_TUNNEL_LIMIT: u32 = 10;
pub const PROVISIONING_LIMIT: std::time::Duration = std::time::Duration::from_secs(35);
pub const MANAGED_TUNNEL_PROVIDER: &str = "cloudflare_tunnel";

pub const HEALTH: &str = "/api/s1-connect/health";
pub const MINT: &str = "/api/s1-connect/mint-credential";

pub const PAIRING_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

pub fn verification_code(key: &str) -> Option<String> {
    const BASE64URL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    if key.len() != 43 {
        return None;
    }
    let mut code = String::with_capacity(9);
    for (i, ch) in key.bytes().take(8).enumerate() {
        let value = BASE64URL.iter().position(|b| *b == ch)?;
        if i == 4 {
            code.push('-');
        }
        code.push(char::from(PAIRING_ALPHABET[value % PAIRING_ALPHABET.len()]));
    }
    Some(code)
}
