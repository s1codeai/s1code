use super::{AuthError, Engine, Grants, Identity, Origin, PairOptions, Reply};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use s1_protocol::{
    ErrorCode, RpcError,
    connect::{Endpoint, HostAction, HostStatus, TunnelStatus},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, watch};

pub mod enrollment;
mod proof;
mod tunnel;
mod tunnel_policy;

use s1_protocol::connect::{Link, PROVISIONING_LIMIT, Runtime};

pub(super) struct Host {
    binding: Binding,
    enrollment: enrollment::Enrollment,
    binaries: PathBuf,
    addr: SocketAddr,
    change: watch::Sender<Option<Link>>,
    status: watch::Sender<TunnelStatus>,
    revision: watch::Sender<String>,
    pub(super) gate: Mutex<()>,
    recheck: tokio::sync::Notify,
    http: reqwest::Client,
}

struct Binding {
    path: PathBuf,
    _owner: std::fs::File,
}

impl Binding {
    fn path(home: &Path) -> PathBuf {
        home.join("secrets/connect-link.json")
    }

    fn open(home: &Path) -> io::Result<Self> {
        let path = Self::path(home);
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let owner = options.open(path.with_file_name("connect-owner.lock"))?;
        owner.try_lock().map_err(io::Error::from)?;
        Ok(Self {
            path,
            _owner: owner,
        })
    }
    fn read(&self) -> io::Result<Option<Link>> {
        read_optional(&self.path)
    }
    fn write(&self, link: Option<&Link>) -> io::Result<()> {
        write_json(&self.path, &link)
    }
}

fn read_optional<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    crate::atomic_file::write_atomic(path, |file| {
        serde_json::to_writer(&mut *file, value)?;
        file.sync_all()
    })
    .map_err(Into::into)
}

pub async fn unlink_offline(
    home: &Path,
    account: Option<s1_protocol::connect::RelayBearer>,
) -> anyhow::Result<TunnelStatus> {
    if !home.join("secrets").try_exists()? {
        return Ok(TunnelStatus::Unlinked);
    }
    let binding = Binding::open(home)?;
    let enrollment = enrollment::Enrollment::at(home);
    enrollment
        .forget(crate::clock::Clock::default().now_ms() / 1000)
        .await?;
    let Some(mut link) = binding.read()? else {
        return Ok(TunnelStatus::Unlinked);
    };
    link.disabled = true;
    binding.write(Some(&link))?;
    if !link.remote_revoked
        && let Some(account) = account
    {
        let http = http_client()?;
        link.remote_revoked = withdrawn(&http, &link, &account).await?;
        binding.write(Some(&link))?;
    }
    Ok(if link.remote_revoked {
        TunnelStatus::Unlinked
    } else {
        TunnelStatus::UnlinkPending
    })
}

fn http_client() -> io::Result<reqwest::Client> {
    crate::http::direct_any_scheme()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(io::Error::other)
}

async fn withdrawn(
    http: &reqwest::Client,
    link: &Link,
    account: &s1_protocol::connect::RelayBearer,
) -> Result<bool, RpcError> {
    match withdraw_link(http, link, account).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::NotFound => Ok(true),
        Err(error) if error.code == ErrorCode::Disconnected => {
            tracing::warn!(relay = %link.relay_issuer, "relay did not confirm that this machine left the account");
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

async fn withdraw_link(
    http: &reqwest::Client,
    link: &Link,
    account: &s1_protocol::connect::RelayBearer,
) -> Result<(), RpcError> {
    if origin_url(&account.relay)? != link.relay_issuer {
        return Err(invalid());
    }
    let _: Value = receive(
        http.delete(format!(
            "{}/v1/client/environment-links/{}",
            link.relay_issuer, link.environment_id
        ))
        .query(&[("cloudUserId", &link.cloud_user_id)])
        .bearer_auth(&account.token),
    )
    .await?;
    Ok(())
}

fn account(link: &Link) -> String {
    format!("{}@{}", link.cloud_user_id, link.relay_issuer)
}

fn invalid() -> RpcError {
    ErrorCode::InvalidParams.into()
}
fn offline() -> RpcError {
    ErrorCode::Disconnected.into()
}

fn origin_url(raw: &str) -> Result<String, RpcError> {
    s1_client_core::net::remote::account::secure_origin(raw).map_err(|_| invalid())
}

fn timestamp(ms: i64) -> Result<String, AuthError> {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .ok_or(AuthError::Unavailable)
}

async fn receive<T: DeserializeOwned>(req: reqwest::RequestBuilder) -> Result<T, RpcError> {
    let response = crate::http::send(req).await.map_err(|_| offline())?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = read_body(response).await.unwrap_or_default();
        return Err(refusal(status, &body).into());
    }
    let body = read_body(response).await?;
    serde_json::from_slice(&body).map_err(|_| invalid())
}

fn refusal(status: u16, body: &[u8]) -> ErrorCode {
    #[derive(Deserialize)]
    struct Refusal {
        code: Option<String>,
    }
    let code = serde_json::from_slice::<Refusal>(body)
        .ok()
        .and_then(|r| r.code);
    match (status, code.as_deref()) {
        (403, Some("environment_link_limit_exceeded")) => ErrorCode::TunnelLimit,
        (401 | 403, _code) => ErrorCode::InsufficientScope,
        (404, _code) => ErrorCode::NotFound,
        (_status, _code) => ErrorCode::Disconnected,
    }
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, RpcError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| offline())? {
        if body.len() + chunk.len() > 1024 * 1024 {
            return Err(invalid());
        }
        body.extend(chunk);
    }
    Ok(body)
}

impl Host {
    pub(super) fn load(home: &Path, addr: SocketAddr) -> io::Result<Self> {
        let binding = Binding::open(home)?;
        let link = binding.read()?;
        let http = http_client()?;
        Ok(Self {
            binding,
            enrollment: enrollment::Enrollment::at(home),
            binaries: home.join("connect/bin"),
            addr,
            http,
            gate: Mutex::default(),
            recheck: tokio::sync::Notify::new(),
            revision: watch::Sender::new(uuid::Uuid::new_v4().to_string()),
            change: watch::Sender::new(link),
            status: watch::Sender::new(TunnelStatus::Starting),
        })
    }

    pub(super) fn prepare(&self, engine: &Engine) -> Result<(), AuthError> {
        if let Some(link) = self.change.borrow().as_ref() {
            if link.disabled {
                engine.store().withdraw_connect(engine.clock().now_ms())?;
            }
            engine
                .store()
                .connect_account(&account(link), engine.clock().now_ms())?;
        }
        Ok(())
    }

    pub(super) fn start(&self, engine: Arc<Engine>) {
        let clear = self
            .change
            .borrow()
            .as_ref()
            .is_some_and(|link| link.disabled && link.remote_revoked);
        if clear && let Err(error) = self.save(None) {
            tracing::error!(%error, "could not clear revoked connect link");
        }
        tokio::spawn(enrollment::supervise(engine.clone()));
        tokio::spawn(tunnel::supervise(engine, self.change.subscribe()));
    }

    pub(super) fn notify(&self) {
        self.revision.send_replace(uuid::Uuid::new_v4().to_string());
    }
    fn set_status(&self, next: TunnelStatus) {
        if self.status.send_if_modified(|s| {
            if *s == next {
                false
            } else {
                *s = next;
                true
            }
        }) {
            self.notify();
        }
    }

    fn save(&self, link: Option<Link>) -> Result<(), RpcError> {
        self.binding
            .write(link.as_ref())
            .map_err(|_| RpcError::new(ErrorCode::Internal))?;
        self.status.send_replace(TunnelStatus::Starting);
        self.change.send_replace(link);
        self.notify();
        Ok(())
    }

    fn local(&self) -> Value {
        json!({"localHttpHost":"127.0.0.1","localHttpPort":self.addr.port()})
    }

    pub(super) fn endpoint(&self) -> Option<String> {
        self.change
            .borrow()
            .as_ref()
            .filter(|l| !l.disabled)
            .map(|l| l.endpoint.http_base_url.clone())
    }

    pub(super) fn online_endpoint(&self) -> Option<String> {
        (*self.status.borrow() == TunnelStatus::Online)
            .then(|| self.endpoint())
            .flatten()
    }

    fn platform() -> (&'static str, &'static str) {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            "linux" => "linux",
            "windows" => "windows",
            _other => "unknown",
        };
        let arch = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            _other => "other",
        };
        (os, arch)
    }

    fn descriptor(engine: &Engine, origin: &Origin) -> Value {
        let (os, arch) = Self::platform();
        json!({"environmentId":origin.identity.id.to_string(),"label":engine.name(),"platform":{"os":os,"arch":arch},
            "serverVersion":crate::service::update::VERSION,"orchestrationProtocolVersion":s1_protocol::PROTOCOL_VERSION.major,"capabilities":{"repositoryIdentity":false,"accessTokenRenewal":true}})
    }

    fn check_relay(&self, relay: &str) -> Result<String, RpcError> {
        let relay = origin_url(relay)?;
        if self
            .change
            .borrow()
            .as_ref()
            .is_some_and(|link| !link.disabled && link.relay_issuer == relay)
        {
            return Err(ErrorCode::AlreadyExists.into());
        }
        Ok(relay)
    }

    async fn link(
        &self,
        engine: &Engine,
        origin: &Origin,
        relay: &str,
        bearer: &str,
    ) -> Result<(), RpcError> {
        let relay = self.check_relay(relay)?;
        #[derive(Deserialize)]
        struct Challenge {
            challenge: String,
        }
        let challenge: Challenge = receive(
            self.http
                .post(format!("{relay}/v1/client/environment-link-challenges"))
                .bearer_auth(bearer)
                .json(&json!({"managedTunnelsEnabled":true})),
        )
        .await?;
        let proof = self.link_proof(engine, origin, &relay, &challenge.challenge)?;
        let link: Link = receive(
            self.http
                .post(format!("{relay}/v1/client/environment-links"))
                .timeout(PROVISIONING_LIMIT)
                .bearer_auth(bearer)
                .json(&json!({"proof":proof,"managedTunnelsEnabled":true})),
        )
        .await?;
        self.install(engine, origin, &relay, link)
    }

    pub(super) fn link_proof(
        &self,
        engine: &Engine,
        origin: &Origin,
        relay: &str,
        challenge: &str,
    ) -> Result<String, RpcError> {
        let relay = self.check_relay(relay)?;
        let now = proof::challenge_time(challenge).map_err(super::management::rpc_error)?;
        proof::sign(&origin.identity,"s1-env-link+jwt",&relay,now,now+300,json!({
            "challenge":challenge,"descriptor":Self::descriptor(engine,origin),
            "environmentPublicKey":proof::pem(&origin.identity),"origin":self.local(),"scopes":["managed_tunnels"],
            "endpoint":{"providerKind":"cloudflare_tunnel","httpBaseUrl":format!("http://{}",self.addr),"wsBaseUrl":format!("ws://{}",self.addr)}
        })).map_err(super::management::rpc_error)
    }

    pub(super) fn install(
        &self,
        engine: &Engine,
        origin: &Origin,
        relay: &str,
        mut link: Link,
    ) -> Result<(), RpcError> {
        let relay = self.check_relay(relay)?;
        if link.environment_id != origin.identity.id.to_string()
            || origin_url(&link.relay_issuer)? != relay
            || link.endpoint_runtime.provider_kind != "cloudflare_tunnel"
            || link.endpoint.provider_kind != "cloudflare_tunnel"
        {
            return Err(invalid());
        }
        proof::public_key(&link.cloud_mint_public_key).map_err(super::management::rpc_error)?;
        link.endpoint.http_base_url = origin_url(&link.endpoint.http_base_url)?;
        link.relay_issuer = relay;
        link.disabled = false;
        link.remote_revoked = false;
        let previous = self.change.borrow().clone();
        if let Some(mut old) = previous {
            self.deactivate(engine, origin, &mut old)?;
        }
        engine
            .store()
            .connect_account(&account(&link), engine.clock().now_ms())
            .map_err(super::management::rpc_error)?;
        self.save(Some(link))
    }

    fn deactivate(
        &self,
        engine: &Engine,
        origin: &Origin,
        link: &mut Link,
    ) -> Result<(), RpcError> {
        link.disabled = true;
        self.save(Some(link.clone()))?;
        engine
            .store()
            .withdraw_connect(engine.clock().now_ms())
            .map_err(super::management::rpc_error)?;
        origin.invalidation.send_replace(());
        Ok(())
    }

    async fn unlink(
        &self,
        engine: &Engine,
        origin: &Origin,
        account: Option<s1_protocol::connect::RelayBearer>,
    ) -> Result<(), RpcError> {
        self.enrollment
            .forget(engine.clock().now_ms() / 1000)
            .await
            .map_err(RpcError::internal)?;
        let previous = self.change.borrow().clone();
        let Some(mut link) = previous else {
            return Ok(());
        };
        self.deactivate(engine, origin, &mut link)?;
        if let Some(account) = account
            && withdrawn(&self.http, &link, &account).await?
        {
            self.save(None)?;
        }
        Ok(())
    }

    pub(super) async fn control(
        &self,
        engine: &Engine,
        origin: &Origin,
        action: HostAction,
    ) -> Result<HostStatus, RpcError> {
        let _guard = self.gate.lock().await;
        let now = engine.clock().now_ms();
        let store = engine.store();
        let changed = !matches!(action, HostAction::Status);
        match action {
            HostAction::Status => {
                self.enrollment.look_now();
                self.recheck.notify_waiters();
            }
            HostAction::ConfirmUnlink { relay } => {
                let held = self.change.borrow().clone();
                if let Some(link) = held {
                    if !link.disabled || link.relay_issuer != relay {
                        return Err(invalid());
                    }
                    self.save(None)?;
                }
            }
            HostAction::Link { relay, bearer } => {
                self.link(engine, origin, &relay, &bearer).await?
            }
            HostAction::Unlink { account } => self.unlink(engine, origin, account).await?,
            HostAction::Policy { required } => store
                .connect_policy(required)
                .map_err(super::management::rpc_error)?,
            HostAction::Approve { key } => store
                .decide_connect(&key, true, now)
                .map_err(super::management::rpc_error)?,
            HostAction::Deny { key } => store
                .decide_connect(&key, false, now)
                .map_err(super::management::rpc_error)?,
            HostAction::Revoke { key } => {
                store
                    .remove_key(&key, now)
                    .map_err(super::management::rpc_error)?;
                origin.invalidation.send_replace(());
            }
        }
        if changed {
            self.notify();
        }
        let revision = self.revision.borrow().clone();
        let link = self.change.borrow();
        Ok(HostStatus {
            revision,
            environment_id: origin.identity.id.to_string(),
            tunnel: match link.as_ref() {
                None => TunnelStatus::Unlinked,
                Some(l) if l.disabled => TunnelStatus::UnlinkPending,
                Some(_) => *self.status.borrow(),
            },
            relay: link.as_ref().map(|l| l.relay_issuer.clone()),
            endpoint: link
                .as_ref()
                .filter(|l| !l.disabled)
                .map(|l| l.endpoint.http_base_url.clone()),
            cloud_user_id: link.as_ref().map(|l| l.cloud_user_id.clone()),
            can_link: true,
            can_manage_devices: true,
            can_change_policy: true,
            require_approval: store
                .connect_required()
                .map_err(super::management::rpc_error)?,
            devices: store
                .connect_devices(now)
                .map_err(super::management::rpc_error)?,
        })
    }

    pub(super) async fn callback(
        &self,
        engine: &Engine,
        origin: &Origin,
        body: Incoming,
        mint: bool,
    ) -> Result<Reply, AuthError> {
        #[derive(Deserialize)]
        struct Request {
            proof: String,
        }
        let body = tokio::time::timeout(
            Duration::from_secs(10),
            Limited::new(body, 16 * 1024).collect(),
        )
        .await
        .map_err(|_| AuthError::Request)?
        .map_err(|_| AuthError::Request)?
        .to_bytes();
        let req: Request = serde_json::from_slice(&body).map_err(|_| AuthError::Request)?;
        let _guard = self.gate.lock().await;
        let links = self.change.borrow();
        let link = links
            .as_ref()
            .filter(|l| !l.disabled)
            .ok_or(AuthError::Invalid)?;
        let ms = engine.clock().now_ms();
        let now = ms / 1000;
        let c = proof::verify(&req.proof, link, &origin.identity.id.to_string(), mint, now)?;
        engine
            .store()
            .connect_replay(&c.jti, &c.nonce, c.exp, now)?;
        let mut data;
        let mut payload;
        let exp;
        let typ;
        if mint {
            let key = c.client_proof_key_thumbprint.ok_or(AuthError::Invalid)?;
            let wait = engine.store().connect_waiting(&key, ms)?;
            let pending = if wait {
                engine.store().pending_connect(&key, ms)?
            } else {
                None
            };
            let (code, expires) = match pending {
                Some((id, expires)) => (origin.signer.pairing_code(&id), expires),
                None => {
                    let grant = origin.grant(
                        engine,
                        &Grants::owner(),
                        &PairOptions {
                            ttl_seconds: Some(if wait { 600 } else { 120 }),
                            label: Some("S1 Connect".into()),
                            ..PairOptions::default()
                        },
                        super::GrantKind::Connect(&key, wait),
                    )?;
                    (grant.code, grant.expires_at)
                }
            };
            exp = expires / 1000;
            typ = "s1-env-mint+jwt";
            data = json!({"credential":code,"expiresAt":timestamp(expires)?});
            payload = json!({"credential":code,"clientProofKeyThumbprint":key});
        } else {
            exp = now + 300;
            typ = "s1-env-health+jwt";
            data = json!({"environmentId":origin.identity.id.to_string(),"status":"online","descriptor":Self::descriptor(engine,origin),"checkedAt":timestamp(ms)?});
            payload = data.clone();
        }
        payload["requestNonce"] = json!(c.nonce);
        data["proof"] = json!(proof::sign(
            &origin.identity,
            typ,
            &link.relay_issuer,
            now,
            exp,
            payload
        )?);
        super::json(data)
    }
}

impl Origin {
    pub(crate) async fn wait_connect(
        &self,
        engine: &Engine,
        previous: &str,
    ) -> Result<(), RpcError> {
        let mut revision = self.connect.revision.subscribe();
        let now = engine.clock().now_ms();
        let deadline = engine
            .store()
            .next_connect_expiry(now)
            .map_err(super::management::rpc_error)?;
        let expiry = async {
            if let Some(exp) = deadline {
                tokio::time::sleep(Duration::from_millis(exp.saturating_sub(now) as u64)).await;
            } else {
                std::future::pending().await
            }
        };
        tokio::select! {
            result=revision.wait_for(|s|s!=previous)=>{result.map_err(|_|offline())?;}
            ()=expiry=>self.connect.notify(),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_refusals_keep_the_tunnel_limit_apart_from_permission() {
        let limit = br#"{"_tag":"RelayEnvironmentLinkLimitExceededError","code":"environment_link_limit_exceeded","maxTunnels":10,"traceId":"t"}"#;
        assert_eq!(refusal(403, limit), ErrorCode::TunnelLimit);
        assert_eq!(
            refusal(403, br#"{"code":"auth_invalid"}"#),
            ErrorCode::InsufficientScope
        );
        assert_eq!(refusal(401, b"not json"), ErrorCode::InsufficientScope);
        assert_eq!(refusal(404, b""), ErrorCode::NotFound);
        assert_eq!(refusal(502, b""), ErrorCode::Disconnected);
    }
}
