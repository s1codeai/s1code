use std::collections::HashMap;

use s1_protocol::model::{
    AgentKind, ModelInfo, ProviderAuth, ProviderAuthStatus, ProviderHealth, ProviderState,
    ProviderStatusMessage, Timestamp, UsageLimits, now_ms,
};
use s1_provider::{BoxFuture, LaunchCommand, ProviderStatus};

use super::{Launcher, Limits};
use crate::agent::path::{agent_home, find_executable};
use crate::sync::LockExt;

#[derive(Clone)]
pub(super) struct Probe {
    pub(super) status: ProviderStatus,
    pub(super) checked_at: Timestamp,
    pub(super) shadow_home_invalid: bool,
    pub(super) location: ProbeLocation,
}

#[derive(Clone, Default)]
pub(super) struct ProbeLocation {
    executable: Option<String>,
    config_dir: Option<String>,
}

impl ProbeLocation {
    fn read(kind: AgentKind, command: &LaunchCommand) -> Self {
        Self {
            executable: find_executable(
                &command.program,
                command.env.get("PATH").map(String::as_str),
            )
            .map(|path| path.to_string_lossy().into_owned()),
            config_dir: agent_home(kind, &command.env),
        }
    }
}

#[derive(Default)]
pub(super) struct StatusCache {
    pub(super) results: HashMap<String, Probe>,
    pub(super) retained: HashMap<String, Vec<ModelInfo>>,
    pub(super) pending: HashMap<String, u64>,
    pub(super) generation: u64,
}

pub(super) fn provider_health(
    kind: AgentKind,
    enabled: bool,
    result: Option<&Probe>,
) -> Option<ProviderHealth> {
    use ProviderState::*;
    use ProviderStatusMessage::*;
    let installed = result.is_some_and(|probe| probe.status.installed);
    let auth = result
        .map(|Probe { status, .. }| ProviderAuth {
            status: match status.authenticated {
                Some(true) => ProviderAuthStatus::Authenticated,
                Some(false) => ProviderAuthStatus::Unauthenticated,
                None => ProviderAuthStatus::Unknown,
            },
            kind: status.account.kind.clone(),
            label: status.account.label.clone(),
            email: status.account.email.clone(),
        })
        .unwrap_or_default();
    let (state, message) = if !enabled {
        (Disabled, None)
    } else if result?.shadow_home_invalid {
        (Error, Some(ShadowHomeInvalid))
    } else if !installed {
        (Error, Some(CliMissing))
    } else if result.is_some_and(|probe| probe.status.version_unsupported) {
        (Error, Some(VersionUnsupported))
    } else if auth.status == ProviderAuthStatus::Unauthenticated {
        (Warning, Some(SignInRequired))
    } else if kind == AgentKind::Agy && auth.status == ProviderAuthStatus::Unknown {
        (Warning, Some(SignInUnchecked))
    } else if auth.status == ProviderAuthStatus::Unknown
        && result.is_some_and(|probe| probe.status.models.is_empty())
    {
        (Warning, Some(CheckIncomplete))
    } else {
        (Ready, None)
    };
    Some(ProviderHealth {
        state,
        installed,
        executable: result.and_then(|probe| probe.location.executable.clone()),
        config_dir: result.and_then(|probe| probe.location.config_dir.clone()),
        auth,
        message,
    })
}

pub(super) fn merge_limits(limits: &Limits, agent_id: &str, fresh: UsageLimits) -> bool {
    let mut map = limits.locked();
    let entry = map.entry(agent_id.to_owned()).or_default();
    let before = entry.clone();
    entry.merge(fresh);
    let windows_changed = entry.windows != before.windows || entry.plan != before.plan;
    windows_changed || before.updated_at == 0
}

impl Launcher {
    pub fn refresh(&self) -> BoxFuture<bool> {
        self.refresh_only(None)
    }

    pub fn refresh_only(&self, only: Option<Vec<String>>) -> BoxFuture<bool> {
        let mut cache = self.statuses.locked();
        let settings = self.settings.get();
        cache.generation += 1;
        let generation = cache.generation;
        let probes: Vec<_> = self
            .specs(&settings)
            .into_iter()
            .filter(|spec| only.as_ref().is_none_or(|ids| ids.contains(&spec.id)))
            .filter(|spec| settings.agent_or_default(&spec.id).enabled)
            .filter_map(|spec| {
                let provider = self.provider(&spec)?;
                let command = self.command(&spec, &settings);
                let shadow_home = settings
                    .provider_instances
                    .get(&spec.id)
                    .is_some_and(|instance| instance.config.shadow_home_path.is_some());
                cache.pending.insert(spec.id.clone(), generation);
                let kind = spec.kind;
                Some((spec.id, async move {
                    match command {
                        Ok(command) => {
                            let location = ProbeLocation::read(kind, &command);
                            (provider.probe(command).await, false, location)
                        }
                        Err(error) => {
                            tracing::warn!(%error, "cannot prepare provider command");
                            (
                                ProviderStatus::default(),
                                shadow_home,
                                ProbeLocation::default(),
                            )
                        }
                    }
                }))
            })
            .collect();
        drop(cache);
        let statuses = self.statuses.clone();
        let limits = self.limits.clone();
        Box::pin(async move {
            let handles: Vec<_> = probes
                .into_iter()
                .map(|(id, probe)| (id, tokio::spawn(probe)))
                .collect();
            let mut changed = false;
            for (id, handle) in handles {
                let result = handle.await;
                let mut cache = statuses.locked();
                if cache.pending.get(&id) != Some(&generation) {
                    continue;
                }
                cache.pending.remove(&id);
                let Ok((mut status, shadow_error, location)) = result else {
                    continue;
                };
                if let Some(fresh) = status.limits.take() {
                    changed |= merge_limits(&limits, &id, fresh);
                }
                if cache.results.get(&id).is_none_or(|old| {
                    old.status != status || old.shadow_home_invalid != shadow_error
                }) {
                    changed = true;
                }
                cache.results.insert(
                    id,
                    Probe {
                        status,
                        checked_at: now_ms(),
                        shadow_home_invalid: shadow_error,
                        location,
                    },
                );
            }
            changed
        })
    }
}
