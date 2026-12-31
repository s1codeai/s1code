pub(crate) mod cards;
mod client;
pub(crate) mod handoff;
pub(crate) mod mcp;
mod oauth;
mod read;

use std::path::PathBuf;

use s1_protocol::peer::{Access, Create, Failure, MAX_ADDRESSES, Removed, Status, Summary};
use s1_protocol::{ErrorCode, Op, RpcError, ops::*};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::*;
pub(super) use oauth::pairing_digest;

const READ_THREAD: &str = "/api/peer-link/thread";
const PAIR_CLIENT: &str = "/api/peer-link/client-pairing";
const LINK_EXPIRY: &str = "s1-link-expires-at";
const MCP: &str = "/mcp";
const MODE_LIMIT: &str = "s1-mode-limit";
const MAX_PEERS: usize = 100;

pub(crate) struct Peers {
    pub(crate) changes: watch::Sender<()>,
    reads: read::Readers,
    workers: handoff::Workers,
    sending: tokio::sync::Semaphore,
    arrivals: Arc<tokio::sync::Semaphore>,
    authorizations: oauth::Authorizations,
    folder: PathBuf,
    local: reqwest::Client,
    public: reqwest::Client,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    summary: Summary,
    token: String,
}

impl Peers {
    pub(super) fn new(home: &Path) -> io::Result<Self> {
        let client = |builder: reqwest::ClientBuilder| {
            builder
                .user_agent(concat!("s1code-peer/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(io::Error::other)
        };
        Ok(Self {
            changes: watch::channel(()).0,
            workers: Default::default(),
            sending: tokio::sync::Semaphore::new(3),
            arrivals: Arc::new(tokio::sync::Semaphore::new(3)),
            authorizations: Default::default(),
            reads: Default::default(),
            folder: home.join("secrets").join("peer-links"),
            local: client(crate::http::loopback())?,
            public: client(crate::http::direct())?,
        })
    }

    pub(crate) fn existing(&self, id: &str, now: i64) -> Result<Summary, Failure> {
        let stored = self.load(id)?.ok_or(Failure::NoAddress)?;
        if stored.summary.expires_at <= now || stored.summary.status == Status::Expired {
            return Err(Failure::Refused);
        }
        Ok(stored.summary)
    }
    fn path(&self, id: &str) -> Result<PathBuf, Failure> {
        let uuid = uuid::Uuid::parse_str(id).map_err(|_| Failure::WrongEnvironment)?;
        Ok(self.folder.join(format!("{uuid}.json")))
    }

    fn load(&self, id: &str) -> Result<Option<Stored>, Failure> {
        let bytes = match std::fs::read(self.path(id)?) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Failure::Storage),
        };
        let stored: Stored = serde_json::from_slice(&bytes).map_err(|_| Failure::Storage)?;
        if stored.summary.environment_id != id
            || stored.token.is_empty()
            || client::clean_urls(&stored.summary.urls, true).as_ref() != Ok(&stored.summary.urls)
        {
            return Err(Failure::Storage);
        }
        Ok(Some(stored))
    }

    fn save(&self, stored: &Stored) -> Result<(), Failure> {
        let path = self.path(&stored.summary.environment_id)?;
        let mut folder = std::fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            folder.mode(0o700);
        }
        folder.create(&self.folder).map_err(|_| Failure::Storage)?;
        crate::atomic_file::write_atomic(&path, |file| {
            serde_json::to_writer(&mut *file, stored)?;
            file.sync_all()
        })
        .map_err(|_| Failure::Storage)
    }

    fn stored(&self) -> Result<Vec<Stored>, Failure> {
        let files = match std::fs::read_dir(&self.folder) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(Failure::Storage),
        };
        let mut stored = Vec::new();
        for item in files {
            let path = item.map_err(|_| Failure::Storage)?.path();
            if path.extension().is_some_and(|x| x == "json") {
                let id = path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or(Failure::Storage)?;
                if let Some(entry) = self.load(id)? {
                    stored.push(entry);
                }
            }
        }
        stored.sort_by_key(|entry| entry.summary.linked_at);
        Ok(stored)
    }
}

pub(super) fn handles(path: &str) -> bool {
    matches!(
        path,
        oauth::REGISTER
            | oauth::DECIDE
            | oauth::TOKEN
            | oauth::REVOKE
            | MCP
            | PAIR_CLIENT
            | handoff::ENDPOINT
            | READ_THREAD
    )
}

pub(super) fn enters(path: &str) -> bool {
    handles(path) && path != oauth::REVOKE
}

fn decode<T: serde::de::DeserializeOwned>(raw: &[u8], form: bool) -> Result<T, AuthError> {
    if form {
        serde_urlencoded::from_bytes(raw).map_err(|_| AuthError::Request)
    } else {
        serde_json::from_slice(raw).map_err(|_| AuthError::Request)
    }
}

pub(super) async fn serve(
    engine: &Arc<Engine>,
    origin: &Origin,
    request: Request<Incoming>,
    external: Url,
) -> Result<Reply, AuthError> {
    let (parts, body) = request.into_parts();
    if parts.headers.contains_key(header::ORIGIN) {
        return Err(AuthError::Invalid);
    }
    let form = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/x-www-form-urlencoded"));
    let resource = format!("{}{MCP}", external.origin().ascii_serialization());
    let now = engine.clock().now_ms();
    let auth = &origin.peers.authorizations;
    let path = parts.uri.path();
    if path == handoff::ENDPOINT {
        return handoff::serve(engine, origin, parts.headers, body).await;
    }
    let limit = if path == MCP { 1024 * 1024 } else { 16 * 1024 };
    let bytes = tokio::time::timeout(Duration::from_secs(10), Limited::new(body, limit).collect())
        .await
        .map_err(|_| AuthError::Request)?
        .map_err(|_| AuthError::Request)?
        .to_bytes();
    match path {
        oauth::REGISTER => {
            oauth::allowed(engine)?;
            auth.register(decode(&bytes, false)?, now)
        }
        oauth::DECIDE => auth.decide(engine, decode(&bytes, false)?, &resource, now),
        oauth::TOKEN => auth.exchange(engine, decode(&bytes, form)?, &resource, now),
        oauth::REVOKE => oauth::revoke(engine, origin, decode(&bytes, form)?, now),
        READ_THREAD => read::serve(engine, origin, &parts.headers, &bytes).await,
        PAIR_CLIENT => oauth::pair_client(engine, origin, &parts.headers, decode(&bytes, false)?),
        MCP => mcp::handle(engine, &parts.headers, &bytes).await,
        _unknown => Err(AuthError::Request),
    }
}

pub(crate) fn handles_rpc(op: &str) -> bool {
    matches!(
        op,
        PeerCreate::NAME
            | PeerList::NAME
            | PeerPair::NAME
            | PeerIssue::NAME
            | PeerRemove::NAME
            | PeerHandoff::NAME
            | PeerHandoffOptions::NAME
            | PeerAnswer::NAME
            | PeerNames::NAME
            | PeerRead::NAME
            | PeerClose::NAME
    )
}

pub(crate) async fn admin(
    engine: &Arc<Engine>,
    origin: &Origin,
    request: &s1_protocol::Request,
    caller: Option<&Grants>,
) -> Result<Value, RpcError> {
    let peers = &origin.peers;
    match request.op.as_str() {
        PeerHandoffOptions::NAME => serde_json::to_value(
            handoff::options(engine, request.params::<PeerHandoffOptions>()?).await,
        ),
        PeerHandoff::NAME => {
            if caller.is_some_and(|grants| !grants.contains(Scope::Operate)) {
                return Err(ErrorCode::InsufficientScope.into());
            }
            serde_json::to_value(handoff::decide(engine, request.params::<PeerHandoff>()?).await)
        }
        PeerRead::NAME => serde_json::to_value(
            peers
                .reads
                .read(peers, engine, request.params::<PeerRead>()?)
                .await,
        ),
        PeerClose::NAME => {
            peers
                .reads
                .close(&request.params::<PeerClose>()?.request_id);
            serde_json::to_value(Empty {})
        }
        PeerAnswer::NAME => {
            if caller.is_some_and(|grants| !grants.contains(Scope::Operate)) {
                return Err(ErrorCode::InsufficientScope.into());
            }
            cards::answer(engine, peers, request.params::<PeerAnswer>()?).await?;
            serde_json::to_value(Empty {})
        }
        PeerPair::NAME => serde_json::to_value(
            peers
                .pair_client(engine, caller, request.params::<PeerPair>()?)
                .await,
        ),
        PeerIssue::NAME => {
            return issue(engine, origin, request, caller);
        }
        PeerNames::NAME => {
            request.params::<PeerNames>()?;
            let now = engine.clock().now_ms();
            let linked = peers
                .stored()
                .map_err(|_| ErrorCode::Internal)?
                .into_iter()
                .map(|stored| stored.summary)
                .filter(|link| link.expires_at > now && link.status != Status::Expired)
                .map(|link| s1_protocol::peer::MachineName {
                    environment_id: link.environment_id,
                    label: link.label,
                })
                .collect::<Vec<_>>();
            serde_json::to_value(linked)
        }
        PeerList::NAME => {
            request.params::<PeerList>()?;
            serde_json::to_value(peers.list(engine).await.map_err(|_| ErrorCode::Internal)?)
        }
        PeerCreate::NAME => {
            let input = request.params::<PeerCreate>()?;
            serde_json::to_value(
                peers
                    .create(engine, &origin.identity.id.to_string(), input)
                    .await,
            )
        }
        PeerRemove::NAME => {
            let input = request.params::<PeerRemove>()?;
            serde_json::to_value(
                peers
                    .remove(
                        engine,
                        &input.environment_id,
                        input.expected_grant_id.as_deref(),
                    )
                    .await
                    .map_err(|_| ErrorCode::Internal)?,
            )
        }
        other => return Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
    }
    .map_err(RpcError::internal)
}

fn issue(
    engine: &Engine,
    origin: &Origin,
    request: &s1_protocol::Request,
    caller: Option<&Grants>,
) -> Result<Value, RpcError> {
    let input = request.params::<PeerIssue>()?;
    let grants = input.access.grants();
    oauth::allowed(engine).map_err(super::management::rpc_error)?;
    if input.label.len() > 256 || input.label.chars().any(char::is_control) {
        return Err(ErrorCode::InvalidParams.into());
    }
    if caller.is_some_and(|current| {
        grants
            .scopes()
            .iter()
            .any(|scope| !current.contains(*scope))
    }) {
        return Err(ErrorCode::InsufficientScope.into());
    }
    let options = PairOptions {
        ttl_seconds: Some(180),
        label: Some(input.label),
        scopes: grants.scopes().to_vec(),
        ..Default::default()
    };
    serde_json::to_value(
        origin
            .grant(engine, &grants, &options, GrantKind::Peer(input.access))
            .map_err(management::rpc_error)?,
    )
    .map_err(RpcError::internal)
}
