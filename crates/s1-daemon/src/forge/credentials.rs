use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::HeaderValue;
use s1_provider::{Env, shell_env};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::Instant;

use super::{Error, GitHubHost};
use crate::agent::path::find_executable;
use crate::git::process::{GitCommand, GitProcessError};
use crate::sync::LockExt;

const TOKEN_TTL: Duration = Duration::from_secs(300);
const MISSING_TTL: Duration = Duration::from_secs(10);
const PATH_TTL: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub(super) struct Held {
    header: HeaderValue,
    fingerprint: [u8; 32],
}

impl Held {
    pub(super) fn parse(token: &str) -> Result<Self, Error> {
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::CliUnauthenticated);
        }
        let mut header =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Invalid)?;
        header.set_sensitive(true);
        Ok(Self {
            header,
            fingerprint: Sha256::digest(token.as_bytes()).into(),
        })
    }

    pub(super) fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    pub(super) fn authorization(&self) -> HeaderValue {
        self.header.clone()
    }

    pub(super) fn appears_in(&self, bytes: &[u8]) -> bool {
        let token = &self.header.as_bytes()[b"Bearer ".len()..];
        bytes.windows(token.len()).any(|window| window == token)
    }
}

struct Entry {
    result: Result<Held, Error>,
    expires: Instant,
}

struct SearchPath {
    value: Option<String>,
    refresh_at: Instant,
}

type CacheSlot = Arc<AsyncMutex<Option<Entry>>>;

pub(super) struct Credentials {
    cache: Mutex<HashMap<GitHubHost, CacheSlot>>,
    path: Mutex<SearchPath>,
    refresh: AsyncMutex<()>,
}

impl Credentials {
    pub(super) fn new(path: Option<String>) -> Self {
        Self {
            cache: Mutex::default(),
            path: Mutex::new(SearchPath {
                value: path,
                refresh_at: Instant::now() + PATH_TTL,
            }),
            refresh: AsyncMutex::default(),
        }
    }

    pub(super) fn path(&self) -> Option<String> {
        self.path.locked().value.clone()
    }

    pub(super) async fn refresh_path(&self, env: &Env) {
        let _guard = self.refresh.lock().await;
        if self.path.locked().refresh_at > Instant::now() {
            return;
        }
        let mut env = env.clone();
        for key in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            env.remove(key);
        }
        let latest = tokio::task::spawn_blocking(move || shell_env::fix_path(env)).await;
        let mut path = self.path.locked();
        if let Ok(mut latest) = latest {
            path.value = latest.remove("PATH");
        }
        path.refresh_at = Instant::now() + PATH_TTL;
    }

    pub(super) async fn get(&self, host: &GitHubHost, env: &Env) -> Result<Held, Error> {
        if let Some((_, token)) = environment_token(host, env) {
            return Held::parse(token);
        }
        let slot = self.cache.locked().entry(host.clone()).or_default().clone();
        let mut entry = slot.lock().await;
        if let Some(cached) = entry
            .as_ref()
            .filter(|entry| entry.expires > Instant::now())
        {
            return cached.result.clone();
        }
        *entry = None;
        let result = self.fetch(host, env).await;
        let ttl = if result.is_ok() {
            TOKEN_TTL
        } else {
            MISSING_TTL
        };
        *entry = Some(Entry {
            result: result.clone(),
            expires: Instant::now() + ttl,
        });
        result
    }

    pub(super) async fn invalidate(&self, host: &GitHubHost, held: &Held) {
        let slot = self.cache.locked().get(host).cloned();
        if let Some(slot) = slot {
            let mut entry = slot.lock().await;
            if entry
                .as_ref()
                .and_then(|entry| entry.result.as_ref().ok())
                .is_some_and(|ready| ready.fingerprint() == held.fingerprint())
            {
                *entry = None;
            }
        }
    }

    pub(super) fn gh(&self, env: &Env) -> GitCommand {
        let cwd = s1_provider::shell_env::home_from_env(env)
            .map(Path::new)
            .filter(|p| p.is_dir())
            .unwrap_or(Path::new(if cfg!(windows) { "." } else { "/" }));
        let mut command = GitCommand::gh(cwd);
        command = command.env("PATH", self.path().unwrap_or_default());
        for key in ["HOME", "USERPROFILE", "APPDATA", "GH_CONFIG_DIR"] {
            if let Some(value) = env.get(key) {
                command = command.env(key, value);
            }
        }
        command
    }

    async fn fetch(&self, host: &GitHubHost, env: &Env) -> Result<Held, Error> {
        if find_executable("gh", self.path().as_deref()).is_none() {
            return Err(Error::CliMissing);
        }
        let output = self
            .gh(env)
            .args(["auth", "token", "--hostname", host.as_str()])
            .env("GH_TOKEN", "")
            .env("GITHUB_TOKEN", "")
            .env("GH_ENTERPRISE_TOKEN", "")
            .env("GITHUB_ENTERPRISE_TOKEN", "")
            .timeout(Duration::from_secs(10))
            .max_output_bytes(8192)
            .run()
            .await
            .map_err(|error| match error {
                GitProcessError::NotInstalled => Error::CliMissing,
                GitProcessError::Cancelled
                | GitProcessError::MissingCwd
                | GitProcessError::Spawn(_)
                | GitProcessError::Stdin(_)
                | GitProcessError::Read(_)
                | GitProcessError::Timeout(_)
                | GitProcessError::MissingExitCode
                | GitProcessError::HooksUnreadable
                | GitProcessError::Exit { .. } => Error::Unreachable,
            })?;
        if !output.success() || output.stdout_truncated {
            return Err(Error::CliUnauthenticated);
        }
        let token = std::str::from_utf8(&output.stdout).map_err(|_| Error::CliUnauthenticated)?;
        Held::parse(token)
    }
}

pub(super) fn environment_token<'a>(
    host: &GitHubHost,
    env: &'a Env,
) -> Option<(&'static str, &'a str)> {
    if !host.cloud() {
        return None;
    }
    ["GH_TOKEN", "GITHUB_TOKEN"].into_iter().find_map(|name| {
        env.get(name)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(|value| (name, value))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn expired_credentials_are_replaced_and_old_failures_leave_new_tokens_alone() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_str().unwrap().to_owned();
        let credentials = Credentials::new(Some(path));
        let host = GitHubHost::parse("github.com").unwrap();
        let old = Held::parse("fixture-old-token").unwrap();
        let new = Held::parse("fixture-new-token").unwrap();
        let slot = credentials
            .cache
            .locked()
            .entry(host.clone())
            .or_default()
            .clone();
        *slot.lock().await = Some(Entry {
            result: Ok(new.clone()),
            expires: Instant::now() + TOKEN_TTL,
        });
        credentials.invalidate(&host, &old).await;
        tokio::time::advance(Duration::from_secs(299)).await;
        let active = credentials.get(&host, &Env::new()).await.unwrap();
        assert_eq!(active.fingerprint(), new.fingerprint());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(matches!(
            credentials.get(&host, &Env::new()).await,
            Err(Error::CliMissing)
        ));
    }
}
