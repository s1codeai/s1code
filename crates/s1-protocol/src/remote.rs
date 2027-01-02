use serde::{Deserialize, Serialize};
use std::net::IpAddr;

use crate::version::ProtocolVersion;

pub fn private_address(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

pub fn proof_target(url: &str) -> Option<String> {
    let mut url = url::Url::parse(url).ok()?;
    url.set_fragment(None);
    url.set_query(None);
    Some(url.into())
}

pub fn token_digest(bytes: impl AsRef<[u8]>) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProofJwk {
    #[serde(rename = "d", default, skip_serializing_if = "Option::is_none")]
    pub private: Option<String>,
    pub crv: String,
    pub kty: String,
    pub x: String,
    pub y: String,
}

impl ProofJwk {
    pub fn thumbprint(&self) -> Result<String, serde_json::Error> {
        serde_json::to_vec(self).map(token_digest)
    }
}
#[derive(Serialize, Deserialize)]
pub struct ProofHeader {
    pub typ: String,
    pub alg: String,
    pub jwk: ProofJwk,
}

#[derive(Serialize, Deserialize)]
pub struct ProofClaims {
    pub htm: String,
    pub htu: String,
    pub iat: i64,
    pub jti: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ath: Option<String>,
}

crate::string_enum! {
    pub enum ProofReason {
        Malformed=>"malformed_proof", Method=>"method_mismatch", Target=>"url_mismatch", Signature=>"invalid_signature", TokenHash=>"access_token_hash_mismatch", Replay=>"replay", Clock=>"time_window"
    }
}

pub const EXPECTED_ENVIRONMENT: &str = "x-s1-environment";
pub const PROTOCOL_MAJOR: &str = "x-s1-protocol-major";
pub const MAINTENANCE: &str = "x-s1-maintenance";
pub const MAINTENANCE_VALUE: &str = "true";
pub const DESCRIPTOR: &str = "/.well-known/s1/environment";
pub const PAIR: &str = "/pair";
pub const TOKEN: &str = "/oauth/token";
pub const RPC_TICKET: &str = "/api/auth/websocket-ticket/rpc";
pub const SOCKET: &str = "/ws";
pub const UPLOAD: &str = "/api/attachments/upload";
pub const UPLOAD_OFFSET: &str = "x-s1-upload-offset";
pub const EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
pub const ACCESS_TOKEN: &str = "urn:ietf:params:oauth:token-type:access_token";
pub const BOOTSTRAP: &str = "urn:s1:params:oauth:token-type:environment-bootstrap";
pub const COMPUTER_BOOTSTRAP: &str = "urn:s1:params:oauth:token-type:computer-bootstrap";
crate::string_enum! {
    pub enum Scope{
        Read=>"orchestration:read", Operate=>"orchestration:operate", Settings=>"settings:write", Providers=>"providers:manage",
        RelayRead=>"relay:read", RelayWrite=>"relay:write",RelayConfigure=>"relay:configure",AccessRead=>"access:read", AccessWrite=>"access:write",
        Maintain=>"environment:maintain", Diagnostics=>"diagnostics:read", TerminalRead=>"terminal:read", TerminalOperate=>"terminal:operate",
        PreviewForward=>"preview:forward",
        SourceControl=>"source-control:write", FilesRead=>"filesystem:read", FilesWrite=>"filesystem:write",
    }
}
impl std::str::FromStr for Scope {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown authorization scope {value}"))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    ReadOnly,
    Standard,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionAccess {
    pub level: AccessLevel,
    pub access_read: bool,
    pub access_write: bool,
    pub relay_read: bool,
    pub terminal_operate: bool,
    pub files_read: bool,
    pub diagnostics: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grants(Vec<Scope>);
impl Grants {
    pub fn owner() -> Self {
        Self(Scope::ALL.to_vec())
    }
    pub fn standard() -> Self {
        Self(
            Scope::ALL
                .iter()
                .copied()
                .filter(|s| *s != Scope::RelayConfigure)
                .collect(),
        )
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
    pub fn scopes(&self) -> &[Scope] {
        &self.0
    }
    pub fn read_only() -> Self {
        Self::from_scopes(&[
            Scope::Read,
            Scope::FilesRead,
            Scope::Diagnostics,
            Scope::TerminalRead,
        ])
    }
    pub fn contains(&self, scope: Scope) -> bool {
        self.0.contains(&scope)
    }
    pub fn level(&self) -> AccessLevel {
        let read_only = Self::read_only();
        if self.scopes().iter().all(|s| read_only.contains(*s)) {
            AccessLevel::ReadOnly
        } else if Self::standard().scopes().iter().all(|s| self.contains(*s)) {
            AccessLevel::Standard
        } else {
            AccessLevel::Custom
        }
    }
    pub fn access(&self) -> SessionAccess {
        SessionAccess {
            level: self.level(),
            access_read: self.contains(Scope::AccessRead),
            access_write: self.contains(Scope::AccessWrite),
            relay_read: self.contains(Scope::RelayRead),
            terminal_operate: self.contains(Scope::TerminalOperate),
            files_read: self.contains(Scope::FilesRead),
            diagnostics: self.contains(Scope::Diagnostics),
        }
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
    #[serde(default)]
    pub computer_pairing: bool,
    #[serde(default)]
    pub peer_links: bool,
    #[serde(default)]
    pub link_pairing_for_link: bool,
    #[serde(default)]
    pub linked_thread_read: bool,
    #[serde(default)]
    pub thread_handoff: bool,
    #[serde(default)]
    pub preview_forward: bool,
    #[serde(default)]
    pub preview_forward_window: usize,
    #[serde(default)]
    pub agent_browser: bool,
    #[serde(default)]
    pub result_context: bool,
    #[serde(default)]
    pub reliable_dispatch: bool,
    #[serde(default)]
    pub model_transition: bool,
    #[serde(default)]
    pub environment_sync: bool,
    #[serde(default)]
    pub environment_name: bool,
    #[serde(default)]
    pub attachment_transfer: bool,
    #[serde(default)]
    pub attachment_handoff: bool,
    #[serde(default)]
    pub queue_restore: bool,
    pub access_token_renewal: bool,
    #[serde(default)]
    pub automatic_cleanup: bool,
    #[serde(default)]
    pub workstreams: bool,
    #[serde(default)]
    pub project_asks: bool,
    #[serde(default)]
    pub work_models: bool,
    #[serde(default)]
    pub project_tasks: bool,
    #[serde(default)]
    pub project_opening: bool,
    #[serde(default)]
    pub post_sources: bool,
    #[serde(default)]
    pub chat_retention: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    #[serde(default)]
    pub capabilities: Capabilities,
    pub environment_id: String,
    pub label: String,
    pub protocol_version: ProtocolVersion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ssh_targets: Vec<SshTarget>,
    pub direct_endpoints: Vec<DirectEndpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshTarget {
    pub kind: SshKind,
    pub host: String,
    pub username: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SshKind {
    Mdns,
    Tailscale,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_machine_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask: bool,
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
            client_machine_id: None,
            ask: false,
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeQuery {
    pub ws_ticket: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_major: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maintenance: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PairingGrant {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https_pending: bool,
    pub code: String,
    pub id: String,
    pub host_label: String,
    pub endpoints: Vec<ShareEndpoint>,
    pub origin: String,
    pub expires_at: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ComputerClaim {
    pub code: String,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ComputerAddress {
    pub environment_id: String,
    pub origins: Vec<String>,
    pub code: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ComputerReply {
    pub address: Option<ComputerAddress>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ComputerReceipt {
    pub id: String,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    pub id: String,
    pub label: String,
    pub paired_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareEndpoint {
    pub origin: String,
    pub state: ShareState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareState {
    Loopback,
    Ready,
    HttpsPending,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingLink {
    pub id: String,
    pub label: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
    pub scopes: Vec<Scope>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthorizedClient {
    pub id: String,
    #[serde(default)]
    pub agent_link: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revocable_sessions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_access: Option<crate::peer::Access>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    pub name: String,
    pub paired_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
    pub scopes: Vec<Scope>,
    pub current: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessDevice {
    pub id: String,
    pub name: String,
    pub account: bool,
    pub scopes: Vec<Scope>,
    pub added_at: i64,
    pub last_seen_at: i64,
    pub current: bool,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
}

crate::string_enum! {
    pub enum AgentPolicy {
        Ask => "ask",
        Allow => "allow",
        Never => "never",
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct SharingOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<AgentPolicy>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceAccess {
    pub id: String,
    pub scopes: Vec<Scope>,
}

fn open() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct NetworkAccess {
    pub enabled: bool,
    pub active: bool,
    pub locked: bool,
}

impl Default for NetworkAccess {
    fn default() -> Self {
        Self {
            enabled: false,
            active: false,
            locked: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetworkAccessOptions {
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccessSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<AccessDevice>>,
    #[serde(default = "open")]
    pub sharing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<AgentPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailnet_access: Option<bool>,
    #[serde(default)]
    pub network_access: NetworkAccess,
    #[serde(default)]
    pub endpoints: Vec<ShareEndpoint>,
    #[serde(default)]
    pub can_configure_serve: bool,
    pub links: Vec<PendingLink>,
    pub clients: Vec<AuthorizedClient>,
    pub scopes: Vec<Scope>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServeOptions {
    pub enabled: bool,
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SessionRevocation {
    Session { session_id: String },
    Device { id: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PairOptions {
    pub label: Option<String>,
    pub ttl_seconds: Option<u32>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner: bool,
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
        UnsupportedTarget=>"unsupported_target",Timeout=>"timeout",CommandFailed=>"command_failed",InvalidStatus=>"invalid_status",Persistence=>"persistence_failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_context_requires_an_explicit_capability() {
        let mut host: Capabilities = serde_json::from_value(serde_json::json!({
            "accessTokenRenewal": true, "reliableDispatch": true
        }))
        .unwrap();
        assert!(!host.result_context);
        host.result_context = true;
        assert_eq!(serde_json::to_value(host).unwrap()["resultContext"], true);
    }

    #[test]
    fn older_access_snapshots_lock_the_network_setting() {
        let snapshot: AccessSnapshot = serde_json::from_value(serde_json::json!({
            "links": [], "clients": [], "scopes": []
        }))
        .unwrap();
        assert!(snapshot.network_access.locked);
        assert!(!snapshot.network_access.enabled);
        assert!(!snapshot.network_access.active);
    }

    #[test]
    fn a_session_only_revocation_cannot_be_read_as_a_device_revocation() {
        let device = serde_json::json!({"id":"target"});
        assert_eq!(
            serde_json::from_value::<SessionRevocation>(device.clone()).unwrap(),
            SessionRevocation::Device {
                id: "target".into()
            }
        );
        let single = serde_json::to_value(SessionRevocation::Session {
            session_id: "target".into(),
        })
        .unwrap();
        assert!(serde_json::from_value::<DeviceRef>(single).is_err());
        assert!(
            serde_json::from_value::<SessionRevocation>(
                serde_json::json!({"id":"target","session_id":"other"})
            )
            .is_err()
        );
    }

    #[test]
    fn maintenance_endpoints_and_headers_are_frozen() {
        assert_eq!(
            (MAINTENANCE, MAINTENANCE_VALUE),
            ("x-s1-maintenance", "true")
        );
        assert_eq!(RPC_TICKET, "/api/auth/websocket-ticket/rpc");
        assert_eq!(SOCKET, "/ws");
        assert_eq!(PROTOCOL_MAJOR, "x-s1-protocol-major");
        assert_eq!(EXPECTED_ENVIRONMENT, "x-s1-environment");
    }
}
