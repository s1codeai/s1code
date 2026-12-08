use super::{Failure, Url, delay, fetch, http, now};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub relay: String,
    pub clerk: String,
    pub client_id: String,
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

#[derive(Clone)]
pub struct Storage {
    #[cfg(not(target_arch = "wasm32"))]
    dir: std::path::PathBuf,
}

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

    pub async fn read(&self) -> Result<Option<Account>, Failure> {
        #[cfg(not(target_arch = "wasm32"))]
        let raw = self.raw()?;
        #[cfg(target_arch = "wasm32")]
        let raw = super::web::host()?.account().await?;
        raw.map(|s| serde_json::from_str(&s).map_err(|_| Failure::Storage))
            .transpose()
    }

    pub async fn replace(
        &self,
        old: Option<&Account>,
        new: Option<&Account>,
    ) -> Result<(), Failure> {
        let leaving = old
            .filter(|account| new.is_none_or(|next| next.generation != account.generation))
            .map(|account| account.generation.clone());
        let encode = |v: Option<&Account>| {
            v.map(serde_json::to_string)
                .transpose()
                .map_err(|_| Failure::Storage)
        };
        let old = encode(old)?;
        let new = encode(new)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::{
                io::Write,
                os::unix::fs::{DirBuilderExt, OpenOptionsExt},
            };
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&self.dir)
                .map_err(|_| Failure::Storage)?;
            let lock = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(self.dir.join("connect-account.lock"))
                .map_err(|_| Failure::Storage)?;
            lock.lock().map_err(|_| Failure::Storage)?;
            if self.raw()? != old {
                return Err(Failure::Authentication);
            }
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
        if !super::web::host()?.replace_account(old, new).await? {
            return Err(Failure::Authentication);
        }
        if let Some(generation) = leaving {
            let cleanup = super::connect::clear_session_tokens(&generation);
            #[cfg(not(target_arch = "wasm32"))]
            super::super::with_application_home(
                self.dir.parent().ok_or(Failure::Storage)?.to_owned(),
                cleanup,
            )
            .await?;
            #[cfg(target_arch = "wasm32")]
            cleanup.await?;
        }
        Ok(())
    }

    pub async fn active(&self) -> Result<Account, Failure> {
        let old = self.read().await?.ok_or(Failure::Authentication)?;
        if old.expires_at > now() + 60_000 {
            return Ok(old);
        }
        let (status, body) = form(
            format!("{}/oauth/token", old.config.clerk),
            &[
                ("client_id", &old.config.client_id),
                ("grant_type", "refresh_token"),
                ("refresh_token", &old.refresh),
            ],
        )
        .await?;
        if status != 200 {
            return Err(if status >= 500 {
                Failure::EndpointUnavailable
            } else {
                Failure::Authentication
            });
        }
        let t: Tokens = serde_json::from_slice(&body).map_err(|_| Failure::InvalidResponse)?;
        let mut account = old.clone();
        account.identity = identity(t.id_token.as_deref()).or(account.identity);
        account.access = t.access_token;
        if let Some(refresh) = t.refresh_token {
            account.refresh = refresh;
        }
        account.expires_at = now() + i64::from(t.expires_in) * 1000;
        self.replace(Some(&old), Some(&account)).await?;
        Ok(account)
    }
}

impl Account {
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
    config: Config,
    redirect: Url,
    state: String,
    verifier: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl BrowserLogin {
    pub async fn begin(config: Config, port: u16, hosted: Option<&str>) -> Result<Self, Failure> {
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
    pub async fn finish(self, code: &str) -> Result<Account, Failure> {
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
