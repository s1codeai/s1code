use super::*;
use crate::git::handoff::Manifest;

pub(in crate::remote::peer) const ENDPOINT: &str = "/api/peer-link/handoff";
const MAX_HEADER: usize = MAX_HISTORY + 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Message {
    pub user: bool,
    pub text: String,
    pub at: i64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Contents {
    pub id: uuid::Uuid,
    pub source: String,
    pub thread: ThreadId,
    pub label: String,
    pub project: Option<ProjectId>,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub tier: Option<String>,
    pub mode: PermissionMode,
    pub interaction: InteractionMode,
    pub messages: Vec<Message>,
    pub continuation: String,
    pub git: Option<Manifest>,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Operation {
    Projects,
    Import {
        key: uuid::Uuid,
        contents: Box<Contents>,
    },
    Confirm {
        key: uuid::Uuid,
    },
}

#[derive(Serialize, Deserialize)]
struct Packet {
    target: String,
    operation: Operation,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Project {
    pub choice: Choice,
    pub repository: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Answer {
    Projects(Vec<Project>),
    Committed(ThreadId),
    Refused(Problem),
}

pub(super) fn failed(error: Failure) -> Problem {
    match error {
        Failure::NoAddress | Failure::Unreachable => Problem::Unavailable,
        Failure::Incompatible => Problem::Incompatible,
        Failure::SelfLink | Failure::AlreadyLinked | Failure::ThreadMissing => Problem::Changed,
        Failure::WrongEnvironment
        | Failure::Refused
        | Failure::NoPermission
        | Failure::InsecureRoute => Problem::Access,
        Failure::Storage => Problem::Storage,
    }
}

pub(super) struct Route {
    url: String,
    stored: Stored,
    request: reqwest::RequestBuilder,
}

pub(super) async fn route(engine: &Engine, id: &str) -> Result<Route, Problem> {
    let peers = &engine.remote.get().ok_or(Problem::Unavailable)?.peers;
    let stored = peers
        .load(id)
        .map_err(failed)?
        .ok_or(Problem::Unavailable)?;
    if stored.summary.access == Access::ReadOnly {
        return Err(Problem::ReadOnly);
    }
    if stored.summary.status == Status::Expired
        || stored.summary.expires_at <= engine.clock().now_ms()
    {
        return Err(Problem::Access);
    }
    let (descriptor, url) = peers.first(&stored.summary).await.map_err(failed)?;
    if !descriptor.capabilities.thread_handoff {
        return Err(Problem::Incompatible);
    }
    let request = peers
        .client(&url)
        .post(format!("{url}{ENDPOINT}"))
        .bearer_auth(&stored.token)
        .header(header::CONTENT_TYPE, "application/octet-stream");
    Ok(Route {
        url,
        stored,
        request,
    })
}

impl Route {
    pub(super) fn access(&self) -> Access {
        self.stored.summary.access
    }

    pub(super) async fn send(
        self,
        engine: &Engine,
        operation: Operation,
        data: &[u8],
    ) -> Result<Answer, Problem> {
        let Self {
            mut stored,
            request,
            url,
        } = self;
        let peers = &engine.remote.get().ok_or(Problem::Unavailable)?.peers;
        let id = stored.summary.environment_id.clone();
        let timeout = match operation {
            Operation::Projects => 8,
            Operation::Confirm { .. } => 30,
            Operation::Import { .. } => 240,
        };
        let mut packet = Vec::with_capacity(data.len() + 4096);
        packet.extend_from_slice(&[0; 4]);
        serde_json::to_writer(
            &mut packet,
            &Packet {
                target: id.clone(),
                operation,
            },
        )
        .map_err(|_| Problem::Invalid)?;
        let size = packet.len() - 4;
        if data.len() > MAX_BYTES || size > MAX_HEADER {
            return Err(Problem::TooLarge);
        }
        packet[..4].copy_from_slice(&(size as u32).to_be_bytes());
        packet.extend_from_slice(data);
        let current = peers.load(&id).map_err(failed)?.ok_or(Problem::Access)?;
        if current.token != stored.token || !current.summary.urls.contains(&url) {
            return Err(Problem::Access);
        }
        let result =
            client::response::<Answer>(request.timeout(Duration::from_secs(timeout)).body(packet))
                .await;
        if let Ok((_, Some(expires))) = &result {
            stored.summary.expires_at = *expires;
        }
        let update = peers
            .remember(engine, stored, result.as_ref().err().copied())
            .await;
        if let Err(error) = update
            && error != Failure::Refused
        {
            tracing::warn!(%error,"could not record link status after a thread move");
        }
        result.map(|(answer, _)| answer).map_err(failed)
    }
}

fn decode_packet(bytes: &Bytes) -> Result<(Packet, Bytes), AuthError> {
    let size = bytes
        .get(..4)
        .and_then(|raw| raw.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(AuthError::Request)? as usize;
    if size > MAX_HEADER || bytes.len() < size + 4 || bytes.len() - size - 4 > MAX_BYTES {
        return Err(AuthError::Request);
    }
    let packet = decode(&bytes[4..4 + size], false)?;
    Ok((packet, bytes.slice(size + 4..)))
}

pub(in crate::remote::peer) async fn serve(
    engine: &Arc<Engine>,
    origin: &Origin,
    headers: http::HeaderMap,
    body: Incoming,
) -> Result<Reply, AuthError> {
    let (access, _, _) = oauth::authorize(engine, &headers)?;
    if access == Access::ReadOnly {
        return Err(AuthError::Scope);
    }
    let slot = origin
        .peers
        .arrivals
        .clone()
        .try_acquire_owned()
        .map_err(|_| AuthError::Unavailable)?;
    let bytes = tokio::time::timeout(
        Duration::from_secs(120),
        Limited::new(body, 4 + MAX_BYTES + MAX_HEADER).collect(),
    )
    .await
    .map_err(|_| AuthError::Request)?
    .map_err(|_| AuthError::Request)?
    .to_bytes();
    let (packet, data) = decode_packet(&bytes)?;
    drop(bytes);
    if packet.target != origin.identity.id.to_string() {
        return Err(AuthError::Invalid);
    }
    let (access, session, mut expires) = oauth::authorize(engine, &headers)?;
    let now = engine.clock().now_ms();
    if now + LINK_MS - expires >= 24 * 60 * 60_000 {
        expires = engine.store().renew_peer(&session, now, now + LINK_MS)?;
    }
    let answer = match packet.operation {
        Operation::Projects if data.is_empty() => targets::projects(engine).await,
        Operation::Confirm { key } if data.is_empty() => {
            arrival::receive(engine, &session, access, key, None, data).await
        }
        Operation::Import { key, contents } => {
            let host = engine.clone();
            tokio::spawn(async move {
                let _permit = slot;
                arrival::receive(&host, &session, access, key, Some(*contents), data).await
            })
            .await
            .map_err(|_| AuthError::Unavailable)?
        }
        _invalid => return Err(AuthError::Request),
    };
    let mut response = json(answer.unwrap_or_else(Answer::Refused))?;
    response.headers_mut().insert(
        LINK_EXPIRY,
        header::HeaderValue::from_str(&crate::mcp::time::IsoTime(expires).format())
            .map_err(|_| AuthError::Unavailable)?,
    );
    Ok(response)
}
