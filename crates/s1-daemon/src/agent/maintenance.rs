mod install;
mod latest;
mod process;
mod runner;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::model::AgentKind;
use s1_protocol::update::{AgentUpdateFailure, AgentUpdateState, VersionAdvisory, VersionStatus};
use s1_provider::LaunchCommand;
use semver::Version;
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use tokio::time::Instant;

use self::install::{Binary, Installation, Source};
use self::latest::{Cache, Endpoints, Found};
use crate::sync::LockExt;

pub(crate) use install::resolve_provider;
pub(crate) use runner::{Request, Target};

const CAPABILITY_TTL: Duration = Duration::from_secs(3600);
const UPDATE_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

type Gate = Arc<RwLock<u64>>;
pub(crate) struct Work(Vec<OwnedRwLockReadGuard<u64>>);

impl Work {
    pub(crate) fn revision(&self) -> u64 {
        self.0.iter().map(|guard| **guard).max().unwrap_or_default()
    }
}

#[derive(Default)]
pub(crate) struct Maintenance {
    capabilities: Mutex<HashMap<String, Capability>>,
    latest: Cache,
    endpoints: Endpoints,
    gates: Mutex<HashMap<WorkKey, Gate>>,
    revision: std::sync::atomic::AtomicU64,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    states: Mutex<HashMap<String, AgentUpdateState>>,
    #[cfg(any(test, feature = "fake-agent"))]
    fake_updated: Mutex<BTreeSet<String>>,
}

#[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
enum WorkKey {
    Agent(String),
    Binary(std::path::PathBuf),
}

struct Capability {
    kind: AgentKind,
    version: Option<Version>,
    custom: bool,
    expires: Instant,
    installation: Installation,
}

#[derive(Clone)]
pub(crate) struct Inspection {
    installation: Installation,
    pub(crate) advisory: VersionAdvisory,
}

fn version(text: &str) -> Option<Version> {
    text.split_ascii_whitespace()
        .map(|word| word.trim_matches(|c: char| matches!(c, '(' | ')' | ',')))
        .find_map(|word| Version::parse(word.strip_prefix('v').unwrap_or(word)).ok())
}

fn status(current: Option<&Version>, latest: Option<&Version>) -> VersionStatus {
    if let Some((current, latest)) = current.zip(latest) {
        if current.cmp_precedence(latest).is_lt() {
            VersionStatus::BehindLatest
        } else {
            VersionStatus::Current
        }
    } else {
        VersionStatus::Unknown
    }
}

impl Maintenance {
    pub fn reset_checks(&self) {
        self.capabilities.locked().clear();
        self.latest.clear();
    }

    pub fn forget(&self, agent_id: &str) {
        self.capabilities.locked().remove(agent_id);
    }

    pub fn state(&self, agent_id: &str) -> Option<AgentUpdateState> {
        self.states.locked().get(agent_id).cloned()
    }

    fn keys(agent_id: &str, binary: Option<&Binary>) -> BTreeSet<WorkKey> {
        let mut keys = BTreeSet::from([WorkKey::Agent(agent_id.into())]);
        if let Some(binary) = binary {
            keys.insert(WorkKey::Binary(binary.resolved.clone()));
            keys.insert(WorkKey::Binary(binary.real.clone()));
        }
        keys
    }

    fn gates(&self, agent_id: &str, binary: Option<&Binary>) -> Vec<Gate> {
        let mut gates = self.gates.locked();
        Self::keys(agent_id, binary)
            .into_iter()
            .map(|key| gates.entry(key).or_default().clone())
            .collect()
    }

    pub async fn work(&self, agent_id: &str, command: Option<&LaunchCommand>) -> Work {
        let binary = command.and_then(Binary::find);
        let mut permits = Vec::new();
        for gate in self.gates(agent_id, binary.as_ref()) {
            permits.push(gate.read_owned().await);
        }
        Work(permits)
    }

    async fn exclusive(
        &self,
        agent_id: &str,
        binary: Option<&Binary>,
        siblings: impl Iterator<Item = String>,
    ) -> Result<Vec<OwnedRwLockWriteGuard<u64>>, AgentUpdateFailure> {
        let gates = {
            let mut gates = self.gates.locked();
            let mut keys = Self::keys(agent_id, binary);
            keys.extend(siblings.map(WorkKey::Agent));
            keys.into_iter()
                .map(|key| gates.entry(key).or_default().clone())
                .collect::<Vec<_>>()
        };
        tokio::time::timeout(UPDATE_DRAIN_TIMEOUT, async {
            let mut permits = Vec::new();
            for gate in gates {
                permits.push(gate.write_owned().await);
            }
            permits
        })
        .await
        .map_err(|_| AgentUpdateFailure::Busy)
    }

    fn fake_version(&self, agent_id: &str, kind: AgentKind) -> Option<Version> {
        #[cfg(any(test, feature = "fake-agent"))]
        if kind == AgentKind::Fake {
            use s1_provider::fake::maintenance::{CURRENT, LATEST};
            let value = if self.fake_updated.locked().contains(agent_id) {
                LATEST
            } else {
                CURRENT
            };
            return version(value);
        }
        let _ = (agent_id, kind);
        None
    }

    async fn detect(
        &self,
        id: &str,
        kind: AgentKind,
        command: &LaunchCommand,
        current: Option<&Version>,
        custom: bool,
    ) -> Installation {
        let installation = Installation::resolve(kind, command, current, custom).await;
        #[cfg(any(test, feature = "fake-agent"))]
        if kind == AgentKind::Fake && !custom {
            return installation.with_fake(id);
        }
        #[cfg(not(any(test, feature = "fake-agent")))]
        let _ = id;
        installation
    }

    async fn latest(&self, kind: AgentKind, installation: &Installation, fresh: bool) -> Found {
        #[cfg(any(test, feature = "fake-agent"))]
        if kind == AgentKind::Fake && installation.action.is_some() {
            return Found {
                version: version(s1_provider::fake::maintenance::LATEST),
                checked_at: s1_protocol::model::now_ms(),
            };
        }
        let _ = kind;
        self.latest
            .get(
                latest::key(installation),
                fresh,
                self.endpoints.latest(installation),
            )
            .await
    }

    pub async fn inspect(
        &self,
        id: &str,
        kind: AgentKind,
        command: &LaunchCommand,
        reported_version: Option<&str>,
        custom: bool,
        checks: bool,
    ) -> Inspection {
        let parsed = reported_version.and_then(version);
        let current = self.fake_version(id, kind).or(parsed);
        let binary = Binary::find(command);
        let cached = self
            .capabilities
            .locked()
            .get(id)
            .filter(|entry| {
                entry.kind == kind
                    && entry.installation.env == command.env
                    && entry.installation.binary == binary
                    && entry.custom == custom
                    && entry.version == current
                    && entry.expires > Instant::now()
            })
            .map(|entry| entry.installation.clone());
        let installation = if let Some(cached) = cached {
            cached
        } else {
            let installation = self
                .detect(id, kind, command, current.as_ref(), custom)
                .await;
            self.capabilities.locked().insert(
                id.into(),
                Capability {
                    kind,
                    version: current.clone(),
                    custom,
                    expires: Instant::now() + CAPABILITY_TTL,
                    installation: installation.clone(),
                },
            );
            installation
        };
        self.advisory(kind, installation, current, checks, false)
            .await
    }

    async fn advisory(
        &self,
        kind: AgentKind,
        installation: Installation,
        current: Option<Version>,
        checks: bool,
        fresh: bool,
    ) -> Inspection {
        let found = if checks
            && current.is_some()
            && (installation.binary.is_some() && installation.source != Source::None
                || kind == AgentKind::Fake && installation.action.is_some())
        {
            Some(self.latest(kind, &installation, fresh).await)
        } else {
            None
        };
        let newest = found.as_ref().and_then(|found| found.version.as_ref());
        let can_update = installation.action.is_some()
            && (installation.source != Source::Agy || newest.is_some());
        Inspection {
            advisory: VersionAdvisory {
                status: status(current.as_ref(), newest),
                current_version: current.map(|version| version.to_string()),
                latest_version: newest.map(ToString::to_string),
                install_method: installation.method,
                update_command: installation
                    .action
                    .as_ref()
                    .map(|action| action.display())
                    .or_else(|| installation.manual_command.clone()),
                can_update,
                checked_at: found.map(|found| found.checked_at),
            },
            installation,
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
