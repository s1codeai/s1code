use crate::{
    bridge::{Bridge, view_from},
    codes::FailureCode,
    rpc::{self, Fallible},
};
use nsh_core::prelude::*;
use qrcode::{QrCode, render::svg};
use s1_protocol::{
    ops::{AccessGet, Empty, PairIssue},
    remote::{AuthorizedClient, PairOptions, PendingLink, Scope, ShareState},
};

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct HostAccessView {
    pub links: Vec<PairingLinkView>,
    pub clients: Vec<AuthorizedClientView>,
    pub scopes: Vec<String>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct PairingLinkView {
    pub id: String,
    pub label: Option<String>,
    pub created_at: f64,
    pub expires_at: f64,
    pub scopes: Vec<String>,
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
}

impl Bridge<String> for Scope {
    fn bridge(self) -> String {
        self.as_str().into()
    }
}
view_from!(PendingLink => PairingLinkView { id, label, created_at, expires_at, scopes });
view_from!(AuthorizedClient => AuthorizedClientView { id, name, paired_at, last_seen_at, scopes, current, connected, revoked_at });

#[derive(Clone, PartialEq, PropEnum)]
pub enum EndpointState {
    Ready,
    HttpsPending,
    Loopback,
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
        Err(e) => return IssuedPairingLink::failed(e),
    };
    let mut endpoints = Vec::new();
    for endpoint in grant.endpoints {
        let Ok((link, app)) =
            s1_client_core::net::remote::pairing_links(&endpoint.origin, &grant.code)
        else {
            return IssuedPairingLink::failed(FailureCode::InvalidPairingLink.into());
        };
        let state = match endpoint.state {
            ShareState::Loopback => EndpointState::Loopback,
            ShareState::HttpsPending => EndpointState::HttpsPending,
            ShareState::Ready => EndpointState::Ready,
        };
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
        id: Some(grant.id),
        code: Some(grant.code),
        origin: Some(grant.origin),
        expires_at: Some(grant.expires_at as f64),
        endpoints,
        error: None,
    }
}
