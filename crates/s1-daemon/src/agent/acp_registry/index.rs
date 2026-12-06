use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};
use std::sync::LazyLock;

use regex::Regex;
use reqwest::Url;
use s1_protocol::acp_registry::AcpRegistryDistribution;
use serde::Deserialize;

use super::RegistryError;

pub(super) const MAX_INDEX_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct Envelope {
    version: String,
    agents: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Agent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    pub website: Option<String>,
    pub repository: Option<String>,
    distribution: Distributions,
}

#[derive(Debug, Deserialize)]
struct Distributions {
    #[serde(default)]
    binary: BTreeMap<String, Binary>,
    npx: Option<Package>,
    uvx: Option<Package>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Options {
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Binary {
    pub archive: String,
    pub cmd: String,
    pub sha256: Option<String>,
    #[serde(flatten)]
    pub options: Options,
}

#[derive(Debug, Deserialize)]
pub(super) struct Package {
    pub package: String,
    #[serde(flatten)]
    pub options: Options,
}

#[derive(Clone, Copy)]
pub(super) enum Distribution<'a> {
    Binary(&'a Binary),
    Npx(&'a Package),
    Uvx(&'a Package),
}

impl Distribution<'_> {
    pub fn kind(self) -> AcpRegistryDistribution {
        match self {
            Self::Binary(_) => AcpRegistryDistribution::Binary,
            Self::Npx(_) => AcpRegistryDistribution::Npx,
            Self::Uvx(_) => AcpRegistryDistribution::Uvx,
        }
    }

    pub fn runner(self) -> Option<&'static str> {
        match self {
            Self::Binary(_) => None,
            Self::Npx(_) => Some("npm"),
            Self::Uvx(_) => Some("uv"),
        }
    }

    pub fn options(&self) -> &Options {
        match self {
            Self::Binary(entry) => &entry.options,
            Self::Npx(entry) | Self::Uvx(entry) => &entry.options,
        }
    }
}

impl Agent {
    pub fn distributions(&self, platform: &str) -> impl Iterator<Item = Distribution<'_>> {
        let binary = self.distribution.binary.get(platform).or_else(|| {
            (platform == "windows-aarch64")
                .then(|| self.distribution.binary.get("windows-x86_64"))
                .flatten()
        });
        [
            binary.map(Distribution::Binary),
            self.distribution.npx.as_ref().map(Distribution::Npx),
            self.distribution.uvx.as_ref().map(Distribution::Uvx),
        ]
        .into_iter()
        .flatten()
    }
}

pub(super) fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let libc = if cfg!(all(target_os = "linux", target_env = "musl")) {
        "-musl"
    } else {
        ""
    };
    format!("{os}-{}{libc}", std::env::consts::ARCH)
}

pub(super) fn https(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (value.len() <= 2048
        && url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

pub(super) fn identifier(value: &str) -> bool {
    component(value, b"._-")
}

pub(super) fn version(value: &str) -> bool {
    component(value, b"._-+")
}

fn component(value: &str, punctuation: &[u8]) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || punctuation.contains(&byte))
}

pub(super) fn relative_path(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['\\', ':', '\0'])
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        && Path::new(value).file_name().is_some()
}

fn validate_options(options: &Options) -> bool {
    options.args.len() <= 64
        && options
            .args
            .iter()
            .all(|value| value.len() <= 1024 && !value.contains('\0'))
        && options.env.len() <= 128
        && options.env.iter().all(|(key, value)| {
            !key.is_empty()
                && key.len() <= 256
                && !key.contains(['=', '\0'])
                && value.len() <= 1024
                && !value.contains('\0')
        })
}

const VERSION: &str = r"v?[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?";
const PACKAGE_NAME: &str = r"[A-Za-z0-9][A-Za-z0-9._-]*";
#[expect(clippy::expect_used, reason = "the pattern is built from literals")]
static NPX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^(?:@{PACKAGE_NAME}/)?{PACKAGE_NAME}@{VERSION}$"))
        .expect("valid package pattern")
});
#[expect(clippy::expect_used, reason = "the pattern is built from literals")]
static UVX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^{PACKAGE_NAME}(?:@|==){VERSION}$")).expect("valid package pattern")
});

fn validate_agent(mut agent: Agent) -> Option<Agent> {
    if !identifier(&agent.id)
        || !version(&agent.version)
        || agent.name.trim().is_empty()
        || agent.name.len() > 160
        || agent.description.len() > 1024
    {
        return None;
    }
    agent.website = agent.website.filter(|link| https(link).is_some());
    agent.repository = agent.repository.filter(|link| https(link).is_some());
    agent.authors.truncate(16);
    agent.authors.retain(|value| value.len() <= 256);
    agent.distribution.binary.retain(|_, target| {
        https(&target.archive).is_some()
            && relative_path(&target.cmd)
            && target.sha256.as_ref().is_none_or(|hash| {
                hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            && validate_options(&target.options)
    });
    let valid_package = |entry: &Package, regex: &Regex| {
        entry.package.len() <= 256
            && regex.is_match(&entry.package)
            && validate_options(&entry.options)
    };
    agent.distribution.npx = agent
        .distribution
        .npx
        .filter(|entry| valid_package(entry, &NPX));
    agent.distribution.uvx = agent
        .distribution
        .uvx
        .filter(|entry| valid_package(entry, &UVX));
    Some(agent)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Vec<Agent>, RegistryError> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    if envelope.version != "1.0.0" || envelope.agents.len() > 1024 {
        return Err(RegistryError::Catalog);
    }
    let mut seen = HashSet::new();
    let mut agents: Vec<_> = envelope
        .agents
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .filter_map(validate_agent)
        .filter(|agent| seen.insert(agent.id.clone()))
        .collect();
    agents.sort_by_cached_key(|agent| (agent.name.to_lowercase(), agent.id.clone()));
    Ok(agents)
}
