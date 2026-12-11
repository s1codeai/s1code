use crate::{
    bridge::Bridge,
    codes::FailureCode,
    rpc::{self, Fallible},
    view::env::RouteNetwork,
};
use nsh_core::prelude::*;
use qrcode::{QrCode, render::svg};
use s1_protocol::{
    ops::{AccessGet, Empty, PairIssue},
    remote::{AuthorizedClient, Grants, PairOptions, PendingLink, Scope, ShareState},
};

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct HostAccessView {
    pub network_access: NetworkAccessView,
    pub endpoints: Vec<ShareEndpointView>,
    pub can_configure_serve: bool,
    pub links: Vec<PairingLinkView>,
    pub clients: Vec<AuthorizedClientView>,
    pub scopes: Vec<String>,
    pub error: Option<FailureCode>,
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
    pub scopes: Vec<String>,
    pub access: AccessLevel,
}

#[derive(Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum AccessLevel {
    ReadOnly,
    Standard,
    Custom,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct AuthorizedClientView {
    pub id: String,
    pub name: String,
    pub paired_at: f64,
    pub last_seen_at: f64,
    pub scopes: Vec<String>,
    pub current: bool,
    pub connected: bool,
    pub revoked_at: Option<f64>,
    pub access: AccessLevel,
}

impl Bridge<String> for Scope {
    fn bridge(self) -> String {
        self.as_str().into()
    }
}
fn access_level(scopes: &[Scope]) -> AccessLevel {
    let read_only = Grants::read_only();
    if scopes.iter().all(|scope| read_only.contains(*scope)) {
        return AccessLevel::ReadOnly;
    }
    if Grants::standard()
        .scopes()
        .iter()
        .all(|scope| scopes.contains(scope))
    {
        return AccessLevel::Standard;
    }
    AccessLevel::Custom
}
impl From<PendingLink> for PairingLinkView {
    fn from(link: PendingLink) -> Self {
        Self {
            access: access_level(&link.scopes),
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
            access: access_level(&client.scopes),
            id: client.id,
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
    pub scopes: Option<Vec<String>>,
    pub ttl_seconds: Option<u32>,
    pub tailscale: bool,
}
rpc::fallible!(HostAccessView, IssuedPairingLink);

pub async fn snapshot(env: &str) -> HostAccessView {
    match rpc::call::<AccessGet>(env, &Empty {}).await {
        Ok(s) => HostAccessView {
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
            links: s.links.bridge(),
            clients: s.clients.bridge(),
            scopes: s.scopes.bridge(),
            error: None,
        },
        Err(e) => HostAccessView::failed(e),
    }
}

pub async fn issue(env: &str, options: CreatePairingOptions) -> IssuedPairingLink {
    let scopes = options.scopes.map(|scopes| {
        if scopes.is_empty() {
            return None;
        }
        scopes
            .iter()
            .map(|s| Scope::parse(s))
            .collect::<Option<Vec<_>>>()
    });
    let scopes = match scopes {
        Some(Some(scopes)) => scopes,
        None => Vec::new(),
        Some(None) => return IssuedPairingLink::failed(FailureCode::InvalidParams.into()),
    };
    let options = PairOptions {
        label: options.label,
        scopes,
        read_only: options.read_only,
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
    let mut endpoints = Vec::new();
    for endpoint in grant.endpoints {
        let Ok((link, app)) =
            s1_client_core::net::remote::pairing_links(&endpoint.origin, &grant.code)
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
        code: Some(grant.code),
        origin: Some(grant.origin),
        expires_at: Some(grant.expires_at as f64),
        endpoints,
        error: None,
    }
}
