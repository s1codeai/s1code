use super::{Failure, HTTP_LIMIT, Url, delay, fetch, http, now};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::sync::watch;

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub relay: String,
    pub clerk: String,
    pub client_id: String,
}

fn relay_override() -> Option<String> {
    std::env::var("S1CODE_RELAY_URL").ok()
}

impl Default for Config {
    fn default() -> Self {
        use s1_protocol::connect::{BUILT_IN_CLERK, BUILT_IN_CLIENT_ID, BUILT_IN_RELAY};
        Self {
            relay: relay_override().unwrap_or_else(|| BUILT_IN_RELAY.into()),
            clerk: std::env::var("S1CODE_CLERK_URL").unwrap_or_else(|_| BUILT_IN_CLERK.into()),
            client_id: std::env::var("S1CODE_CLERK_CLIENT_ID")
                .unwrap_or_else(|_| BUILT_IN_CLIENT_ID.into()),
        }
    }
}

pub fn configured_relay() -> Result<String, Failure> {
    #[cfg(target_arch = "wasm32")]
    if let Some(relay) = super::web::host()?.relay_override()? {
        return secure_origin(&relay);
    }
    match relay_override() {
        Some(relay) => secure_origin(&relay),
        None => Ok(s1_protocol::connect::BUILT_IN_RELAY.into()),
    }
}

pub fn relay_changed(relay: &str) -> Result<bool, Failure> {
    Ok(relay != configured_relay()?)
}

pub async fn verification_code() -> Result<String, Failure> {
    super::proof::verification_code().await
}
pub fn secure_origin(raw: &str) -> Result<String, Failure> {
    let url = Url::parse(raw).map_err(|_| Failure::InvalidLink)?;
    let origin = super::base(&url)?;
    if (url.scheme() != "https" && super::network(&origin) != super::RouteNetwork::Loopback)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Failure::InvalidLink);
    }
    Ok(origin)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub config: Config,
    pub generation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    pub expires_at: i64,
    access: String,
    refresh: String,
}

#[derive(Clone, Deserialize)]
pub struct Prompt {
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub user_code: String,
    device_code: String,
    expires_in: u32,
    interval: Option<u32>,
}

pub struct Login {
    pub prompt: Prompt,
    pub expires_at: i64,
    config: Config,
}

static DEV_BROWSER: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

async fn post_form(url: String, body: &str) -> Result<(u16, Vec<u8>), Failure> {
    fetch(
        &http()?,
        "POST",
        url,
        vec![(
            "content-type".into(),
            "application/x-www-form-urlencoded".into(),
        )],
        body.as_bytes().to_vec(),
        HTTP_LIMIT,
    )
    .await
}

fn dev_browser_token(origin: &str) -> Option<String> {
    let cached = DEV_BROWSER.lock().ok()?;
    cached
        .as_ref()
        .filter(|(owner, _)| owner == origin)
        .map(|(_, token)| token.clone())
}

fn dev_browser_required(status: u16, body: &[u8]) -> bool {
    status == 401
        && serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|value| {
            value["errors"][0]["code"].as_str() == Some("dev_browser_unauthenticated")
        })
}

async fn open_dev_browser(origin: &str) -> Result<String, Failure> {
    #[derive(Deserialize)]
    struct DevBrowser {
        token: String,
    }
    let (status, body) = fetch(
        &http()?,
        "POST",
        format!("{origin}/v1/dev_browser"),
        vec![],
        vec![],
        HTTP_LIMIT,
    )
    .await?;
    if status != 200 {
        return Err(Failure::Authentication);
    }
    let opened: DevBrowser = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
    if let Ok(mut cached) = DEV_BROWSER.lock() {
        *cached = Some((origin.to_owned(), opened.token.clone()));
    }
    Ok(opened.token)
}

async fn form(url: String, fields: &[(&str, &str)]) -> Result<(u16, Vec<u8>), Failure> {
    let body = serde_urlencoded::to_string(fields).map_err(|_| Failure::InvalidResponse)?;
    let target = Url::parse(&url).map_err(|_| Failure::InvalidLink)?;
    let origin = super::base(&target)?;
    let with_token = |token: &str| {
        let mut target = target.clone();
        target
            .query_pairs_mut()
            .append_pair("__clerk_db_jwt", token);
        target.to_string()
    };
    let cached = dev_browser_token(&origin);
    let (status, data) = post_form(cached.as_deref().map_or(url, with_token), &body).await?;
    if !dev_browser_required(status, &data) {
        return Ok((status, data));
    }
    let token = open_dev_browser(&origin).await?;
    post_form(with_token(&token), &body).await
}

impl Config {
    fn validate(mut self) -> Result<Self, Failure> {
        self.relay = secure_origin(&self.relay)?;
        self.clerk = secure_origin(&self.clerk)?;
        if self.client_id.trim().is_empty() {
            return Err(Failure::InvalidLink);
        }
        Ok(self)
    }
}

pub async fn begin(config: Config) -> Result<Login, Failure> {
    let config = config.validate()?;
    let (status, body) = form(
        format!("{}/oauth/device_authorization", config.clerk),
        &[
            ("client_id", &config.client_id),
            ("scope", "openid profile email offline_access"),
        ],
    )
    .await?;
    if status != 200 {
        return Err(Failure::Authentication);
    }
    let prompt: Prompt = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
    for raw in
        std::iter::once(&prompt.verification_uri).chain(prompt.verification_uri_complete.iter())
    {
        let url = Url::parse(raw).map_err(|_| Failure::InvalidResponse)?;
        secure_origin(&super::base(&url)?)?;
    }
    Ok(Login {
        expires_at: now() + i64::from(prompt.expires_in) * 1000,
        prompt,
        config,
    })
}

#[derive(Deserialize)]
struct Tokens {
    id_token: Option<String>,
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u32,
}

fn identity(token: Option<&str>) -> Option<String> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let bytes = URL_SAFE_NO_PAD.decode(token?.split('.').nth(1)?).ok()?;
    let body: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    ["email", "preferred_username", "sub"]
        .into_iter()
        .filter_map(|field| body[field].as_str().map(str::trim))
        .find(|s| !s.is_empty())
        .map(str::to_owned)
}

impl Login {
    pub async fn finish(self) -> Result<Account, Failure> {
        let mut interval = self.prompt.interval.unwrap_or(5).max(1);
        loop {
            let remaining = self.expires_at.saturating_sub(now());
            if remaining <= i64::from(interval) * 1000 {
                return Err(Failure::Timeout);
            }
            delay(Duration::from_secs(u64::from(interval))).await;
            let result = form(
                format!("{}/oauth/token", self.config.clerk),
                &[
                    ("client_id", &self.config.client_id),
                    ("device_code", &self.prompt.device_code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            )
            .await;
            let (status, body) = match result {
                Ok(r) => r,
                Err(Failure::Timeout | Failure::EndpointUnavailable) => {
                    interval = interval.saturating_add(5);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if status >= 500 {
                interval = interval.saturating_add(5);
                continue;
            }
            if status == 200 {
                let t: Tokens =
                    serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
                return account_from(self.config, t).await;
            }
            let error: serde_json::Value =
                serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
            match error["error"].as_str() {
                Some("authorization_pending") => (),
                Some("slow_down") => interval = interval.saturating_add(5),
                Some("expired_token") => return Err(Failure::Timeout),
                Some("access_denied") => return Err(Failure::Permission),
                _other => return Err(Failure::Authentication),
            }
        }
    }
}

#[derive(Clone, Ord, PartialOrd, Eq, PartialEq)]
pub struct Storage {
    #[cfg(not(target_arch = "wasm32"))]
    dir: std::path::PathBuf,
}

static RELAY_CHANGES: std::sync::Mutex<std::collections::BTreeSet<Storage>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

const RENEWAL_POLL: Duration = Duration::from_millis(100);
const RENEWAL_WAIT: Duration = Duration::from_secs(45);
const RENEWAL_ATTEMPTS: u32 = 3;
const RENEWAL_RETRY: Duration = Duration::from_millis(500);

type Refresh = watch::Receiver<Option<Result<(), Failure>>>;
static REFRESHING: std::sync::Mutex<BTreeMap<(Storage, String), Refresh>> =
    std::sync::Mutex::new(BTreeMap::new());

impl Storage {
    pub fn local() -> Result<Self, Failure> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Ok(Self::at(
                &super::super::application_home().ok_or(Failure::Storage)?,
            ))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Ok(Self {})
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn at(home: &std::path::Path) -> Self {
        Self {
            dir: home.join("secrets"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn raw(&self) -> Result<Option<String>, Failure> {
        match std::fs::read_to_string(self.dir.join("connect-account.json")) {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_e) => Err(Failure::Storage),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn require_generation(&self, generation: &str) -> Result<(), Failure> {
        let account: Account = serde_json::from_str(&self.raw()?.ok_or(Failure::Authentication)?)
            .map_err(|_| Failure::Storage)?;
        if account.generation == generation && !relay_changed(&account.config.relay)? {
            Ok(())
        } else {
            Err(Failure::Authentication)
        }
    }

    pub async fn read(&self) -> Result<Option<Account>, Failure> {
        loop {
            #[cfg(not(target_arch = "wasm32"))]
            let raw = self.raw()?;
            #[cfg(target_arch = "wasm32")]
            let raw = super::web::host()?.account().await?;
            let Some(raw) = raw else {
                super::connect::forget(self);
                return Ok(None);
            };
            let account: Account = serde_json::from_str(&raw).map_err(|_| Failure::Storage)?;
            if !relay_changed(&account.config.relay)? {
                return Ok(Some(account));
            }
            match self.replace_raw(Some(raw), None, true).await {
                Ok(()) => {
                    RELAY_CHANGES
                        .lock()
                        .map_err(|_| Failure::Storage)?
                        .insert(self.clone());
                    return Ok(None);
                }
                Err(Failure::Authentication) => continue,
                Err(error) => return Err(error),
            }
        }
    }

    pub fn take_relay_change(&self) -> Result<bool, Failure> {
        Ok(RELAY_CHANGES
            .lock()
            .map_err(|_| Failure::Storage)?
            .remove(self))
    }

    pub async fn replace(
        &self,
        old: Option<&Account>,
        new: Option<&Account>,
    ) -> Result<(), Failure> {
        let account_changed = old.map(|a| &a.generation) != new.map(|a| &a.generation);
        let encode = |v: Option<&Account>| {
            v.map(serde_json::to_string)
                .transpose()
                .map_err(|_| Failure::Storage)
        };
        self.replace_raw(encode(old)?, encode(new)?, account_changed)
            .await
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_lock(&self, name: &str) -> Result<std::fs::File, Failure> {
        #[cfg(unix)]
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

        let mut dir = std::fs::DirBuilder::new();
        dir.recursive(true);
        #[cfg(unix)]
        dir.mode(0o700);
        dir.create(&self.dir).map_err(|_| Failure::Storage)?;

        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        options
            .open(self.dir.join(name))
            .map_err(|_| Failure::Storage)
    }

    async fn replace_raw(
        &self,
        old: Option<String>,
        new: Option<String>,
        account_changed: bool,
    ) -> Result<(), Failure> {
        let forget_removed = old.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Write;

            let lock = self.open_lock("connect-account.lock")?;
            lock.lock().map_err(|_| Failure::Storage)?;
            if self.raw()? != old {
                return Err(Failure::Authentication);
            }
            let _catalog_guard = if account_changed {
                Some(super::catalog::prepare_account_change(
                    self.dir.parent().ok_or(Failure::Storage)?,
                    forget_removed,
                )?)
            } else {
                None
            };
            let path = self.dir.join("connect-account.json");
            if let Some(new) = new {
                let mut f =
                    tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| Failure::Storage)?;
                f.write_all(new.as_bytes())
                    .and_then(|()| f.as_file().sync_all())
                    .map_err(|_| Failure::Storage)?;
                f.persist(path).map_err(|_| Failure::Storage)?;
            } else if old.is_some() {
                std::fs::remove_file(path).map_err(|_| Failure::Storage)?;
            }
        }
        #[cfg(target_arch = "wasm32")]
        loop {
            let host = super::web::host()?;
            let cleanup = if account_changed {
                Some(host.load().await?.account_change(forget_removed)?)
            } else {
                None
            };
            if host
                .replace_account(old.clone(), new.clone(), cleanup)
                .await?
            {
                break;
            }
        }
        if account_changed {
            super::connect::forget(self);
        }
        Ok(())
    }

    pub async fn active(&self) -> Result<Account, Failure> {
        let old = self.read().await?.ok_or(Failure::Authentication)?;
        if !old.expiring() {
            return Ok(old);
        }
        let mut pending = self.refreshing(&old.generation)?;
        pending
            .changed()
            .await
            .map_err(|_| Failure::EndpointUnavailable)?;
        let result = (*pending.borrow()).ok_or(Failure::InvalidResponse)?;
        let current = self.for_login(&old.generation).await?;
        match result {
            Ok(()) => Ok(current),
            Err(Failure::Authentication) if !current.expiring() => Ok(current),
            Err(error) => Err(error),
        }
    }

    async fn for_login(&self, generation: &str) -> Result<Account, Failure> {
        self.read()
            .await?
            .filter(|account| account.generation == generation)
            .ok_or(Failure::Authentication)
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn renewal_turn(&self) -> Result<std::fs::File, Failure> {
        let lock = self.open_lock("connect-renewal.lock")?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(std::fs::TryLockError::WouldBlock) => delay(RENEWAL_POLL).await,
                Err(std::fs::TryLockError::Error(_)) => return Err(Failure::Storage),
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    async fn renewal_turn(&self) -> Result<super::web::RenewalTurn, Failure> {
        let owner = super::proof::nonce().await?;
        while !super::web::host()?.take_renewal(&owner).await? {
            delay(RENEWAL_POLL).await;
        }
        Ok(super::web::RenewalTurn(owner))
    }

    fn refreshing(&self, generation: &str) -> Result<Refresh, Failure> {
        let mut active = REFRESHING.lock().map_err(|_| Failure::Storage)?;
        active.retain(|_, pending| matches!(pending.has_changed(), Ok(false)));
        let pending = active
            .entry((self.clone(), generation.to_owned()))
            .or_insert_with_key(|key| {
                let (storage, generation) = key.clone();
                let (done, pending) = watch::channel(None);
                crate::net::session::background(async move {
                    done.send_replace(Some(storage.refresh(&generation).await));
                });
                pending
            });
        Ok(pending.clone())
    }

    async fn refresh(&self, generation: &str) -> Result<(), Failure> {
        let _turn = super::bounded(self.renewal_turn(), RENEWAL_WAIT)
            .await
            .map_err(|error| match error {
                Failure::Timeout => Failure::EndpointUnavailable,
                other => other,
            })?;
        let old = self.for_login(generation).await?;
        if !old.expiring() {
            return Ok(());
        }
        let (status, body) = old.exchange_refresh().await?;
        if status != 200 {
            return Err(match status {
                408 | 429 | 500..=599 => Failure::EndpointUnavailable,
                400..=499 => Failure::Authentication,
                _unexpected => Failure::InvalidResponse,
            });
        }
        let t: Tokens = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
        if t.access_token.is_empty()
            || t.expires_in == 0
            || t.refresh_token.as_ref().is_some_and(String::is_empty)
        {
            return Err(Failure::InvalidResponse);
        }
        let mut account = old.clone();
        account.identity = identity(t.id_token.as_deref()).or(account.identity);
        account.access = t.access_token;
        if let Some(refresh) = t.refresh_token {
            account.refresh = refresh;
        }
        account.expires_at = now() + i64::from(t.expires_in) * 1000;
        self.replace(Some(&old), Some(&account)).await
    }
}

impl Account {
    async fn exchange_refresh(&self) -> Result<(u16, Vec<u8>), Failure> {
        let url = format!("{}/oauth/token", self.config.clerk);
        let fields = [
            ("client_id", self.config.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", &self.refresh),
        ];
        for _ in 1..RENEWAL_ATTEMPTS {
            match form(url.clone(), &fields).await {
                Ok((500..=599, _)) | Err(Failure::Timeout | Failure::EndpointUnavailable) => {
                    delay(RENEWAL_RETRY).await;
                }
                answered => return answered,
            }
        }
        form(url, &fields).await
    }

    fn expiring(&self) -> bool {
        self.expires_at <= now().saturating_add(60_000)
    }

    pub async fn require_current(&self) -> Result<(), Failure> {
        if Storage::local()?
            .read()
            .await?
            .is_some_and(|a| a.generation == self.generation)
        {
            Ok(())
        } else {
            Err(Failure::Authentication)
        }
    }

    pub(super) fn bearer(&self) -> &str {
        &self.access
    }
    pub fn link(&self) -> s1_protocol::connect::HostAction {
        s1_protocol::connect::HostAction::Link {
            relay: self.config.relay.clone(),
            bearer: self.access.clone(),
        }
    }
    pub fn unlink(&self) -> s1_protocol::connect::HostAction {
        s1_protocol::connect::HostAction::Unlink {
            account: Some(s1_protocol::connect::RelayBearer {
                relay: self.config.relay.clone(),
                token: self.access.clone(),
            }),
        }
    }
}

async fn account_from(config: Config, t: Tokens) -> Result<Account, Failure> {
    Ok(Account {
        config,
        generation: super::proof::nonce().await?,
        identity: identity(t.id_token.as_deref()),
        access: t.access_token,
        refresh: t.refresh_token.ok_or(Failure::InvalidResponse)?,
        expires_at: now() + i64::from(t.expires_in) * 1000,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub struct BrowserLogin {
    pub authorize: Url,
    pub expires_at: i64,
    listener: tokio::net::TcpListener,
    config: Config,
    redirect: Url,
    state: String,
    verifier: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl BrowserLogin {
    pub async fn begin(config: Config, port: u16, hosted: Option<&str>) -> Result<Self, Failure> {
        if port == 8790 {
            return Err(Failure::InvalidLink);
        }
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| Failure::EndpointUnavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| Failure::EndpointUnavailable)?
            .port();
        let config = config.validate()?;
        let redirect = Url::parse(&format!("http://127.0.0.1:{port}/callback"))
            .map_err(|_| Failure::InvalidLink)?;
        let verifier = format!(
            "{}{}",
            super::proof::nonce().await?,
            super::proof::nonce().await?
        );
        let state = super::proof::nonce().await?;
        let challenge = s1_protocol::remote::token_digest(verifier.as_bytes());
        let authorize = if let Some(hosted) = hosted {
            let mut url = Url::parse(&format!("{}/connect", secure_origin(hosted)?))
                .map_err(|_| Failure::InvalidLink)?;
            let fragment = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("state", &state)
                .append_pair("port", &port.to_string())
                .append_pair("challenge", &challenge)
                .finish();
            url.set_fragment(Some(&fragment));
            url
        } else {
            let mut url = Url::parse(&format!("{}/oauth/authorize", config.clerk))
                .map_err(|_| Failure::InvalidLink)?;
            url.query_pairs_mut().extend_pairs([
                ("client_id", config.client_id.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("response_type", "code"),
                ("scope", "openid profile email offline_access"),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ]);
            url
        };
        Ok(Self {
            authorize,
            listener,
            expires_at: now() + 600_000,
            redirect,
            config,
            state,
            verifier,
        })
    }
    pub fn callback(&self, target: &str) -> Result<String, Failure> {
        let mut url = self
            .redirect
            .join(target)
            .map_err(|_| Failure::InvalidLink)?;
        let pairs = url.query_pairs().into_owned().collect::<Vec<_>>();
        url.set_query(None);
        if url != self.redirect {
            return Err(Failure::InvalidLink);
        }
        let single = |name: &str| {
            let mut matches = pairs.iter().filter(|(k, _)| k == name);
            matches
                .next()
                .filter(|(_, v)| !v.is_empty() && matches.next().is_none())
                .map(|(_, v)| v.as_str())
        };
        if single("state") != Some(&self.state) {
            return Err(Failure::InvalidLink);
        }
        if single("error").is_some() {
            return Err(Failure::Permission);
        }
        single("code")
            .map(str::to_owned)
            .ok_or(Failure::InvalidLink)
    }
    async fn receive(&self) -> Result<(String, BrowserReply), Failure> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
        loop {
            let (mut socket, _) = self
                .listener
                .accept()
                .await
                .map_err(|_| Failure::EndpointUnavailable)?;
            let mut line = String::new();
            let read = tokio::time::timeout(
                Duration::from_secs(2),
                BufReader::new((&mut socket).take(8192)).read_line(&mut line),
            )
            .await;
            if !matches!(read, Ok(Ok(1..=8191))) {
                continue;
            }
            let result = line
                .strip_prefix("GET ")
                .and_then(|rest| rest.split_once(' '))
                .ok_or(Failure::InvalidLink)
                .and_then(|(target, _)| self.callback(target));
            let reply = BrowserReply(socket);
            match result {
                Ok(code) => return Ok((code, reply)),
                Err(Failure::Permission) => {
                    reply.complete(Returned::Cancelled).await;
                    return Err(Failure::Permission);
                }
                Err(_) => reply.complete(Returned::Expired).await,
            }
        }
    }

    async fn wait_for_code(&self) -> Result<(String, BrowserReply), Failure> {
        let remaining = self.expires_at.saturating_sub(now()).max(0) as u64;
        tokio::time::timeout(Duration::from_millis(remaining), self.receive())
            .await
            .map_err(|_| Failure::Timeout)?
    }

    pub async fn finish(self) -> Result<Account, Failure> {
        let (account, reply) = self.finish_for_app().await?;
        reply
            .complete(Returned::Terminal(account.identity.as_deref()))
            .await;
        Ok(account)
    }

    pub async fn finish_for_app(self) -> Result<(Account, BrowserReply), Failure> {
        let (code, reply) = self.wait_for_code().await?;
        match self.exchange(&code).await {
            Ok(account) => Ok((account, reply)),
            Err(error) => {
                reply.complete(Returned::Failed).await;
                Err(error)
            }
        }
    }

    async fn exchange(self, code: &str) -> Result<Account, Failure> {
        let (status, body) = form(
            format!("{}/oauth/token", self.config.clerk),
            &[
                ("client_id", &self.config.client_id),
                ("grant_type", "authorization_code"),
                ("redirect_uri", self.redirect.as_str()),
                ("code_verifier", &self.verifier),
                ("code", code),
            ],
        )
        .await?;
        if status != 200 {
            return Err(Failure::Authentication);
        }
        account_from(
            self.config,
            serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?,
        )
        .await
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub enum Returned<'a> {
    App(Option<&'a str>),
    Terminal(Option<&'a str>),
    Cancelled,
    Failed,
    Expired,
}

#[cfg(not(target_arch = "wasm32"))]
impl Returned<'_> {
    fn page(&self) -> String {
        let (state, open, identity) = match self {
            Self::App(identity) => ("app", "s1code://open", *identity),
            Self::Terminal(identity) => ("terminal", "", *identity),
            Self::Cancelled => ("cancelled", "", None),
            Self::Failed => ("failed", "", None),
            Self::Expired => ("expired", "", None),
        };
        let identity = identity
            .unwrap_or("S1 Connect")
            .replace('&', "&amp;")
            .replace('<', "&lt;");
        include_str!("returned.html")
            .replace("{{state}}", state)
            .replace("{{open}}", open)
            .replace("{{identity}}", &identity)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct BrowserReply(tokio::net::TcpStream);

#[cfg(not(target_arch = "wasm32"))]
impl BrowserReply {
    pub async fn complete(self, returned: Returned<'_>) {
        let status = match returned {
            Returned::Expired => "400 Bad Request",
            Returned::App(_) | Returned::Terminal(_) | Returned::Cancelled | Returned::Failed => {
                "200 OK"
            }
        };
        self.send(status, &returned.page()).await;
    }

    async fn send(mut self, status: &str, body: &str) {
        use tokio::io::AsyncWriteExt;
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        if let Err(error) = self.0.write_all(response.as_bytes()).await {
            eprintln!("Connect browser response failed: {error}");
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::net::{remote, with_application_home};
    use s1_protocol::connect::{Endpoint, ListedEnvironment};

    fn config() -> Config {
        Config {
            clerk: "https://clerk.invalid".into(),
            relay: configured_relay().unwrap(),
            client_id: "client".into(),
        }
    }

    fn signed_in(generation: &str) -> Account {
        Account {
            config: config(),
            generation: generation.into(),
            identity: None,
            expires_at: i64::MAX,
            access: "access".into(),
            refresh: "refresh".into(),
        }
    }

    const ROTATED: &str =
        r#"{"access_token":"renewed","refresh_token":"rotated","expires_in":3600}"#;

    async fn expiring(storage: &Storage, endpoint: Url) -> Account {
        let mut old = signed_in("first");
        old.expires_at = 0;
        old.config.clerk = endpoint.origin().ascii_serialization();
        storage.replace(None, Some(&old)).await.unwrap();
        old
    }

    #[tokio::test]
    async fn simultaneous_machine_reconnects_share_the_renewed_account() {
        let home = tempfile::tempdir().unwrap();
        let storage = Storage::at(home.path());
        let (count, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let endpoint = remote::tests::replying_after("200 OK", ROTATED, move || {
            count.send(()).unwrap();
            std::future::ready(())
        })
        .await;
        expiring(&storage, endpoint).await;
        let (listing, laptop, studio) =
            tokio::join!(storage.active(), storage.active(), storage.active());
        for result in [listing, laptop, studio, storage.active().await] {
            let account = result.unwrap();
            assert_eq!(account.generation, "first");
            assert_eq!(account.bearer(), "renewed");
            assert_eq!(account.refresh, "rotated");
        }
        assert_eq!(requests.try_recv(), Ok(()));
        assert!(requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn another_process_waits_for_the_renewal_instead_of_spending_the_same_token() {
        use tokio::sync::oneshot;
        let home = tempfile::tempdir().unwrap();
        let storage = Storage::at(home.path());
        let (count, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let (release, reply) = oneshot::channel::<()>();
        let mut reply = Some(reply);
        let endpoint = remote::tests::replying_after("200 OK", ROTATED, move || {
            count.send(()).unwrap();
            let reply = reply.take().expect("only one token exchange");
            async move { reply.await.unwrap() }
        })
        .await;
        expiring(&storage, endpoint).await;
        let app = tokio::spawn({
            let storage = storage.clone();
            async move { storage.refresh("first").await }
        });
        requests.recv().await.unwrap();
        let command = tokio::spawn({
            let storage = storage.clone();
            async move { storage.refresh("first").await }
        });
        tokio::task::yield_now().await;
        release.send(()).unwrap();
        assert_eq!(app.await.unwrap(), Ok(()));
        assert_eq!(command.await.unwrap(), Ok(()));
        assert!(requests.try_recv().is_err());
        assert_eq!(storage.read().await.unwrap().unwrap().refresh, "rotated");
    }

    #[tokio::test]
    async fn a_lost_renewal_answer_is_asked_for_again_while_the_old_token_still_works() {
        use tokio::io::{AsyncReadExt, copy_bidirectional};
        let home = tempfile::tempdir().unwrap();
        let storage = Storage::at(home.path());
        let service = remote::tests::replying("200 OK", ROTATED).await;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut lost, _) = listener.accept().await.unwrap();
            let _ = lost.read(&mut [0; 1024]).await.unwrap();
            drop(lost);
            let (mut client, _) = listener.accept().await.unwrap();
            let port = service.port().unwrap();
            let mut service = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let _ = copy_bidirectional(&mut client, &mut service).await;
        });
        expiring(&storage, Url::parse(&origin).unwrap()).await;
        assert_eq!(storage.active().await.unwrap().bearer(), "renewed");
    }

    #[tokio::test]
    async fn cancelling_a_connection_keeps_renewal_alive_but_cannot_restore_a_previous_login() {
        use tokio::sync::oneshot;
        for switch_account in [false, true] {
            let home = tempfile::tempdir().unwrap();
            let storage = Storage::at(home.path());
            let (seen, request) = oneshot::channel();
            let (release, reply) = oneshot::channel();
            let mut first = Some((seen, reply));
            let endpoint = remote::tests::replying_after("200 OK", ROTATED, move || {
                let (seen, reply) = first.take().expect("only one token exchange");
                seen.send(()).unwrap();
                async move { reply.await.unwrap() }
            })
            .await;
            let old = expiring(&storage, endpoint).await;
            let source = storage.clone();
            let connecting = tokio::spawn(async move { source.active().await });
            request.await.unwrap();
            connecting.abort();
            assert!(connecting.await.is_err_and(|error| error.is_cancelled()));
            let (waiting, ()) = tokio::join!(biased; storage.active(), async {
                if switch_account {
                    storage.replace(Some(&old), Some(&signed_in("next"))).await.unwrap();
                }
                release.send(()).unwrap();
            });
            let saved = storage.read().await.unwrap().unwrap();
            if switch_account {
                assert!(matches!(waiting, Err(Failure::Authentication)));
                assert_eq!(saved.generation, "next");
                assert_eq!(saved.refresh, "refresh");
            } else {
                assert_eq!(waiting.unwrap().bearer(), "renewed");
                assert_eq!(saved.refresh, "rotated");
            }
        }
    }

    #[tokio::test]
    async fn only_permanent_refresh_rejections_require_signing_in_again() {
        for (status, expected) in [
            ("429 Too Many Requests", Failure::EndpointUnavailable),
            ("408 Request Timeout", Failure::EndpointUnavailable),
            ("503 Service Unavailable", Failure::EndpointUnavailable),
            ("400 Bad Request", Failure::Authentication),
            ("401 Unauthorized", Failure::Authentication),
        ] {
            let home = tempfile::tempdir().unwrap();
            let storage = Storage::at(home.path());
            let endpoint = remote::tests::replying(status, "{}").await;
            expiring(&storage, endpoint).await;
            assert_eq!(storage.active().await.err(), Some(expected), "{status}");
            assert_eq!(storage.read().await.unwrap().unwrap().generation, "first");
        }
    }

    #[tokio::test]
    async fn desktop_callback_waits_for_commit_and_never_forwards_credentials() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let login = BrowserLogin::begin(config(), 0, None).await.unwrap();
        let mut browser = tokio::net::TcpStream::connect(login.listener.local_addr().unwrap())
            .await
            .unwrap();
        let request = format!(
            "GET /callback?state={}&code=private-code HTTP/1.1\r\nHost: localhost\r\n\r\n",
            login.state
        );
        browser.write_all(request.as_bytes()).await.unwrap();
        let (code, reply) = login.receive().await.unwrap();
        assert_eq!(code, "private-code");
        assert_eq!(
            browser.try_read(&mut [0; 1]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        reply
            .complete(Returned::App(Some("<mia>@example.com")))
            .await;
        let mut response = String::new();
        browser.read_to_string(&mut response).await.unwrap();
        assert!(response.contains("s1code://open"));
        assert!(response.contains("data-state=\"app\""));
        assert!(response.contains("&lt;mia>@example.com"));
        assert!(!response.contains("<mia>"));
        assert!(!response.contains("{{"));
        assert!(response.contains("Referrer-Policy: no-referrer"));
        assert!(!response.contains("private-code"));
        assert!(!response.contains(&login.state));
    }

    #[tokio::test]
    async fn denied_sign_in_does_not_launch_the_desktop_app() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let login = BrowserLogin::begin(config(), 0, None).await.unwrap();
        let mut browser = tokio::net::TcpStream::connect(login.listener.local_addr().unwrap())
            .await
            .unwrap();
        let request = format!(
            "GET /callback?state={}&error=access_denied HTTP/1.1\r\n\r\n",
            login.state
        );
        browser.write_all(request.as_bytes()).await.unwrap();
        assert!(matches!(
            login.finish_for_app().await,
            Err(Failure::Permission)
        ));
        let mut response = String::new();
        browser.read_to_string(&mut response).await.unwrap();
        assert!(response.contains("data-state=\"cancelled\""));
        assert!(!response.contains("s1code://"));
    }

    #[tokio::test]
    async fn a_callback_from_an_earlier_attempt_is_told_so_and_the_wait_goes_on() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let login = BrowserLogin::begin(config(), 0, None).await.unwrap();
        let address = login.listener.local_addr().unwrap();
        let current = format!(
            "GET /callback?state={}&code=current HTTP/1.1\r\n\r\n",
            login.state
        );
        let waiting = tokio::spawn(async move { login.receive().await });
        let mut stale = tokio::net::TcpStream::connect(address).await.unwrap();
        stale
            .write_all(b"GET /callback?state=earlier&code=old HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut response = String::new();
        stale.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1 400"));
        assert!(response.contains("data-state=\"expired\""));
        let mut browser = tokio::net::TcpStream::connect(address).await.unwrap();
        browser.write_all(current.as_bytes()).await.unwrap();
        assert_eq!(waiting.await.unwrap().unwrap().0, "current");
    }

    #[tokio::test]
    async fn cancelling_a_browser_attempt_releases_its_loopback_callback() {
        let login = BrowserLogin::begin(config(), 0, None).await.unwrap();
        let address = login.listener.local_addr().unwrap();
        assert!(address.ip().is_loopback());
        let authorize = login
            .authorize
            .query_pairs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(authorize["code_challenge_method"], "S256");
        assert_eq!(
            authorize["code_challenge"],
            s1_protocol::remote::token_digest(&login.verifier)
        );
        assert_eq!(
            login.callback("/callback?state=wrong&code=x"),
            Err(Failure::InvalidLink)
        );
        assert_eq!(
            login.callback(&format!(
                "/callback?state={}&error=access_denied",
                login.state
            )),
            Err(Failure::Permission)
        );
        let waiting = tokio::spawn(login.finish());
        waiting.abort();
        assert!(waiting.await.err().unwrap().is_cancelled());
        assert!(tokio::net::TcpStream::connect(address).await.is_err());
    }

    #[tokio::test]
    async fn replacing_a_relay_signs_out_and_notifies_only_the_detecting_session() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::at(dir.path());
        let old = Account {
            config: Config {
                relay: "https://old.invalid".into(),
                ..config()
            },
            generation: "old".into(),
            identity: None,
            expires_at: i64::MAX,
            access: "access".into(),
            refresh: "refresh".into(),
        };
        storage.replace(None, Some(&old)).await.unwrap();
        assert!(matches!(
            storage.active().await,
            Err(Failure::Authentication)
        ));
        assert!(storage.read().await.unwrap().is_none());
        assert!(!storage.dir.join("connect-account.json").exists());
        assert!(storage.take_relay_change().unwrap());
        assert!(!storage.take_relay_change().unwrap());
        let next = Account {
            config: config(),
            generation: "new".into(),
            ..old
        };
        storage.replace(None, Some(&next)).await.unwrap();
        assert_eq!(storage.active().await.unwrap().generation, "new");
        assert!(!storage.take_relay_change().unwrap());
    }

    #[tokio::test]
    async fn removal_manual_pairing_and_signout_bound_relay_adoption() {
        let home = tempfile::tempdir().unwrap();
        with_application_home(home.path().into(), async {
            let storage = Storage::local().unwrap();
            let account = signed_in("first");
            storage.replace(None, Some(&account)).await.unwrap();
            let id = "00000000-0000-4000-a000-000000000001";
            let origin = "https://tunnel.invalid";
            let env = ListedEnvironment { environment_id: id.into(), label: "Relay".into(), linked_at: String::new(), endpoint: Endpoint { http_base_url: origin.into(), ws_base_url: "wss://tunnel.invalid".into(), provider_kind: "cloudflare_tunnel".into() } };
            account.adopt(&env, origin.into()).await.unwrap();
            let issued = remote::load().await.unwrap().remove(0);
            let pinned = remote::edit(id, remote::CatalogEdit::Pinned(true), true).await.unwrap();
            assert_eq!(pinned.connection_revision(), issued.connection_revision());
            remote::remove(id).await.unwrap();
            account.adopt(&env, origin.into()).await.unwrap();
            assert!(remote::load().await.unwrap().is_empty());
            assert!(remote::load_report().await.unwrap().removed.contains_key(id));
            let restored = remote::save_pairing(&issued).await.unwrap();
            assert!(!restored.preferences.pinned);
            assert!(remote::load_report().await.unwrap().removed.is_empty());
            let direct: remote::Saved = serde_json::from_value(serde_json::json!({
                "id": id, "label":"Direct", "paired_origin":"https://direct.invalid", "token":"direct",
                "preferences":{"alias":"Old local alias"}, "routes":[{"id":"https://direct.invalid","origin":"https://direct.invalid","network":"public"}]
            })).unwrap();
            let mixed = remote::save_pairing(&direct).await.unwrap();
            assert_eq!(mixed.status().label, "Direct");
            assert!(serde_json::to_value(mixed).unwrap()["preferences"].get("alias").is_none());
            let second = ListedEnvironment { environment_id: "00000000-0000-4000-a000-000000000002".into(), ..env.clone() };
            account.adopt(&second, origin.into()).await.unwrap();
            remote::remove(&second.environment_id).await.unwrap();
            remote::pin_local(true).await.unwrap();
            storage.replace(Some(&account), None).await.unwrap();
            let catalog = remote::load_report().await.unwrap();
            assert!(catalog.local_pin.unwrap().0);
            remote::pin_local(false).await.unwrap();
            assert!(!remote::load_report().await.unwrap().local_pin.unwrap().0);
            assert!(catalog.removed.is_empty());
            assert_eq!(catalog.entries.len(), 1);
            assert_eq!(catalog.entries[0].routes.len(), 1);
            assert!(!catalog.entries[0].routes[0].connect);
            assert_eq!(account.adopt(&second, origin.into()).await, Err(Failure::Authentication));
            let next = Account { generation: "second".into(), ..account.clone() };
            storage.replace(None, Some(&next)).await.unwrap();
            assert_eq!(account.adopt(&second, origin.into()).await, Err(Failure::Authentication));
            next.adopt(&second, origin.into()).await.unwrap();
            assert_eq!(remote::load().await.unwrap().len(), 2);
        }).await;
    }

    #[tokio::test]
    async fn approving_a_machine_brings_it_back_after_it_was_removed() {
        const APPROVED: &str = r#"{"requestId":"hr_aaaaaaaaaaaaaaaa","status":"approved",
            "environmentId":"00000000-0000-4000-a000-000000000001","environmentPublicKey":"AQ==",
            "hostKeyThumbprint":"S_WGG4RZLgPxQJUiAu5xwUOvRPpjkUJ5BWGPyw3fjgQ","managedTunnelsEnabled":true,
            "reported":{"hostName":"host","arch":"arm64","platform":"linux","version":"1"},
            "observed":null,"createdAt":"now","expiresAt":"later","lastSeenAt":"now","decidedAt":"now"}"#;
        let home = tempfile::tempdir().unwrap();
        with_application_home(home.path().into(), async {
            let account = signed_in("first");
            Storage::local()
                .unwrap()
                .replace(None, Some(&account))
                .await
                .unwrap();
            let id = "00000000-0000-4000-a000-000000000001";
            let origin = "https://tunnel.invalid";
            let env = ListedEnvironment {
                environment_id: id.into(),
                label: "Server".into(),
                linked_at: String::new(),
                endpoint: Endpoint {
                    http_base_url: origin.into(),
                    ws_base_url: "wss://tunnel.invalid".into(),
                    provider_kind: "cloudflare_tunnel".into(),
                },
            };
            account.adopt(&env, origin.into()).await.unwrap();
            remote::remove(id).await.unwrap();
            account.adopt(&env, origin.into()).await.unwrap();
            assert!(remote::load().await.unwrap().is_empty());

            let key = "AQ==";
            let thumbprint = s1_protocol::connect::host_request::key_thumbprint(key).unwrap();
            let request = "hr_aaaaaaaaaaaaaaaa".to_owned().try_into().ok().unwrap();
            let relay = remote::tests::replying("200 OK", APPROVED).await;
            let deciding = Account {
                config: Config {
                    relay: relay.as_str().trim_end_matches('/').into(),
                    ..config()
                },
                ..account.clone()
            };
            deciding
                .approve_host_request(&request, key, &thumbprint)
                .await
                .unwrap();
            account.adopt(&env, origin.into()).await.unwrap();
            assert_eq!(remote::load().await.unwrap().len(), 1);
        })
        .await;
    }

    #[tokio::test]
    async fn a_pasted_link_never_takes_the_place_of_the_account() {
        let home = tempfile::tempdir().unwrap();
        with_application_home(home.path().into(), async {
            let account = signed_in("first");
            let storage = Storage::local().unwrap();
            let id = "00000000-0000-4000-a000-000000000001";
            let origin = "https://tunnel.invalid";
            let pasted: remote::Saved = serde_json::from_value(serde_json::json!({
                "id": id, "label": "Server", "paired_origin": origin, "token": "pasted",
                "routes": [{ "id": origin, "origin": origin, "network": "public" }]
            }))
            .unwrap();
            let by_account = |saved: &remote::Saved| {
                assert_eq!(saved.routes.len(), 1);
                saved.routes[0].connect
            };
            assert!(!by_account(&remote::save_pairing(&pasted).await.unwrap()));
            storage.replace(None, Some(&account)).await.unwrap();
            assert!(account.join(id, origin).await.unwrap());
            assert!(!account.join(id, origin).await.unwrap());
            assert!(by_account(&remote::load().await.unwrap().remove(0)));
            assert!(by_account(&remote::save_pairing(&pasted).await.unwrap()));
            storage.replace(Some(&account), None).await.unwrap();
            assert!(!by_account(&remote::save_pairing(&pasted).await.unwrap()));
        })
        .await;
    }

    #[tokio::test]
    async fn a_paired_machine_joins_connect_until_that_way_is_removed() {
        let home = tempfile::tempdir().unwrap();
        with_application_home(home.path().into(), async {
            let storage = Storage::local().unwrap();
            let account = signed_in("first");
            storage.replace(None, Some(&account)).await.unwrap();
            let id = "00000000-0000-4000-a000-000000000001";
            let relay = "https://tunnel.invalid";
            let direct: remote::Saved = serde_json::from_value(serde_json::json!({
                "id": id, "label": "Server", "paired_origin": "ssh://dev@server.invalid", "token": "direct",
                "routes": [
                    { "id": "ssh://dev@server.invalid", "origin": "ssh://dev@server.invalid", "network": "ssh" },
                    { "id": "http://100.64.0.9:4100", "origin": "http://100.64.0.9:4100", "network": "tailnet",
                      "learned": true, "credential_origin": "ssh://dev@server.invalid" }
                ]
            }))
            .unwrap();
            let paired = remote::save_pairing(&direct).await.unwrap();
            let origins = |saved: &remote::Saved| {
                saved.routes.iter().map(|r| r.origin.clone()).collect::<Vec<_>>()
            };

            assert!(account.join(id, relay).await.unwrap());
            let joined = remote::load().await.unwrap().remove(0);
            assert_eq!(
                origins(&joined),
                ["http://100.64.0.9:4100", "ssh://dev@server.invalid", relay]
            );
            joined.validate().unwrap();
            assert!(joined.routes[2].connect);
            assert_eq!(joined.connection_revision(), paired.connection_revision());
            assert!(!account.join(id, relay).await.unwrap());

            assert!(account.join(id, "https://moved.invalid").await.unwrap());
            let moved = remote::load().await.unwrap().remove(0);
            assert_eq!(
                origins(&moved),
                ["http://100.64.0.9:4100", "ssh://dev@server.invalid", "https://moved.invalid"]
            );

            let left = remote::edit(id, remote::CatalogEdit::LeaveConnect, true).await.unwrap();
            assert_eq!(origins(&left), ["http://100.64.0.9:4100", "ssh://dev@server.invalid"]);
            assert_eq!(left.connection_revision(), moved.connection_revision());
            assert!(account.join(id, "https://moved.invalid").await.unwrap());

            let edit = remote::CatalogEdit::RemoveRoute("https://moved.invalid".into());
            remote::edit(id, edit, false).await.unwrap();
            assert!(!account.join(id, relay).await.unwrap());

            storage.replace(Some(&account), None).await.unwrap();
            let next = signed_in("second");
            storage.replace(None, Some(&next)).await.unwrap();
            assert!(next.join(id, relay).await.unwrap());

            remote::edit(id, remote::CatalogEdit::Enabled(false), false).await.unwrap();
            let paused = remote::load().await.unwrap().remove(0);
            assert!(next.join(id, "https://moved.invalid").await.unwrap());
            let still_paused = remote::load().await.unwrap().remove(0);
            assert!(!still_paused.preferences.enabled);
            assert_ne!(still_paused.connection_revision(), paused.connection_revision());
        })
        .await;
    }
}
