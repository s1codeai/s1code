use super::{Failure, Url, delay, fetch, http, now};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub relay: String,
    pub clerk: String,
    pub client_id: String,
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

async fn form(url: String, fields: &[(&str, &str)]) -> Result<(u16, Vec<u8>), Failure> {
    let body = serde_urlencoded::to_string(fields).map_err(|_| Failure::InvalidResponse)?;
    fetch(
        &http()?,
        "POST",
        url,
        vec![(
            "content-type".into(),
            "application/x-www-form-urlencoded".into(),
        )],
        body.into_bytes(),
    )
    .await
}

pub async fn begin(mut config: Config) -> Result<Login, Failure> {
    config.relay = secure_origin(&config.relay)?;
    config.clerk = secure_origin(&config.clerk)?;
    if config.client_id.trim().is_empty() {
        return Err(Failure::InvalidLink);
    }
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
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u32,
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
                let refresh = t.refresh_token.ok_or(Failure::InvalidResponse)?;
                return Ok(Account {
                    config: self.config,
                    generation: super::proof::nonce().await?,
                    access: t.access_token,
                    refresh,
                    expires_at: now() + i64::from(t.expires_in) * 1000,
                });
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
