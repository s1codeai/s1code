use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use futures::future::{Either, MaybeDone, maybe_done, select};
use futures::{FutureExt, StreamExt, stream::FuturesUnordered};
use s1_protocol::remote::{
    self, Descriptor, DirectEndpoint, Exchange, Network, SessionToken, Ticket, UpgradeQuery,
};
use s1_protocol::update::ProtocolMismatchData;
use s1_protocol::{ErrorCode, PROTOCOL_VERSION, ProtocolVersion, RpcError};
use s1_protocol::{
    Request,
    env_sync::{Base, Restored, SnapshotDelta},
    ids::ThreadId,
    ops::{
        Empty, EnvSnapshot, EnvSubscribe, EnvSync, EnvWatch, EnvironmentDescribe, Hello,
        HelloParams,
    },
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

use super::session::{Initial, Opening, Outcome, SessionInbox, Update, Watched, Wire};
use crate::OfflineReason;
use liveness::Monitor;

pub mod account;
mod catalog;
mod connect;
pub use connect::{Discovery, DiscoveryUpdate, request_access};
pub mod host_requests;
pub(crate) mod journal;
mod liveness;
pub(crate) mod maintenance;
pub mod pairing;
mod proof;
pub(super) use proof::nonce;
#[cfg(not(target_arch = "wasm32"))]
pub mod ssh;
pub(super) mod uplink;
pub use catalog::{Catalog, CatalogCleanup, CatalogRow, load, load_report, pin_local, remove};
#[cfg(not(target_arch = "wasm32"))]
pub use catalog::{local_enabled, set_local_enabled};
pub use uplink::Sending;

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
    #[error("request_denied")]
    RequestDenied,
    #[error("device_removed")]
    DeviceRemoved,
    #[error("sharing_off")]
    SharingOff,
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
    #[error("ssh_target")]
    SshTarget,
    #[error("ssh_missing")]
    SshMissing,
    #[error("ssh_authentication")]
    SshAuthentication,
    #[error("ssh_host_unknown")]
    SshHostUnknown,
    #[error("ssh_host_changed")]
    SshHostChanged,
    #[error("ssh_platform")]
    SshPlatform,
    #[error("ssh_download")]
    SshDownload,
    #[error("ssh_setup")]
    SshSetup,
}

impl Failure {
    fn answered(self) -> bool {
        matches!(
            self,
            Self::ApprovalPending | Self::RequestDenied | Self::DeviceRemoved | Self::SharingOff
        )
    }
}

const SSH: &str = "ssh";
const SSH_AFTER_OTHERS: Duration = Duration::from_millis(2500);

#[cfg(not(target_arch = "wasm32"))]
type Link = std::sync::Arc<ssh::Tunnel>;
#[cfg(target_arch = "wasm32")]
type Link = std::convert::Infallible;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteNetwork {
    Loopback,
    Lan,
    Tailnet,
    Vpn,
    Public,
    Ssh,
}

pub fn network(origin: &str) -> RouteNetwork {
    let Ok(url) = Url::parse(origin) else {
        return RouteNetwork::Public;
    };
    if url.scheme() == SSH {
        return RouteNetwork::Ssh;
    }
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
        if ip.is_private() || ip.is_link_local() {
            return RouteNetwork::Lan;
        }
    }
    if host
        .parse::<std::net::Ipv6Addr>()
        .is_ok_and(|ip| ip.is_unique_local() || ip.is_unicast_link_local())
        || host.ends_with(".local")
    {
        return RouteNetwork::Lan;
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
    #[serde(skip)]
    link: Option<Link>,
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
struct ActiveAddress {
    origin: std::sync::Arc<str>,
    #[cfg(not(target_arch = "wasm32"))]
    forward: Option<ssh::Forward>,
}

impl ActiveAddress {
    fn live(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(forward) = &self.forward {
            return forward.live();
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub host_browser: bool,
    pub hello: Option<std::sync::Arc<s1_protocol::ops::HelloResult>>,
    pub maintenance: Option<ProtocolMismatchData>,
    pub connection_epoch: u64,
    rename_access: RenameAccess,
    pub revision: u64,
    saved: u64,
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
    active_address: Option<ActiveAddress>,
    pub switching: Option<String>,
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

    pub fn follow(&mut self, entry: &Saved) {
        self.adopt(entry.status());
    }

    pub fn keep_later_edits(&mut self, shown: &Self) {
        if shown.saved > self.saved {
            self.adopt(shown.clone());
        }
    }

    fn adopt(&mut self, base: Self) {
        self.revision = base.revision;
        self.saved = base.saved;
        self.routes = base.routes;
        self.label = base.label;
        self.advertised_label = base.advertised_label;
        self.preferences = base.preferences;
        self.server_version = base.server_version;
        self.ssh_targets = base.ssh_targets;
    }

    pub fn place_for(&self, network: RouteNetwork, connect: bool) -> usize {
        let mut routes = self.routes.clone();
        routes.push(Route {
            connect,
            learned: true,
            credential_origin: None,
            link: None,
            id: String::new(),
            origin: String::new(),
            network,
        });
        arrange(&mut routes, &self.preferences.route_order);
        let place = routes.iter().position(|route| route.id.is_empty());
        place.unwrap_or(self.routes.len())
    }

    fn connecting(&mut self, again: bool) {
        self.attempt = self.attempt.saturating_add(1);
        self.active_route = None;
        self.active_address = None;
        self.switching = None;
        self.retry_at = None;
        if !again || self.failure.is_none() {
            self.phase = Phase::Connecting;
            self.failure = None;
        }
        self.failed_hop = None;
        self.maintenance = None;
        self.hello = None;
        self.host_browser = false;
    }

    fn retrying(&mut self, failure: Failure, blocked: bool, wait: Duration) {
        self.phase = if blocked {
            Phase::Blocked
        } else {
            Phase::Backoff
        };
        self.active_route = None;
        self.active_address = None;
        self.switching = None;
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
    pub connect_declined: bool,
    pub ssh_alias: Option<String>,
    pub route_order: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<String>,
}
impl Preferences {
    pub fn stops(&self, routes: &[Route], route: &Route) -> bool {
        let stopped = |route: &Route| self.stopped.iter().any(|way| way == route.way());
        stopped(route) && !routes.iter().all(stopped)
    }
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            pinned: false,
            enabled: true,
            connect_declined: false,
            ssh_alias: None,
            route_order: Vec::new(),
            stopped: Vec::new(),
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

impl Credential {
    fn expiring(&self) -> bool {
        self.proof_expires_at
            .is_some_and(|expiry| expiry <= now() + 60_000)
    }

    fn spent(&self) -> bool {
        self.token.is_empty() || self.proof_expires_at == Some(0)
    }
}

impl Route {
    fn way(&self) -> &str {
        if self.connect {
            return "connect";
        }
        match self.network {
            RouteNetwork::Loopback => "loopback",
            RouteNetwork::Lan => "lan",
            RouteNetwork::Tailnet => "tailnet",
            RouteNetwork::Vpn => "vpn",
            RouteNetwork::Public | RouteNetwork::Ssh => &self.id,
        }
    }

    pub fn carrier(&self, routes: &[Self]) -> Option<RouteNetwork> {
        if self.network != RouteNetwork::Ssh {
            return None;
        }
        let host = Url::parse(&self.origin).ok()?.host_str()?.to_owned();
        let beside = |route: &&Self| {
            route.network == RouteNetwork::Tailnet
                && Url::parse(&route.origin).is_ok_and(|url| url.host_str() == Some(&host))
        };
        match network(&format!("http://{host}")) {
            RouteNetwork::Vpn if routes.iter().any(|route| beside(&route)) => {
                Some(RouteNetwork::Tailnet)
            }
            RouteNetwork::Public
                if host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_err() =>
            {
                None
            }
            known => Some(known),
        }
    }

    fn issuer<'a>(&'a self, entry: &'a Saved) -> &'a str {
        self.credential_origin
            .as_deref()
            .unwrap_or(&entry.paired_origin)
    }

    fn address(&self) -> &str {
        address(&self.origin, self.link.as_ref())
    }

    fn check_forward(&self) -> Result<(), Failure> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.network == RouteNetwork::Ssh
            && !self.link.as_ref().is_some_and(|tunnel| tunnel.running())
        {
            return Err(Failure::EndpointUnavailable);
        }
        Ok(())
    }

    async fn linked(&self, preferred: bool, expected: &str) -> Result<Self, Failure> {
        if self.network != RouteNetwork::Ssh {
            return Ok(self.clone());
        }
        if !preferred {
            delay(SSH_AFTER_OTHERS).await;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = expected;
            return Err(Failure::Unsupported);
        }
        #[cfg(not(target_arch = "wasm32"))]
        Ok(Self {
            link: Some(ssh::open(&self.origin, expected).await?),
            ..self.clone()
        })
    }
}

fn address<'a>(origin: &'a str, link: Option<&'a Link>) -> &'a str {
    match link {
        #[cfg(not(target_arch = "wasm32"))]
        Some(link) => &link.origin,
        #[cfg(target_arch = "wasm32")]
        Some(never) => match *never {},
        None => origin,
    }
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
        self.preferences.connect_declined &= self.credential.connect.is_none();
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
    fn remember_link(&mut self, id: &str, link: Option<&Link>) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(link) = link
            && let Some(route) = self.routes.iter_mut().find(|route| route.id == id)
        {
            route.link = Some(link.clone());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (id, link);
    }
    async fn held_by_account(&self, origin: &str) -> bool {
        let held = self.credential_at(origin);
        match held.and_then(|credential| credential.connect.as_ref()) {
            Some(transport) => connect::owner(transport).await.is_ok(),
            None => false,
        }
    }

    fn credential_at(&self, origin: &str) -> Option<&Credential> {
        if origin == self.paired_origin {
            Some(&self.credential)
        } else {
            self.alternates.get(origin)
        }
    }

    fn replace_credential(&mut self, route: &Route, next: Credential) -> Result<(), Failure> {
        let issuer = route.issuer(self);
        let slot = if issuer == self.paired_origin {
            &mut self.credential
        } else {
            let issuer = issuer.to_owned();
            self.alternates.get_mut(&issuer).ok_or(Failure::Storage)?
        };
        *slot = next;
        Ok(())
    }

    fn sign_in_again(&mut self, route: &Route) -> Result<bool, Failure> {
        let refused = self
            .credential_for(route)
            .filter(|held| held.connect.is_some() && !held.expiring());
        let Some(refused) = refused.cloned() else {
            return Ok(false);
        };
        let spent = Credential {
            proof_expires_at: Some(0),
            ..refused
        };
        self.replace_credential(route, spent)?;
        Ok(true)
    }

    fn credential_for(&self, route: &Route) -> Option<&Credential> {
        let issuer = route.issuer(self);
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
    fn open_for(&self, route: &Route) -> bool {
        !self.preferences.stops(&self.routes, route) && self.credential_for(route).is_some()
    }
    fn open_routes(&self) -> Vec<Route> {
        let open = |route: &&Route| self.open_for(route);
        self.routes.iter().filter(open).cloned().collect()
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
            if canonical(&route.origin).as_deref() != Some(&route.origin)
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
            saved: self.revision,
            outcomes: Default::default(),
            failed_hop: None,
            preferences: self.preferences.clone(),
            advertised_label: self.label.clone(),
            server_version: self.server_version.clone(),
            ssh_targets: self.ssh_targets.clone(),
            label: self.label.clone(),
            rename_access: RenameAccess::HostTooOld,
            hello: None,
            host_browser: false,
            maintenance: None,
            connection_epoch: 0,
            phase: Phase::Available,
            attempt: 0,
            retry_at: None,
            active_route: None,
            active_address: None,
            switching: None,
            failure: None,
            routes: self
                .routes
                .iter()
                .cloned()
                .map(|mut route| {
                    route.link = None;
                    route
                })
                .collect(),
        }
    }
}

#[derive(Clone)]
pub struct Invitation {
    pub descriptor: Descriptor,
    pub computer: bool,
    origin: String,
    code: String,
    link: Option<Link>,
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

pub fn peer_origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let origin = base(&url).ok()?;
    if url.path() != "/" || url.fragment().is_some() || url.query().is_some() {
        return None;
    }
    if url.scheme() == "https" {
        return Some(origin);
    }
    let private = match network(&origin) {
        RouteNetwork::Loopback | RouteNetwork::Vpn => true,
        RouteNetwork::Tailnet => matches!(url.host(), Some(url::Host::Ipv6(_))),
        RouteNetwork::Lan => matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_private()),
        RouteNetwork::Public | RouteNetwork::Ssh => false,
    };
    private.then_some(origin)
}

pub fn plain_lan(origin: &str) -> bool {
    origin.starts_with("http://") && network(origin) == RouteNetwork::Lan
}

pub fn add_peer_origin(urls: &mut Vec<String>, origin: String) {
    if let Some(first) = urls.first()
        && plain_lan(first) != plain_lan(&origin)
    {
        if plain_lan(&origin) {
            return;
        }
        urls.clear();
    }
    if urls.len() < s1_protocol::peer::MAX_ADDRESSES && !urls.contains(&origin) {
        urls.push(origin);
    }
}

fn canonical(origin: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if network(origin) == RouteNetwork::Ssh {
        return ssh::origin(origin).ok();
    }
    base(&Url::parse(origin).ok()?).ok()
}

pub fn pairing_links(origin: &str, code: &str) -> Result<(Url, Url), Failure> {
    links(origin, code, false)
}

pub fn links(origin: &str, code: &str, computer: bool) -> Result<(Url, Url), Failure> {
    let base_url = Url::parse(origin).map_err(|_| Failure::InvalidLink)?;
    let mut invitation = Url::parse(&base(&base_url)?).map_err(|_| Failure::InvalidLink)?;
    invitation.set_path(remote::PAIR);
    invitation.set_fragment(Some(
        &url::form_urlencoded::Serializer::new(String::new())
            .append_pair(if computer { "computer" } else { "token" }, code)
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
        parse_invitation(raw).ok()?;
        return Some((raw.to_owned(), None));
    }
    if !matches!(url.path(), "/" | "/pair") {
        return None;
    }
    let origin = base(&url).ok()?;
    url.set_path(remote::PAIR);
    parse_invitation(url.as_str()).ok()?;
    Some((url.into(), Some(format!("{origin}/"))))
}

pub(super) fn parse(raw: &str) -> Result<(String, String), Failure> {
    let (origin, code, computer) = parse_invitation(raw)?;
    if computer {
        return Err(Failure::InvalidLink);
    }
    Ok((origin, code))
}

fn parse_invitation(raw: &str) -> Result<(String, String, bool), Failure> {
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
    let mut fields = url::form_urlencoded::parse(url.fragment().unwrap_or_default().as_bytes())
        .filter(|(k, _)| k == "token" || k == "computer");
    let (key, value) = fields
        .next()
        .filter(|(_, v)| !v.trim().is_empty())
        .ok_or(Failure::InvalidLink)?;
    if fields.next().is_some() {
        return Err(Failure::InvalidLink);
    }
    Ok((base(&url)?, value.trim().to_owned(), key == "computer"))
}

const HTTP_LIMIT: Duration = Duration::from_secs(10);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct Http {
    direct: reqwest::Client,
    public: reqwest::Client,
}

#[cfg(not(target_arch = "wasm32"))]
impl Http {
    fn through(public: reqwest::ClientBuilder) -> Result<Self, Failure> {
        let build = |builder: reqwest::ClientBuilder| {
            builder
                .redirect(reqwest::redirect::Policy::none())
                .pool_idle_timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| Failure::EndpointUnavailable)
        };
        Ok(Self {
            direct: build(reqwest::Client::builder().no_proxy())?,
            public: build(public)?,
        })
    }

    fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        let client = if direct(url) {
            &self.direct
        } else {
            &self.public
        };
        client.request(method, url)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn direct(url: &str) -> bool {
    match network(url) {
        RouteNetwork::Loopback | RouteNetwork::Lan | RouteNetwork::Tailnet | RouteNetwork::Vpn => {
            true
        }
        RouteNetwork::Public | RouteNetwork::Ssh => false,
    }
}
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
    let client = Http::through(reqwest::Client::builder())?;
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
    limit: Duration,
) -> Result<(u16, Vec<u8>), Failure> {
    let work = async {
        #[cfg(not(target_arch = "wasm32"))]
        let (status, bytes) = {
            let mut request =
                client.request(method.parse().map_err(|_| Failure::InvalidLink)?, &url);
            for (name, value) in headers {
                request = request.header(name, value)
            }
            let request = request.timeout(limit).body(body);
            let response = request.send().await.map_err(|e| {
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
    bounded(work, limit).await
}

async fn response<T: serde::de::DeserializeOwned>(
    client: &Http,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<T, Failure> {
    let authenticated_ticket = method == "POST" && url.ends_with(remote::RPC_TICKET);
    let (status, bytes) = fetch(client, method, url, headers, body, HTTP_LIMIT).await?;
    let code = (status != 200)
        .then(|| serde_json::from_slice::<serde_json::Value>(&bytes))
        .and_then(Result::ok)
        .and_then(|v| v["code"].as_str().map(str::to_owned));
    match status {
        401 if code.as_deref() == Some("clock_skew") => Err(Failure::ClockSkew),
        401 if code.as_deref() == Some("invalid_dpop_proof") => Err(Failure::InvalidResponse),
        401 => Err(Failure::Authentication),
        403 => Err(match code.as_deref() {
            Some("approval_pending") => Failure::ApprovalPending,
            Some("request_denied") => Failure::RequestDenied,
            Some("device_removed") => Failure::DeviceRemoved,
            Some("sharing_off") => Failure::SharingOff,
            Some(_other) => Failure::Permission,
            None => Failure::EndpointUnavailable,
        }),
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
    let (origin, code, computer) = parse_invitation(raw)?;
    let descriptor = descriptor(&http()?, &origin).await?;
    check_pairing_major(PROTOCOL_VERSION.major, descriptor.protocol_version.major)?;
    if computer && !descriptor.capabilities.computer_pairing {
        return Err(Failure::DaemonUpdateRequired);
    }
    Ok(Invitation {
        computer,
        descriptor,
        origin,
        code,
        link: None,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn preview_ssh(target: &str) -> Result<Invitation, Failure> {
    let (origin, link, code) = ssh::pair(target).await?;
    let descriptor = link.describe(&http()?).await?;
    check_pairing_major(PROTOCOL_VERSION.major, descriptor.protocol_version.major)?;
    Ok(Invitation {
        computer: false,
        descriptor,
        origin,
        code,
        link: Some(link),
    })
}

pub async fn confirm(invitation: Invitation, label: String) -> Result<Saved, Failure> {
    let client = http()?;
    let current = match &invitation.link {
        #[cfg(not(target_arch = "wasm32"))]
        Some(tunnel) => tunnel.describe(&client).await?,
        #[cfg(target_arch = "wasm32")]
        Some(never) => match *never {},
        None => descriptor(&client, &invitation.origin).await?,
    };
    if current.environment_id != invitation.descriptor.environment_id {
        return Err(Failure::IdentityMismatch);
    }
    let invitation = Invitation {
        descriptor: current,
        ..invitation
    };
    redeem(invitation, label, None).await
}

async fn redeem(
    invitation: Invitation,
    label: String,
    transport: Option<s1_transport::ConnectTransport>,
) -> Result<Saved, Failure> {
    let Invitation {
        descriptor: desc,
        computer,
        origin,
        code,
        link,
    } = invitation;
    check_pairing_major(PROTOCOL_VERSION.major, desc.protocol_version.major)?;
    let renewable = desc.capabilities.access_token_renewal;
    #[cfg(not(target_arch = "wasm32"))]
    if link.as_ref().is_some_and(|tunnel| !tunnel.running()) {
        return Err(Failure::EndpointUnavailable);
    }
    let dialed = address(&origin, link.as_ref());
    let mut request = Exchange::bootstrap(code, label);
    if computer {
        request.subject_token_type = remote::COMPUTER_BOOTSTRAP.into();
    }
    let issued = exchange(dialed, request, transport, renewable).await?;
    let paired = origin.clone();
    let mut entry = saved(desc, origin, issued);
    entry.remember_link(&paired, link.as_ref());
    Ok(entry)
}

fn saved(desc: Descriptor, origin: String, issued: Credential) -> Saved {
    let mut entry = Saved {
        connection_revision: None,
        revision: 0,
        preferences: Default::default(),
        server_version: desc.server_version.clone(),
        ssh_targets: desc.ssh_targets.clone(),
        id: desc.environment_id,
        label: desc.label,
        routes: Vec::new(),
        credential: Credential {
            issuing_network: Some(reported_network(&origin, &desc.direct_endpoints)),
            ..issued
        },
        paired_origin: origin,
        alternates: BTreeMap::new(),
    };
    entry.routes = routes(&entry, &desc.direct_endpoints, &entry.paired_origin);
    entry
}

async fn exchange(
    origin: &str,
    mut request: Exchange,
    transport: Option<s1_transport::ConnectTransport>,
    renewable: bool,
) -> Result<Credential, Failure> {
    request.client_machine_id = machine_id();
    let target = format!("{origin}{}", remote::TOKEN);
    let proof = if transport.is_some() {
        Some(proof::sign("POST", &target, None).await?)
    } else if renewable {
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
    let body = serde_urlencoded::to_string(request).map_err(|_| Failure::InvalidLink)?;
    let token: SessionToken =
        response(&http()?, "POST", target, headers, body.into_bytes()).await?;
    if (token.token_type == remote::TokenType::Dpop) != bound
        || token.issued_token_type != remote::ACCESS_TOKEN
        || token.expires_in <= 0
    {
        return Err(Failure::Unsupported);
    }
    Ok(Credential {
        connect: transport,
        proof_expires_at: bound
            .then(|| now().saturating_add(token.expires_in.saturating_mul(1000))),
        token: token.access_token,
        issuing_network: None,
    })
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
            if transport.is_none() && old.held_by_account(&issued.paired_origin).await {
                entry = old.clone();
                entry.preferences.enabled = true;
            } else {
                entry.keep_pairing(old.clone())?;
            }
        }
        let expected = previous
            .as_ref()
            .map(Saved::revision)
            .or_else(|| report.removed.get(&entry.id).copied());
        if catalog::save(expected, &mut entry, None).await? {
            #[cfg(not(target_arch = "wasm32"))]
            for link in issued.routes.iter().filter_map(|route| route.link.as_ref()) {
                ssh::retain(link).await;
            }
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

static DEVICE_NAME: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn introduce(name: &str) {
    let name = Some(name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    *DEVICE_NAME.write().unwrap_or_else(|e| e.into_inner()) = name;
}

fn device_name() -> Option<String> {
    DEVICE_NAME
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn machine_id() -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        local_environment_id().ok().flatten()
    }
    #[cfg(target_arch = "wasm32")]
    None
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
    Stop(Vec<String>),
    RemoveRoute(String),
    LeaveConnect,
}

impl Saved {
    fn apply(&mut self, edit: &CatalogEdit) -> Result<(), EditFailure> {
        match edit {
            CatalogEdit::LeaveConnect => {
                if !self.remove_relay_routes().map_err(EditFailure::Storage)? {
                    return Err(EditFailure::LastRoute);
                }
            }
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
            CatalogEdit::Stop(ids) => {
                let (stopped, open): (Vec<_>, Vec<_>) = self
                    .routes
                    .iter()
                    .partition(|route| ids.contains(&route.id));
                if stopped.len() != ids.len() {
                    return Err(EditFailure::InvalidParams);
                }
                if open.is_empty() {
                    return Err(EditFailure::LastRoute);
                }
                let mut ways: Vec<_> = stopped.iter().map(|r| r.way().to_owned()).collect();
                ways.dedup();
                self.preferences.stopped = ways;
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
                let declined = route.connect;
                let next = self
                    .routes
                    .iter()
                    .find(|r| {
                        let issuer = r.issuer(self);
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
                self.preferences.connect_declined |= declined;
                self.preferences
                    .route_order
                    .retain(|s| self.routes.iter().any(|r| &r.id == s));
                self.preferences
                    .stopped
                    .retain(|way| self.routes.iter().any(|r| r.way() == way));
            }
        }
        Ok(())
    }
}
pub async fn edit(id: &str, edit: CatalogEdit, live: bool) -> Result<Saved, EditFailure> {
    loop {
        let previous = load_report()
            .await?
            .entries
            .into_iter()
            .find(|e| e.id == id)
            .ok_or(EditFailure::UnknownEnvironment)?;
        let mut next = previous.clone();
        next.apply(&edit)?;
        let connection = live.then(|| previous.connection_revision());
        if catalog::save(Some(previous.revision), &mut next, connection).await? {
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
    if matches!(inferred, RouteNetwork::Loopback | RouteNetwork::Ssh) {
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
                link: None,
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
            link: None,
        };
        if entry.credential_for(&route).is_some() {
            list.push(route)
        }
    }
    arrange(&mut list, &entry.preferences.route_order);
    list
}

const fn rank(network: RouteNetwork, connect: bool) -> u8 {
    if connect {
        return 5;
    }
    match network {
        RouteNetwork::Loopback => 0,
        RouteNetwork::Lan => 1,
        RouteNetwork::Tailnet | RouteNetwork::Vpn => 2,
        RouteNetwork::Public => 3,
        RouteNetwork::Ssh => 4,
    }
}

fn arrange(routes: &mut [Route], order: &[String]) {
    let ranks: Vec<u8> = order
        .iter()
        .map(|id| match routes.iter().find(|route| &route.id == id) {
            Some(route) => rank(route.network, route.connect),
            None => rank(network(id), false),
        })
        .collect();
    let beside = |own: u8| {
        let alike = ranks.iter().rposition(|rank| *rank == own);
        let better = || ranks.iter().rposition(|rank| *rank < own);
        alike.or_else(better).unwrap_or(ranks.len())
    };
    routes.sort_by_key(|route| {
        let own = rank(route.network, route.connect);
        match order.iter().position(|id| id == &route.id) {
            Some(place) => (place, false, own),
            None => (beside(own), true, own),
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn refused(status: u16, headers: &reqwest::header::HeaderMap) -> Option<Failure> {
    match status {
        426 => {
            let major = headers
                .get(remote::PROTOCOL_MAJOR)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok());
            Some(mismatch_failure(major))
        }
        409 => Some(Failure::IdentityMismatch),
        401 | 403 => Some(Failure::EndpointUnavailable),
        _status => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn native_socket(client: &Http, url: Url) -> Result<Connection, Failure> {
    use s1_transport::websocket::{Error, Upgrade, connect};
    let offer = Upgrade::offer();
    let mut request = client.request(reqwest::Method::GET, url.as_str());
    for (name, value) in offer.headers() {
        request = request.header(name, value);
    }
    let reply = request.send().await.map_err(|e| network_error(&e))?;
    let (status, headers) = (reply.status().as_u16(), reply.headers());
    if status == 101
        && headers
            .get(Upgrade::ACCEPT)
            .is_some_and(|answer| offer.accepted(answer.as_bytes()))
    {
        let stream = reply.upgrade().await.map_err(|e| network_error(&e))?;
        return Ok(Upgrade::connection(stream).await);
    }
    if let Some(failure) = refused(status, headers) {
        return Err(failure);
    }
    if url.scheme() == "https" {
        return Err(Failure::EndpointUnavailable);
    }
    let mut direct = url;
    direct.set_scheme("ws").map_err(|()| Failure::InvalidLink)?;
    connect(direct.as_str())
        .await
        .map_err(|error| match &error {
            Error::Http(reply) => refused(reply.status().as_u16(), reply.headers())
                .unwrap_or(Failure::EndpointUnavailable),
            other => network_error(other),
        })
}

async fn ticket(
    client: &Http,
    entry: &Saved,
    route: &Route,
    maintenance: bool,
) -> Result<Ticket, Failure> {
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    let bound = credential.proof_expires_at.is_some();
    let target = format!("{}{}", route.address(), remote::RPC_TICKET);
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
    route.check_forward()?;
    response(client, "POST", target, headers, vec![]).await
}

async fn socket(
    client: &Http,
    entry: &Saved,
    route: &Route,
    ticket: Ticket,
    maintenance: bool,
) -> Result<Connection, Failure> {
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    let mut url = Url::parse(route.address()).map_err(|_| Failure::InvalidLink)?;
    url.set_path(remote::SOCKET);
    let dpop = if credential.proof_expires_at.is_some() {
        Some(proof::sign("GET", url.as_str(), Some(&ticket.ticket)).await?)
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
    route.check_forward()?;
    let opened = async {
        #[cfg(not(target_arch = "wasm32"))]
        {
            native_socket(client, url).await
        }
        #[cfg(target_arch = "wasm32")]
        {
            url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
                .map_err(|()| Failure::InvalidLink)?;
            client.socket(url.as_str()).await
        }
    };
    bounded(opened, Duration::from_secs(15)).await
}

async fn dial_socket(
    client: &Http,
    entry: &Saved,
    route: &Route,
    hop: &mut Hop,
    maintenance: bool,
) -> Result<Connection, Failure> {
    *hop = Hop::Ticket;
    let ticket = ticket(client, entry, route, maintenance).await?;
    *hop = Hop::Socket;
    socket(client, entry, route, ticket, maintenance).await
}

struct Catchup<'a> {
    base: &'a Base,
    threads: Vec<(ThreadId, Option<u64>)>,
}

struct Ready {
    descriptor: Descriptor,
    ticket: Option<Ticket>,
}

async fn dial(
    client: &Http,
    entry: &Saved,
    route: &Route,
    hop: &mut Hop,
    ready: Ready,
    catchup: &Catchup<'_>,
) -> Result<Lease, Failure> {
    let start = now();
    let Ready {
        mut descriptor,
        ticket,
    } = ready;
    let conn = match ticket {
        Some(ticket) => {
            *hop = Hop::Socket;
            socket(client, entry, route, ticket, false).await?
        }
        None => dial_socket(client, entry, route, hop, false).await?,
    };
    let connected_at = now();
    let mut opening = Opening::new(conn);
    let ahead = descriptor.capabilities.environment_sync;
    let Synchronized {
        hello,
        snapshot,
        removed,
        base,
        greeted_at,
    } = synchronize(&mut opening, &entry.id, hop, ahead, catchup).await?;
    journal::note(
        &entry.id,
        format_args!(
            "ready connect={} socket_ms={} hello_ms={} sync_ms={} threads={}",
            route.connect,
            connected_at - start,
            greeted_at - connected_at,
            now() - greeted_at,
            snapshot.threads.len()
        ),
    );
    if let Some(machine) = &hello.machine_label {
        descriptor.label = snapshot.settings.environment_label(machine).to_owned();
    }
    descriptor.server_version = Some(hello.daemon_version.clone());
    Ok(Lease {
        base,
        opening,
        hello,
        snapshot,
        removed,
        route: route.clone(),
        descriptor,
        seen: None,
        outrun: false,
    })
}

struct Synchronized {
    hello: s1_protocol::ops::HelloResult,
    snapshot: EnvSnapshot,
    removed: Option<Vec<ThreadId>>,
    base: Base,
    greeted_at: i64,
}

async fn synchronize(
    opening: &mut Opening,
    id: &str,
    hop: &mut Hop,
    ahead: bool,
    catchup: &Catchup<'_>,
) -> Result<Synchronized, Failure> {
    *hop = Hop::Hello;
    let introduction = HelloParams {
        version: PROTOCOL_VERSION,
        client_name: "s1code".into(),
        client_version: s1_protocol::update::VERSION.into(),
        joins_parts: true,
    };
    let hello =
        Request::new::<Hello>("hello", &introduction).map_err(|_| Failure::InvalidResponse)?;
    let sync = Request::new::<EnvSync>("initial-sync", &catchup.base.resume)
        .map_err(|_| Failure::InvalidResponse)?;
    let greeting = async {
        opening.send(&hello).await?;
        if ahead {
            opening.send(&sync).await?;
            for (thread, after) in &catchup.threads {
                opening.subscribe(thread, *after).await?;
            }
        }
        opening.greet(&hello, id).await
    };
    let greeting = greeting.map(|result| result.map_err(|error| hello_failure(&error)));
    let hello = bounded(greeting, Duration::from_secs(15)).await?;
    let greeted_at = now();
    *hop = Hop::Snapshot;
    let receiving = async {
        if !ahead && !hello.capabilities.environment_sync {
            return Ok(Restored {
                snapshot: snapshot(opening).await?,
                base: Base::default(),
                removed: None,
            });
        }
        changes(opening, &sync, ahead)
            .await
            .map_err(|error| snapshot_failure(&error))?
            .restore(catchup.base)
            .map_err(|_| Failure::InvalidResponse)
    };
    let Restored {
        snapshot,
        removed,
        base,
    } = bounded(receiving, Duration::from_secs(75)).await?;
    Ok(Synchronized {
        hello,
        snapshot,
        removed,
        base,
        greeted_at,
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
    } else if error.code == ErrorCode::Disconnected {
        Failure::EndpointUnavailable
    } else {
        Failure::InvalidResponse
    }
}

async fn snapshot(opening: &mut Opening) -> Result<EnvSnapshot, Failure> {
    let request = Request::new::<EnvWatch>("initial-snapshot", &EnvWatch::LIVE)
        .map_err(|_| Failure::InvalidResponse)?;
    let reply = async {
        opening.send(&request).await?;
        opening.receive(&request).await?.decode::<EnvSubscribe>()
    };
    reply.await.map_err(|error| snapshot_failure(&error))
}

async fn changes(
    opening: &mut Opening,
    sync: &Request,
    asked: bool,
) -> Result<SnapshotDelta, RpcError> {
    if !asked {
        opening.send(sync).await?;
    }
    opening.receive(sync).await?.decode::<EnvSync>()
}

fn snapshot_failure(error: &RpcError) -> Failure {
    if error.code == ErrorCode::InsufficientScope {
        Failure::Permission
    } else if error.code == ErrorCode::Disconnected {
        Failure::EndpointUnavailable
    } else {
        Failure::InvalidResponse
    }
}

struct Lease {
    base: Base,
    hello: s1_protocol::ops::HelloResult,
    opening: Opening,
    route: Route,
    descriptor: Descriptor,
    snapshot: EnvSnapshot,
    removed: Option<Vec<ThreadId>>,
    seen: Option<u64>,
    outrun: bool,
}
async fn renew(client: &Http, entry: &mut Saved, route: &Route) -> Result<(), Failure> {
    match renewed(client, entry, route).await? {
        Some(credential) => keep_credential(entry, route, credential).await,
        None => Ok(()),
    }
}

async fn renewed(
    client: &Http,
    entry: &Saved,
    route: &Route,
) -> Result<Option<Credential>, Failure> {
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    if let Some(transport) = &credential.connect {
        connect::owner(transport).await?;
    }
    let asking = credential.connect.is_some() && connect::asking(&entry.id);
    if !credential.expiring() && !asking {
        return Ok(None);
    }
    if credential.connect.is_none() || !(asking || credential.spent()) {
        match renew_direct(client, route, credential).await {
            Err(Failure::Authentication) if credential.connect.is_some() => (),
            renewed => return renewed.map(Some),
        }
    }
    let transport = credential.connect.as_ref().ok_or(Failure::Permission)?;
    let account = account::Storage::local()?.active().await?;
    if !transport.belongs_to(&account.config.relay, &account.generation) {
        return Err(Failure::Authentication);
    }
    let issued = account.reissue(&entry.id, route.issuer(entry)).await?;
    Ok(Some(Credential {
        issuing_network: credential.issuing_network,
        ..issued
    }))
}

async fn keep_credential(
    entry: &mut Saved,
    route: &Route,
    credential: Credential,
) -> Result<(), Failure> {
    let previous = entry.clone();
    entry.replace_credential(route, credential)?;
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
    let target = format!("{}{}", route.address(), remote::TOKEN);
    let signed = proof::sign("POST", &target, None).await?;
    let body = Exchange {
        grant_type: remote::EXCHANGE.into(),
        subject_token: credential.token.clone(),
        subject_token_type: remote::ACCESS_TOKEN.into(),
        requested_token_type: remote::ACCESS_TOKEN.into(),
        client_label: device_name(),
        client_machine_id: machine_id(),
        ask: false,
        scope: None,
    };
    route.check_forward()?;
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

struct Approach<'a> {
    recovering: bool,
    eager: bool,
    catchup: Catchup<'a>,
}

struct Admitted {
    renewed: Option<Credential>,
    ticket: Ticket,
}

async fn admit(
    client: &Http,
    mut entry: Saved,
    route: Route,
    eager: bool,
) -> Result<Option<Admitted>, Failure> {
    let route = &route;
    let credential = entry.credential_for(route).ok_or(Failure::Permission)?;
    let guarded = credential.proof_expires_at.is_some() || route.origin.starts_with("https:");
    if route.network == RouteNetwork::Ssh || !guarded || credential.expiring() && !eager {
        return Ok(None);
    }
    let renewed = renewed(client, &entry, route).await?;
    if let Some(credential) = &renewed {
        entry.replace_credential(route, credential.clone())?;
    }
    let ticket = ticket(client, &entry, route, false).await?;
    Ok(Some(Admitted { renewed, ticket }))
}

struct Reached<A: Future> {
    route: Route,
    descriptor: Descriptor,
    admission: std::pin::Pin<Box<MaybeDone<A>>>,
}

async fn reach<A: Future>(
    route: Route,
    probe: impl Future<Output = Result<Descriptor, Failure>>,
    admission: A,
) -> Result<Reached<A>, Failure> {
    let mut admission = Box::pin(maybe_done(admission));
    futures::pin_mut!(probe);
    let descriptor = match select(probe, admission.as_mut()).await {
        Either::Left((checked, _)) => checked?,
        Either::Right(((), probe)) => probe.await?,
    };
    Ok(Reached {
        route,
        descriptor,
        admission,
    })
}

async fn reach_route(
    client: &Http,
    saved: &Saved,
    route: &Route,
    preferred: bool,
    eager: bool,
) -> Result<Reached<impl Future<Output = Result<Option<Admitted>, Failure>>>, Failure> {
    let cloud = saved
        .credential_for(route)
        .and_then(|c| c.connect.as_ref())
        .filter(|_| route.connect);
    let route = route.linked(preferred, &saved.id).await?;
    let dialed = route.clone();
    let probe = async {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(tunnel) = &dialed.link {
            return tunnel.describe(client).await;
        }
        connect::probe(client, dialed.address(), cloud, &saved.id).await
    };
    let admission = admit(client, saved.clone(), route.clone(), eager);
    reach(route, probe, admission).await
}

async fn open(
    entry: &mut Saved,
    status: &mut Status,
    recovery: &mut Option<Route>,
    approach: &Approach<'_>,
) -> Result<Lease, Failure> {
    let client = http()?;
    let candidates = entry.open_routes();
    let saved = entry.clone();
    let mut probes = FuturesUnordered::new();
    let mut unanswered = BTreeSet::new();
    for (i, route) in candidates.iter().enumerate() {
        unanswered.insert(i);
        let (client, saved) = (&client, &saved);
        probes.push(async move {
            (
                i,
                reach_route(client, saved, route, i == 0, approach.eager).await,
            )
        });
    }
    let mut ready = BTreeMap::<usize, Reached<_>>::new();
    let mut patient = true;
    let head_start = delay(Duration::from_millis(500)).fuse();
    futures::pin_mut!(head_start);
    let mut failure = Failure::EndpointUnavailable;
    let mut older = BTreeMap::new();
    let mut newer = None;
    while !probes.is_empty() || !ready.is_empty() {
        if !ready.is_empty() && (!patient || !unanswered.contains(&0)) {
            let Some((i, reached)) = ready.pop_first() else {
                continue;
            };
            let route = &reached.route.clone();
            let mut hop = Hop::Discovery;
            let server_version = reached.descriptor.server_version.clone();
            match open_route(&client, entry, &mut hop, reached, &approach.catchup).await {
                Ok(mut lease) => {
                    status.route_outcome(route, Hop::Live, None);
                    lease.outrun = unanswered.first().is_some_and(|better| *better < i);
                    return Ok(lease);
                }
                Err(error) => {
                    if error == Failure::DaemonUpdateRequired {
                        older.insert(i, (hop, server_version, route.clone()));
                    } else if error == Failure::ClientUpdateRequired {
                        newer = Some((hop, server_version));
                    }
                    if error.answered() || !failure.answered() {
                        failure = error;
                    }
                    status.route_outcome(route, hop, Some(error));
                    continue;
                }
            }
        }
        tokio::select! {
            _ = &mut head_start, if patient => patient = false,
            Some((i, checked)) = probes.next() => {
                unanswered.remove(&i);
                let checked = checked.and_then(|reached| {
                    if reached.descriptor.environment_id == entry.id { Ok(reached) } else { Err(Failure::IdentityMismatch) }
                });
                match checked {
                    Ok(reached) => { ready.insert(i, reached); }
                    Err(error) => {
                        if error == Failure::ClientUpdateRequired {
                            newer = Some((Hop::Discovery, None));
                        }
                        status.outcomes.insert(candidates[i].id.clone(), RouteOutcome { hop: Hop::Discovery, failure: Some(error) });
                        if !failure.answered()
                            && (status.failed_hop.is_none() || failure == Failure::IdentityMismatch)
                        {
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
    if let Some((_, (hop, version, _))) = older.first_key_value() {
        status.failed_hop = Some(*hop);
        status.server_version.clone_from(version);
        let failure = if approach.recovering {
            Failure::DaemonUpdateRequired
        } else {
            maintenance::diagnose(
                &client,
                entry,
                older.values().map(|(_, _, route)| route),
                status,
                recovery,
            )
            .await
        };
        return Err(failure);
    }
    Err(failure)
}

async fn open_route<A: Future<Output = Result<Option<Admitted>, Failure>>>(
    client: &Http,
    entry: &mut Saved,
    hop: &mut Hop,
    reached: Reached<A>,
    catchup: &Catchup<'_>,
) -> Result<Lease, Failure> {
    let Reached {
        route,
        descriptor,
        mut admission,
    } = reached;
    let route = &route;
    if let Some(error) = major_mismatch(PROTOCOL_VERSION.major, descriptor.protocol_version.major) {
        return Err(error);
    }
    *hop = Hop::Ticket;
    if descriptor.closed {
        return Err(Failure::SharingOff);
    }
    admission.as_mut().await;
    let admitted = match admission.as_mut().take_output() {
        Some(Err(Failure::Authentication)) if entry.sign_in_again(route)? => None,
        output => output.transpose()?.flatten(),
    };
    let ticket = match admitted {
        Some(Admitted { renewed, ticket }) => {
            if let Some(credential) = renewed {
                keep_credential(entry, route, credential).await?;
            }
            Some(ticket)
        }
        None => {
            renew(client, entry, route).await?;
            None
        }
    };
    let ready = Ready { descriptor, ticket };
    dial(client, entry, route, hop, ready, catchup).await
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
    pub catalog: u64,
    pub survey: u64,
    pub online: bool,
}
impl Default for Wake {
    fn default() -> Self {
        Self {
            revision: 0,
            restart: 0,
            catalog: 0,
            survey: 0,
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
    pub fn reread(&mut self) {
        self.catalog = self.catalog.wrapping_add(1);
        self.nudge();
    }
    pub fn survey(&mut self) {
        self.survey = self.survey.wrapping_add(1);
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
    entry.routes = routes(entry, &desc.direct_endpoints, route.issuer(entry));
    entry.remember_link(&route.id, route.link.as_ref());
    entry.label = desc.label.clone();
    entry.ssh_targets = desc.ssh_targets.clone();
    if desc.server_version.is_some() {
        entry.server_version.clone_from(&desc.server_version);
    }
}
fn connected(status: &mut Status, entry: &Saved, route: &Route) {
    status.follow(entry);
    status.phase = Phase::Connected;
    status.attempt = 0;
    status.retry_at = None;
    status.maintenance = None;
    status.active_route = Some(route.id.clone());
    status.active_address = Some(ActiveAddress {
        origin: route.address().into(),
        #[cfg(not(target_arch = "wasm32"))]
        forward: route.link.as_ref().map(ssh::Forward::watch),
    });
    status.switching = None;
    status.failure = None;
    status.failed_hop = None;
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
            | Failure::DeviceRemoved
            | Failure::RequestDenied
            | Failure::Permission
            | Failure::Unsupported
            | Failure::ClientUpdateRequired
            | Failure::DaemonUpdateRequired
            | Failure::IdentityMismatch
            | Failure::InvalidLink
            | Failure::SshTarget
            | Failure::SshMissing
            | Failure::SshAuthentication
            | Failure::SshHostUnknown
            | Failure::SshHostChanged
            | Failure::SshPlatform
    );
    let wait = if quick {
        Duration::ZERO
    } else {
        let limit = match failure {
            Failure::ApprovalPending => Duration::from_secs(4),
            Failure::SharingOff => Duration::from_secs(15),
            _unanswered => Duration::MAX,
        };
        backoff(failures, jitter(id, failures)).min(limit)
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
        status.active_address = None;
        status.switching = None;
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
    fn replacing(mut self, base: &Base, seen: u64) -> Self {
        let instance = &base.resume.instance;
        let same = !instance.is_empty() && *instance == self.base.resume.instance;
        self.seen = same.then_some(seen);
        self
    }

    fn start(self, entry: &mut Saved, inbox: &SessionInbox, status: &mut Status) -> (Wire, Route) {
        let Lease {
            base: _,
            opening,
            route,
            descriptor,
            hello,
            snapshot,
            removed,
            seen,
            outrun: _,
        } = self;
        learn(entry, &descriptor, &route);
        let mut wire = opening.wire();
        wire.result_context = hello.capabilities.result_context;
        wire.forward_window = hello.capabilities.preview_forward_window;
        status.host_browser = descriptor.capabilities.agent_browser;
        status.rename_access = RenameAccess::connected(&hello);
        status.hello = Some(std::sync::Arc::new(hello));
        status.connection_epoch += 1;
        wire.initial = match seen {
            Some(seq) if seq > snapshot.env_seq => Initial::Current(seq),
            Some(_) | None => Initial::Snapshot(Box::new(snapshot), removed),
        };
        inbox.attach(&mut wire);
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
async fn reread(entry: &mut Saved, persisted: &mut Saved) -> Result<bool, Failure> {
    let current = load_report()
        .await?
        .entries
        .into_iter()
        .find(|saved| saved.id == entry.id);
    let Some(current) = current else {
        return Ok(persisted.revision == 0);
    };
    if !current.preferences.enabled {
        return Ok(false);
    }
    *persisted = current.clone();
    *entry = current;
    Ok(true)
}

struct Supervised {
    base: Base,
    catalog: u64,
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
        let catalog = self.wake.borrow().catalog;
        if catalog != self.catalog {
            match reread(&mut self.entry, &mut self.persisted).await {
                Ok(true) => {
                    self.catalog = catalog;
                    self.status.follow(&self.entry);
                }
                Ok(false) => return Attempt::Closed,
                Err(failure) => return Attempt::Failed(failure),
            }
        }
        self.status.connecting(self.failures > 0);
        if self
            .updates
            .send(Update::Remote(self.status.clone()))
            .await
            .is_err()
        {
            return Attempt::Closed;
        }
        let nudges = self.wake.borrow().revision;
        self.inbox.settle(&mut self.watched);
        let approach = Approach {
            recovering,
            eager: self.failures == 0,
            catchup: Catchup {
                base: &self.base,
                threads: self.inbox.cursors(&self.watched),
            },
        };
        let opened = tokio::select! {
            opened = open(&mut self.entry, &mut self.status, recovery, &approach) => opened,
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
                if matches!(
                    failure,
                    Failure::InvalidResponse | Failure::Permission | Failure::IdentityMismatch
                ) {
                    self.base = Base::default();
                }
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

    async fn hold(&mut self, mut lease: Lease) -> Ended {
        self.base = std::mem::take(&mut lease.base);
        let outrun = lease.outrun;
        let (mut wire, route) = lease.start(&mut self.entry, &self.inbox, &mut self.status);
        journal::note(
            &self.entry.id,
            format_args!("connected route={}", route.origin),
        );
        let Some(handle) = self.inbox.probe_handle() else {
            return Ended::Closed;
        };
        let monitor = Monitor {
            base: &self.base,
            handle,
            descriptor_changed: wire.descriptor_changed.clone(),
            pulse: wire.pulse.clone(),
            wake: &mut self.wake,
            catalog: &mut self.catalog,
            entry: &mut self.entry,
            persisted: &mut self.persisted,
            route: &route,
            outrun,
            status: &mut self.status,
            updates: &self.updates,
        };
        let result = tokio::select! {
            outcome = wire.serve(&mut self.inbox, &self.updates, &mut self.watched) => outcome,
            check = monitor.run(liveness::describe_route) => match check {
                Ok(Some(replacement)) => {
                    journal::note(
                        &self.entry.id,
                        format_args!("switching route to={}", replacement.route.origin),
                    );
                    let replacement = replacement.replacing(&self.base, wire.env_seq);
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
        if wire.online_since.is_none() {
            self.base = Base::default();
        }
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

#[cfg(not(target_arch = "wasm32"))]
async fn last_list(id: &str) -> Option<EnvSnapshot> {
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        crate::env_cache::decode(&id, &crate::thread_cache::load_environment(&id)?)
    })
    .await
    .ok()?
}

#[cfg(target_arch = "wasm32")]
async fn last_list(id: &str) -> Option<EnvSnapshot> {
    let text = web::host().ok()?.read_environment(id).await.ok()??;
    crate::env_cache::decode(id, &text)
}

pub async fn pause(time: Duration) {
    delay(time).await
}

pub async fn supervise(
    entry: Saved,
    inbox: SessionInbox,
    updates: mpsc::Sender<Update>,
    wake: watch::Receiver<Wake>,
) {
    if let Some(snapshot) = last_list(&entry.id).await
        && updates
            .send(Update::Cached(Box::new(snapshot)))
            .await
            .is_err()
    {
        return;
    }
    let catalog = wake.borrow().catalog;
    let mut link = Supervised {
        base: Base::default(),
        catalog,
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
    use s1_protocol::rpc::{EventFrame, Op, Response, ServerMessage, StreamId};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    const ENVIRONMENT: &str = "fae55131-29bc-4927-b737-fff6dd256c77";

    fn saved(origin: &str) -> Saved {
        serde_json::from_value(serde_json::json!({
            "id": ENVIRONMENT, "label": "Host", "paired_origin": origin, "token": "unit",
            "routes": [{ "id": origin, "origin": origin, "network": "public" }]
        }))
        .unwrap()
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn removing_one_ssh_route_retires_only_its_own_forward() {
        let mut original = saved("ssh://build");
        original.routes[0].network = RouteNetwork::Ssh;
        let mut second = original.routes[0].clone();
        second.id = "ssh://alias".into();
        second.origin = second.id.clone();
        original.routes.push(second);
        let mut kept = original.clone();
        kept.routes.pop();
        assert_eq!(
            ssh::retiring(&original.status(), Some(&kept)),
            ["ssh://alias"]
        );
        assert!(ssh::retiring(&original.status(), Some(&original)).is_empty());
        kept.preferences.enabled = false;
        assert_eq!(
            ssh::retiring(&original.status(), Some(&kept)),
            ["ssh://build", "ssh://alias"]
        );
        assert_eq!(ssh::retiring(&kept.status(), None), ["ssh://build"]);
    }

    fn answer(request: &Request, result: serde_json::Value) -> ServerMessage {
        ServerMessage::Response(Response::success(&request.id, result))
    }

    fn greeting() -> serde_json::Value {
        serde_json::json!({
            "daemon_name": "Host", "daemon_version": "0", "version": PROTOCOL_VERSION,
            "environment_id": ENVIRONMENT
        })
    }

    #[test]
    fn computer_invitations_reuse_only_a_verified_online_standard_route() {
        let origin = "https://studio.example.org";
        let mut status = saved(origin).status();
        let mut hello: s1_protocol::ops::HelloResult = serde_json::from_value(greeting()).unwrap();
        hello.session_access = Some(remote::Grants::standard().access());
        status.hello = Some(hello.clone().into());
        status.phase = Phase::Connected;
        status.active_route = Some(origin.into());
        let matches = |s: &Status| pairing::connected(s, ENVIRONMENT, &[origin.into()]);
        assert!(matches(&status));
        assert!(!pairing::connected(&status, "other", &[origin.into()]));
        assert!(!pairing::connected(
            &status,
            ENVIRONMENT,
            &["https://other.example.org".into()]
        ));
        status.preferences.enabled = false;
        assert!(!matches(&status));
        status.preferences.enabled = true;
        status.phase = Phase::Backoff;
        assert!(!matches(&status));
        status.phase = Phase::Connected;
        hello.session_access = Some(remote::Grants::read_only().access());
        status.hello = Some(hello.into());
        assert!(!matches(&status));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn a_fresh_invitation_can_pair_again_but_a_late_answer_cannot_undo_removal() {
        let home = tempfile::tempdir().unwrap();
        crate::net::with_application_home(home.path().to_owned(), async {
            let candidate = || saved("https://studio.example.org");
            let first = pairing::Returns::capture().await.unwrap();
            let late = pairing::Returns::capture().await.unwrap();
            assert!(first.save(candidate()).await.unwrap().is_some());
            let existing = pairing::Returns::capture().await.unwrap();
            assert!(existing.save(candidate()).await.unwrap().is_none());
            remove(ENVIRONMENT).await.unwrap();
            assert!(late.save(candidate()).await.unwrap().is_none());
            let fresh = pairing::Returns::capture().await.unwrap();
            assert!(fresh.save(candidate()).await.unwrap().is_some());
            assert!(
                load()
                    .await
                    .unwrap()
                    .iter()
                    .any(|row| row.id == ENVIRONMENT)
            );
        })
        .await;
    }

    fn empty_environment() -> EnvSnapshot {
        serde_json::from_value(serde_json::json!({
            "env_seq": 7, "projects": [], "threads": [], "permissions": [], "agents": []
        }))
        .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_is_asked_for_everything_before_its_first_answer() {
        let (client, host) = tokio::io::duplex(64 * 1024);
        let mut host = Connection::new(host);
        let mut opening = Opening::new(Connection::new(client));
        let (open, other) = (ThreadId::from_raw("open"), ThreadId::from_raw("other"));
        let base = Base::default();
        let catchup = Catchup {
            base: &base,
            threads: vec![(open.clone(), Some(4))],
        };
        let answering = async {
            let mut asked = Vec::new();
            for _ in 0..3 {
                asked.push(host.recv_json::<Request>().await.unwrap().unwrap());
            }
            let [hello, sync, subscribe] = asked.try_into().unwrap();
            assert_eq!(subscribe.params["after_seq"], 4);
            let event = EventFrame {
                stream: StreamId::Thread(open.clone()),
                seq: 5,
                event: serde_json::json!({ "type": "noise" }),
            };
            let delta = SnapshotDelta::encode(empty_environment(), "instance".into(), &base.resume)
                .unwrap();
            for message in [
                answer(
                    &subscribe,
                    serde_json::json!({ "mode": "catchup", "from_seq": 4 }),
                ),
                ServerMessage::Event(event),
                answer(&hello, greeting()),
                answer(&sync, serde_json::to_value(delta).unwrap()),
            ] {
                host.send_json(&message).await.unwrap();
            }
        };
        let mut hop = Hop::Socket;
        let synchronizing = synchronize(&mut opening, ENVIRONMENT, &mut hop, true, &catchup);
        let (synchronized, ()) = tokio::join!(synchronizing, answering);
        let mut wire = opening.wire();
        wire.initial = Initial::Snapshot(Box::new(synchronized.unwrap().snapshot), None);

        let (_handle, mut inbox) = super::super::remote_channel();
        let (updates, mut seen) = mpsc::channel(8);
        let mut watched = Watched::from([(open.clone(), Some(4)), (other, None)]);
        let observe = async {
            assert!(matches!(seen.recv().await, Some(Update::Snapshot(s)) if s.env_seq == 7));
            assert!(matches!(seen.recv().await, Some(Update::Link(_))));
            assert!(matches!(seen.recv().await, Some(Update::Subscribed(id, _)) if id == open));
            assert!(matches!(seen.recv().await, Some(Update::Event(frame)) if frame.seq == 5));
            host.recv_json::<Request>().await.unwrap().unwrap()
        };
        let later = tokio::select! {
            _ = wire.serve(&mut inbox, &updates, &mut watched) => panic!("the session ended"),
            later = observe => later,
        };
        assert_eq!(
            (later.id.as_str(), later.params["thread_id"].as_str()),
            ("c_2", Some("other"))
        );
        assert_eq!(watched[&open], Some(5));
    }

    fn lease(conn: Connection, entry: &Saved, instance: &str) -> Lease {
        let mut base = Base::default();
        base.resume.instance = instance.into();
        Lease {
            base,
            hello: serde_json::from_value(greeting()).unwrap(),
            opening: Opening::new(conn),
            route: entry.routes[0].clone(),
            descriptor: described(),
            snapshot: empty_environment(),
            removed: None,
            seen: None,
            outrun: false,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_replacement_route_does_not_bring_back_an_older_environment() {
        let same = "instance:read";
        for (instance, seen, older) in [
            (same, 9, true),
            (same, 7, false),
            ("restarted:read", 9, false),
            ("", 9, false),
        ] {
            let (client, host) = tokio::io::duplex(64 * 1024);
            let mut host = Connection::new(host);
            let mut entry = saved("https://host.invalid");
            let mut status = entry.status();
            let mut base = Base::default();
            base.resume.instance = if instance.is_empty() { "" } else { same }.into();
            let lease = lease(Connection::new(client), &entry, instance).replacing(&base, seen);
            let (_handle, mut inbox) = super::super::remote_channel();
            let (mut wire, _) = lease.start(&mut entry, &inbox, &mut status);
            let (updates, mut observed) = mpsc::channel(8);
            let mut watched = Watched::new();
            let observe = async {
                let event = EventFrame {
                    stream: StreamId::Env,
                    seq: 8,
                    event: serde_json::json!({ "type": "noise" }),
                };
                host.send_json(&ServerMessage::Event(event)).await.unwrap();
                let mut snapshots = 0;
                loop {
                    match observed.recv().await.unwrap() {
                        Update::Snapshot(_) => snapshots += 1,
                        Update::Remote(status) => assert_eq!(status.phase, Phase::Connected),
                        Update::Event(_) => break snapshots,
                        other => panic!("unexpected update: {other:?}"),
                    }
                }
            };
            let snapshots = tokio::select! {
                _ = wire.serve(&mut inbox, &updates, &mut watched) => panic!("the session ended"),
                snapshots = observe => snapshots,
            };
            assert_eq!(snapshots, usize::from(!older), "{instance} {seen}");
            assert_eq!(wire.env_seq, if older { seen } else { 8 });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_older_host_is_asked_step_by_step() {
        let (client, host) = tokio::io::duplex(64 * 1024);
        let mut host = Connection::new(host);
        let mut opening = Opening::new(Connection::new(client));
        let base = Base::default();
        let catchup = Catchup {
            base: &base,
            threads: vec![(ThreadId::from_raw("open"), None)],
        };
        let answering = async {
            let hello = host.recv_json::<Request>().await.unwrap().unwrap();
            let next = tokio::time::timeout(Duration::from_secs(5), host.recv_json::<Request>());
            assert!(next.await.is_err());
            host.send_json(&answer(&hello, greeting())).await.unwrap();
            let snapshot = host.recv_json::<Request>().await.unwrap().unwrap();
            assert_eq!(snapshot.op, EnvSubscribe::NAME);
            let environment = serde_json::to_value(empty_environment()).unwrap();
            host.send_json(&answer(&snapshot, environment))
                .await
                .unwrap();
        };
        let mut hop = Hop::Socket;
        let synchronizing = synchronize(&mut opening, ENVIRONMENT, &mut hop, false, &catchup);
        let (synchronized, ()) = tokio::join!(synchronizing, answering);
        assert_eq!(synchronized.unwrap().snapshot.env_seq, 7);
        assert_eq!(hop, Hop::Snapshot);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_connection_during_the_handshake_is_not_an_invalid_answer() {
        for answered in [0, 1] {
            let (client, host) = tokio::io::duplex(64 * 1024);
            let mut host = Connection::new(host);
            let mut opening = Opening::new(Connection::new(client));
            let base = Base::default();
            let catchup = Catchup {
                base: &base,
                threads: Vec::new(),
            };
            let closing = async {
                let hello = host.recv_json::<Request>().await.unwrap().unwrap();
                for _ in 0..answered {
                    host.send_json(&answer(&hello, greeting())).await.unwrap();
                }
                drop(host);
            };
            let mut hop = Hop::Socket;
            let synchronizing = synchronize(&mut opening, ENVIRONMENT, &mut hop, true, &catchup);
            let (synchronized, ()) = tokio::join!(synchronizing, closing);
            assert_eq!(synchronized.err(), Some(Failure::EndpointUnavailable));
        }
    }

    fn described() -> Descriptor {
        serde_json::from_value(serde_json::json!({
            "environmentId": ENVIRONMENT, "label": "Host",
            "protocolVersion": PROTOCOL_VERSION, "directEndpoints": []
        }))
        .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn admission_runs_beside_the_probe_and_never_holds_a_route_back() {
        let route = saved("https://host.invalid").routes[0].clone();
        let started = tokio::time::Instant::now();
        let after = async |seconds| {
            delay(Duration::from_secs(seconds)).await;
            seconds
        };
        let probe = async {
            delay(Duration::from_secs(2)).await;
            Ok(described())
        };
        let mut reached = reach(route.clone(), probe, after(3)).await.unwrap();
        assert_eq!(started.elapsed(), Duration::from_secs(2));
        reached.admission.as_mut().await;
        assert_eq!(reached.admission.as_mut().take_output(), Some(3));
        assert_eq!(started.elapsed(), Duration::from_secs(3));

        let probe = async {
            delay(Duration::from_secs(2)).await;
            Err(Failure::Timeout)
        };
        assert_eq!(
            reach(route, probe, after(60)).await.err(),
            Some(Failure::Timeout)
        );
        assert_eq!(started.elapsed(), Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_plain_token_waits_until_the_host_has_shown_its_identity() {
        let client = http().unwrap();
        let entry = saved("http://192.168.1.8");
        let admitted = admit(&client, entry.clone(), entry.routes[0].clone(), true).await;
        assert!(matches!(admitted, Ok(None)));

        let mut expired = saved("https://host.invalid");
        expired.credential.proof_expires_at = Some(0);
        let admitted = admit(&client, expired.clone(), expired.routes[0].clone(), false).await;
        assert!(matches!(admitted, Ok(None)));
    }

    async fn answering(answers: &'static [&'static str]) -> Url {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}/ws", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut asked = Vec::new();
                while !asked.ends_with(b"\r\n\r\n") {
                    asked.push(stream.read_u8().await.unwrap());
                }
                let asked = String::from_utf8(asked).unwrap().to_ascii_lowercase();
                assert!(
                    asked.contains("upgrade: websocket") && asked.contains("sec-websocket-key")
                );
                let reply =
                    format!("HTTP/1.1 {answer}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        Url::parse(&origin).unwrap()
    }

    pub(super) async fn replying(status: &'static str, body: &'static str) -> Url {
        replying_after(status, body, || std::future::ready(())).await
    }

    pub(super) async fn replying_after<F: Future<Output = ()> + Send>(
        status: &'static str,
        body: &'static str,
        mut received: impl FnMut() -> F + Send + 'static,
    ) -> Url {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut asked = Vec::new();
                while !asked.ends_with(b"\r\n\r\n") {
                    asked.push(stream.read_u8().await.unwrap());
                }
                let asked = String::from_utf8(asked).unwrap().to_ascii_lowercase();
                let sent = asked
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .map_or(0, |length| length.parse().unwrap());
                stream.read_exact(&mut vec![0; sent]).await.unwrap();
                received().await;
                let length = body.len();
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
                );
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        Url::parse(&origin).unwrap()
    }

    #[tokio::test]
    async fn a_proxy_serves_public_addresses_only_and_its_refusal_is_not_a_permission() {
        let proxy = replying("403 Forbidden", "").await;
        let host = replying("200 OK", "1").await;
        let client = Http::through(
            reqwest::Client::builder().proxy(reqwest::Proxy::all(proxy.as_str()).unwrap()),
        )
        .unwrap();
        let ask = async |origin: &str| {
            response::<u8>(&client, "GET", format!("{origin}path"), vec![], vec![]).await
        };
        assert_eq!(ask(host.as_str()).await, Ok(1));
        assert_eq!(
            ask("http://public.invalid/").await,
            Err(Failure::EndpointUnavailable)
        );
        for private in [
            "http://192.168.1.4:4100",
            "http://10.112.0.2:18791",
            "http://100.65.5.2",
            "https://host.tail.ts.net",
            "http://[fd7a:115c:a1e0::1]:4100",
            "http://127.0.0.1:4100",
        ] {
            assert!(direct(private), "{private}");
        }
        for public in ["https://relay.example.com", "http://203.0.113.7:4100"] {
            assert!(!direct(public), "{public}");
        }

        let host = replying("403 Forbidden", r#"{"code":"insufficient_scope"}"#).await;
        assert_eq!(ask(host.as_str()).await, Err(Failure::Permission));
    }

    #[tokio::test]
    async fn a_refused_upgrade_names_its_reason_and_a_broken_one_is_tried_directly() {
        let client = Http::through(reqwest::Client::builder()).unwrap();
        for (answers, failure) in [
            (
                &["426 Upgrade Required\r\nx-s1-protocol-major: 65535"][..],
                Failure::ClientUpdateRequired,
            ),
            (&["409 Conflict"][..], Failure::IdentityMismatch),
            (&["401 Unauthorized"][..], Failure::EndpointUnavailable),
            (
                &["502 Bad Gateway", "409 Conflict"][..],
                Failure::IdentityMismatch,
            ),
            (
                &[
                    "101 Switching Protocols\r\nupgrade: websocket\r\nsec-websocket-accept: wrong",
                    "409 Conflict",
                ][..],
                Failure::IdentityMismatch,
            ),
        ] {
            let url = answering(answers).await;
            let opened = native_socket(&client, url).await;
            assert_eq!(opened.err(), Some(failure), "{answers:?}");
        }
    }
    #[test]
    fn app_and_same_origin_browser_invites_reach_the_same_preview() {
        let (link, app) = pairing_links("https://host.invalid", "PAIR-CODE").unwrap();
        let (cold, clean) = incoming_pairing(app.as_str()).unwrap();
        assert_eq!(parse(&cold).unwrap(), parse(link.as_str()).unwrap());
        assert!(clean.is_none());
        let (web, clean) = incoming_pairing("https://host.invalid/#token=PAIR-CODE").unwrap();
        assert_eq!(parse(&web).unwrap(), parse(link.as_str()).unwrap());
        assert_eq!(clean.as_deref(), Some("https://host.invalid/"));
        assert!(incoming_pairing("https://host.invalid/").is_none());
        assert!(incoming_pairing("s1code://").is_none());
        assert!(incoming_pairing("s1code://open").is_none());
        let (link, app) = links("https://host.invalid", "ABCD", true).unwrap();
        for raw in [link.as_str(), app.as_str()] {
            assert!(parse_invitation(raw).unwrap().2);
            assert!(parse(raw).is_err(), "cannot be used as a peer link");
            assert!(incoming_pairing(raw).is_some());
        }
        assert!(parse_invitation("https://host.invalid/pair#token=A&computer=B").is_err());
        assert!(parse_invitation("https://host.invalid/pair#computer=A&computer=B").is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_peer_ends_the_snapshot_and_going_offline_clears_maintenance() {
        let (client, _peer) = tokio::io::duplex(4096);
        let mut opening = Opening::new(Connection::new(client));
        assert!(matches!(
            bounded(snapshot(&mut opening), Duration::from_secs(75)).await,
            Err(Failure::Timeout)
        ));
        let entry:Saved=serde_json::from_value(serde_json::json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Host","paired_origin":"https://host.invalid","token":"unit",
            "routes":[{"id":"https://host.invalid","origin":"https://host.invalid","network":"public"}]
        })).unwrap();
        let mut status = entry.status();

        let (network, mut offline) = watch::channel(Wake {
            online: false,
            ..Wake::default()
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
        status.connecting(false);
        status.retrying(Failure::SharingOff, false, Duration::from_secs(4));
        status.connecting(true);
        assert_eq!(
            (status.attempt, status.phase, status.failure),
            (2, Phase::Backoff, Some(Failure::SharingOff))
        );
        status.connecting(false);
        assert_eq!((status.phase, status.failure), (Phase::Connecting, None));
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
    fn an_ssh_route_keeps_its_target_and_shares_its_credential_with_secure_routes_only() {
        let mut entry = saved("ssh://me@box:2200");
        entry.validate().unwrap();
        entry.routes[0].network = network(&entry.paired_origin);
        assert_eq!(entry.routes[0].network, RouteNetwork::Ssh);

        let kept: Saved = serde_json::from_value(serde_json::to_value(&entry).unwrap()).unwrap();
        assert_eq!(kept.routes, entry.routes);
        for origin in ["ssh://me@box:2200/", "ssh://-oProxyCommand=x", "ftp://box"] {
            assert_eq!(saved(origin).validate(), Err(Failure::Storage), "{origin}");
        }
        let endpoint = |url: &str, kind| DirectEndpoint {
            http_base_url: url.into(),
            kind,
        };
        let reported = [
            endpoint("http://192.168.1.4:4100", Network::Lan),
            endpoint("https://box.tail.ts.net", Network::Tailnet),
        ];
        let origins: Vec<_> = routes(&entry, &reported, "ssh://me@box:2200")
            .into_iter()
            .map(|route| route.origin)
            .collect();
        assert_eq!(
            origins,
            [
                "https://box.tail.ts.net".to_owned(),
                "ssh://me@box:2200".to_owned(),
            ]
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
        for nearby in [
            "http://studio.local:4100",
            "http://169.254.3.4:4100",
            "http://[fe80::1]:4100",
            "http://[fd00::5]:4100",
        ] {
            assert_eq!(network(nearby), RouteNetwork::Lan, "{nearby}");
        }
        assert_eq!(network("http://studio.example"), RouteNetwork::Public);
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
    fn a_status_from_before_an_edit_does_not_bring_the_old_choices_back() {
        let (first, second) = ("https://one.invalid", "https://two.invalid");
        let mut entry = saved(first);
        let mut other = entry.routes[0].clone();
        (other.id, other.origin) = (second.into(), second.into());
        entry.routes.push(other);
        let ids = |status: &Status| -> Vec<_> {
            status.routes.iter().map(|route| route.id.clone()).collect()
        };
        let mut late = entry.status();
        let order = CatalogEdit::Order(vec![second.into(), first.into()]);
        entry.apply(&order).unwrap();
        entry.revision += 1;
        let shown = entry.status();
        late.phase = Phase::Connected;
        late.keep_later_edits(&shown);
        assert_eq!(late.phase, Phase::Connected);
        assert_eq!(ids(&late), [second, first]);
        assert_eq!(late.preferences, shown.preferences);

        let known = entry.status();
        entry.routes.pop();
        entry.revision += 1;
        let mut latest = entry.status();
        latest.keep_later_edits(&known);
        assert_eq!(ids(&latest), [second]);
    }

    #[test]
    fn a_new_address_joins_its_kind_in_the_chosen_order() {
        let relay = "https://relay.invalid";
        let route = |origin: &str| Route {
            connect: origin == relay,
            learned: true,
            credential_origin: None,
            link: None,
            id: origin.into(),
            origin: origin.into(),
            network: network(origin),
        };
        let (wifi, moved) = ("http://192.168.1.8:4100", "http://192.168.1.9:4100");
        let (tailnet, ssh) = ("https://box.tail.ts.net", "ssh://me@box");
        let place = |known: &[&str], order: &[&str], added: RouteNetwork, connect: bool| {
            let mut entry = saved("https://unused.invalid");
            entry.routes = known.iter().copied().map(route).collect();
            entry.preferences.route_order = order.iter().map(|id| (*id).to_owned()).collect();
            let place = entry.status().place_for(added, connect);
            let mut routes = entry.routes.clone();
            arrange(&mut routes, &entry.preferences.route_order);
            assert!(
                routes
                    .iter()
                    .map(|r| r.id.as_str())
                    .eq(known.iter().copied())
            );
            place
        };
        let (lan, vpn) = (RouteNetwork::Lan, RouteNetwork::Tailnet);
        assert_eq!(place(&[wifi, ssh, relay], &[], vpn, false), 1);
        assert_eq!(place(&[wifi, ssh], &[], RouteNetwork::Public, true), 2);
        assert_eq!(place(&[relay, wifi], &[relay, wifi], vpn, false), 2);
        assert_eq!(place(&[relay, ssh], &[relay, ssh], lan, false), 2);
        assert_eq!(
            place(&[relay, wifi, ssh], &[relay, wifi, ssh], lan, false),
            2
        );
        assert_eq!(
            place(&[relay, tailnet], &[relay, wifi, tailnet], lan, false),
            1
        );

        let mut routes = [route(relay), route(moved), route(tailnet)];
        let order = [tailnet, wifi, relay].map(str::to_owned);
        arrange(&mut routes, &order);
        assert_eq!(routes.map(|route| route.id), [tailnet, moved, relay]);
    }

    #[test]
    fn a_way_that_is_turned_off_stays_off_for_its_new_addresses_and_never_leaves_none() {
        let relay = "https://relay.invalid";
        let route = |origin: &str| Route {
            connect: origin == relay,
            learned: true,
            credential_origin: None,
            link: None,
            id: origin.into(),
            origin: origin.into(),
            network: network(origin),
        };
        let (wifi, moved) = ("http://192.168.1.8:4100", "http://192.168.1.9:4100");
        let mut entry = saved("https://unused.invalid");
        entry.routes = [wifi, "ssh://me@box", relay].map(route).to_vec();
        let used = |entry: &Saved| {
            let stops = |route: &&Route| !entry.preferences.stops(&entry.routes, route);
            entry
                .routes
                .iter()
                .filter(stops)
                .map(|route| route.id.clone())
                .collect::<Vec<_>>()
        };
        let stop = |ids: &[&str]| CatalogEdit::Stop(ids.iter().map(|id| (*id).into()).collect());
        let every = entry.apply(&stop(&[wifi, "ssh://me@box", relay]));
        assert!(matches!(every, Err(EditFailure::LastRoute)));
        assert!(entry.apply(&stop(&["http://gone.invalid"])).is_err());
        entry.apply(&stop(&[wifi, relay])).unwrap();
        assert_eq!(used(&entry), ["ssh://me@box"]);

        entry.routes[0] = route(moved);
        assert_eq!(used(&entry), ["ssh://me@box"]);
        entry.routes.remove(1);
        assert_eq!(used(&entry), [moved, relay]);
        entry.apply(&stop(&[])).unwrap();
        assert!(entry.preferences.stopped.is_empty());
    }

    #[test]
    fn an_ssh_way_names_the_network_that_carries_it() {
        let route = |origin: &str| Route {
            connect: false,
            learned: false,
            credential_origin: None,
            link: None,
            id: origin.into(),
            origin: origin.into(),
            network: network(origin),
        };
        let beside = [route("http://100.101.102.103:4100")];
        let carried = |origin: &str| route(origin).carrier(&beside);
        assert_eq!(carried("ssh://me@192.168.1.4"), Some(RouteNetwork::Lan));
        assert_eq!(carried("ssh://me@studio.local"), Some(RouteNetwork::Lan));
        assert_eq!(
            carried("ssh://box.tail.ts.net"),
            Some(RouteNetwork::Tailnet)
        );
        assert_eq!(carried("ssh://me@workbox"), None);
        assert_eq!(carried("http://192.168.1.4:4100"), None);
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
