use serde::{Deserialize, Serialize};

use crate::version::ProtocolVersion;

pub const DESCRIPTOR: &str = "/.well-known/s1/environment";
pub const TOKEN: &str = "/oauth/token";
pub const RPC_TICKET: &str = "/api/auth/websocket-ticket/rpc";
pub const SOCKET: &str = "/ws";
pub const EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
pub const ACCESS_TOKEN: &str = "urn:ietf:params:oauth:token-type:access_token";
pub const BOOTSTRAP: &str = "urn:s1:params:oauth:token-type:environment-bootstrap";
pub const CLIENT_SCOPES: &str = "orchestration:read orchestration:operate settings:write providers:manage environment:maintain diagnostics:read terminal:read terminal:operate source-control:write filesystem:read filesystem:write";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    pub environment_id: String,
    pub label: String,
    pub protocol_version: ProtocolVersion,
    pub direct_endpoints: Vec<DirectEndpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectEndpoint {
    pub kind: Network,
    pub http_base_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    Lan,
    Tailnet,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Exchange {
    pub grant_type: String,
    pub subject_token: String,
    pub subject_token_type: String,
    pub requested_token_type: String,
    pub client_label: Option<String>,
    pub scope: Option<String>,
}

impl Exchange {
    pub fn bootstrap(code: String, label: String) -> Self {
        Self {
            grant_type: EXCHANGE.into(),
            subject_token: code,
            subject_token_type: BOOTSTRAP.into(),
            requested_token_type: ACCESS_TOKEN.into(),
            client_label: Some(label),
            scope: None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SessionToken {
    pub access_token: String,
    pub issued_token_type: String,
    pub token_type: TokenType,
    pub expires_in: i64,
    pub scope: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenType {
    Bearer,
    #[serde(rename = "DPoP")]
    Dpop,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub ticket: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingGrant {
    pub code: String,
    pub origin: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub paired_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: String,
}
