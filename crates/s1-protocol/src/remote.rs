use serde::{Deserialize, Serialize};

use crate::version::ProtocolVersion;

pub const DESCRIPTOR: &str = "/.well-known/s1/environment";
pub const PAIR: &str = "/pair";
pub const TOKEN: &str = "/oauth/token";
pub const RPC_TICKET: &str = "/api/auth/websocket-ticket/rpc";
pub const SOCKET: &str = "/ws";
pub const EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
pub const ACCESS_TOKEN: &str = "urn:ietf:params:oauth:token-type:access_token";
pub const BOOTSTRAP: &str = "urn:s1:params:oauth:token-type:environment-bootstrap";
crate::string_enum! {
    pub enum Scope{
        Read=>"orchestration:read", Operate=>"orchestration:operate", Settings=>"settings:write", Providers=>"providers:manage",
        Maintain=>"environment:maintain", Diagnostics=>"diagnostics:read", TerminalRead=>"terminal:read", TerminalOperate=>"terminal:operate",
        SourceControl=>"source-control:write", FilesRead=>"filesystem:read", FilesWrite=>"filesystem:write",
    }
}
impl std::str::FromStr for Scope {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown authorization scope {value}"))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grants(Vec<Scope>);
impl Grants {
    pub fn standard() -> Self {
        Self(Scope::ALL.to_vec())
    }
    pub fn from_scopes(scopes: &[Scope]) -> Self {
        Self(
            Scope::ALL
                .iter()
                .copied()
                .filter(|s| scopes.contains(s))
                .collect(),
        )
    }
    pub fn parse(text: &str) -> Option<Self> {
        let scopes = text
            .split_ascii_whitespace()
            .map(Scope::parse)
            .collect::<Option<Vec<_>>>()?;
        (!scopes.is_empty()).then(|| Self::from_scopes(&scopes))
    }
    pub fn contains(&self, scope: Scope) -> bool {
        self.0.contains(&scope)
    }
    pub fn intersect(&self, requested: &Self) -> Option<Self> {
        let scopes: Vec<_> = self
            .0
            .iter()
            .copied()
            .filter(|s| requested.contains(*s))
            .collect();
        (!scopes.is_empty()).then_some(Self(scopes))
    }
    pub fn encode(&self) -> String {
        self.0
            .iter()
            .copied()
            .map(Scope::as_str)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub access_token_renewal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    #[serde(default)]
    pub capabilities: Capabilities,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https_pending: bool,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PairOptions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<Scope>,
    #[serde(default)]
    pub tailscale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serve_port: Option<u16>,
}

crate::string_enum! {
    pub enum TailnetFailure{
        NotInstalled=>"not_installed",NotRunning=>"not_running",MagicDnsMissing=>"magic_dns_missing",
        HttpsDisabled=>"https_disabled",PortOccupied=>"port_occupied",OperatorRequired=>"operator_required",
        Timeout=>"timeout",CommandFailed=>"command_failed",InvalidStatus=>"invalid_status",Persistence=>"persistence_failed",
    }
}
