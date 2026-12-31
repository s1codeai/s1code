use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use s1_protocol::model::{Timestamp, now_ms};
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::install::{Installation, Packager, Source};
use super::process::probe;
use super::version;
use crate::agent::path::find_executable_in_env;
use crate::sync::LockExt;

const HTTP_TIMEOUT: Duration = Duration::from_secs(4);
const FOUND_TTL: Duration = Duration::from_secs(3600);
const MISSING_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub(super) struct Found {
    pub version: Option<Version>,
    pub checked_at: Timestamp,
}

struct Entry {
    value: Found,
    expires: Instant,
    generation: u64,
}

#[derive(Default)]
struct Slot {
    fresh: Option<Entry>,
    last: Option<Found>,
}

#[derive(Default)]
pub(super) struct Cache {
    entries: std::sync::Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
    generation: AtomicU64,
}

impl Cache {
    pub fn clear(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn get(
        &self,
        key: String,
        fresh: bool,
        lookup: impl Future<Output = Option<Version>>,
    ) -> Found {
        let slot = self.entries.locked().entry(key).or_default().clone();
        let mut slot = slot.lock().await;
        let generation = self.generation.load(Ordering::Relaxed);
        if !fresh
            && let Some(entry) = &slot.fresh
            && entry.generation == generation
            && entry.expires > Instant::now()
        {
            return entry.value.clone();
        }
        let version = lookup.await;
        let ttl = if version.is_some() {
            FOUND_TTL
        } else {
            MISSING_TTL
        };
        let value = Found {
            version,
            checked_at: now_ms(),
        };
        if value.version.is_some() {
            slot.last = Some(value.clone());
        }
        let retained = slot.last.clone().unwrap_or_else(|| value.clone());
        slot.fresh = Some(Entry {
            value: retained.clone(),
            expires: Instant::now() + ttl,
            generation,
        });
        if fresh { value } else { retained }
    }
}

pub(super) struct Endpoints {
    client: Option<reqwest::Client>,
    pub registry: String,
    pub claude: String,
    pub codex: String,
    pub agy: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            client: crate::http::https().timeout(HTTP_TIMEOUT).build().ok(),
            registry: "https://registry.npmjs.org".into(),
            claude: "https://downloads.claude.ai/claude-code-releases".into(),
            codex: "https://releases.openai.com/codex/channels/latest".into(),
            agy: "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests"
                .into(),
        }
    }
}

impl Endpoints {
    #[cfg(all(test, unix))]
    pub fn fixture(client: Option<reqwest::Client>, root: &str) -> Self {
        Self {
            client,
            registry: format!("{root}/npm"),
            claude: format!("{root}/claude"),
            codex: format!("{root}/codex"),
            agy: format!("{root}/agy"),
        }
    }

    async fn body(&self, url: &str) -> Option<String> {
        let request = self.client.as_ref()?.get(url);
        let mut response = crate::http::send(request)
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if data.len() + chunk.len() > 256 * 1024 {
                return None;
            }
            data.extend_from_slice(&chunk);
        }
        String::from_utf8(data).ok()
    }

    async fn package(&self, install: &Installation, package: &str) -> Option<Version> {
        let env = &install.env;
        if let Some(npm) = find_executable_in_env("npm", env) {
            let spec = format!("{package}@latest");
            let output = probe(
                &npm,
                &[
                    "view",
                    "--global",
                    "--fetch-retries=0",
                    "--fetch-timeout=4000",
                    "--json",
                    &spec,
                    "version",
                ],
                env,
                &[0],
            )
            .await;
            if let Some(value) = output.and_then(|out| serde_json::from_str::<Value>(&out).ok())
                && let Some(version) = value
                    .as_str()
                    .or_else(|| value.get(0)?.as_str())
                    .and_then(version)
            {
                return Some(version);
            }
        }
        let package = package.replace('/', "%2f");
        let body = self
            .body(&format!("{}/{package}/latest", self.registry))
            .await?;
        let json: Value = serde_json::from_str(&body).ok()?;
        parse_field(&json, &["version"])
    }

    pub async fn latest(&self, install: &Installation) -> Option<Version> {
        let executable = install
            .action
            .as_ref()
            .map(|action| action.executable.as_path());
        let env = &install.env;
        match &install.source {
            Source::Claude(channel) => {
                let text = self.body(&format!("{}/{channel}", self.claude)).await?;
                stable(text.trim())
            }
            Source::Codex => {
                let body = self.body(&self.codex).await?;
                let release: Value = serde_json::from_str(&body).ok()?;
                stable(release.get("tag_name")?.as_str()?.strip_prefix("rust-v")?)
            }
            Source::Agy => {
                let target = agy_target()?;
                let body = self.body(&format!("{}/{target}.json", self.agy)).await?;
                let manifest: Value = serde_json::from_str(&body).ok()?;
                agy_version(&manifest)
            }
            Source::Grok => {
                let args = ["update", "--check", "--json"];
                let report = probe(executable?, &args, env, &[0]).await?;
                let report: Value = serde_json::from_str(&report).ok()?;
                parse_field(&report, &["latestVersion"])
            }
            Source::Mise(tool) => {
                let value = probe(executable?, &["latest", tool], env, &[0]).await?;
                version(&value)
            }
            Source::Brew { name, cask } => {
                let text = probe(executable?, &["info", "--json=v2", name], env, &[0]).await?;
                let json: Value = serde_json::from_str(&text).ok()?;
                if *cask {
                    version(json["casks"][0]["version"].as_str()?.split(',').next()?)
                } else {
                    version(json["formulae"][0]["versions"]["stable"].as_str()?)
                }
            }
            Source::Npm(prefix) => {
                let package = install.package?;
                if let Some(npm) = executable
                    && let Some(available) = npm_global(npm, prefix, package, env).await
                {
                    return Some(available);
                }
                self.package(install, package).await
            }
            Source::Packager(manager) => {
                let package = install.package?;
                let available = if let Some(executable) = executable {
                    packager(executable, *manager, package, env).await
                } else {
                    None
                };
                match available {
                    Some(version) => Some(version),
                    None => self.package(install, package).await,
                }
            }
            Source::Registry => self.package(install, install.package?).await,
            Source::None => None,
        }
    }
}

pub(super) fn key(install: &Installation) -> String {
    let mut hash = Sha256::new();
    for (key, value) in &install.env {
        hash.update(key.as_bytes());
        hash.update([0]);
        hash.update(value.as_bytes());
        hash.update([0]);
    }
    let executable = install.action.as_ref().map(|action| &action.executable);
    let digest = hash.finalize();
    format!(
        "{:?}:{:?}:{executable:?}:{digest:x}",
        install.source, install.package
    )
}

async fn npm_global(
    npm: &std::path::Path,
    prefix: &std::path::Path,
    package: &str,
    env: &s1_provider::Env,
) -> Option<Version> {
    let prefix = prefix.to_str()?;
    let flags = [
        "-g",
        "--prefix",
        prefix,
        "--json",
        "--fetch-retries=0",
        "--fetch-timeout=4000",
    ];
    let args: Vec<_> = ["outdated"]
        .into_iter()
        .chain(flags)
        .chain([package])
        .collect();
    let output = probe(npm, &args, env, &[0, 1]).await?;
    let json: Value = serde_json::from_str(&output).ok()?;
    if json.get("error").is_some() {
        return None;
    }
    if let Some(latest) = parse_field(&json, &[package, "latest"]) {
        return Some(latest);
    }
    let args: Vec<_> = ["ls"]
        .into_iter()
        .chain(flags)
        .chain(["--depth=0", package])
        .collect();
    let output = probe(npm, &args, env, &[0, 1]).await?;
    let json: Value = serde_json::from_str(&output).ok()?;
    parse_field(&json, &["dependencies", package, "version"])
}

async fn packager(
    executable: &std::path::Path,
    manager: Packager,
    package: &str,
    env: &s1_provider::Env,
) -> Option<Version> {
    match manager {
        Packager::Pnpm => {
            let output = probe(
                executable,
                &[
                    "outdated",
                    "-g",
                    "--reporter=silent",
                    "--format",
                    "json",
                    package,
                ],
                env,
                &[0, 1],
            )
            .await?;
            let json: Value = serde_json::from_str(&output).ok()?;
            if let Some(latest) = parse_field(&json, &[package, "latest"]) {
                return Some(latest);
            }
            let output = probe(
                executable,
                &["list", "-g", "--json", "--depth", "0", package],
                env,
                &[0],
            )
            .await?;
            let json: Value = serde_json::from_str(&output).ok()?;
            parse_field(json.get(0)?, &["dependencies", package, "version"])
        }
        Packager::Bun => {
            let mut env = env.clone();
            env.insert("FORCE_COLOR".into(), "0".into());
            let output = probe(executable, &["outdated", "-g", package], &env, &[0]).await?;
            output.lines().find_map(|line| {
                let cells: Vec<_> = line.split('|').map(str::trim).collect();
                (cells.len() == 6 && cells[1] == package)
                    .then(|| version(cells[4]))
                    .flatten()
            })
        }
        Packager::VitePlus => {
            let output = probe(executable, &["env", "current", "--json"], env, &[0]).await?;
            let json: Value = serde_json::from_str(&output).ok()?;
            let node = json.get("node")?;
            if !node.get("installed")?.as_bool()? || node.get("source")?.as_str()? == "system PATH"
            {
                return None;
            }
            let node = std::path::Path::new(node.get("bin_path")?.as_str()?);
            if !node.is_absolute() {
                return None;
            }
            let npm = node.with_file_name("npm");
            let spec = format!("{package}@latest");
            let output = probe(
                &npm,
                &["pack", "--dry-run", "--json=false", "--global", &spec],
                env,
                &[0],
            )
            .await?;
            let prefix = format!("{}-", package.trim_start_matches('@').replace('/', "-"));
            output
                .lines()
                .find_map(|line| version(line.trim().strip_prefix(&prefix)?.strip_suffix(".tgz")?))
        }
    }
}

fn parse_field(value: &Value, keys: &[&str]) -> Option<Version> {
    let field = keys.iter().try_fold(value, |value, key| value.get(key))?;
    version(field.as_str()?)
}

fn stable(text: &str) -> Option<Version> {
    let version = Version::parse(text).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

fn agy_target() -> Option<String> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        unsupported => {
            tracing::debug!(unsupported, "no Antigravity release target");
            return None;
        }
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        unsupported => {
            tracing::debug!(unsupported, "no Antigravity release architecture");
            return None;
        }
    };
    let suffix = if cfg!(target_env = "musl") {
        "_musl"
    } else {
        ""
    };
    Some(format!("{os}_{arch}{suffix}"))
}

fn agy_version(manifest: &Value) -> Option<Version> {
    let release = manifest.get("version")?.as_str()?;
    let digest = manifest.get("sha512")?.as_str()?;
    let url = manifest.get("url")?.as_str()?;
    let prefix =
        format!("https://storage.googleapis.com/antigravity-public/antigravity-cli/{release}-");
    let (build, file) = url.strip_prefix(&prefix)?.split_once('/')?;
    let (os, file_os) = if cfg!(target_os = "macos") {
        ("darwin", "mac")
    } else {
        ("linux", "linux")
    };
    let (folder, cpu) = if cfg!(target_arch = "aarch64") {
        ("arm", "arm64")
    } else {
        ("x64", "x64")
    };
    let suffix = if cfg!(target_env = "musl") {
        "_musl"
    } else {
        ""
    };
    let expected = format!(
        "{os}-{folder}{}/cli_{file_os}_{cpu}{suffix}.tar.gz",
        suffix.replace('_', "-")
    );
    if digest.len() != 128
        || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        || build.is_empty()
        || !build.bytes().all(|byte| byte.is_ascii_digit())
        || file != expected
    {
        return None;
    }
    stable(release)
}
