use crate::{
    actions,
    bridge::{ActionResult, Bridge},
    codes::{AccessLevel, AgentPolicy, FailureCode, PairingScope, PeerAccess, RouteNetwork},
    live::remote,
    rpc::{self, Fallible},
};
use nsh_core::prelude::*;
use qrcode::{QrCode, render::svg};
use s1_client_core::net::remote::pairing;
use s1_protocol::{
    ops::{
        AccessGet, ComputerInvite, DeviceAccessSet, DeviceRevoke, Empty, PairIssue, SessionRevoke,
        SharingConfigure, TailnetAccessConfigure,
    },
    remote::{
        AccessDevice, AuthorizedClient, DeviceAccess, DeviceRef, Grants, NetworkAccessOptions,
        PairOptions, PendingLink, Scope, SessionRevocation, ShareState, SharingOptions,
    },
};

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct HostAccessView {
    pub tailnet_access: Option<bool>,
    pub computer_origin: Option<String>,
    pub network_access: NetworkAccessView,
    pub endpoints: Vec<ShareEndpointView>,
    pub can_configure_serve: bool,
    pub can_manage_devices: bool,
    pub links: Vec<PairingLinkView>,
    pub clients: Vec<AuthorizedClientView>,
    pub devices: Vec<AccessDeviceView>,
    pub sharing: Option<bool>,
    pub agents: Option<AgentPolicy>,
    pub pairing: PairingChoices,
    pub error: Option<FailureCode>,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct AccessDeviceView {
    pub id: String,
    pub name: String,
    pub account: bool,
    pub scopes: Vec<PairingScope>,
    pub access: AccessLevel,
    pub adjustable: bool,
    pub added_at: f64,
    pub last_seen_at: f64,
    pub current: bool,
    pub connected: bool,
    pub env_id: Option<String>,
}

const SESSION: &str = "session:";

impl From<AccessDevice> for AccessDeviceView {
    fn from(device: AccessDevice) -> Self {
        Self {
            access: Grants::from_scopes(&device.scopes).level().into(),
            id: device.id,
            name: device.name,
            account: device.account,
            scopes: device.scopes.bridge(),
            adjustable: true,
            added_at: device.added_at.bridge(),
            last_seen_at: device.last_seen_at.bridge(),
            current: device.current,
            connected: device.connected,
            env_id: device.machine_id,
        }
    }
}

impl From<&AuthorizedClient> for AccessDeviceView {
    fn from(client: &AuthorizedClient) -> Self {
        Self {
            access: Grants::from_scopes(&client.scopes).level().into(),
            id: format!("{SESSION}{}", client.id),
            name: client.name.clone(),
            account: false,
            scopes: client.scopes.clone().bridge(),
            adjustable: false,
            added_at: client.paired_at.bridge(),
            last_seen_at: client.last_seen_at.bridge(),
            current: client.current,
            connected: client.connected,
            env_id: None,
        }
    }
}

fn listed(
    devices: Option<Vec<AccessDevice>>,
    clients: &[AuthorizedClient],
) -> Vec<AccessDeviceView> {
    match devices {
        Some(devices) => devices.into_iter().map(Into::into).collect(),
        None => clients
            .iter()
            .filter(|client| !client.agent_link && client.revoked_at.is_none())
            .map(Into::into)
            .collect(),
    }
}

pub async fn remove_device(env: &str, id: String) -> ActionResult {
    match id.strip_prefix(SESSION) {
        Some(id) => {
            let target = SessionRevocation::Device { id: id.to_owned() };
            actions::perform::<SessionRevoke>(env, &target).await
        }
        None => actions::perform::<DeviceRevoke>(env, &DeviceRef { id }).await,
    }
}

pub async fn set_device_access(env: &str, id: String, scopes: Vec<PairingScope>) -> ActionResult {
    let scopes = scopes.into_iter().map(Scope::from).collect();
    actions::perform::<DeviceAccessSet>(env, &DeviceAccess { id, scopes }).await
}

pub async fn share(env: &str, enabled: Option<bool>, agents: Option<AgentPolicy>) -> ActionResult {
    let options = SharingOptions {
        enabled,
        agents: agents.map(Into::into),
    };
    actions::perform::<SharingConfigure>(env, &options).await
}

#[derive(Clone, PartialEq, JsObject)]
pub struct NetworkAccessView {
    pub enabled: bool,
    pub active: bool,
    pub locked: bool,
}

impl From<s1_protocol::remote::NetworkAccess> for NetworkAccessView {
    fn from(state: s1_protocol::remote::NetworkAccess) -> Self {
        Self {
            enabled: state.enabled,
            active: state.active,
            locked: state.locked,
        }
    }
}

impl Default for NetworkAccessView {
    fn default() -> Self {
        s1_protocol::remote::NetworkAccess::default().into()
    }
}

#[derive(Clone, PartialEq, JsObject)]
pub struct PairingLinkView {
    pub id: String,
    pub label: Option<String>,
    pub created_at: f64,
    pub expires_at: f64,
    pub scopes: Vec<PairingScope>,
    pub access: AccessLevel,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct AuthorizedClientView {
    pub id: String,
    pub agent_link: bool,
    pub env_id: Option<String>,
    pub revocable_sessions: Option<u32>,
    pub peer_access: Option<PeerAccess>,
    pub expires_at: Option<f64>,
    pub name: String,
    pub paired_at: f64,
    pub last_seen_at: f64,
    pub scopes: Vec<PairingScope>,
    pub current: bool,
    pub connected: bool,
    pub revoked_at: Option<f64>,
    pub access: AccessLevel,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct PairingChoices {
    pub available: Vec<PairingScope>,
    pub standard: Vec<PairingScope>,
    pub read_only: Vec<PairingScope>,
    pub limited: bool,
}

impl From<pairing::Choices> for PairingChoices {
    fn from(choices: pairing::Choices) -> Self {
        Self {
            available: choices.available.bridge(),
            standard: choices.standard.bridge(),
            read_only: choices.read_only.bridge(),
            limited: choices.limited,
        }
    }
}

pub fn toggle_scope(
    held: Vec<PairingScope>,
    selected: Vec<PairingScope>,
    scope: PairingScope,
    enabled: bool,
) -> Vec<PairingScope> {
    let convert =
        |scopes: Vec<PairingScope>| scopes.into_iter().map(Scope::from).collect::<Vec<_>>();
    pairing::toggle(&convert(held), &convert(selected), scope.into(), enabled).bridge()
}

impl From<PendingLink> for PairingLinkView {
    fn from(link: PendingLink) -> Self {
        Self {
            access: Grants::from_scopes(&link.scopes).level().into(),
            id: link.id,
            label: link.label,
            created_at: link.created_at.bridge(),
            expires_at: link.expires_at.bridge(),
            scopes: link.scopes.bridge(),
        }
    }
}
impl Bridge<PairingLinkView> for PendingLink {
    fn bridge(self) -> PairingLinkView {
        self.into()
    }
}
impl From<AuthorizedClient> for AuthorizedClientView {
    fn from(client: AuthorizedClient) -> Self {
        Self {
            access: Grants::from_scopes(&client.scopes).level().into(),
            id: client.id,
            agent_link: client.agent_link,
            env_id: client.machine_id,
            revocable_sessions: client.revocable_sessions,
            peer_access: client.peer_access.map(Into::into),
            expires_at: client.expires_at.bridge(),
            name: client.name,
            paired_at: client.paired_at.bridge(),
            last_seen_at: client.last_seen_at.bridge(),
            scopes: client.scopes.bridge(),
            current: client.current,
            connected: client.connected,
            revoked_at: client.revoked_at.bridge(),
        }
    }
}
impl Bridge<AuthorizedClientView> for AuthorizedClient {
    fn bridge(self) -> AuthorizedClientView {
        self.into()
    }
}

#[derive(Clone, PartialEq, PropEnum)]
pub enum EndpointState {
    Ready,
    HttpsPending,
    Loopback,
}
impl From<ShareState> for EndpointState {
    fn from(state: ShareState) -> Self {
        match state {
            ShareState::Loopback => Self::Loopback,
            ShareState::Ready => Self::Ready,
            ShareState::HttpsPending => Self::HttpsPending,
        }
    }
}
#[derive(Clone, PartialEq, JsObject)]
pub struct ShareEndpointView {
    pub origin: String,
    pub state: EndpointState,
    pub network: RouteNetwork,
}
#[derive(Clone, PartialEq, JsObject)]
pub struct PairingEndpointView {
    pub origin: String,
    pub state: EndpointState,
    pub link: String,
    pub app_link: String,
    pub qr_svg: Option<String>,
}
#[derive(Clone, Default, PartialEq, JsObject)]
pub struct IssuedPairingLink {
    pub tailnet_reason: Option<String>,
    pub id: Option<String>,
    pub code: Option<String>,
    pub origin: Option<String>,
    pub expires_at: Option<f64>,
    pub endpoints: Vec<PairingEndpointView>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct CreatePairingOptions {
    pub label: Option<String>,
    pub read_only: bool,
    pub scopes: Option<Vec<PairingScope>>,
    pub ttl_seconds: Option<u32>,
    pub tailscale: bool,
}
rpc::fallible!(HostAccessView, IssuedPairingLink);

pub async fn snapshot(env: &str) -> HostAccessView {
    match rpc::call::<AccessGet>(env, &Empty {}).await {
        Ok(s) => HostAccessView {
            tailnet_access: s.tailnet_access,
            computer_origin: pairing::computer_origins(&s.endpoints).into_iter().next(),
            network_access: s.network_access.into(),
            endpoints: s
                .endpoints
                .into_iter()
                .map(|e| ShareEndpointView {
                    network: s1_client_core::net::remote::network(&e.origin).into(),
                    origin: e.origin,
                    state: e.state.into(),
                })
                .collect(),
            can_configure_serve: s.can_configure_serve,
            can_manage_devices: s.scopes.contains(&Scope::AccessWrite),
            links: s.links.bridge(),
            sharing: s.agents.is_some().then_some(s.sharing),
            agents: s.agents.map(Into::into),
            devices: listed(s.devices, &s.clients),
            clients: s.clients.bridge(),
            pairing: pairing::choices(&s.scopes).into(),
            error: None,
        },
        Err(e) => HostAccessView::failed(e),
    }
}

pub async fn set_tailnet(env: &str, enabled: bool) -> ActionResult {
    let cuts_itself_off = !enabled
        && remote::route_in_use(env, |route| {
            route.network == s1_client_core::net::remote::RouteNetwork::Tailnet && !route.connect
        }) == Some(true);
    let options = NetworkAccessOptions { enabled };
    let result = actions::perform::<TailnetAccessConfigure>(env, &options).await;
    remote::survey(env);
    if cuts_itself_off && result.code == Some(FailureCode::Disconnected) {
        return ActionResult::ok();
    }
    result
}

pub async fn issue(env: &str, options: CreatePairingOptions) -> IssuedPairingLink {
    let scopes = match options.scopes {
        Some(items)
            if items.contains(&PairingScope::Read)
                && (!items.contains(&PairingScope::TerminalOperate)
                    || items.contains(&PairingScope::TerminalRead)) =>
        {
            items.into_iter().map(Scope::from).collect()
        }
        Some(_) => return IssuedPairingLink::failed(FailureCode::InvalidParams.into()),
        None => Vec::new(),
    };
    let options = PairOptions {
        label: options.label,
        scopes,
        read_only: options.read_only,
        owner: false,
        ttl_seconds: options.ttl_seconds,
        tailscale: options.tailscale,
        serve_port: None,
    };
    let grant = match rpc::call::<PairIssue>(env, &options).await {
        Ok(g) => g,
        Err(e) => {
            let tailnet_reason = e.text("reason").map(str::to_owned);
            return IssuedPairingLink {
                tailnet_reason,
                ..IssuedPairingLink::failed(e)
            };
        }
    };
    render(grant, false)
}

pub async fn invite_computer() -> IssuedPairingLink {
    let mut grant = match rpc::call::<ComputerInvite>(crate::state::LOCAL, &Empty {}).await {
        Ok(grant) => grant,
        Err(error) => return IssuedPairingLink::failed(error),
    };
    let origins = pairing::computer_origins(&grant.endpoints);
    let Some(origin) = origins.first() else {
        crate::computers::revoke(grant.id).await;
        return IssuedPairingLink::failed(FailureCode::RemoteEndpointUnavailable.into());
    };
    grant.origin = origin.clone();
    grant
        .endpoints
        .retain(|endpoint| origins.contains(&endpoint.origin));
    grant
        .endpoints
        .sort_by_key(|endpoint| origins.iter().position(|item| *item == endpoint.origin));
    let id = grant.id.clone();
    let result = render(grant, true);
    if result.error.is_some() {
        crate::computers::revoke(id).await;
    }
    result
}

fn render(grant: s1_protocol::remote::PairingGrant, computer: bool) -> IssuedPairingLink {
    let mut endpoints = Vec::new();
    for endpoint in grant.endpoints {
        let Ok((link, app)) =
            s1_client_core::net::remote::links(&endpoint.origin, &grant.code, computer)
        else {
            return IssuedPairingLink::failed(FailureCode::InvalidPairingLink.into());
        };
        let state = endpoint.state.into();
        let qr_svg = if state == EndpointState::Ready {
            match QrCode::new(link.as_str()) {
                Ok(qr) => Some(qr.render::<svg::Color>().build()),
                Err(_) => return IssuedPairingLink::failed(FailureCode::InvalidPairingLink.into()),
            }
        } else {
            None
        };
        endpoints.push(PairingEndpointView {
            origin: endpoint.origin,
            state,
            link: link.into(),
            app_link: app.into(),
            qr_svg,
        });
    }
    IssuedPairingLink {
        tailnet_reason: None,
        id: Some(grant.id),
        code: (!computer).then_some(grant.code),
        origin: Some(grant.origin),
        expires_at: Some(grant.expires_at as f64),
        endpoints,
        error: None,
    }
}
