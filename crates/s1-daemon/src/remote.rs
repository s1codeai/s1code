mod access;
mod dpop;
mod endpoints;
mod identity;
pub(crate) mod permissions;
mod tailscale;

use crate::engine::Engine;
use crate::rpc::server::Principal;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bytes::Bytes;
pub(crate) use dpop::Proof;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
pub use identity::Identity;
use s1_protocol::remote::*;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{handshake::server::create_response_with_body, protocol::Role},
};

const GRANT_MS: i64 = 300_000;
const ACCESS_MS: i64 = 3_600_000;
const SESSION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const TICKET_MS: i64 = 300_000;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid_scope")]
    Scope,
    #[error("invalid_credential")]
    Invalid,
    #[error("invalid_request")]
    Request,
    #[error("unknown_device")]
    Device,
    #[error("auth_unavailable")]
    Unavailable,
    #[error(transparent)]
    Store(#[from] rusqlite::Error),
}

pub struct Origin {
    signer: access::Signer,
    serve: tailscale::Serve,
    pub identity: Identity,
    pub address: SocketAddr,
    pub endpoints: Vec<DirectEndpoint>,
    invalidation: watch::Sender<()>,
}

pub async fn listen(
    engine: Arc<Engine>,
    mut bind: SocketAddr,
    home: &Path,
) -> io::Result<SocketAddr> {
    if !endpoints::private(bind.ip()) && !bind.ip().is_unspecified() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let identity = Identity::load(home)?;
    let port_file = home.join("remote-port");
    let auto = bind.port() == 0;
    if auto {
        match std::fs::read_to_string(&port_file) {
            Ok(port) => bind.set_port(
                port.trim()
                    .parse()
                    .map_err(|_| io::ErrorKind::InvalidData)?,
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    let listener = TcpListener::bind(bind).await?;
    let address = listener.local_addr()?;
    if auto {
        crate::atomic_file::write_atomic(&port_file, |file| writeln!(file, "{}", address.port()))?
    }
    let origin = Origin {
        signer: access::Signer::load(home)?,
        serve: tailscale::Serve::load(home)?,
        identity,
        address,
        endpoints: endpoints::advertised(address)?,
        invalidation: watch::Sender::new(()),
    };
    engine
        .remote
        .set(origin)
        .map_err(|_| io::ErrorKind::AlreadyExists)?;
    tokio::spawn(async move {
        let mut closing = engine.closing();
        loop {
            let accepted = tokio::select! {result=listener.accept()=>result, _=closing.wait_for(|closed|*closed)=>break};
            let Ok((stream, peer)) = accepted else { break };
            if !endpoints::private(peer.ip())
                || !stream
                    .local_addr()
                    .is_ok_and(|addr| endpoints::private(addr.ip()))
            {
                continue;
            }
            let engine = engine.clone();
            tokio::spawn(async move {
                let handler = service_fn(move |request| {
                    let engine = engine.clone();
                    async move {
                        let mut response = route(engine, request).await.unwrap_or_else(failure);
                        let headers = response.headers_mut();
                        headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
                        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
                        Ok::<_, Infallible>(response)
                    }
                });
                if let Err(error) = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), handler)
                    .with_upgrades()
                    .await
                {
                    tracing::debug!(%error,"remote connection closed")
                }
            });
        }
    });
    Ok(address)
}

impl Origin {
    pub fn descriptor(&self, engine: &Engine) -> Descriptor {
        let mut direct_endpoints = self.endpoints.clone();
        direct_endpoints.extend(self.serve.endpoint());
        Descriptor {
            capabilities: Capabilities {
                access_token_renewal: true,
            },
            environment_id: self.identity.id.to_string(),
            label: engine.name().into(),
            protocol_version: s1_protocol::PROTOCOL_VERSION,
            direct_endpoints,
        }
    }
    pub fn grant(&self, engine: &Engine, grants: &Grants) -> Result<PairingGrant, AuthError> {
        const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
        let mut bytes = [0; 12];
        getrandom::fill(&mut bytes).map_err(|_| AuthError::Unavailable)?;
        let code = bytes
            .iter()
            .map(|byte| ALPHABET[usize::from(byte & 31)] as char)
            .collect::<String>();
        let now = engine.clock().now_ms();
        engine
            .store()
            .grant(&dpop::digest(&code), grants, now, now + GRANT_MS)?;
        let fallback = if self.address.ip().is_unspecified() {
            SocketAddr::from(([127, 0, 0, 1], self.address.port()))
        } else {
            self.address
        };
        let origin = self
            .endpoints
            .first()
            .map(|e| e.http_base_url.trim_end_matches('/').into())
            .unwrap_or_else(|| format!("http://{fallback}"));
        Ok(PairingGrant {
            https_pending: false,
            code,
            origin,
            expires_at: now + GRANT_MS,
        })
    }
    pub fn devices(&self, engine: &Engine) -> Result<Vec<Device>, AuthError> {
        engine.store().devices()
    }
    pub fn revoke(&self, engine: &Engine, id: &str) -> Result<(), AuthError> {
        if !engine.store().revoke(id, engine.clock().now_ms())? {
            return Err(AuthError::Device);
        }
        self.invalidation.send_replace(());
        Ok(())
    }
}

fn random_token() -> Result<String, AuthError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| AuthError::Unavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

type Reply = Response<Full<Bytes>>;

fn empty(status: StatusCode) -> Reply {
    let mut r = Response::new(Full::new(Bytes::new()));
    *r.status_mut() = status;
    r
}
fn json(value: impl Serialize) -> Result<Reply, AuthError> {
    let mut r = Response::new(Full::new(Bytes::from(
        serde_json::to_vec(&value).map_err(|_| AuthError::Unavailable)?,
    )));
    r.headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    Ok(r)
}
fn failure(error: AuthError) -> Reply {
    let (status, code) = match error {
        AuthError::Invalid => (StatusCode::UNAUTHORIZED, "invalid_credential"),
        AuthError::Request => (StatusCode::BAD_REQUEST, "invalid_request"),
        AuthError::Scope => (StatusCode::BAD_REQUEST, "invalid_scope"),
        AuthError::Device => (StatusCode::NOT_FOUND, "unknown_device"),
        AuthError::Unavailable => (StatusCode::INTERNAL_SERVER_ERROR, "auth_unavailable"),
        AuthError::Store(error) => {
            tracing::error!(%error,"remote auth storage failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "auth_unavailable")
        }
    };
    let mut r = json(serde_json::json!({"code":code})).unwrap_or_else(|_| empty(status));
    *r.status_mut() = status;
    r
}

#[derive(Deserialize)]
struct UpgradeQuery {
    #[serde(rename = "wsTicket")]
    ticket: String,
    dpop: Option<String>,
}

async fn route(engine: Arc<Engine>, mut request: Request<Incoming>) -> Result<Reply, AuthError> {
    let origin = engine.remote.get().ok_or(AuthError::Unavailable)?;
    let path = request.uri().path();
    let method = request.method();
    if *method == Method::OPTIONS && [TOKEN, RPC_TICKET, DESCRIPTOR].contains(&path) {
        let mut r = empty(StatusCode::NO_CONTENT);
        r.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "GET, POST, OPTIONS".parse().unwrap(),
        );
        r.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "authorization, dpop, content-type".parse().unwrap(),
        );
        return Ok(r);
    }
    if *method == Method::GET {
        if path == PAIR {
            let mut response = Response::new(Full::new(Bytes::from_static(include_bytes!(
                "remote/pair.html"
            ))));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::REFERRER_POLICY,
                header::HeaderValue::from_static("no-referrer"),
            );
            response.headers_mut().insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static("default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'"));
            return Ok(response);
        }
        if path == "/healthz" {
            return Ok(empty(StatusCode::NO_CONTENT));
        }
        if path == DESCRIPTOR {
            if origin.serve.due() {
                let host = engine.clone();
                tokio::spawn(async move {
                    if let Some(origin) = host.remote.get() {
                        origin.serve.refresh(&origin.identity.id.to_string()).await;
                    }
                });
            }
            return json(origin.descriptor(&engine));
        }
    }
    let now = engine.clock().now_ms();
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .ok_or(AuthError::Request)?;
    let scheme = if request
        .headers()
        .get("x-forwarded-proto")
        .is_some_and(|proto| proto == "https")
    {
        "https"
    } else {
        "http"
    };
    let external =
        url::Url::parse(&format!("{scheme}://{host}{path}")).map_err(|_| AuthError::Request)?;
    let proof_header = request
        .headers()
        .get("dpop")
        .map(|h| h.to_str().map_err(|_| AuthError::Invalid))
        .transpose()?;
    let proof = |jwt: Option<&str>, token: Option<&str>| {
        jwt.map(|jwt| dpop::verify(jwt, method.as_str(), external.as_str(), token, now))
            .transpose()
    };
    if *method == Method::POST && path == TOKEN {
        let key = proof(proof_header, None)?;
        let bytes = Limited::new(request.into_body(), 16 * 1024)
            .collect()
            .await
            .map_err(|_| AuthError::Request)?
            .to_bytes();
        let exchange: Exchange =
            serde_urlencoded::from_bytes(&bytes).map_err(|_| AuthError::Request)?;
        if exchange.grant_type != EXCHANGE || exchange.requested_token_type != ACCESS_TOKEN {
            return Err(AuthError::Request);
        }
        let ttl = if key.is_some() { ACCESS_MS } else { SESSION_MS };
        let (token, grants) = match exchange.subject_token_type.as_str() {
            BOOTSTRAP => {
                let nonce = random_token()?;
                let token = if key.is_some() {
                    origin.signer.issue(&nonce, now + ttl)
                } else {
                    nonce
                };
                let grants = engine.store().exchange(crate::store::remote::Issue {
                    code: &dpop::digest(exchange.subject_token.to_ascii_uppercase()),
                    label: exchange.client_label.as_deref().unwrap_or("Client"),
                    digest: &origin.signer.lookup(&token, now)?,
                    proof: key.as_ref(),
                    requested: exchange.scope.as_deref(),
                    now,
                    expires: now + SESSION_MS,
                })?;
                (token, grants)
            }
            ACCESS_TOKEN => {
                if exchange.scope.is_some() {
                    return Err(AuthError::Scope);
                }
                let proof = key.as_ref().ok_or(AuthError::Invalid)?;
                let nonce = origin.signer.subject(&exchange.subject_token, None)?;
                let grants = engine.store().renew(
                    &access::Signer::bound_digest(nonce),
                    proof,
                    now,
                    now + SESSION_MS,
                )?;
                (origin.signer.issue(nonce, now + ttl), grants)
            }
            _unsupported => return Err(AuthError::Request),
        };
        return json(SessionToken {
            access_token: token,
            issued_token_type: ACCESS_TOKEN.into(),
            token_type: if key.is_some() {
                TokenType::Dpop
            } else {
                TokenType::Bearer
            },
            scope: grants.encode(),
            expires_in: ttl / 1000,
        });
    }
    if *method == Method::POST && path == RPC_TICKET {
        let (scheme, token) = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|value| value.split_once(' '))
            .ok_or(AuthError::Invalid)?;
        let key = proof(proof_header, Some(token))?;
        if !scheme.eq_ignore_ascii_case(if key.is_some() { "DPoP" } else { "Bearer" }) {
            return Err(AuthError::Invalid);
        }
        let ticket = random_token()?;
        engine.store().ticket(
            &origin.signer.lookup(token, now)?,
            &dpop::digest(&ticket),
            key.as_ref(),
            now,
            now + TICKET_MS,
        )?;
        let expires_at = time::OffsetDateTime::from_unix_timestamp((now + TICKET_MS) / 1000)
            .map_err(|_| AuthError::Unavailable)?
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|_| AuthError::Unavailable)?;
        return json(Ticket { ticket, expires_at });
    }
    if *method != Method::GET || path != SOCKET {
        return Ok(empty(StatusCode::NOT_FOUND));
    }
    let query: UpgradeQuery = serde_urlencoded::from_str(request.uri().query().unwrap_or_default())
        .map_err(|_| AuthError::Invalid)?;
    let key = proof(proof_header.or(query.dpop.as_deref()), Some(&query.ticket))?;
    let mut changes = origin.invalidation.subscribe();
    let session = engine
        .store()
        .admit(&dpop::digest(query.ticket), key.as_ref(), now)?;
    let response = create_response_with_body(&request, || Full::new(Bytes::new()))
        .map_err(|_| AuthError::Request)?;
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        if let Ok(stream) = upgrade.await {
            let socket = WebSocketStream::from_raw_socket(
                TokioIo::new(stream),
                Role::Server,
                Some(s1_transport::websocket::config()),
            )
            .await;
            let invalid = async {
                loop {
                    let now = engine.clock().now_ms();
                    let expiry = match engine.store().live_until(&session.id, now) {
                        Ok(Some(expiry)) => expiry,
                        Ok(None) => return,
                        Err(error) => {
                            tracing::error!(%error,session_id=%session.id,"could not verify live session");
                            return;
                        }
                    };
                    let remaining = Duration::from_millis(expiry.saturating_sub(now).max(0) as u64);
                    tokio::select! {_=tokio::time::sleep(remaining)=>(),changed=changes.changed()=>if changed.is_err(){return}}
                }
            };
            crate::rpc::server::handle_as(
                engine.clone(),
                s1_transport::websocket::connection(socket),
                Principal::PairedClient(session.grants),
                invalid,
            )
            .await;
        }
    });
    Ok(response)
}

pub(crate) async fn admin(
    engine: &Engine,
    request: &s1_protocol::Request,
) -> Result<serde_json::Value, s1_protocol::RpcError> {
    use s1_protocol::{
        ErrorCode, Op, RpcError,
        ops::{DeviceRevoke, DevicesList, Empty, PairIssue},
    };
    fn rpc_error(error: AuthError) -> RpcError {
        match error {
            AuthError::Device => RpcError::new(ErrorCode::NotFound),
            AuthError::Store(err) => {
                tracing::error!(%err,"remote administration failed");
                RpcError::new(ErrorCode::Internal)
            }
            AuthError::Invalid | AuthError::Request | AuthError::Scope => {
                RpcError::new(ErrorCode::InvalidParams)
            }
            AuthError::Unavailable => RpcError::new(ErrorCode::Disconnected),
        }
    }
    let origin = engine.remote.get().ok_or(ErrorCode::Disconnected)?;
    match request.op.as_str() {
        PairIssue::NAME => {
            let options = request.params::<PairIssue>()?;
            if options.serve_port == Some(0) || (!options.tailscale && options.serve_port.is_some())
            {
                return Err(RpcError::new(ErrorCode::InvalidParams));
            }
            let served = if options.tailscale {
                Some(
                    origin
                        .serve
                        .enable(
                            options.serve_port.unwrap_or(443),
                            origin.address,
                            &origin.identity.id.to_string(),
                        )
                        .await
                        .map_err(|reason| {
                            RpcError::new(ErrorCode::TailnetUnavailable)
                                .with("reason", reason.as_str())
                        })?,
                )
            } else {
                None
            };
            let grants = if options.scopes.is_empty() {
                Grants::standard()
            } else {
                Grants::from_scopes(&options.scopes)
            };
            let mut grant = origin.grant(engine, &grants).map_err(rpc_error)?;
            if let Some((url, ready)) = served {
                grant.origin = url;
                grant.https_pending = !ready;
            }
            serde_json::to_value(grant)
        }
        DevicesList::NAME => {
            request.params::<DevicesList>()?;
            serde_json::to_value(origin.devices(engine).map_err(rpc_error)?)
        }
        DeviceRevoke::NAME => {
            let p = request.params::<DeviceRevoke>()?;
            origin.revoke(engine, &p.id).map_err(rpc_error)?;
            serde_json::to_value(Empty {})
        }
        other => return Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
    }
    .map_err(RpcError::internal)
}
