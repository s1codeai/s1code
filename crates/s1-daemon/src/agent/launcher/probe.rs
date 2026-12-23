use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use s1_protocol::model::{
    AgentKind, ModelInfo, ProviderAuth, ProviderAuthStatus, ProviderHealth, ProviderState,
    ProviderStatusMessage, Timestamp, UsageLimits, now_ms,
};
use s1_protocol::settings::Settings;
use s1_provider::{AgentSpec, BoxFuture, LaunchCommand, ProviderStatus};
use tokio::task::JoinSet;

use super::{Launcher, Limits};
use crate::agent::maintenance::{Inspection, resolve_provider};
use crate::agent::path::{agent_home, find_executable_in_env};
use crate::sync::LockExt;

const RECENT_MS: i64 = 60_000;
const RECENT_SETUP_MS: i64 = 2_000;

#[derive(Clone, Copy)]
pub(crate) enum Check {
    Asked,
    Routine,
    Limits { fresh: bool },
    Setup,
}

impl Check {
    fn shown(self) -> bool {
        match self {
            Self::Asked => true,
            Self::Routine | Self::Limits { .. } | Self::Setup => false,
        }
    }

    fn keeps_advisory(self) -> bool {
        match self {
            Self::Asked | Self::Routine => false,
            Self::Limits { .. } | Self::Setup => true,
        }
    }

    fn due(self, kind: AgentKind, previous: Option<&Probe>, running: bool) -> bool {
        let older = |ms| previous.is_none_or(|probe| now_ms() - probe.checked_at >= ms);
        match self {
            Self::Asked => true,
            Self::Routine => !running,
            Self::Limits { fresh } => !running && reads_limits(kind) && (fresh || older(RECENT_MS)),
            Self::Setup => {
                let ready = previous.is_some_and(|probe| {
                    probe.status.installed && probe.status.authenticated != Some(false)
                });
                !running && older(if ready { RECENT_MS } else { RECENT_SETUP_MS })
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Running {
    generation: u64,
    pub(super) shown: bool,
}

struct Turn {
    statuses: Arc<Mutex<StatusCache>>,
    id: String,
    generation: u64,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.statuses
            .locked()
            .clear_pending(&self.id, self.generation);
    }
}

pub(crate) struct Checks(JoinSet<bool>);

impl Checks {
    pub(crate) async fn next(&mut self) -> Option<bool> {
        let mut changed = self.0.join_next().await?.unwrap_or_default();
        while let Some(done) = self.0.try_join_next() {
            changed |= done.unwrap_or_default();
        }
        Some(changed)
    }

    pub(crate) async fn all(mut self) -> bool {
        let mut changed = false;
        while let Some(more) = self.next().await {
            changed |= more;
        }
        changed
    }
}

impl Drop for Checks {
    fn drop(&mut self) {
        self.0.detach_all();
    }
}

#[derive(Clone, Default)]
pub(super) struct Probe {
    pub(super) status: ProviderStatus,
    pub(super) checked_at: Timestamp,
    pub(super) shadow_home_invalid: bool,
    pub(super) location: ProbeLocation,
    pub(super) inspection: Option<Inspection>,
}

#[derive(Clone, Default)]
pub(super) struct ProbeLocation {
    executable: Option<String>,
    config_dir: Option<String>,
}

impl ProbeLocation {
    fn read(kind: AgentKind, command: &LaunchCommand) -> Self {
        Self {
            executable: find_executable_in_env(&command.program, &command.env)
                .map(|path| path.to_string_lossy().into_owned()),
            config_dir: agent_home(kind, &command.env),
        }
    }
}

#[derive(Default)]
pub(super) struct StatusCache {
    pub(super) results: HashMap<String, Probe>,
    pub(super) retained: HashMap<String, Vec<ModelInfo>>,
    pub(super) pending: HashMap<String, Running>,
    pub(super) generation: u64,
}

impl StatusCache {
    fn clear_pending(&mut self, id: &str, generation: u64) -> bool {
        if self
            .pending
            .get(id)
            .is_none_or(|running| running.generation != generation)
        {
            return false;
        }
        self.pending.remove(id);
        true
    }

    fn settle(&mut self, id: &str, generation: u64, mut probe: Probe, limits: &Limits) -> bool {
        if !self.clear_pending(id, generation) {
            return false;
        }
        let account_changed = self.results.get(id).is_some_and(|old| {
            probe.status.authenticated == Some(true) && old.status.account != probe.status.account
        });
        let limits_changed = {
            let mut map = limits.locked();
            if !probe.status.installed || probe.status.authenticated == Some(false) {
                map.remove(id).is_some()
            } else if let Some(fresh) = probe.status.limits.take() {
                if account_changed
                    || map
                        .get(id)
                        .is_none_or(|old| old.updated_at <= fresh.updated_at)
                {
                    map.insert(id.to_owned(), fresh);
                    true
                } else {
                    false
                }
            } else {
                account_changed && map.remove(id).is_some()
            }
        };
        let changed = self.results.get(id).is_none_or(|old| {
            old.status != probe.status || old.shadow_home_invalid != probe.shadow_home_invalid
        });
        self.results.insert(id.to_owned(), probe);
        changed || limits_changed
    }
}

fn reads_limits(kind: AgentKind) -> bool {
    match kind {
        AgentKind::Claude
        | AgentKind::Codex
        | AgentKind::Agy
        | AgentKind::Grok
        | AgentKind::Opencode => true,
        AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake | AgentKind::Pi => false,
    }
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
        let checks = self.check(only, Check::Asked);
        Box::pin(checks.all())
    }

    pub(crate) fn check(&self, only: Option<Vec<String>>, check: Check) -> Checks {
        let mut cache = self.statuses.locked();
        let settings = self.settings.get();
        cache.generation += 1;
        let generation = cache.generation;
        let mut checks = Checks(JoinSet::new());
        let specs = self.specs(&settings).into_iter().filter(|spec| {
            only.as_ref().is_none_or(|ids| ids.contains(&spec.id))
                && settings.agent_or_default(&spec.id).enabled
        });
        for spec in specs {
            let previous = cache.results.get(&spec.id);
            if !check.due(spec.kind, previous, cache.pending.contains_key(&spec.id)) {
                continue;
            }
            let kept = previous
                .filter(|_| check.keeps_advisory())
                .and_then(|probe| Some((probe.status.version.clone(), probe.inspection.clone()?)));
            let Some(probe) = self.probe(&spec, &settings, kept) else {
                continue;
            };
            cache.pending.insert(
                spec.id.clone(),
                Running {
                    generation,
                    shown: check.shown(),
                },
            );
            let turn = Turn {
                statuses: self.statuses.clone(),
                id: spec.id,
                generation,
            };
            let limits = self.limits.clone();
            checks.0.spawn(async move {
                let mut probe = probe.await;
                probe.checked_at = now_ms();
                turn.statuses
                    .locked()
                    .settle(&turn.id, generation, probe, &limits)
            });
        }
        checks
    }

    fn probe(
        &self,
        spec: &AgentSpec,
        settings: &Settings,
        kept: Option<(Option<String>, Inspection)>,
    ) -> Option<BoxFuture<Probe>> {
        let provider = self.provider(spec)?;
        let command = self.configured_command(spec, settings);
        let shadow_home = settings
            .provider_instances
            .get(&spec.id)
            .is_some_and(|instance| instance.config.shadow_home_path.is_some());
        let kind = spec.kind;
        let custom =
            settings.agent_or_default(&spec.id).binary().is_some() || spec.command != kind.as_str();
        let looks_up = settings.maintenance.agent_update_checks();
        let maintenance = self.maintenance.clone();
        let agent_id = spec.id.clone();
        Some(Box::pin(async move {
            let command = match command {
                Ok(command) => command,
                Err(error) => {
                    tracing::warn!(%error, "cannot prepare provider command");
                    return Probe {
                        shadow_home_invalid: shadow_home,
                        ..Probe::default()
                    };
                }
            };
            let Ok(command) = resolve_provider(command).await.inspect_err(|error| {
                tracing::warn!(%agent_id, %error, "cannot resolve provider executable");
            }) else {
                return Probe::default();
            };
            let _work = maintenance.work(&agent_id, Some(&command)).await;
            let location = ProbeLocation::read(kind, &command);
            let status = provider.probe(command.clone()).await;
            let version = status.version.as_deref();
            let inspection = match kept.filter(|(known, _)| known.as_deref() == version) {
                _ if !status.installed => None,
                Some((_, inspection)) => Some(inspection),
                None => Some(
                    maintenance
                        .inspect(&agent_id, kind, &command, version, custom, looks_up)
                        .await,
                ),
            };
            Probe {
                status,
                location,
                inspection,
                ..Probe::default()
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::model::{LimitWindow, LimitWindowKind};

    use super::*;

    #[test]
    fn full_probes_replace_windows_but_a_failed_read_cannot_leak_between_accounts() {
        let limits = Limits::default();
        let mut cache = StatusCache::default();
        let weekly = LimitWindow::new(LimitWindowKind::Weekly, 20.0, None);
        let session = LimitWindow::new(LimitWindowKind::FiveHour, 30.0, None);
        let mut settle = |email: &str, authenticated, windows| {
            cache.pending.insert(
                "test".into(),
                Running {
                    generation: 1,
                    shown: true,
                },
            );
            let mut status = ProviderStatus::installed(None);
            status.authenticated = Some(authenticated);
            status.account.email = Some(email.into());
            status.limits = windows;
            let probe = Probe {
                status,
                checked_at: 10,
                shadow_home_invalid: false,
                location: ProbeLocation::default(),
                inspection: None,
            };
            cache.settle("test", 1, probe, &limits);
        };
        let both = UsageLimits::from_windows(None, vec![session, weekly.clone()], 1);
        let one = UsageLimits::from_windows(None, vec![weekly.clone()], 2);
        settle("first", true, Some(both.clone()));
        settle("first", true, Some(one.clone()));
        settle("first", true, Some(both));
        settle("first", true, None);
        assert_eq!(limits.locked()["test"].windows, [weekly]);
        settle("second", true, None);
        assert!(limits.locked().is_empty());
        settle("second", true, Some(one));
        settle("second", false, None);
        assert!(limits.locked().is_empty());
    }
    #[test]
    fn setup_checks_revisit_an_agent_that_is_not_ready_sooner() {
        let probe = |installed, authenticated, age| Probe {
            status: ProviderStatus {
                installed,
                authenticated,
                ..ProviderStatus::default()
            },
            checked_at: now_ms() - age,
            ..Probe::default()
        };
        let due = |probe: &Probe, running| Check::Setup.due(AgentKind::Pi, Some(probe), running);
        for (installed, authenticated, waits) in [
            (false, None, 2_000),
            (true, Some(false), 2_000),
            (true, Some(true), 60_000),
            (true, None, 60_000),
        ] {
            let probe = |age| probe(installed, authenticated, age);
            assert!(!due(&probe(waits - 1_000), false));
            assert!(due(&probe(waits + 1_000), false));
            assert!(!due(&probe(waits + 1_000), true));
        }
        assert!(Check::Setup.due(AgentKind::Pi, None, false));
    }
}
