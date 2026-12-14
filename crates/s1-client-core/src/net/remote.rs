use std::{collections::BTreeMap, time::Duration};

use futures::{FutureExt, StreamExt, stream::FuturesUnordered};
use s1_protocol::remote::{
    self, Descriptor, DirectEndpoint, Exchange, Network, SessionToken, Ticket, UpgradeQuery,
};
use s1_protocol::update::ProtocolMismatchData;
use s1_protocol::{ErrorCode, PROTOCOL_VERSION, ProtocolVersion, RpcError};
use s1_protocol::{
    Request, ServerMessage,
    ops::{Empty, EnvSnapshot, EnvSubscribe, EnvironmentDescribe},
};
use s1_transport::Connection;
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, watch};
use url::Url;
use uuid::Uuid;
#[cfg(target_arch = "wasm32")]
pub mod web;

use super::session::{Outcome, SessionInbox, Update, Watched, Wire};
use crate::OfflineReason;

pub mod account;
mod catalog;
mod connect;
pub use connect::Discovery;
pub mod host_requests;
pub(crate) mod journal;
pub(crate) mod maintenance;
mod proof;
pub use catalog::{Catalog, CatalogCleanup, CatalogRow, load, load_report, pin_local, remove};
#[cfg(not(target_arch = "wasm32"))]
pub use catalog::{local_enabled, set_local_enabled};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Available,
    Offline,
    Connecting,
    Backoff,
    Connected,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Failure {
    #[error("invalid_link")]
    InvalidLink,
    #[error("authentication")]
    Authentication,
    #[error("permission")]
    Permission,
    #[error("unsupported")]
    Unsupported,
    #[error("daemon_update_required")]
    DaemonUpdateRequired,
    #[error("client_update_required")]
    ClientUpdateRequired,
    #[error("identity_mismatch")]
    IdentityMismatch,
    #[error("endpoint_unavailable")]
    EndpointUnavailable,
    #[error("storage")]
    Storage,
    #[error("clock_skew")]
    ClockSkew,
    #[error("relay_error")]
    RelayError,
    #[error("approval_pending")]
    ApprovalPending,
    #[error("tunnel_down")]
    TunnelDown,
    #[error("origin_unreachable")]
    OriginUnreachable,
    #[error("dns")]
    Dns,
    #[error("tls")]
    Tls,
    #[error("refused")]
    Refused,
    #[error("timeout")]
    Timeout,
    #[error("invalid_response")]
    InvalidResponse,
    #[error("unknown")]
    Unknown,
    #[error("not_linked")]
    NotLinked,
    #[error("tunnel_pending")]
    TunnelPending,
    #[error("tunnel_not_enabled")]
    TunnelNotEnabled,
    #[error("tunnel_limit")]
    TunnelLimit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteNetwork {
    Loopback,
    Lan,
    Tailnet,
    Vpn,
    Public,
}

pub fn network(origin: &str) -> RouteNetwork {
    let Ok(url) = Url::parse(origin) else {
        return RouteNetwork::Public;
    };
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .trim_end_matches('.');
    if host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.to_canonical().is_loopback())
    {
        return RouteNetwork::Loopback;
    }
    if host.ends_with(".ts.net")
        || host
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|v| v.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0])
    {
        return RouteNetwork::Tailnet;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        if ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]) {
            return RouteNetwork::Vpn;
        }
        if ip.is_private() {
            return RouteNetwork::Lan;
        }
    }
    RouteNetwork::Public
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    #[serde(default)]
    pub connect: bool,
    #[serde(default)]
    pub learned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credential_origin: Option<String>,
    pub id: String,
    pub origin: String,
    pub network: RouteNetwork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hop {
    Discovery,
    Ticket,
    Socket,
    Hello,
    Snapshot,
    Live,
    Storage,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteOutcome {
    pub hop: Hop,
    pub failure: Option<Failure>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameAccess {
    Allowed,
    NotConnected,
    HostTooOld,
    NoSettingsWrite,
}

impl RenameAccess {
    pub fn connected(hello: &s1_protocol::ops::HelloResult) -> Self {
        if !hello.capabilities.environment_name {
            Self::HostTooOld
        } else if !hello.settings_write {
            Self::NoSettingsWrite
        } else {
            Self::Allowed
        }
    }

    pub async fn rename(
        self,
        name: String,
        write: impl AsyncFnOnce(
            s1_protocol::settings::SettingsUpdateParams,
        )
            -> Result<s1_protocol::settings::Settings, s1_protocol::RpcError>,
    ) -> Result<s1_protocol::settings::Settings, s1_protocol::RpcError> {
        match self {
            Self::Allowed => {
                write(s1_protocol::settings::SettingsUpdateParams {
                    environment_name: Some(name),
                    ..Default::default()
                })
                .await
            }
            Self::NotConnected => Err(ErrorCode::Disconnected.into()),
            Self::HostTooOld => Err(ErrorCode::UnknownOp.into()),
            Self::NoSettingsWrite => Err(ErrorCode::InsufficientScope.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub hello: Option<std::sync::Arc<s1_protocol::ops::HelloResult>>,
    pub maintenance: Option<ProtocolMismatchData>,
    pub connection_epoch: u64,
    rename_access: RenameAccess,
    pub revision: u64,
    pub outcomes: BTreeMap<String, RouteOutcome>,
    pub failed_hop: Option<Hop>,
    pub preferences: Preferences,
    pub advertised_label: String,
    pub server_version: Option<String>,
    pub ssh_targets: Vec<remote::SshTarget>,
    pub label: String,
    pub phase: Phase,
    pub attempt: u32,
    pub retry_at: Option<i64>,
    pub active_route: Option<String>,
    pub failure: Option<Failure>,
    pub routes: Vec<Route>,
}

impl Status {
    fn route_outcome(&mut self, route: &Route, hop: Hop, failure: Option<Failure>) {
        if failure.is_some() {
            self.failed_hop = Some(hop);
        }
        self.outcomes
            .insert(route.id.clone(), RouteOutcome { hop, failure });
    }

    fn connecting(&mut self) {
        self.attempt = self.attempt.saturating_add(1);
        self.phase = Phase::Connecting;
        self.active_route = None;
        self.retry_at = None;
        self.failure = None;
        self.failed_hop = None;
        self.maintenance = None;
        self.hello = None;
    }

    fn retrying(&mut self, failure: Failure, blocked: bool, wait: Duration) {
        self.phase = if blocked {
            Phase::Blocked
        } else {
            Phase::Backoff
        };
        self.active_route = None;
        self.failure = Some(failure);
        self.retry_at = (!blocked).then(|| now() + wait.as_millis() as i64);
    }

    pub fn rename_access(&self) -> RenameAccess {
        if self.phase == Phase::Connected {
            self.rename_access
        } else {
            RenameAccess::NotConnected
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub pinned: bool,
    pub enabled: bool,
    pub ssh_alias: Option<String>,
    pub route_order: Vec<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            pinned: false,
            enabled: true,
            ssh_alias: None,
            route_order: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connection_revision: Option<u64>,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    pub preferences: Preferences,
    #[serde(default)]
    server_version: Option<String>,
    #[serde(default)]
    ssh_targets: Vec<remote::SshTarget>,
    pub id: String,
    pub label: String,
    paired_origin: String,
    pub routes: Vec<Route>,
    #[serde(flatten)]
    credential: Credential,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    alternates: BTreeMap<String, Credential>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Credential {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connect: Option<s1_transport::ConnectTransport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proof_expires_at: Option<i64>,
    token: String,
    #[serde(default)]
    issuing_network: Option<RouteNetwork>,
}

impl Saved {
    pub fn connection_revision(&self) -> u64 {
        self.connection_revision.unwrap_or(self.revision)
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    pub fn keep_pairing(&mut self, previous: Saved) -> Result<(), Failure> {
        if self.id != previous.id {
            return Err(Failure::IdentityMismatch);
        }
        self.preferences = previous.preferences;
        self.preferences.enabled = true;
        self.routes.retain(|r| {
            !r.learned
                || !previous
                    .routes
                    .iter()
                    .any(|p| !p.learned && p.origin == r.origin)
        });
        self.alternates.extend(previous.alternates);
        self.alternates
            .insert(previous.paired_origin.clone(), previous.credential);
        self.alternates.remove(&self.paired_origin);
        self.routes.extend(
            previous
                .routes
                .into_iter()
                .filter(|r| !r.learned && r.origin != self.paired_origin)
                .map(|mut route| {
                    route
                        .credential_origin
                        .get_or_insert_with(|| previous.paired_origin.clone());
                    route
                }),
        );
        Ok(())
    }
    fn credential_at(&self, origin: &str) -> Option<&Credential> {
        if origin == self.paired_origin {
            Some(&self.credential)
        } else {
            self.alternates.get(origin)
        }
    }

    fn credential_for(&self, route: &Route) -> Option<&Credential> {
        let issuer = route
            .credential_origin
            .as_deref()
            .unwrap_or(&self.paired_origin);
        let credential = self.credential_at(issuer)?;
        let issuing_network = credential
            .issuing_network
            .or_else(|| {
                self.routes
                    .iter()
                    .find(|r| r.origin == issuer)
                    .map(|r| r.network)
            })
            .unwrap_or_else(|| network(issuer));
        let eligible = route.origin == issuer
            || route.origin.starts_with("https:")
            || (route.network == RouteNetwork::Tailnet
                && network(&route.origin) != RouteNetwork::Loopback)
            || (issuer.starts_with("http:")
                && matches!(issuing_network, RouteNetwork::Lan | RouteNetwork::Public)
                && matches!(network(issuer), RouteNetwork::Lan | RouteNetwork::Public)
                && network(&route.origin) != RouteNetwork::Loopback);
        (allowed_here(&route.origin) && eligible).then_some(credential)
    }
    pub fn validate(&self) -> Result<(), Failure> {
        if Uuid::parse_str(&self.id).is_err()
            || (self.credential.token.is_empty() && self.credential.connect.is_none())
            || self.routes.is_empty()
        {
            return Err(Failure::Storage);
        }
        let mut known = std::collections::HashSet::new();
        for route in &self.routes {
            let url = Url::parse(&route.origin).map_err(|_| Failure::Storage)?;
            if base(&url).ok().as_deref() != Some(&route.origin)
                || route.id != route.origin
                || !known.insert(&route.id)
            {
                return Err(Failure::Storage);
            }
        }
        if !known.contains(&self.paired_origin) {
            return Err(Failure::Storage);
        }
        Ok(())
    }
    pub fn status(&self) -> Status {
        Status {
            revision: self.connection_revision(),
            outcomes: Default::default(),
            failed_hop: None,
            preferences: self.preferences.clone(),
            advertised_label: self.label.clone(),
            server_version: self.server_version.clone(),
            ssh_targets: self.ssh_targets.clone(),
            label: self.label.clone(),
            rename_access: RenameAccess::HostTooOld,
            hello: None,
            maintenance: None,
            connection_epoch: 0,
            phase: Phase::Available,
            attempt: 0,
            retry_at: None,
            active_route: None,
            failure: None,
            routes: self.routes.clone(),
        }
    }
}

#[derive(Clone)]
pub struct Invitation {
    pub descriptor: Descriptor,
    origin: String,
    code: String,
}

impl Invitation {
    pub fn origin(&self) -> &str {
        &self.origin
    }
}

fn base(url: &Url) -> Result<String, Failure> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Failure::InvalidLink);
    }
    Ok(url.origin().ascii_serialization())
}

pub fn pairing_links(origin: &str, code: &str) -> Result<(Url, Url), Failure> {
    let base_url = Url::parse(origin).map_err(|_| Failure::InvalidLink)?;
    let mut invitation = Url::parse(&base(&base_url)?).map_err(|_| Failure::InvalidLink)?;
    invitation.set_path(remote::PAIR);
    invitation.set_fragment(Some(
        &url::form_urlencoded::Serializer::new(String::new())
            .append_pair("token", code)
            .finish(),
    ));
    let mut app = Url::parse("s1code://pair").map_err(|_| Failure::InvalidLink)?;
    app.query_pairs_mut()
        .append_pair("pairingUrl", invitation.as_str());
    Ok((invitation, app))
}

pub fn incoming_pairing(raw: &str) -> Option<(String, Option<String>)> {
    let mut url = Url::parse(raw).ok()?;
    if url.scheme() == "s1code" {
        parse(raw).ok()?;
        return Some((raw.to_owned(), None));
    }
    if !matches!(url.path(), "/" | "/pair") {
        return None;
    }
    let origin = base(&url).ok()?;
    url.set_path(remote::PAIR);
    parse(url.as_str()).ok()?;
    Some((url.into(), Some(format!("{origin}/"))))
}

fn parse(raw: &str) -> Result<(String, String), Failure> {
    let mut url = Url::parse(raw.trim()).map_err(|_| Failure::InvalidLink)?;
    if url.scheme() == "s1code" && url.host_str() == Some("pair") {
        let link = url
            .query_pairs()
            .find(|(k, _)| k == "pairingUrl")
            .ok_or(Failure::InvalidLink)?
            .1;
        url = Url::parse(&link).map_err(|_| Failure::InvalidLink)?;
    }
    if url.path().trim_end_matches('/') != remote::PAIR {
        return Err(Failure::InvalidLink);
    }
    let code = url::form_urlencoded::parse(url.fragment().unwrap_or_default().as_bytes())
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v.trim().to_owned())
        .filter(|code| !code.is_empty())
        .ok_or(Failure::InvalidLink)?;
    Ok((base(&url)?, code))
}

#[cfg(not(target_arch = "wasm32"))]
type Http = reqwest::Client;
#[cfg(target_arch = "wasm32")]
type Http = std::rc::Rc<dyn web::Host>;

#[cfg(not(target_arch = "wasm32"))]
static POOL: std::sync::Mutex<Option<Http>> = std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
fn http() -> Result<Http, Failure> {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(client) = pool.as_ref() {
        return Ok(client.clone());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Failure::EndpointUnavailable)?;
    *pool = Some(client.clone());
    Ok(client)
}
#[cfg(target_arch = "wasm32")]
fn http() -> Result<Http, Failure> {
    web::host()
}

fn drop_idle_connections() {
    #[cfg(not(target_arch = "wasm32"))]
    POOL.lock().unwrap_or_else(|e| e.into_inner()).take();
}

#[cfg(not(target_arch = "wasm32"))]
fn network_error(error: &(dyn std::error::Error + 'static)) -> Failure {
    let mut cause = Some(error);
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            match io.kind() {
                std::io::ErrorKind::ConnectionRefused => return Failure::Refused,
                std::io::ErrorKind::TimedOut => return Failure::Timeout,
                _kind => (),
            }
        }
        let message = e.to_string().to_ascii_lowercase();
        if message.contains("dns error") || message.contains("failed to lookup address") {
            return Failure::Dns;
        }
        if message.contains("invalid peer certificate") || message.contains("tls handshake") {
            return Failure::Tls;
        }
        cause = e.source();
    }
    Failure::EndpointUnavailable
}

async fn fetch(
    client: &Http,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<(u16, Vec<u8>), Failure> {
    let work = async {
        #[cfg(not(target_arch = "wasm32"))]
        let (status, bytes) = {
            let mut request =
                client.request(method.parse().map_err(|_| Failure::InvalidLink)?, url);
            for (name, value) in headers {
                request = request.header(name, value)
            }
            let response = request.body(body).send().await.map_err(|e| {
                if e.is_timeout() {
                    Failure::Timeout
                } else {
                    network_error(&e)
                }
            })?;
            let status = response.status().as_u16();
            let mut response = response;
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| Failure::EndpointUnavailable)?
            {
                if bytes.len() + chunk.len() > 1024 * 1024 {
                    return Err(Failure::InvalidResponse);
                }
                bytes.extend(chunk);
            }
            (status, bytes)
        };
        #[cfg(target_arch = "wasm32")]
        let (status, bytes) = client.http(method, &url, headers, body).await?;
        Ok((status, bytes))
    };
    bounded(work, Duration::from_secs(10)).await
}

async fn response<T: serde::de::DeserializeOwned>(
    client: &Http,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<T, Failure> {
    let authenticated_ticket = method == "POST" && url.ends_with(remote::RPC_TICKET);
    let (status, bytes) = fetch(client, method, url, headers, body).await?;
    let code = (status != 200)
        .then(|| serde_json::from_slice::<serde_json::Value>(&bytes))
        .and_then(Result::ok)
        .and_then(|v| v["code"].as_str().map(str::to_owned));
    match status {
        401 if code.as_deref() == Some("clock_skew") => Err(Failure::ClockSkew),
        401 if code.as_deref() == Some("invalid_dpop_proof") => Err(Failure::InvalidResponse),
        401 => Err(Failure::Authentication),
        403 if code.as_deref() == Some("approval_pending") => Err(Failure::ApprovalPending),
        403 => Err(Failure::Permission),
        400 if code.as_deref() == Some("invalid_scope") => Err(Failure::Permission),
        426 if authenticated_ticket && code.as_deref() == Some("protocol_mismatch") => {
            #[derive(Deserialize)]
            struct Rejection {
                protocol_version: Option<ProtocolVersion>,
            }
            let major = serde_json::from_slice::<Rejection>(&bytes)
                .map_err(|_| Failure::InvalidResponse)?
                .protocol_version
                .map(|version| version.major);
            Err(mismatch_failure(major))
        }
        409 if code.as_deref() == Some("environment_mismatch") => Err(Failure::IdentityMismatch),
        200 => serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidResponse),
        _status => Err(Failure::EndpointUnavailable),
    }
}

async fn bounded<T>(
    work: impl Future<Output = Result<T, Failure>>,
    time: Duration,
) -> Result<T, Failure> {
    tokio::select! {result=work=>result,()=delay(time)=>Err(Failure::Timeout)}
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn delay(time: Duration) {
    tokio::time::sleep(time).await
}

#[cfg(target_arch = "wasm32")]
pub(super) async fn delay(time: Duration) {
    if let Ok(host) = web::host() {
        host.delay(time).await
    }
}

fn allowed_here(origin: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    if web::host().is_ok_and(|h| h.https()) && origin.starts_with("http:") {
        return false;
    }
    !origin.is_empty()
}

async fn descriptor(client: &Http, origin: &str) -> Result<Descriptor, Failure> {
    if !allowed_here(origin) {
        return Err(Failure::EndpointUnavailable);
    }
    let value: Descriptor = response(
        client,
        "GET",
        format!("{origin}{}", remote::DESCRIPTOR),
        vec![],
        vec![],
    )
    .await?;
    if Uuid::parse_str(&value.environment_id).is_err() {
        return Err(Failure::IdentityMismatch);
    }
    Ok(value)
}

pub async fn preview(raw: &str) -> Result<Invitation, Failure> {
    let (origin, code) = parse(raw)?;
    let descriptor = descriptor(&http()?, &origin).await?;
    check_pairing_major(PROTOCOL_VERSION.major, descriptor.protocol_version.major)?;
    Ok(Invitation {
        descriptor,
        origin,
        code,
    })
}

pub async fn confirm(invitation: Invitation, label: String) -> Result<Saved, Failure> {
    redeem(invitation, label, None).await
}

async fn redeem(
    invitation: Invitation,
    label: String,
    transport: Option<s1_transport::ConnectTransport>,
) -> Result<Saved, Failure> {
    let client = http()?;
    let desc = descriptor(&client, &invitation.origin).await?;
    if desc.environment_id != invitation.descriptor.environment_id {
        return Err(Failure::IdentityMismatch);
    }
    check_pairing_major(PROTOCOL_VERSION.major, desc.protocol_version.major)?;
    let target = format!("{}{}", invitation.origin, remote::TOKEN);
    let proof = if transport.is_some() {
        Some(proof::sign("POST", &target, None).await?)
    } else if desc.capabilities.access_token_renewal {
        proof::sign("POST", &target, None).await.ok()
    } else {
        None
    };
    let bound = proof.is_some();
    let mut headers = vec![(
        "content-type".into(),
        "application/x-www-form-urlencoded".into(),
    )];
    if let Some(proof) = proof {
        headers.push(("dpop".into(), proof));
    }
    let body = serde_urlencoded::to_string(Exchange::bootstrap(invitation.code, label))
        .map_err(|_| Failure::InvalidLink)?;
    let token: SessionToken = response(&client, "POST", target, headers, body.into_bytes()).await?;
    if (token.token_type == remote::TokenType::Dpop) != bound
        || token.issued_token_type != remote::ACCESS_TOKEN
        || token.expires_in <= 0
    {
        return Err(Failure::Unsupported);
    }
    let mut entry = Saved {
        connection_revision: None,
        revision: 0,
        preferences: Default::default(),
        server_version: desc.server_version.clone(),
        ssh_targets: desc.ssh_targets.clone(),
        id: desc.environment_id,
        label: desc.label,
        paired_origin: invitation.origin.clone(),
        routes: Vec::new(),
        credential: Credential {
            connect: transport,
            proof_expires_at: bound
                .then(|| now().saturating_add(token.expires_in.saturating_mul(1000))),
            token: token.access_token,
            issuing_network: Some(reported_network(&invitation.origin, &desc.direct_endpoints)),
        },
        alternates: BTreeMap::new(),
    };
    entry.routes = routes(&entry, &desc.direct_endpoints, &entry.paired_origin);
    Ok(entry)
}

pub async fn save_pairing(issued: &Saved) -> Result<Saved, Failure> {
    let transport = issued.credential.connect.as_ref();
    loop {
        if let Some(transport) = transport {
            connect::owner(transport).await?;
        }
        let report = load_report().await?;
        let previous = report.entries.into_iter().find(|e| e.id == issued.id);
        let mut entry = issued.clone();
        if let Some(old) = &previous {
            entry.keep_pairing(old.clone())?;
        }
        let expected = previous
            .as_ref()
            .map(Saved::revision)
            .or_else(|| report.removed.get(&entry.id).copied());
        if catalog::save(expected, &mut entry, None).await? {
            return Ok(entry);
        }
        if report.invalid && previous.is_none() {
            return Err(Failure::Storage);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditFailure {
    Storage(Failure),
    InvalidParams,
    UnknownEnvironment,
    LearnedRoute,
    LastRoute,
}
impl From<Failure> for EditFailure {
    fn from(f: Failure) -> Self {
        Self::Storage(f)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn local_environment_id() -> Result<Option<String>, Failure> {
    let home = super::application_home().ok_or(Failure::Storage)?;
    match std::fs::read_to_string(home.join("environment-id")) {
        Ok(id) => Ok(Some(
            Uuid::parse_str(id.trim())
                .map_err(|_| Failure::Storage)?
                .to_string(),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Failure::Storage),
    }
}

pub fn order_pinned_first<T>(rows: &mut [T], pinned: impl Fn(&T) -> bool) {
    rows.sort_by_key(|row| !pinned(row));
}

pub enum CatalogEdit {
    Pinned(bool),
    Enabled(bool),
    SshAlias(Option<String>),
    Order(Vec<String>),
    RemoveRoute(String),
}

impl Saved {
    fn apply(&mut self, edit: &CatalogEdit) -> Result<(), EditFailure> {
        match edit {
            CatalogEdit::Pinned(pinned) => self.preferences.pinned = *pinned,
            CatalogEdit::Enabled(enabled) => self.preferences.enabled = *enabled,
            CatalogEdit::SshAlias(alias) => {
                let value = alias.as_deref().map(str::trim).filter(|s| !s.is_empty());
                if value.is_some_and(|s| {
                    s.starts_with('-')
                        || s.len() > 255
                        || s.chars().any(|c| {
                            c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#')
                        })
                }) {
                    return Err(EditFailure::InvalidParams);
                }
                self.preferences.ssh_alias = value.map(str::to_owned);
            }
            CatalogEdit::Order(order) => {
                let ids: std::collections::HashSet<_> = order.iter().collect();
                if order.len() != self.routes.len()
                    || ids.len() != order.len()
                    || self.routes.iter().any(|r| !ids.contains(&r.id))
                {
                    return Err(EditFailure::InvalidParams);
                }
                self.preferences.route_order = order.clone();
                self.routes
                    .sort_by_key(|r| order.iter().position(|id| id == &r.id));
            }
            CatalogEdit::RemoveRoute(id) => {
                let route = self
                    .routes
                    .iter()
                    .find(|r| &r.id == id)
                    .ok_or(EditFailure::InvalidParams)?;
                if route.learned {
                    return Err(EditFailure::LearnedRoute);
                }
                let next = self
                    .routes
                    .iter()
                    .find(|r| {
                        let issuer = r
                            .credential_origin
                            .as_deref()
                            .unwrap_or(&self.paired_origin);
                        !r.learned
                            && &r.id != id
                            && issuer != id
                            && self.credential_at(issuer).is_some()
                    })
                    .ok_or(EditFailure::LastRoute)?
                    .clone();
                let old_primary = self.paired_origin.clone();
                self.routes.retain(|r| {
                    &r.id != id && r.credential_origin.as_deref().unwrap_or(&old_primary) != id
                });
                if id == &old_primary {
                    let issuer = next.credential_origin.as_deref().unwrap_or(&next.origin);
                    self.credential = self.alternates.remove(issuer).ok_or(Failure::Storage)?;
                    self.paired_origin = issuer.into();
                }
                self.alternates.remove(id);
                self.preferences
                    .route_order
                    .retain(|s| self.routes.iter().any(|r| &r.id == s));
            }
        }
        Ok(())
    }
}
pub async fn edit(id: &str, edit: CatalogEdit) -> Result<Saved, EditFailure> {
    loop {
        let previous = load_report()
            .await?
            .entries
            .into_iter()
            .find(|e| e.id == id)
            .ok_or(EditFailure::UnknownEnvironment)?;
        let mut next = previous.clone();
        next.apply(&edit)?;
        let same_connection = if matches!(edit, CatalogEdit::Pinned(_)) {
            if next.preferences.pinned == previous.preferences.pinned {
                return Ok(previous);
            }
            Some(previous.connection_revision())
        } else {
            None
        };
        if catalog::save(Some(previous.revision), &mut next, same_connection).await? {
            return Ok(next);
        }
    }
}

pub async fn preview_code(host: &str, code: &str) -> Result<Invitation, Failure> {
    let host = host.trim();
    let origin = if host.contains("://") {
        host.to_owned()
    } else {
        format!("http://{host}")
    };
    let url = Url::parse(&origin).map_err(|_| Failure::InvalidLink)?;
    if url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || code.trim().is_empty()
    {
        return Err(Failure::InvalidLink);
    }
    let (link, _app) = pairing_links(&origin, code)?;
    preview(link.as_str()).await
}

fn reported_network(origin: &str, reported: &[DirectEndpoint]) -> RouteNetwork {
    let inferred = network(origin);
    if inferred == RouteNetwork::Loopback {
        return inferred;
    }
    reported
        .iter()
        .find(|endpoint| endpoint.http_base_url.trim_end_matches('/') == origin)
        .map_or(inferred, |endpoint| match endpoint.kind {
            Network::Tailnet => RouteNetwork::Tailnet,
            Network::Lan => inferred,
        })
}

fn routes(entry: &Saved, reported: &[DirectEndpoint], issuer: &str) -> Vec<Route> {
    let mut list: Vec<_> = entry
        .routes
        .iter()
        .filter(|route| !route.learned)
        .cloned()
        .collect();
    if !list.iter().any(|r| r.origin == entry.paired_origin) {
        list.insert(
            0,
            Route {
                connect: entry.credential.connect.is_some(),
                id: entry.paired_origin.clone(),
                origin: entry.paired_origin.clone(),
                network: reported_network(&entry.paired_origin, reported),
                learned: false,
                credential_origin: None,
            },
        );
    }
    for endpoint in reported {
        let Ok(url) = Url::parse(&endpoint.http_base_url) else {
            continue;
        };
        let Ok(origin) = base(&url) else { continue };
        if network(&origin) == RouteNetwork::Loopback || list.iter().any(|r| r.origin == origin) {
            continue;
        }
        let route = Route {
            connect: false,
            network: match endpoint.kind {
                Network::Lan => network(&origin),
                Network::Tailnet => RouteNetwork::Tailnet,
            },
            id: origin.clone(),
            origin,
            learned: true,
            credential_origin: Some(issuer.into()),
        };
        if entry.credential_for(&route).is_some() {
            list.push(route)
        }
    }
    list.sort_by_key(|r| {
        (
            entry
                .preferences
                .route_order
                .iter()
                .position(|id| id == &r.id)
                .unwrap_or(usize::MAX),
            r.connect,
            match r.network {
                RouteNetwork::Loopback => 0,
                RouteNetwork::Lan => 1,
                RouteNetwork::Tailnet | RouteNetwork::Vpn => 2,
                RouteNetwork::Public => 3,
            },
        )
    });
    list
}

#[cfg(not(target_arch = "wasm32"))]
async fn native_socket(url: &str) -> Result<Connection, Failure> {
    s1_transport::websocket::connect(url)
        .await
        .map_err(|e| match &e {
            s1_transport::websocket::Error::Http(reply) if reply.status().as_u16() == 426 => {
                let major = reply
                    .headers()
                    .get(remote::PROTOCOL_MAJOR)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse().ok());
                mismatch_failure(major)
            }
            s1_transport::websocket::Error::Http(reply) if reply.status().as_u16() == 409 => {
                Failure::IdentityMismatch
            }
            s1_transport::websocket::Error::Tls(_) => Failure::Tls,
            other => network_error(other),
        })
}

async fn dial_socket(
    client: &Http,
    entry: &Saved,
    route: &Route,
    hop: &mut Hop,
    maintenance: bool,
) -> Result<(Connection, String), Failure> {
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    let bound = credential.proof_expires_at.is_some();
    let target = format!("{}{}", route.origin, remote::RPC_TICKET);
    let scheme = if bound { "DPoP" } else { "Bearer" };
    let mut headers = vec![
        (
            "authorization".into(),
            format!("{scheme} {}", credential.token),
        ),
        (
            remote::PROTOCOL_MAJOR.into(),
            PROTOCOL_VERSION.major.to_string(),
        ),
        (remote::EXPECTED_ENVIRONMENT.into(), entry.id.clone()),
    ];
    if bound {
        headers.push((
            "dpop".into(),
            proof::sign("POST", &target, Some(&credential.token)).await?,
        ));
    }
    if maintenance {
        headers.push((remote::MAINTENANCE.into(), remote::MAINTENANCE_VALUE.into()));
    }
    *hop = Hop::Ticket;
    let ticket: Ticket = response(client, "POST", target, headers, vec![]).await?;
    use sha2::{Digest, Sha256};
    let namespace = format!("{:x}", Sha256::digest(ticket.ticket.as_bytes()));
    let mut url = Url::parse(&route.origin).map_err(|_| Failure::InvalidLink)?;
    url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| Failure::InvalidLink)?;
    url.set_path(remote::SOCKET);
    let dpop = if bound {
        Some(
            proof::sign(
                "GET",
                &format!("{}{}", route.origin, remote::SOCKET),
                Some(&ticket.ticket),
            )
            .await?,
        )
    } else {
        None
    };
    let query = UpgradeQuery {
        ws_ticket: ticket.ticket,
        dpop,
        protocol_major: Some(PROTOCOL_VERSION.major),
        environment_id: Some(entry.id.clone()),
        maintenance,
    };
    url.set_query(Some(
        &serde_urlencoded::to_string(query).map_err(|_| Failure::InvalidResponse)?,
    ));
    *hop = Hop::Socket;
    let conn = bounded(
        async {
            #[cfg(not(target_arch = "wasm32"))]
            {
                native_socket(url.as_str()).await
            }
            #[cfg(target_arch = "wasm32")]
            {
                client.socket(url.as_str()).await
            }
        },
        Duration::from_secs(15),
    )
    .await?;
    Ok((conn, namespace))
}

async fn dial(
    client: &Http,
    entry: &Saved,
    route: &Route,
    hop: &mut Hop,
    mut descriptor: Descriptor,
) -> Result<Lease, Failure> {
    let (mut conn, namespace) = dial_socket(client, entry, route, hop, false).await?;
    *hop = Hop::Hello;
    let hello = bounded(
        async {
            super::session::greet(
                &mut conn,
                "s1code",
                s1_protocol::update::VERSION,
                Some(&entry.id),
                PROTOCOL_VERSION,
            )
            .await
            .map_err(|error| hello_failure(&error))
        },
        Duration::from_secs(15),
    )
    .await?;
    *hop = Hop::Snapshot;
    let reply = bounded(snapshot(&mut conn), Duration::from_secs(75)).await?;
    if let Some(machine) = &hello.machine_label {
        descriptor.label = reply.settings.environment_label(machine).to_owned();
    }
    descriptor.server_version = Some(hello.daemon_version.clone());
    Ok(Lease {
        conn,
        hello,
        nonce: namespace,
        snapshot: reply,
        route: route.clone(),
        descriptor,
    })
}

fn major_mismatch(client: u16, daemon: u16) -> Option<Failure> {
    use std::cmp::Ordering;
    match daemon.cmp(&client) {
        Ordering::Less => Some(Failure::DaemonUpdateRequired),
        Ordering::Equal => None,
        Ordering::Greater => Some(Failure::ClientUpdateRequired),
    }
}

fn check_pairing_major(client: u16, daemon: u16) -> Result<(), Failure> {
    if major_mismatch(client, daemon) == Some(Failure::ClientUpdateRequired) {
        return Err(Failure::ClientUpdateRequired);
    }
    Ok(())
}

fn mismatch_failure(daemon: Option<u16>) -> Failure {
    daemon
        .and_then(|major| major_mismatch(PROTOCOL_VERSION.major, major))
        .unwrap_or(Failure::Unsupported)
}

pub(super) fn hello_failure(error: &RpcError) -> Failure {
    if error.code == ErrorCode::ProtocolMismatch {
        let major = error
            .params
            .get("local_major")
            .and_then(serde_json::Value::as_u64)
            .and_then(|major| u16::try_from(major).ok());
        mismatch_failure(major)
    } else if error.code == ErrorCode::InvalidParams {
        Failure::IdentityMismatch
    } else if error.code == ErrorCode::InsufficientScope {
        Failure::Permission
    } else {
        Failure::InvalidResponse
    }
}

async fn snapshot(conn: &mut Connection) -> Result<EnvSnapshot, Failure> {
    let request = Request::new::<EnvSubscribe>("initial-snapshot", &Empty {})
        .map_err(|_| Failure::InvalidResponse)?;
    conn.send_json(&request)
        .await
        .map_err(|_| Failure::EndpointUnavailable)?;
    let Some(ServerMessage::Response(reply)) = conn
        .recv_json()
        .await
        .map_err(|_| Failure::InvalidResponse)?
    else {
        return Err(Failure::EndpointUnavailable);
    };
    if reply.id != request.id {
        return Err(Failure::InvalidResponse);
    }
    if !reply.ok {
        return Err(
            if reply
                .error
                .as_ref()
                .is_some_and(|e| e.code == ErrorCode::InsufficientScope)
            {
                Failure::Permission
            } else {
                Failure::InvalidResponse
            },
        );
    }
    reply
        .decode::<EnvSubscribe>()
        .map_err(|_| Failure::InvalidResponse)
}
struct Lease {
    hello: s1_protocol::ops::HelloResult,
    conn: Connection,
    nonce: String,
    route: Route,
    descriptor: Descriptor,
    snapshot: EnvSnapshot,
}
async fn renew(client: &Http, entry: &mut Saved, route: &Route) -> Result<(), Failure> {
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    if let Some(transport) = &credential.connect {
        connect::owner(transport).await?;
    }
    if !credential
        .proof_expires_at
        .is_some_and(|t| t <= now() + 60_000)
    {
        return Ok(());
    }
    let updated = if let Some(transport) = &credential.connect {
        let account = account::Storage::local()?.active().await?;
        if !transport.belongs_to(&account.config.relay, &account.generation) {
            return Err(Failure::Authentication);
        }
        let issued = account.connect(&entry.id, "S1 Connect".into()).await?;
        if issued.paired_origin
            != route
                .credential_origin
                .as_deref()
                .unwrap_or(&entry.paired_origin)
        {
            return Err(Failure::IdentityMismatch);
        }
        issued.credential
    } else {
        renew_direct(client, route, credential).await?
    };
    let previous = entry.clone();
    let issuer = route
        .credential_origin
        .as_deref()
        .unwrap_or(&entry.paired_origin);
    let credential = if issuer == entry.paired_origin {
        &mut entry.credential
    } else {
        entry.alternates.get_mut(issuer).ok_or(Failure::Storage)?
    };
    *credential = updated;
    if !catalog::persist(Some(&previous), entry).await? {
        *entry = load()
            .await?
            .into_iter()
            .find(|e| e.id == previous.id)
            .ok_or(Failure::Storage)?;
        return Err(Failure::EndpointUnavailable);
    }
    Ok(())
}

async fn renew_direct(
    client: &Http,
    route: &Route,
    credential: &Credential,
) -> Result<Credential, Failure> {
    let target = format!("{}{}", route.origin, remote::TOKEN);
    let signed = proof::sign("POST", &target, None).await?;
    let body = Exchange {
        grant_type: remote::EXCHANGE.into(),
        subject_token: credential.token.clone(),
        subject_token_type: remote::ACCESS_TOKEN.into(),
        requested_token_type: remote::ACCESS_TOKEN.into(),
        client_label: None,
        scope: None,
    };
    let token: SessionToken = response(
        client,
        "POST",
        target,
        vec![
            ("dpop".into(), signed),
            (
                "content-type".into(),
                "application/x-www-form-urlencoded".into(),
            ),
        ],
        serde_urlencoded::to_string(body)
            .map_err(|_| Failure::InvalidResponse)?
            .into_bytes(),
    )
    .await?;
    if token.token_type != remote::TokenType::Dpop
        || token.issued_token_type != remote::ACCESS_TOKEN
        || token.expires_in <= 0
    {
        return Err(Failure::InvalidResponse);
    }
    Ok(Credential {
        token: token.access_token,
        proof_expires_at: Some(now().saturating_add(token.expires_in.saturating_mul(1000))),
        ..credential.clone()
    })
}

async fn open(
    entry: &mut Saved,
    status: &mut Status,
    recovery: &mut Option<Route>,
    recovering: bool,
) -> Result<Lease, Failure> {
    let client = http()?;
    let candidates = entry.routes.clone();
    let mut probes = FuturesUnordered::new();
    for (i, route) in candidates
        .iter()
        .enumerate()
        .filter(|(_, route)| entry.credential_for(route).is_some())
    {
        let client = &client;
        let cloud = entry
            .credential_for(route)
            .and_then(|c| c.connect.clone())
            .filter(|_| route.connect);
        let id = entry.id.clone();
        probes.push(async move {
            let checked = connect::probe(client, &route.origin, cloud.as_ref(), &id).await;
            (i, checked)
        });
    }
    let mut ready = BTreeMap::<usize, Descriptor>::new();
    let mut preferred_pending = true;
    let head_start = delay(Duration::from_millis(500)).fuse();
    futures::pin_mut!(head_start);
    let mut failure = Failure::EndpointUnavailable;
    let mut older = BTreeMap::new();
    let mut newer = None;
    while !probes.is_empty() || !ready.is_empty() {
        if !ready.is_empty() && (!preferred_pending || probes.is_empty()) {
            let Some((i, desc)) = ready.pop_first() else {
                continue;
            };
            let route = &candidates[i];
            let mut hop = Hop::Discovery;
            let server_version = desc.server_version.clone();
            match open_route(&client, entry, route, &mut hop, desc).await {
                Ok(lease) => {
                    status.route_outcome(route, Hop::Live, None);
                    return Ok(lease);
                }
                Err(error) => {
                    if error == Failure::DaemonUpdateRequired {
                        older.insert(i, (hop, server_version));
                    } else if error == Failure::ClientUpdateRequired {
                        newer = Some((hop, server_version));
                    }
                    failure = error;
                    status.route_outcome(route, hop, Some(error));
                    continue;
                }
            }
        }
        tokio::select! {
            _ = &mut head_start, if preferred_pending => preferred_pending = false,
            Some((i, checked)) = probes.next() => {
                if i == 0 { preferred_pending = false; }
                let checked = checked.and_then(|desc| {
                    if desc.environment_id == entry.id { Ok(desc) } else { Err(Failure::IdentityMismatch) }
                });
                match checked {
                    Ok(desc) => { ready.insert(i, desc); }
                    Err(error) => {
                        if error == Failure::ClientUpdateRequired {
                            newer = Some((Hop::Discovery, None));
                        }
                        status.outcomes.insert(candidates[i].id.clone(), RouteOutcome { hop: Hop::Discovery, failure: Some(error) });
                        if status.failed_hop.is_none() || failure == Failure::IdentityMismatch {
                            failure = error;
                            status.failed_hop = Some(Hop::Discovery);
                        }
                    }
                }
            }
        }
    }
    if let Some((hop, version)) = newer {
        status.failed_hop = Some(hop);
        status.server_version = version;
        return Err(Failure::ClientUpdateRequired);
    }
    if let Some((_, (hop, version))) = older.first_key_value() {
        status.failed_hop = Some(*hop);
        status.server_version.clone_from(version);
        let failure = if recovering {
            Failure::DaemonUpdateRequired
        } else {
            maintenance::diagnose(
                &client,
                entry,
                older.keys().map(|&i| &candidates[i]),
                status,
                recovery,
            )
            .await
        };
        return Err(failure);
    }
    Err(failure)
}

async fn open_route(
    client: &Http,
    entry: &mut Saved,
    route: &Route,
    hop: &mut Hop,
    descriptor: Descriptor,
) -> Result<Lease, Failure> {
    if let Some(error) = major_mismatch(PROTOCOL_VERSION.major, descriptor.protocol_version.major) {
        return Err(error);
    }
    *hop = Hop::Ticket;
    renew(client, entry, route).await?;
    dial(client, entry, route, hop, descriptor).await
}

#[cfg(target_arch = "wasm32")]
pub(super) fn now() -> i64 {
    web::host().map(|h| h.now()).unwrap_or_default()
}
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn jitter(id: &str, failures: u32) -> u32 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    (id, now(), failures).hash(&mut hash);
    hash.finish() as u32
}
fn backoff(failures: u32, random: u32) -> Duration {
    let ceiling = (1000u64 << failures.saturating_add(1).min(9)).min(300_000);
    Duration::from_millis(
        ceiling / 2
            + (u64::from(random) * (ceiling / 2) + u64::from(u32::MAX) / 2) / u64::from(u32::MAX),
    )
}

#[derive(Clone, Copy)]
pub struct Wake {
    pub revision: u64,
    pub restart: u64,
    pub online: bool,
}
impl Default for Wake {
    fn default() -> Self {
        Self {
            revision: 0,
            restart: 0,
            online: true,
        }
    }
}
impl Wake {
    pub fn nudge(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn restart(&mut self) {
        self.restart = self.restart.wrapping_add(1);
        self.nudge();
    }
}

async fn restart_requested(wake: &mut watch::Receiver<Wake>) -> bool {
    let seen = wake.borrow().restart;
    wake.wait_for(|next| next.restart != seen || !next.online)
        .await
        .is_ok()
}

fn learn(entry: &mut Saved, desc: &Descriptor, route: &Route) {
    let issuer = route
        .credential_origin
        .as_deref()
        .unwrap_or(&entry.paired_origin);
    entry.routes = routes(entry, &desc.direct_endpoints, issuer);
    entry.label = desc.label.clone();
    entry.ssh_targets = desc.ssh_targets.clone();
    if desc.server_version.is_some() {
        entry.server_version.clone_from(&desc.server_version);
    }
}
fn connected(status: &mut Status, entry: &Saved, route: &Route) {
    status.revision = entry.connection_revision();
    let base = entry.status();
    status.routes = base.routes;
    status.label = base.label;
    status.advertised_label = base.advertised_label;
    status.preferences = base.preferences;
    status.server_version = base.server_version;
    status.ssh_targets = base.ssh_targets;
    status.phase = Phase::Connected;
    status.attempt = 0;
    status.retry_at = None;
    status.maintenance = None;
    status.active_route = Some(route.id.clone());
    status.failure = None;
    status.failed_hop = None;
}
const PROBE_INTERVAL: Duration = Duration::from_secs(20);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const RESUME_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_MISSES: u32 = 2;
const ROUTE_CHECK_TIMEOUT: Duration = Duration::from_millis(2500);
const BETTER_ROUTE_INTERVAL_MS: i64 = 60_000;
const BETTER_ROUTE_COOLDOWN_MS: i64 = 300_000;

struct Liveness<'a> {
    handle: &'a super::SessionHandle,
    descriptor_changed: &'a tokio::sync::Notify,
    last_inbound: &'a std::sync::atomic::AtomicI64,
}

enum Probed {
    Described(Box<Descriptor>),
    Busy,
    Silent,
}

impl Liveness<'_> {
    async fn probe(
        &self,
        client: &Http,
        route: &Route,
        limit: Duration,
    ) -> Result<Probed, Failure> {
        let asked = now();
        let described = bounded(
            async {
                match self.handle.request::<EnvironmentDescribe>(&Empty {}).await {
                    Ok(d) => Ok(d),
                    Err(e) if e.code == ErrorCode::UnknownOp => {
                        descriptor(client, &route.origin).await
                    }
                    Err(_) => Err(Failure::EndpointUnavailable),
                }
            },
            limit,
        )
        .await;
        match described {
            Ok(desc) => Ok(Probed::Described(Box::new(desc))),
            Err(Failure::IdentityMismatch) => Err(Failure::IdentityMismatch),
            Err(_) if self.last_inbound.load(std::sync::atomic::Ordering::Acquire) > asked => {
                Ok(Probed::Busy)
            }
            Err(_) => Ok(Probed::Silent),
        }
    }
}

enum Upgrade {
    Unneeded,
    Unreachable,
    Refused,
    Ready(Box<Lease>),
}

async fn better_route(client: &Http, entry: &mut Saved, route: &Route) -> Upgrade {
    let Some(preferred) = entry.routes.first().filter(|p| p.id != route.id).cloned() else {
        return Upgrade::Unneeded;
    };
    let checked = bounded(descriptor(client, &preferred.origin), ROUTE_CHECK_TIMEOUT).await;
    let Some(desc) = checked.ok().filter(|desc| desc.environment_id == entry.id) else {
        return Upgrade::Unreachable;
    };
    if renew(client, entry, &preferred).await.is_err() {
        return Upgrade::Refused;
    }
    match dial(client, entry, &preferred, &mut Hop::Ticket, desc).await {
        Ok(lease) => Upgrade::Ready(Box::new(lease)),
        Err(_) => Upgrade::Refused,
    }
}

async fn monitor(
    session: Liveness<'_>,
    wake: &mut watch::Receiver<Wake>,
    entry: &mut Saved,
    persisted: &mut Saved,
    route: &Route,
    status: &mut Status,
    updates: &mpsc::Sender<Update>,
) -> Result<Option<Lease>, Failure> {
    let mut misses = 0;
    let mut next_route_check = now() + BETTER_ROUTE_INTERVAL_MS;
    let mut restarts = wake.borrow().restart;
    loop {
        let dirty = entry.routes != persisted.routes
            || entry.label != persisted.label
            || entry.ssh_targets != persisted.ssh_targets
            || entry.server_version != persisted.server_version
            || entry.revision != persisted.revision;
        let mut wait = PROBE_INTERVAL;
        if dirty {
            let mut candidate = entry.clone();
            match catalog::persist(Some(persisted), &mut candidate).await {
                Ok(true) => {
                    *persisted = candidate.clone();
                    *entry = candidate
                }
                Ok(false) => {
                    if let Some(current) = load_report()
                        .await?
                        .entries
                        .into_iter()
                        .find(|r| r.id == entry.id)
                    {
                        if !current.preferences.enabled {
                            return Ok(None);
                        }
                        *persisted = current.clone();
                        *entry = current;
                    } else if persisted.revision > 0 {
                        return Ok(None);
                    }
                }
                Err(_) => wait = Duration::from_secs(1),
            }
        }
        let mut limit = PROBE_TIMEOUT;
        let mut allowed = PROBE_MISSES;
        if misses == 0 {
            tokio::select! {
                _ = session.descriptor_changed.notified() => (),
                _ = delay(wait) => (),
                r = wake.changed() => {
                    if r.is_err() { return Ok(None) }
                    allowed = 1;
                    let seen = wake.borrow().restart;
                    if std::mem::replace(&mut restarts, seen) != seen {
                        limit = RESUME_PROBE_TIMEOUT;
                    }
                    next_route_check = now();
                }
            }
        }
        if let Some(transport) = entry.credential_for(route).and_then(|c| c.connect.as_ref()) {
            connect::owner(transport).await?;
        }
        let client = http()?;
        match session.probe(&client, route, limit).await? {
            Probed::Described(desc) => {
                misses = 0;
                if desc.environment_id != entry.id {
                    return Err(Failure::IdentityMismatch);
                }
                learn(entry, &desc, route);
                connected(status, entry, route);
                if updates.send(Update::Remote(status.clone())).await.is_err() {
                    return Ok(None);
                }
            }
            Probed::Busy => misses = 0,
            Probed::Silent => {
                misses += 1;
                if misses >= allowed {
                    return Err(Failure::Timeout);
                }
                drop_idle_connections();
                continue;
            }
        }
        if now() >= next_route_check {
            next_route_check = now()
                + match better_route(&client, entry, route).await {
                    Upgrade::Ready(lease) => return Ok(Some(*lease)),
                    Upgrade::Refused => BETTER_ROUTE_COOLDOWN_MS,
                    Upgrade::Unneeded | Upgrade::Unreachable => BETTER_ROUTE_INTERVAL_MS,
                };
        }
        if let Err(failure) = renew(&client, entry, route).await {
            journal::note(&entry.id, format_args!("renewal failed failure={failure}"));
        }
    }
}

fn retry_delay(
    failure: Failure,
    quick: bool,
    failures: u32,
    id: &str,
    recovering: bool,
) -> (bool, Duration) {
    let blocked = matches!(
        failure,
        Failure::Authentication
            | Failure::Permission
            | Failure::Unsupported
            | Failure::ClientUpdateRequired
            | Failure::DaemonUpdateRequired
            | Failure::IdentityMismatch
            | Failure::InvalidLink
    );
    let wait = if quick {
        Duration::from_millis(125 + u64::from(jitter(id, failures)) % 126)
    } else {
        backoff(failures, jitter(id, failures))
    };
    if recovering && failure != Failure::ClientUpdateRequired {
        (false, wait.min(Duration::from_secs(5)))
    } else {
        (blocked, wait)
    }
}
async fn wait_for_network(
    wake: &mut watch::Receiver<Wake>,
    status: &mut Status,
    updates: &mpsc::Sender<Update>,
    inbox: &mut SessionInbox,
    watched: &mut Watched,
    failures: &mut u32,
) -> bool {
    if !wake.borrow().online {
        status.phase = Phase::Offline;
        status.maintenance = None;
        status.active_route = None;
        status.retry_at = None;
        status.failure = Some(Failure::EndpointUnavailable);
        if updates.send(Update::Remote(status.clone())).await.is_err() {
            return false;
        }
        loop {
            tokio::select! {
                changed = wake.changed() => {
                    if changed.is_err() { return false }
                    if wake.borrow().online { break }
                }
                closed = inbox.disconnected(watched) => if closed { return false },
            }
        }
        *failures = 0;
    }
    true
}
enum Retry {
    After(Duration),
    WhenWoken,
}

async fn retry_or_wake(
    wait: Retry,
    wake: &mut watch::Receiver<Wake>,
    inbox: &mut SessionInbox,
    watched: &mut Watched,
    failures: &mut u32,
) -> bool {
    let (blocked, wait) = match wait {
        Retry::After(wait) => (false, wait),
        Retry::WhenWoken => (true, Duration::ZERO),
    };
    let pause = delay(wait);
    tokio::pin!(pause);
    loop {
        tokio::select! {
            _=&mut pause,if !blocked=>break,
            changed=wake.changed()=>{if changed.is_err(){return false}*failures=0;break},
            closed=inbox.disconnected(watched)=>if closed{return false}
        }
    }
    true
}
impl Lease {
    fn start(self, entry: &mut Saved, inbox: &SessionInbox, status: &mut Status) -> (Wire, Route) {
        let Lease {
            conn,
            nonce,
            route,
            descriptor,
            hello,
            snapshot,
        } = self;
        learn(entry, &descriptor, &route);
        let mut wire = Wire::new(conn);
        status.rename_access = RenameAccess::connected(&hello);
        status.hello = Some(std::sync::Arc::new(hello));
        status.connection_epoch += 1;
        wire.initial = Some(snapshot);
        inbox.attach(&mut wire);
        inbox.set_namespace(nonce);
        connected(status, entry, &route);
        wire.remote_status = Some(status.clone());
        (wire, route)
    }
}
fn live_failure(result: Outcome, status: &mut Status, route: &Route) -> Option<Failure> {
    let failure = match result {
        Outcome::Closed => return None,
        Outcome::Failed(OfflineReason::Rejected(ErrorCode::InsufficientScope)) => {
            Failure::Permission
        }
        Outcome::Failed(_) => status
            .outcomes
            .get(&route.id)
            .and_then(|o| o.failure)
            .unwrap_or(Failure::EndpointUnavailable),
    };
    status.failed_hop = Some(Hop::Live);
    status.outcomes.insert(
        route.id.clone(),
        RouteOutcome {
            hop: Hop::Live,
            failure: Some(failure),
        },
    );
    Some(failure)
}
struct Supervised {
    entry: Saved,
    persisted: Saved,
    status: Status,
    inbox: SessionInbox,
    updates: mpsc::Sender<Update>,
    wake: watch::Receiver<Wake>,
    watched: Watched,
    failures: u32,
}

enum Attempt {
    Opened(Box<Lease>),
    Failed(Failure),
    Restarted,
    Closed,
}

enum Ended {
    Lost { failure: Failure, quick: bool },
    Switched(Box<Lease>),
    Closed,
}

impl Supervised {
    async fn attempt(&mut self, recovery: &mut Option<Route>, recovering: bool) -> Attempt {
        if !wait_for_network(
            &mut self.wake,
            &mut self.status,
            &self.updates,
            &mut self.inbox,
            &mut self.watched,
            &mut self.failures,
        )
        .await
        {
            return Attempt::Closed;
        }
        self.status.connecting();
        if self
            .updates
            .send(Update::Remote(self.status.clone()))
            .await
            .is_err()
        {
            return Attempt::Closed;
        }
        let nudges = self.wake.borrow().revision;
        let opened = tokio::select! {
            opened = open(&mut self.entry, &mut self.status, recovery, recovering) => opened,
            restart = restart_requested(&mut self.wake) => {
                if !restart {
                    return Attempt::Closed;
                }
                self.status.attempt = self.status.attempt.saturating_sub(1);
                return Attempt::Restarted;
            }
        };
        match opened {
            Ok(lease) => Attempt::Opened(Box::new(lease)),
            Err(failure) => {
                journal::note(
                    &self.entry.id,
                    format_args!(
                        "attempt failed hop={:?} failure={failure}",
                        self.status.failed_hop
                    ),
                );
                if self.wake.borrow().revision != nudges {
                    self.failures = 0;
                }
                Attempt::Failed(failure)
            }
        }
    }

    async fn hold(&mut self, lease: Lease) -> Ended {
        let (mut wire, route) = lease.start(&mut self.entry, &self.inbox, &mut self.status);
        journal::note(
            &self.entry.id,
            format_args!("connected route={}", route.origin),
        );
        let Some(handle) = self.inbox.probe_handle() else {
            return Ended::Closed;
        };
        let changed = wire.descriptor_changed.clone();
        let seen = wire.last_inbound.clone();
        let liveness = Liveness {
            handle: &handle,
            descriptor_changed: &changed,
            last_inbound: &seen,
        };
        let result = tokio::select! {
            outcome = wire.serve(&mut self.inbox, &self.updates, &mut self.watched) => outcome,
            check = monitor(
                liveness,
                &mut self.wake,
                &mut self.entry,
                &mut self.persisted,
                &route,
                &mut self.status,
                &self.updates,
            ) => match check {
                Ok(Some(replacement)) => {
                    journal::note(
                        &self.entry.id,
                        format_args!("switching route to={}", replacement.route.origin),
                    );
                    return Ended::Switched(Box::new(replacement));
                }
                Ok(None) => return Ended::Closed,
                Err(error) => {
                    self.status.outcomes.insert(
                        route.id.clone(),
                        RouteOutcome {
                            hop: Hop::Live,
                            failure: Some(error),
                        },
                    );
                    Outcome::Failed(OfflineReason::Disconnected)
                }
            },
        };
        if wire
            .online_since
            .is_some_and(|start| now().saturating_sub(start) >= 30_000)
        {
            self.failures = 0
        }
        let quick = wire.reached_online && self.failures == 0;
        let Some(failure) = live_failure(result, &mut self.status, &route) else {
            return Ended::Closed;
        };
        journal::note(
            &self.entry.id,
            format_args!("lost route={} failure={failure}", route.origin),
        );
        Ended::Lost { failure, quick }
    }

    async fn pause(&mut self, failure: Failure, quick: bool, recovering: bool) -> Option<Retry> {
        drop_idle_connections();
        let (blocked, wait) =
            retry_delay(failure, quick, self.failures, &self.entry.id, recovering);
        self.failures = self.failures.saturating_add(1);
        self.status.retrying(failure, blocked, wait);
        if quick && !blocked {
            self.status.failure = None;
            self.status.failed_hop = None;
            self.status.retry_at = None;
        }
        self.updates
            .send(Update::Remote(self.status.clone()))
            .await
            .ok()?;
        Some(if blocked {
            Retry::WhenWoken
        } else {
            Retry::After(wait)
        })
    }
}

pub async fn supervise(
    entry: Saved,
    inbox: SessionInbox,
    updates: mpsc::Sender<Update>,
    wake: watch::Receiver<Wake>,
) {
    let mut link = Supervised {
        status: entry.status(),
        persisted: entry.clone(),
        entry,
        inbox,
        updates,
        wake,
        watched: Watched::new(),
        failures: 0,
    };
    let mut promoted: Option<Box<Lease>> = None;
    let mut restart_deadline = 0;
    loop {
        let recovering = now() < restart_deadline;
        let mut recovery = None;
        let lease = match promoted.take() {
            Some(lease) => Ok(lease),
            None => match link.attempt(&mut recovery, recovering).await {
                Attempt::Opened(lease) => Ok(lease),
                Attempt::Failed(failure) => Err(failure),
                Attempt::Restarted => continue,
                Attempt::Closed => return,
            },
        };
        let (failure, quick) = match lease {
            Ok(lease) => {
                restart_deadline = 0;
                match link.hold(*lease).await {
                    Ended::Lost { failure, quick } => (failure, quick),
                    Ended::Switched(replacement) => {
                        promoted = Some(replacement);
                        continue;
                    }
                    Ended::Closed => return,
                }
            }
            Err(failure) => (failure, false),
        };
        let Some(wait) = link.pause(failure, quick, recovering).await else {
            return;
        };
        if let Some(route) = recovery {
            match maintenance::wait(
                &mut link.entry,
                &route,
                &mut link.wake,
                &mut link.inbox,
                &mut link.watched,
            )
            .await
            {
                maintenance::Next::Closed => return,
                maintenance::Next::Wake => link.failures = 0,
                maintenance::Next::Restarting => {
                    restart_deadline = now() + crate::updates::RECONNECT_TIMEOUT.as_millis() as i64;
                    link.failures = 0;
                }
            }
            continue;
        }
        if !retry_or_wake(
            wait,
            &mut link.wake,
            &mut link.inbox,
            &mut link.watched,
            &mut link.failures,
        )
        .await
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_and_same_origin_browser_invites_reach_the_same_preview() {
        let (link, app) = pairing_links("https://host.invalid", "T3-CODE").unwrap();
        let (cold, clean) = incoming_pairing(app.as_str()).unwrap();
        assert_eq!(parse(&cold).unwrap(), parse(link.as_str()).unwrap());
        assert!(clean.is_none());
        let (web, clean) = incoming_pairing("https://host.invalid/#token=T3-CODE").unwrap();
        assert_eq!(parse(&web).unwrap(), parse(link.as_str()).unwrap());
        assert_eq!(clean.as_deref(), Some("https://host.invalid/"));
        assert!(incoming_pairing("https://host.invalid/").is_none());
        assert!(incoming_pairing("s1code://").is_none());
        assert!(incoming_pairing("s1code://open").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_peer_has_separate_snapshot_and_live_deadlines() {
        let (client, _peer) = tokio::io::duplex(4096);
        let mut conn = Connection::new(client);
        assert!(matches!(
            bounded(snapshot(&mut conn), Duration::from_secs(75)).await,
            Err(Failure::Timeout)
        ));
        let mut entry:Saved=serde_json::from_value(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Host","paired_origin":"https://host.invalid","token":"unit",
            "routes":[{"id":"https://host.invalid","origin":"https://host.invalid","network":"public"}]
        })).unwrap();
        let mut status = entry.status();
        let mut persisted = entry.clone();
        let (handle, inbox) = super::super::remote_channel();
        inbox
            .generation
            .as_ref()
            .unwrap()
            .store(1, std::sync::atomic::Ordering::Release);
        let (_wake, mut wake) = watch::channel(Wake::default());
        let (updates, _rx) = mpsc::channel(1);
        let route = entry.routes[0].clone();
        assert!(matches!(
            monitor(
                Liveness {
                    handle: &handle,
                    descriptor_changed: &tokio::sync::Notify::new(),
                    last_inbound: &std::sync::atomic::AtomicI64::new(0),
                },
                &mut wake,
                &mut entry,
                &mut persisted,
                &route,
                &mut status,
                &updates
            )
            .await,
            Err(Failure::Timeout)
        ));

        let (network, mut offline) = watch::channel(Wake {
            online: false,
            revision: 1,
            restart: 0,
        });
        let (_session, mut inbox) = super::super::remote_channel();
        let (updates, mut rx) = mpsc::channel(1);
        status.maintenance = Some(ProtocolMismatchData {
            daemon_version: "1.0.0".into(),
            protocol_version: ProtocolVersion { major: 0, minor: 0 },
            update: Default::default(),
        });
        let mut watched = Watched::new();
        let mut failures = 0;
        let waiting = wait_for_network(
            &mut offline,
            &mut status,
            &updates,
            &mut inbox,
            &mut watched,
            &mut failures,
        );
        let observe = async {
            let Some(Update::Remote(offline)) = rx.recv().await else {
                panic!("expected offline status");
            };
            assert!(offline.maintenance.is_none());
            drop(network);
        };
        assert!(!tokio::join!(waiting, observe).0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_socket_that_still_receives_frames_is_not_declared_dead() {
        let mut entry:Saved=serde_json::from_value(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Host","paired_origin":"https://host.invalid","token":"unit",
            "routes":[{"id":"https://host.invalid","origin":"https://host.invalid","network":"public"}]
        })).unwrap();
        let mut status = entry.status();
        let mut persisted = entry.clone();
        let (handle, inbox) = super::super::remote_channel();
        inbox
            .generation
            .as_ref()
            .unwrap()
            .store(1, std::sync::atomic::Ordering::Release);
        let (_wake, mut wake) = watch::channel(Wake::default());
        let (updates, _rx) = mpsc::channel(1);
        let route = entry.routes[0].clone();
        let busy = std::sync::atomic::AtomicI64::new(i64::MAX);
        let unchanged = tokio::sync::Notify::new();
        let watching = monitor(
            Liveness {
                handle: &handle,
                descriptor_changed: &unchanged,
                last_inbound: &busy,
            },
            &mut wake,
            &mut entry,
            &mut persisted,
            &route,
            &mut status,
            &updates,
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(600), watching)
                .await
                .is_err()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_restart_or_going_offline_interrupts_an_attempt() {
        let (owner, mut wake) = watch::channel(Wake::default());
        owner.send_modify(Wake::nudge);
        assert!(
            tokio::time::timeout(Duration::from_secs(60), restart_requested(&mut wake))
                .await
                .is_err()
        );
        let (interrupted, ()) = tokio::join!(restart_requested(&mut wake), async {
            owner.send_modify(Wake::restart)
        });
        assert!(interrupted);
        let (interrupted, ()) = tokio::join!(restart_requested(&mut wake), async {
            owner.send_modify(|wake| wake.online = false)
        });
        assert!(interrupted);
    }

    #[test]
    fn a_new_connection_clears_the_retry_counters() {
        let entry:Saved=serde_json::from_value(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Host","paired_origin":"https://host.invalid","token":"unit",
            "routes":[{"id":"https://host.invalid","origin":"https://host.invalid","network":"public"}]
        })).unwrap();
        let mut status = entry.status();
        status.connecting();
        status.retrying(Failure::Timeout, false, Duration::from_secs(4));
        status.connecting();
        assert_eq!(status.attempt, 2);
        connected(&mut status, &entry, &entry.routes[0]);
        assert_eq!(
            (status.attempt, status.retry_at, status.failure),
            (0, None, None)
        );
    }

    #[tokio::test]
    async fn renaming_on_an_old_host_or_without_authority_never_writes_settings() {
        let old: s1_protocol::ops::HelloResult = serde_json::from_value(serde_json::json!({
            "daemon_name": "Old host", "daemon_version":"0", "version": PROTOCOL_VERSION
        }))
        .unwrap();
        for (access, expected) in [
            (RenameAccess::connected(&old), ErrorCode::UnknownOp),
            (RenameAccess::NoSettingsWrite, ErrorCode::InsufficientScope),
            (RenameAccess::NotConnected, ErrorCode::Disconnected),
        ] {
            assert_eq!(
                access
                    .rename("New name".into(), async |_| panic!("sent a blocked rename"))
                    .await
                    .unwrap_err()
                    .code,
                expected
            );
        }
    }

    #[test]
    fn pins_preserve_each_groups_existing_order() {
        let mut rows = [(3, false), (4, true), (2, false), (1, true)];
        order_pinned_first(&mut rows, |r| r.1);
        assert_eq!(rows, [(4, true), (1, true), (3, false), (2, false)]);
    }

    #[test]
    fn editing_routes_preserves_preference_and_separate_credentials() {
        let make = |origin: &str, token: &str| {
            serde_json::from_value::<Saved>(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Advertised","paired_origin":origin,"token":token,
            "routes":[{"id":origin,"origin":origin,"network":"public"}]
        })).unwrap()
        };
        let mut entry = make("https://one.invalid", "first");
        entry
            .keep_pairing(make("https://two.invalid", "second"))
            .unwrap();
        entry.apply(&CatalogEdit::Pinned(true)).unwrap();
        entry
            .apply(&CatalogEdit::Order(vec![
                "https://two.invalid".into(),
                "https://one.invalid".into(),
            ]))
            .unwrap();
        assert!(entry.status().preferences.pinned);
        assert_eq!(entry.status().label, "Advertised");
        assert_eq!(entry.status().advertised_label, "Advertised");
        assert_eq!(
            entry.credential_for(&entry.routes[0]).unwrap().token,
            "second"
        );
        entry
            .apply(&CatalogEdit::RemoveRoute("https://one.invalid".into()))
            .unwrap();
        entry.validate().unwrap();
        assert_eq!(
            entry.credential_for(&entry.routes[0]).unwrap().token,
            "second"
        );
        assert!(
            entry
                .apply(&CatalogEdit::RemoveRoute("https://two.invalid".into()))
                .is_err()
        );
    }

    #[test]
    fn legacy_catalog_obeys_issuing_transport_before_dial() {
        let saved: Saved = serde_json::from_value(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77", "label":"Host",
            "paired_origin":"http://100.65.5.2", "token":"fixture",
            "routes":[
                {"id":"http://100.65.5.2","origin":"http://100.65.5.2","network":"tailnet"},
                {"id":"http://192.168.1.8","origin":"http://192.168.1.8","network":"lan","learned":true}
            ]
        })).unwrap();
        saved.validate().unwrap();
        assert!(saved.credential_for(&saved.routes[0]).is_some());
        assert_eq!(network("http://[::ffff:127.0.0.1]"), RouteNetwork::Loopback);
        assert_eq!(network("http://[fd7a:115c:a1e0::5]"), RouteNetwork::Tailnet);
        assert_eq!(network("http://100.70.0.1"), RouteNetwork::Vpn);
        assert!(saved.credential_for(&saved.routes[1]).is_none());
        let mut unclassified = saved;
        unclassified.routes[0].network = RouteNetwork::Lan;
        assert!(
            unclassified
                .credential_for(&unclassified.routes[1])
                .is_none()
        );
    }

    #[test]
    fn independently_paired_direct_and_connect_routes_keep_their_credential_provenance() {
        let id = "fae55131-29bc-4927-b737-fff6dd256c77";
        let saved = |origin: &str, token: &str| {
            serde_json::from_value::<Saved>(serde_json::json!({
                "id":id,"label":"Host","paired_origin":origin,"token":token,
                "routes":[{"id":origin,"origin":origin,"network":"public"}]
            }))
            .unwrap()
        };
        let direct = saved("https://host.example", "direct-token");
        let mut cloud = saved("https://tunnel.example", "connect-token");
        cloud.credential.connect = Some(s1_transport::ConnectTransport {
            relay: "https://relay.example".into(),
            account_generation: "first-login".into(),
        });
        cloud.routes[0].connect = true;
        cloud.keep_pairing(direct).unwrap();
        let routes = routes(&cloud, &[], &cloud.paired_origin);
        assert_eq!(routes.len(), 2);
        assert!(!routes[0].connect);
        assert_eq!(
            cloud.credential_for(&routes[0]).unwrap().token,
            "direct-token"
        );
        assert!(routes[1].connect);
        assert_eq!(
            cloud.credential_for(&routes[1]).unwrap().token,
            "connect-token"
        );
    }

    #[test]
    fn routes_respect_credential_origin_and_jitter_ceiling() {
        let e = Saved {
            connection_revision: None,
            revision: 0,
            preferences: Default::default(),
            server_version: None,
            ssh_targets: vec![],
            id: "fae55131-29bc-4927-b737-fff6dd256c77".into(),
            label: "Host".into(),
            paired_origin: "https://host.example".into(),
            routes: vec![],
            credential: Credential {
                connect: None,
                proof_expires_at: None,
                token: "test".into(),
                issuing_network: None,
            },
            alternates: BTreeMap::new(),
        };
        let mut endpoints = vec![DirectEndpoint {
            kind: Network::Lan,
            http_base_url: "http://192.168.1.8".into(),
        }];
        assert_eq!(routes(&e, &endpoints, &e.paired_origin).len(), 1);
        for origin in [
            "http://127.0.0.1",
            "http://host.example.ts.net",
            "http://100.65.5.2",
        ] {
            let mut local = e.clone();
            local.paired_origin = origin.into();
            let mut reported = endpoints.clone();
            reported.push(DirectEndpoint {
                kind: Network::Tailnet,
                http_base_url: origin.into(),
            });
            local.credential.issuing_network = Some(reported_network(origin, &reported));
            assert_eq!(routes(&local, &reported, origin).len(), 1, "{origin}");
        }
        endpoints[0].kind = Network::Tailnet;
        endpoints.push(endpoints[0].clone());
        assert_eq!(routes(&e, &endpoints, &e.paired_origin).len(), 2);
        assert_eq!(backoff(0, 0), Duration::from_secs(1));
        assert_eq!(backoff(40, u32::MAX), Duration::from_secs(300));
        assert_eq!(
            parse("s1code://pair?pairingUrl=http%3A%2F%2Flocalhost%2Fpair%23token%3DABC").unwrap(),
            ("http://localhost".into(), "ABC".into())
        );
    }
}
