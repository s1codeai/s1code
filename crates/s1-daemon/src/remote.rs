mod access;
pub(crate) mod computers;
pub(crate) mod connect;
mod dpop;
mod endpoints;
mod identity;
mod management;
pub(crate) mod network_access;
pub(crate) mod peer;
pub use connect::{enrollment, unlink_offline};
pub(crate) use management::admin;
pub(crate) mod permissions;
mod site;
mod tailnet;
mod tailscale;
pub(crate) mod upload;

use crate::engine::Engine;
use crate::rpc::server::Principal;
use crate::store::StoreError;
use crate::sync::LockExt;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bytes::Bytes;
pub(crate) use dpop::Proof;
#[cfg(unix)]
pub(crate) use endpoints::loopback as local_target;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
pub use identity::Identity;
use s1_protocol::remote::*;
use serde::Serialize;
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

pub(crate) const CAPABILITIES: Capabilities = Capabilities {
    computer_pairing: true,
    peer_links: true,
    link_pairing_for_link: true,
    linked_thread_read: true,
    thread_handoff: true,
    result_context: true,
    environment_name: true,
    access_token_renewal: true,
    reliable_dispatch: true,
    model_transition: true,
    environment_sync: true,
    attachment_transfer: true,
    preview_forward: true,
    preview_forward_window: s1_protocol::browser::FORWARD_WINDOW,
    agent_browser: true,
    attachment_handoff: false,
    queue_restore: true,
    automatic_cleanup: true,
    workstreams: true,
    project_asks: true,
    work_models: true,
    project_tasks: true,
    project_opening: true,
    post_sources: true,
    chat_retention: true,
};

const CALLS: [&str; 4] = [TOKEN, RPC_TICKET, DESCRIPTOR, UPLOAD];
const PREFLIGHT_SECONDS: &str = "7200";

const GRANT_MS: i64 = 300_000;
const ACCESS_MS: i64 = 3_600_000;
const SESSION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const LINK_MS: i64 = 100 * 365 * 24 * 60 * 60 * 1000;
const TICKET_MS: i64 = 300_000;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid_scope")]
    Scope,
    #[error("invalid_dpop_proof")]
    Proof(ProofReason),
    #[error("invalid_credential")]
    Invalid,
    #[error("approval_pending")]
    ApprovalPending,
    #[error("request_denied")]
    Denied,
    #[error("device_removed")]
    Removed,
    #[error("sharing_off")]
    SharingOff,
    #[error("agents_off")]
    AgentsOff,
    #[error("invalid_request")]
    Request,
    #[error("unknown_device")]
    Device,
    #[error("auth_unavailable")]
    Unavailable,
    #[error(transparent)]
    Store(#[from] rusqlite::Error),
}

impl From<StoreError> for AuthError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Sql(error) => Self::Store(error),
            StoreError::Json(_)
            | StoreError::NotFound(_)
            | StoreError::AlreadyExists
            | StoreError::ThreadBusy
            | StoreError::ThreadChanged
            | StoreError::AlreadyResolved => {
                tracing::error!(%error, "remote storage returned an unexpected answer");
                Self::Unavailable
            }
        }
    }
}

pub struct Origin {
    invitations: computers::Invitations,
    site: site::Site,
    connect: connect::Host,
    signer: access::Signer,
    serve: tailscale::Serve,
    tailnet: tailnet::Direct,
    network_access: network_access::Preference,
    ssh_targets: std::sync::RwLock<Vec<SshTarget>>,
    pub identity: Identity,
    pub address: SocketAddr,
    dual_stack: bool,
    cloud: bool,
    invalidation: watch::Sender<()>,
    sockets: std::sync::Mutex<std::collections::HashMap<String, usize>>,
    uploads: upload::Transfers,
    pub(crate) peers: peer::Peers,
}

pub struct Prepared {
    listener: TcpListener,
    tunnel: TcpListener,
    address: SocketAddr,
}

pub async fn listen(engine: Arc<Engine>, bind: SocketAddr, home: &Path) -> io::Result<SocketAddr> {
    Ok(prepare(&engine, Some(bind), home).await?.activate(engine))
}

pub async fn prepare(
    engine: &Arc<Engine>,
    explicit: Option<SocketAddr>,
    home: &Path,
) -> io::Result<Prepared> {
    let network_access = network_access::Preference::at(home, explicit);
    let bind = network_access.bind()?;
    if !endpoints::private(bind.ip()) && !bind.ip().is_unspecified() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let identity = Identity::load(home)?;
    let listener = bind_retained(bind, &home.join("remote-port")).await?;
    let address = listener.local_addr()?;
    let tunnel = bind_retained(
        (std::net::Ipv4Addr::LOCALHOST, 0).into(),
        &home.join("connect-port"),
    )
    .await?;
    let forwarded = if address.ip().is_unspecified() {
        endpoints::loopback(address)
    } else {
        address
    };
    crate::atomic_file::write_atomic(&home.join("remote-listener"), |file| {
        writeln!(file, "{forwarded}")?;
        file.sync_all()
    })?;
    let origin = Origin {
        invitations: Default::default(),
        connect: connect::Host::load(home, tunnel.local_addr()?)?,
        site: site::Site::locate(home),
        ssh_targets: Default::default(),
        signer: access::Signer::load(home)?,
        serve: tailscale::Serve::load(home)?,
        tailnet: tailnet::Direct::load(home, address, explicit.is_none())?,
        network_access,
        identity,
        address,
        dual_stack: address.is_ipv6() && is_dual_stack(&listener)?,
        cloud: address.ip().is_unspecified()
            && tokio::time::timeout(
                Duration::from_millis(300),
                tokio::net::TcpStream::connect((std::net::Ipv4Addr::new(169, 254, 169, 254), 80)),
            )
            .await
            .is_ok_and(|v| v.is_ok()),
        invalidation: watch::Sender::new(()),
        sockets: Default::default(),
        uploads: Default::default(),
        peers: peer::Peers::new(home)?,
    };
    engine
        .remote
        .set(origin)
        .map_err(|_| io::ErrorKind::AlreadyExists)?;
    engine
        .store()
        .discard_abandoned_computer_links()
        .map_err(io::Error::other)?;
    engine
        .remote
        .get()
        .ok_or(io::ErrorKind::NotConnected)?
        .connect
        .prepare(engine)
        .map_err(io::Error::other)?;
    Ok(Prepared {
        listener,
        tunnel,
        address,
    })
}

fn is_dual_stack(listener: &TcpListener) -> io::Result<bool> {
    #[cfg(unix)]
    {
        Ok(!nix::sys::socket::getsockopt(
            listener,
            nix::sys::socket::sockopt::Ipv6V6Only,
        )?)
    }
    #[cfg(not(unix))]
    {
        let _ = listener;
        Ok(false)
    }
}

async fn bind_retained(mut bind: SocketAddr, port_file: &Path) -> io::Result<TcpListener> {
    let auto = bind.port() == 0;
    if auto {
        match std::fs::read_to_string(port_file) {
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
    if auto && bind.port() == 0 {
        crate::atomic_file::write_atomic(port_file, |file| {
            writeln!(file, "{}", listener.local_addr()?.port())?;
            file.sync_all()
        })?;
    }
    Ok(listener)
}

impl Prepared {
    pub fn activate(self, engine: Arc<Engine>) -> SocketAddr {
        crate::mcp::tools::tasks::remote::resume(&engine);
        peer::handoff::resume(&engine);
        let host = engine.clone();
        tokio::spawn(async move {
            let mut closed = host.closing();
            loop {
                let Some(origin) = host.remote.get() else {
                    return;
                };
                let (targets, address) = tailscale::ssh_targets().await;
                origin.tailnet.refresh(address).await;
                *crate::sync::RwLockExt::write_locked(&origin.ssh_targets) = targets;
                tokio::select! {_=tokio::time::sleep(Duration::from_secs(60))=>(),_=closed.wait_for(|v|*v)=>return}
            }
        });
        if let Some(origin) = engine.remote.get() {
            origin.connect.start(engine.clone());
        }
        tokio::spawn(accept_connections(engine.clone(), self.tunnel, true));
        tokio::spawn(accept_connections(engine, self.listener, false));
        self.address
    }
}

async fn accept_connections(engine: Arc<Engine>, listener: TcpListener, tunnel: bool) {
    let mut closing = engine.closing();
    let connections = Arc::new(tokio::sync::Semaphore::new(128));
    loop {
        let permit = tokio::select! {p=connections.clone().acquire_owned()=>match p{Ok(p)=>Arc::new(p),Err(_)=>break},_=closing.wait_for(|c|*c)=>break};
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
                let permit = permit.clone();
                async move {
                    if !tunnel
                        && site::Site::serves(&request)
                        && let Some(origin) = engine.remote.get()
                    {
                        return Ok::<_, Infallible>(origin.site.respond(request).await);
                    }
                    let mut response = route(engine, request, peer, permit, tunnel)
                        .await
                        .unwrap_or_else(failure)
                        .map(site::box_body);
                    let headers = response.headers_mut();
                    headers.insert(
                        header::CACHE_CONTROL,
                        header::HeaderValue::from_static("no-store"),
                    );
                    headers.insert(
                        header::ACCESS_CONTROL_ALLOW_ORIGIN,
                        header::HeaderValue::from_static("*"),
                    );
                    Ok::<_, Infallible>(response)
                }
            });
            if http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(Duration::from_secs(10))
                .serve_connection(TokioIo::new(stream), handler)
                .with_upgrades()
                .await
                .is_err()
            {
                tracing::debug!("remote connection closed")
            }
        });
    }
}

enum GrantKind<'a> {
    Client,
    Computer,
    Connect(&'a str, bool),
    Peer(s1_protocol::peer::Access),
    Via(&'a str, Option<s1_protocol::peer::Access>),
}

impl Origin {
    pub fn descriptor(&self, engine: &Engine) -> io::Result<Descriptor> {
        let mut direct_endpoints =
            endpoints::advertised(self.address, self.dual_stack, self.cloud)?;
        if let Some(tailnet) = self.tailnet.endpoint() {
            direct_endpoints.retain(|item| item.http_base_url != tailnet.http_base_url);
            direct_endpoints.insert(0, tailnet);
        }
        direct_endpoints.extend(self.serve.endpoint());
        Ok(Descriptor {
            closed: !engine.store().sharing().map_err(io::Error::other)?.enabled,
            capabilities: CAPABILITIES,
            environment_id: self.identity.id.to_string(),
            label: engine.name(),
            protocol_version: s1_protocol::PROTOCOL_VERSION,
            server_version: Some(crate::service::update::VERSION.into()),
            ssh_targets: crate::sync::RwLockExt::read_locked(&self.ssh_targets).clone(),
            direct_endpoints,
        })
    }
    fn grant(
        &self,
        engine: &Engine,
        grants: &Grants,
        options: &PairOptions,
        kind: GrantKind<'_>,
    ) -> Result<PairingGrant, AuthError> {
        use crate::store::remote::GrantSource;
        let nonce = uuid::Uuid::new_v4().to_string();
        let source = match kind {
            GrantKind::Connect(key, wait) => Some(GrantSource::Connect(&nonce, key, wait)),
            GrantKind::Via(session, _) => Some(GrantSource::Peer(session)),
            GrantKind::Client | GrantKind::Computer | GrantKind::Peer(_) => None,
        };
        let code = if matches!(kind, GrantKind::Connect(_, _)) {
            self.signer.pairing_code(&nonce)
        } else {
            use s1_protocol::connect::PAIRING_ALPHABET as ALPHABET;
            let mut bytes = [0; 12];
            getrandom::fill(&mut bytes).map_err(|_| AuthError::Unavailable)?;
            bytes
                .iter()
                .map(|byte| ALPHABET[usize::from(byte & 31)] as char)
                .collect::<String>()
        };
        let now = engine.clock().now_ms();
        let expires_at = now
            + options
                .ttl_seconds
                .map_or(GRANT_MS, |n| i64::from(n) * 1000);
        let digest = match kind {
            GrantKind::Computer => computers::digest(&code),
            GrantKind::Peer(access) | GrantKind::Via(_, Some(access)) => {
                peer::pairing_digest(access, &code)
            }
            GrantKind::Client | GrantKind::Connect(_, _) | GrantKind::Via(_, None) => {
                dpop::digest(&code)
            }
        };
        let (origin, endpoints) = self.share_endpoints(engine)?;
        let id = engine
            .store()
            .grant(&digest, options, grants, now, expires_at, source)?;
        Ok(PairingGrant {
            https_pending: false,
            code,
            origin,
            host_label: engine.name(),
            id,
            expires_at,
            endpoints,
        })
    }
    fn share_endpoints(&self, engine: &Engine) -> Result<(String, Vec<ShareEndpoint>), AuthError> {
        let fallback = if self.address.ip().is_unspecified() {
            endpoints::loopback(self.address)
        } else {
            self.address
        };
        let direct = self
            .descriptor(engine)
            .map_err(|_| AuthError::Unavailable)?
            .direct_endpoints;
        let mut endpoints: Vec<_> = direct
            .into_iter()
            .map(|e| ShareEndpoint {
                origin: e.http_base_url.trim_end_matches('/').to_owned(),
                state: ShareState::Ready,
            })
            .collect();
        if let Some(url) = self.connect.online_endpoint() {
            endpoints.push(ShareEndpoint {
                origin: url.trim_end_matches('/').to_owned(),
                state: ShareState::Ready,
            });
        }
        let origin = endpoints
            .first()
            .map(|e| e.origin.clone())
            .unwrap_or_else(|| format!("http://{fallback}"));
        if endpoints.iter().all(|e| e.origin != origin) {
            endpoints.push(ShareEndpoint {
                origin: origin.clone(),
                state: if fallback.ip().is_loopback() {
                    ShareState::Loopback
                } else {
                    ShareState::Ready
                },
            });
        }
        if let Some(pending) = self.serve.pending() {
            endpoints.push(ShareEndpoint {
                origin: pending,
                state: ShareState::HttpsPending,
            });
        }
        Ok((origin, endpoints))
    }
    fn count_socket(&self, session: &str, opened: bool) {
        let mut sockets = self.sockets.locked();
        if opened {
            *sockets.entry(session.to_owned()).or_default() += 1;
        } else if let Some(count) = sockets.get_mut(session) {
            *count -= 1;
            if *count == 0 {
                sockets.remove(session);
            }
        }
    }
    pub(crate) fn accepts_devices(&self, engine: &Engine) -> Result<bool, AuthError> {
        if !engine.store().sharing()?.enabled {
            return Ok(false);
        }
        if self.connect.endpoint().is_some()
            || self.serve.endpoint().is_some()
            || self.network_access.open()
        {
            return Ok(true);
        }
        let direct = self.tailnet.endpoint().is_some();
        engine
            .store()
            .has_device_access(direct, engine.clock().now_ms())
    }
    pub fn devices(&self, engine: &Engine) -> Result<Vec<Device>, AuthError> {
        engine.store().devices(engine.clock().now_ms())
    }
    fn sessions_changed(&self) {
        self.invalidation.send_replace(());
        self.connect.notify();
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
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    Ok(r)
}
fn rejected(status: StatusCode, code: &str) -> Result<Reply, AuthError> {
    let mut reply = json(serde_json::json!({"code":code}))?;
    *reply.status_mut() = status;
    Ok(reply)
}
fn protocol_rejected() -> Result<Reply, AuthError> {
    use s1_protocol::{ErrorCode, PROTOCOL_VERSION};
    let mut reply = json(serde_json::json!({
        "code": ErrorCode::ProtocolMismatch,
        "protocol_version": PROTOCOL_VERSION,
    }))?;
    *reply.status_mut() = StatusCode::UPGRADE_REQUIRED;
    reply.headers_mut().insert(
        PROTOCOL_MAJOR,
        header::HeaderValue::from(PROTOCOL_VERSION.major),
    );
    Ok(reply)
}
fn failure(error: AuthError) -> Reply {
    let reason = if let AuthError::Proof(reason) = &error {
        Some(reason.as_str())
    } else {
        None
    };
    let (status, code) = match error {
        AuthError::Proof(ProofReason::Clock) => (StatusCode::UNAUTHORIZED, "clock_skew"),
        AuthError::Proof(_) => (StatusCode::UNAUTHORIZED, "invalid_dpop_proof"),
        AuthError::Invalid => (StatusCode::UNAUTHORIZED, "invalid_credential"),
        AuthError::ApprovalPending => (StatusCode::FORBIDDEN, "approval_pending"),
        AuthError::Denied => (StatusCode::FORBIDDEN, "request_denied"),
        AuthError::Removed => (StatusCode::FORBIDDEN, "device_removed"),
        AuthError::SharingOff => (StatusCode::FORBIDDEN, "sharing_off"),
        AuthError::AgentsOff => (StatusCode::FORBIDDEN, "agents_off"),
        AuthError::Request => (StatusCode::BAD_REQUEST, "invalid_request"),
        AuthError::Scope => (StatusCode::BAD_REQUEST, "invalid_scope"),
        AuthError::Device => (StatusCode::NOT_FOUND, "unknown_device"),
        AuthError::Unavailable => (StatusCode::INTERNAL_SERVER_ERROR, "auth_unavailable"),
        AuthError::Store(error) => {
            tracing::error!(%error,"remote auth storage failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "auth_unavailable")
        }
    };
    let mut r =
        json(serde_json::json!({"code":code,"reason":reason})).unwrap_or_else(|_| empty(status));
    *r.status_mut() = status;
    if matches!(code, "invalid_dpop_proof" | "clock_skew") {
        r.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            header::HeaderValue::from_static("DPoP error=\"invalid_dpop_proof\""),
        );
    }
    r
}

fn public(
    engine: &Arc<Engine>,
    origin: &Origin,
    method: &Method,
    path: &str,
    tunnel: bool,
) -> Result<Option<Reply>, AuthError> {
    if *method == Method::OPTIONS && CALLS.contains(&path) {
        let mut r = empty(StatusCode::NO_CONTENT);
        r.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            header::HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        r.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            header::HeaderValue::from_str(
                &[
                    "authorization",
                    "dpop",
                    "content-type",
                    PROTOCOL_MAJOR,
                    EXPECTED_ENVIRONMENT,
                    MAINTENANCE,
                    UPLOAD_OFFSET,
                ]
                .join(", "),
            )
            .map_err(|_| AuthError::Unavailable)?,
        );
        r.headers_mut().insert(
            header::ACCESS_CONTROL_MAX_AGE,
            header::HeaderValue::from_static(PREFLIGHT_SECONDS),
        );
        return Ok(Some(r));
    }
    if *method == Method::GET {
        if path == PAIR {
            let html = include_str!("remote/pair.html");
            let page = if !tunnel && origin.site.available() {
                html.replace("id=\"browser\" hidden", "id=\"browser\"")
            } else {
                html.to_owned()
            };
            let mut response = Response::new(Full::new(Bytes::from(page)));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::REFERRER_POLICY,
                header::HeaderValue::from_static("no-referrer"),
            );
            response.headers_mut().insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static("default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'"));
            return Ok(Some(response));
        }
        if path == "/healthz" {
            return Ok(Some(empty(StatusCode::NO_CONTENT)));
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
            return json(
                origin
                    .descriptor(engine)
                    .map_err(|_| AuthError::Unavailable)?,
            )
            .map(Some);
        }
    }
    Ok(None)
}

fn typed_code(text: &str) -> String {
    let typed = text.chars().filter(|c| !c.is_whitespace() && *c != '-');
    typed.collect::<String>().to_ascii_uppercase()
}

async fn exchange(
    engine: &Engine,
    origin: &Origin,
    body: Incoming,
    now: i64,
    key: Option<Proof>,
) -> Result<Reply, AuthError> {
    let bytes = tokio::time::timeout(
        Duration::from_secs(10),
        Limited::new(body, 16 * 1024).collect(),
    )
    .await
    .map_err(|_| AuthError::Request)?
    .map_err(|_| AuthError::Request)?
    .to_bytes();
    let exchange: Exchange =
        serde_urlencoded::from_bytes(&bytes).map_err(|_| AuthError::Request)?;
    if exchange.grant_type != EXCHANGE || exchange.requested_token_type != ACCESS_TOKEN {
        return Err(AuthError::Request);
    }
    let ttl = if key.is_some() { ACCESS_MS } else { SESSION_MS };
    let machine = exchange
        .client_machine_id
        .as_deref()
        .filter(|id| uuid::Uuid::parse_str(id).is_ok());
    let (token, grants) = match exchange.subject_token_type.as_str() {
        BOOTSTRAP | COMPUTER_BOOTSTRAP => {
            let nonce = random_token()?;
            let token = if key.is_some() {
                origin.signer.issue(&nonce, now + ttl)
            } else {
                nonce
            };
            let computer = exchange.subject_token_type == COMPUTER_BOOTSTRAP;
            if computer && exchange.scope.is_some() {
                return Err(AuthError::Scope);
            }
            let code = typed_code(&exchange.subject_token);
            let digest = if computer {
                computers::digest(&code)
            } else {
                dpop::digest(&code)
            };
            let signed = origin.signer.lookup(&token, now)?;
            let issue = crate::store::remote::Issue {
                code: &digest,
                label: exchange.client_label.as_deref().unwrap_or("Client"),
                digest: &signed,
                proof: key.as_ref(),
                requested: exchange
                    .scope
                    .as_deref()
                    .map(crate::store::remote::Requested::Scopes),
                machine,
                ask: exchange.ask,
                now,
                expires: now + SESSION_MS,
            };
            let grants = if computer {
                origin
                    .invitations
                    .redeem(&digest, now, || engine.store().exchange_session(issue))
            } else {
                engine.store().exchange(issue)
            }
            .inspect_err(|error| {
                if matches!(error, AuthError::ApprovalPending) {
                    origin.connect.notify();
                }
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
                exchange.client_label.as_deref(),
                machine,
                now,
                now + SESSION_MS,
            )?;
            (origin.signer.issue(nonce, now + ttl), grants)
        }
        _unsupported => return Err(AuthError::Request),
    };
    json(SessionToken {
        access_token: token,
        issued_token_type: ACCESS_TOKEN.into(),
        token_type: if key.is_some() {
            TokenType::Dpop
        } else {
            TokenType::Bearer
        },
        scope: grants.encode(),
        expires_in: ttl / 1000,
    })
}
fn upgrade(
    engine: Arc<Engine>,
    mut request: Request<Incoming>,
    query: UpgradeQuery,
    key: Option<Proof>,
    now: i64,
    permit: Arc<tokio::sync::OwnedSemaphorePermit>,
    tunnel: bool,
) -> Result<Reply, AuthError> {
    let origin = engine.remote.get().ok_or(AuthError::Unavailable)?;
    let mut changes = origin.invalidation.subscribe();
    let session = engine.store().admit(
        &dpop::digest(query.ws_ticket),
        key.as_ref(),
        now,
        query.maintenance,
    )?;
    if !query.maintenance
        && query
            .protocol_major
            .is_some_and(|major| major != s1_protocol::PROTOCOL_VERSION.major)
    {
        return protocol_rejected();
    }
    if query
        .environment_id
        .is_some_and(|id| id != origin.identity.id.to_string())
    {
        return Ok(empty(StatusCode::CONFLICT));
    }
    let response = create_response_with_body(&request, || Full::new(Bytes::new()))
        .map_err(|_| AuthError::Request)?;
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        let _connection = permit;
        if let Ok(stream) = upgrade.await {
            let socket = WebSocketStream::from_raw_socket(
                TokioIo::new(stream),
                Role::Server,
                Some(s1_transport::websocket::config()),
            )
            .await;
            let Some(origin) = engine.remote.get() else {
                return;
            };
            let live = crate::rpc::server::SessionRef::new(session.id.clone());
            origin.count_socket(&session.id, true);
            let mut held = session.grants.clone();
            let invalid = async {
                loop {
                    if tunnel && origin.connect.endpoint().is_none() {
                        return;
                    }
                    let now = engine.clock().now_ms();
                    let current = live.current();
                    let expiry = match engine.store().live_until(&current, &held, now) {
                        Ok(Some(next)) => {
                            if next.id != current {
                                origin.count_socket(&current, false);
                                origin.count_socket(&next.id, true);
                                live.follow(next.id);
                                held = next.grants;
                            } else if next.grants != held {
                                return;
                            }
                            next.expires
                        }
                        Ok(None) => {
                            tracing::info!(session_id=%current,"closing socket whose session ended");
                            return;
                        }
                        Err(error) => {
                            tracing::error!(%error,session_id=%current,"could not verify live session");
                            return;
                        }
                    };
                    let remaining = Duration::from_millis(expiry.saturating_sub(now).max(0) as u64);
                    tokio::select! {_=tokio::time::sleep(remaining)=>(),changed=changes.changed()=>if changed.is_err(){return}}
                }
            };
            crate::rpc::server::handle(
                engine.clone(),
                s1_transport::websocket::connection(socket, engine.closing()),
                Principal::PairedClient {
                    grants: session.grants,
                    session: live.clone(),
                },
                invalid,
                query.maintenance,
            )
            .await;
            origin.count_socket(&live.current(), false);
        }
    });
    Ok(response)
}

fn open_to_devices(engine: &Engine, method: &Method, path: &str) -> Result<(), AuthError> {
    let enters = [TOKEN, RPC_TICKET, UPLOAD, SOCKET].contains(&path) || peer::enters(path);
    if *method != Method::OPTIONS && enters && !engine.store().sharing()?.enabled {
        return Err(AuthError::SharingOff);
    }
    Ok(())
}

async fn route(
    engine: Arc<Engine>,
    request: Request<Incoming>,
    peer: SocketAddr,
    permit: Arc<tokio::sync::OwnedSemaphorePermit>,
    tunnel: bool,
) -> Result<Reply, AuthError> {
    let origin = engine.remote.get().ok_or(AuthError::Unavailable)?;
    let path = request.uri().path();
    let method = request.method();
    open_to_devices(&engine, method, path)?;
    let tunnel_base = if tunnel {
        use s1_protocol::connect::{HEALTH, MINT};
        if *method == Method::POST && [HEALTH, MINT].contains(&path) {
            let mint = path == MINT;
            return origin
                .connect
                .callback(&engine, origin, request.into_body(), mint)
                .await;
        }
        if path != SOCKET && path != PAIR && !CALLS.contains(&path) && !peer::handles(path) {
            return Ok(empty(StatusCode::NOT_FOUND));
        }
        Some(origin.connect.endpoint().ok_or(AuthError::Invalid)?)
    } else {
        None
    };
    if *method == Method::POST && peer::handles(path) {
        let external = proof_url(&request, origin, peer, tunnel_base)?;
        return peer::serve(&engine, origin, request, external).await;
    }
    if let Some(reply) = public(&engine, origin, method, path, tunnel)? {
        return Ok(reply);
    }
    if *method == Method::POST && path == UPLOAD {
        return upload::receive(&engine, origin, request).await;
    }
    let now = engine.clock().now_ms();
    let external = proof_url(&request, origin, peer, tunnel_base)?;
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
        return exchange(&engine, origin, request.into_body(), now, key).await;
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
        let maintenance = match request.headers().get(MAINTENANCE) {
            None => false,
            Some(value) if value == MAINTENANCE_VALUE => true,
            Some(_) => return Err(AuthError::Request),
        };
        let ticket = random_token()?;
        engine.store().ticket(
            &origin.signer.lookup(token, now)?,
            &dpop::digest(&ticket),
            key.as_ref(),
            now,
            now + TICKET_MS,
            maintenance,
        )?;
        if !maintenance
            && let Some(major) = request.headers().get(PROTOCOL_MAJOR)
            && major.to_str().ok().and_then(|v| v.parse::<u16>().ok())
                != Some(s1_protocol::PROTOCOL_VERSION.major)
        {
            return protocol_rejected();
        }
        if let Some(id) = request.headers().get(EXPECTED_ENVIRONMENT)
            && id.to_str().ok() != Some(origin.identity.id.to_string().as_str())
        {
            return rejected(StatusCode::CONFLICT, "environment_mismatch");
        }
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
    let key = proof(
        proof_header.or(query.dpop.as_deref()),
        Some(&query.ws_ticket),
    )?;
    upgrade(engine, request, query, key, now, permit, tunnel)
}

fn proof_url(
    request: &Request<Incoming>,
    origin: &Origin,
    peer: SocketAddr,
    tunnel_base: Option<String>,
) -> Result<url::Url, AuthError> {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .ok_or(AuthError::Request)?;
    let scheme = if peer.ip().is_loopback()
        && origin
            .serve
            .claimed()
            .is_some_and(|url| url.trim_end_matches('/') == format!("https://{host}"))
        && request
            .headers()
            .get("x-forwarded-proto")
            .is_some_and(|proto| proto == "https")
    {
        "https"
    } else {
        "http"
    };
    let base = tunnel_base.unwrap_or_else(|| format!("{scheme}://{host}"));
    url::Url::parse(&format!("{base}{}", request.uri().path())).map_err(|_| AuthError::Request)
}
