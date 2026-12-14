use std::collections::BTreeMap;

use super::{Progress, Run, observed_daemon_progress};
use s1_protocol::model::AgentInfo;
use s1_protocol::ops::HelloResult;
use s1_protocol::update::{
    AgentUpdateStatus, DaemonInstallation, DaemonRelease, DaemonUpdatePhase, DaemonUpdateState,
    DesktopUpdateCapability, DesktopUpdatePhase, DesktopUpdateStatus, ProtocolMismatchData,
    ReleaseChannel, UpdateCapabilities, VersionStatus,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connection {
    TurnedOff,
    ConnectionError,
    NotConnected,
    Loading,
    Connected,
    DaemonUpdateRequired,
    ClientUpdateRequired,
}

impl Connection {
    pub fn incompatible(client: u16, daemon: u16) -> Option<Self> {
        match daemon.cmp(&client) {
            std::cmp::Ordering::Less => Some(Self::DaemonUpdateRequired),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(Self::ClientUpdateRequired),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Skip {
    TurnedOff,
    ConnectionError,
    NotConnected,
    Loading,
    NoPermission,
    AlreadyUpdating,
    ManualUpdate,
    UpdateOnThatMachine,
    DesktopUpdatesDisabled,
    OtherChannel,
    ClientUpdateRequired,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentTarget {
    pub id: String,
    pub name: String,
    pub current: Option<String>,
    pub latest: String,
    pub command: Option<String>,
    pub one_click: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DaemonAction {
    Update,
    RestartBundled,
    UpdateDesktop,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DaemonTarget {
    pub action: DaemonAction,
    pub version: String,
    pub channel: ReleaseChannel,
    pub staging: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppUpdateKind {
    App,
    Package,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppUpdate {
    pub version: String,
    pub kind: AppUpdateKind,
    pub build: Option<u64>,
    pub notes: Option<String>,
    pub url: String,
    pub can_install: bool,
    pub shell: bool,
}

impl AppUpdate {
    pub fn app(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            kind: AppUpdateKind::App,
            build: None,
            notes: None,
            url: String::new(),
            can_install: true,
            shell: false,
        }
    }
}

pub struct Machine<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub connection: Connection,
    pub version: Option<&'a str>,
    pub hello: Option<&'a HelloResult>,
    pub maintenance: Option<&'a ProtocolMismatchData>,
    pub bundled_here: bool,
    pub agent_updates: bool,
    pub daemon_updates: bool,
    pub daemon_update: Option<&'a DaemonUpdateState>,
    pub desktop_update: Option<&'a DesktopUpdateStatus>,
    pub agents: &'a [AgentInfo],
    pub running: u32,
}

impl Machine<'_> {
    fn local_bundle(&self) -> bool {
        self.bundled_here
            && self
                .update()
                .is_some_and(|update| update.installation == Some(DaemonInstallation::AppBundled))
    }

    fn update(&self) -> Option<&UpdateCapabilities> {
        if self.connection == Connection::DaemonUpdateRequired {
            self.maintenance.map(|data| &data.update)
        } else {
            self.hello.map(|hello| &hello.update)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachinePlan {
    pub id: String,
    pub label: String,
    pub current: Option<String>,
    pub daemon: Option<DaemonTarget>,
    pub skip: Option<Skip>,
    pub channel: Option<ReleaseChannel>,
    pub agents: Vec<AgentTarget>,
    pub running: u32,
    pub mismatch: bool,
    pub update_available: bool,
    pub restarts_with_app: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub app_version: String,
    pub channel: ReleaseChannel,
    pub target: String,
    pub app: Option<AppUpdate>,
    pub machines: Vec<MachinePlan>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Selection {
    Everything,
    Failed,
    App,
    Agents,
    Daemons,
    Machine,
    Agent,
}

#[derive(Default)]
pub struct Scope {
    pub app: bool,
    pub daemons: bool,
    pub providers: bool,
}

impl Selection {
    pub fn scope(self, previous: Option<&Run>) -> Scope {
        match self {
            Self::Everything => Scope {
                app: true,
                daemons: true,
                providers: true,
            },
            Self::App => Scope {
                app: true,
                ..Scope::default()
            },
            Self::Agents | Self::Agent => Scope {
                providers: true,
                ..Scope::default()
            },
            Self::Daemons | Self::Machine => Scope {
                daemons: true,
                ..Scope::default()
            },
            Self::Failed => previous.map_or_else(Scope::default, |run| Scope {
                app: run.app_failure.is_some(),
                daemons: run.machines.iter().any(|row| row.daemon_failure.is_some()),
                providers: run
                    .machines
                    .iter()
                    .any(|row| !row.agent_failures.is_empty()),
            }),
        }
    }
}

impl MachinePlan {
    pub fn actionable(&self) -> bool {
        self.daemon.is_some() || self.agents.iter().any(|agent| agent.one_click)
    }
}

impl Plan {
    pub fn select(
        &self,
        selection: Selection,
        env: Option<&str>,
        agent: Option<&str>,
        previous: Option<&Run>,
    ) -> Self {
        let scope = selection.scope(previous);
        let mut plan = self.clone();
        if !scope.app {
            plan.app = None;
        }
        if matches!(selection, Selection::Machine | Selection::Agent)
            || selection == Selection::Agents && env.is_some()
        {
            plan.machines
                .retain(|machine| Some(machine.id.as_str()) == env);
        }
        for machine in &mut plan.machines {
            machine.restarts_with_app &= scope.app;
            let retry = selection == Selection::Failed;
            let failed = previous
                .filter(|_| retry)
                .and_then(|run| run.machines.iter().find(|row| row.id == machine.id));
            if !scope.daemons || retry && !failed.is_some_and(|row| row.daemon_failure.is_some()) {
                machine.daemon = None;
                machine.skip = None;
            }
            machine.agents.retain(|candidate| {
                scope.providers
                    && (selection != Selection::Agent || Some(candidate.id.as_str()) == agent)
                    && (!retry
                        || failed.is_some_and(|row| {
                            row.agent_failures.iter().any(|(id, _)| id == &candidate.id)
                        }))
            });
        }
        plan
    }

    pub fn update_keys(&self) -> Vec<String> {
        let app = self
            .app
            .iter()
            .filter(|app| app.can_install)
            .map(|app| match app.kind {
                AppUpdateKind::App => serde_json::json!(["app", app.version]),
                AppUpdateKind::Package => match app.build {
                    Some(build) => serde_json::json!(["package", app.version, build]),
                    None => serde_json::json!(["package", app.version]),
                },
            });
        let machines = self.machines.iter().flat_map(|machine| {
            let daemon = machine.daemon.iter().map(|target| {
                let kind = match target.action {
                    DaemonAction::Update | DaemonAction::RestartBundled => "daemon",
                    DaemonAction::UpdateDesktop => "desktop",
                };
                serde_json::json!([kind, machine.id, target.version])
            });
            let agents = machine
                .agents
                .iter()
                .filter(|agent| agent.one_click)
                .map(|agent| serde_json::json!(["agent", machine.id, agent.id, agent.latest]));
            daemon.chain(agents)
        });
        app.chain(machines).map(|key| key.to_string()).collect()
    }

    pub fn has_updates(&self) -> bool {
        !self.update_keys().is_empty()
    }

    pub fn needs_confirmation(&self, local: &str) -> bool {
        self.interrupted() > 0
            || !self.has_updates()
            || self.app.as_ref().is_some_and(|app| !app.can_install)
            || self.machines.iter().any(|machine| {
                machine.id != local
                    && (machine.actionable() || machine.skip.is_some() && machine.update_available)
            })
    }

    pub fn interrupted(&self) -> u32 {
        self.machines
            .iter()
            .filter(|m| m.daemon.is_some() || m.restarts_with_app)
            .map(|m| m.running)
            .sum()
    }
}

pub fn behind(current: &str, target: &str) -> bool {
    semver::Version::parse(current.trim_start_matches('v'))
        .ok()
        .zip(semver::Version::parse(target.trim_start_matches('v')).ok())
        .is_some_and(|(current, target)| current.cmp_precedence(&target).is_lt())
}

pub fn channel(version: &str) -> ReleaseChannel {
    if semver::Version::parse(version.trim_start_matches('v'))
        .is_ok_and(|version| version.pre.as_str().starts_with("nightly"))
    {
        ReleaseChannel::Nightly
    } else {
        ReleaseChannel::Stable
    }
}

pub fn should_auto_restart_bundled(
    shell_version: &str,
    daemon_version: &str,
    installation: Option<DaemonInstallation>,
    connection: Connection,
    running: u32,
    upgraded_to: Option<&str>,
) -> bool {
    if installation != Some(DaemonInstallation::AppBundled) || daemon_version == shell_version {
        return false;
    }
    match connection {
        Connection::DaemonUpdateRequired => true,
        Connection::Connected => running == 0 || upgraded_to == Some(shell_version),
        Connection::TurnedOff
        | Connection::ConnectionError
        | Connection::NotConnected
        | Connection::Loading
        | Connection::ClientUpdateRequired => false,
    }
}

pub fn plan(
    app_version: &str,
    selected_channel: ReleaseChannel,
    app: Option<AppUpdate>,
    release: Option<&DaemonRelease>,
    machines: &[Machine<'_>],
) -> Plan {
    let release_channel = selected_channel;
    let app = app.filter(|update| match update.kind {
        AppUpdateKind::App => {
            channel(&update.version) == release_channel && behind(app_version, &update.version)
        }
        AppUpdateKind::Package => {
            !behind(&update.version, app_version) && !update.version.is_empty()
        }
    });
    let app_replaces_bundle = app
        .as_ref()
        .is_some_and(|update| update.can_install && update.kind == AppUpdateKind::App);
    let baseline = app
        .as_ref()
        .filter(|update| update.can_install && update.kind == AppUpdateKind::App)
        .map_or(app_version, |update| &update.version);
    let target = release
        .filter(|r| {
            r.channel == release_channel
                && channel(&r.version) == release_channel
                && behind(baseline, &r.version)
        })
        .map_or(baseline, |r| &r.version);
    let mut rows: Vec<_> = machines
        .iter()
        .map(|machine| {
            let version = machine
                .maintenance
                .map(|data| data.daemon_version.as_str())
                .or_else(|| machine.hello.map(|hello| hello.daemon_version.as_str()))
                .or(machine.version);
            let recovery = machine.connection == Connection::DaemonUpdateRequired;
            let daemon_target = if recovery { app_version } else { target };
            let mismatch = version.is_some_and(|current| behind(current, app_version));
            let update_available = version.is_some_and(|current| behind(current, daemon_target));
            let decision = daemon(
                machine,
                version,
                app_version,
                daemon_target,
                release_channel,
                app_replaces_bundle,
            );
            let (daemon, skip) = match decision {
                Ok(daemon) => (daemon, None),
                Err(skip) => (None, Some(skip)),
            };
            MachinePlan {
                id: machine.id.to_owned(),
                label: machine.label.to_owned(),
                current: version.map(str::to_owned),
                skip,
                channel: machine
                    .update()
                    .and_then(|update| update.channel)
                    .or_else(|| version.map(channel)),
                agents: agents(machine),
                running: machine.running,
                mismatch: mismatch
                    && machine.connection == Connection::Connected
                    && !(machine.local_bundle() && app_replaces_bundle),
                restarts_with_app: app_replaces_bundle
                    && machine.local_bundle()
                    && machine.connection == Connection::Connected,
                update_available: update_available
                    && (!machine.local_bundle() || daemon.is_some())
                    && (recovery || machine.connection == Connection::Connected),
                daemon,
            }
        })
        .collect();
    rows.sort_by_key(|row| {
        let rank = if row
            .daemon
            .as_ref()
            .is_some_and(|target| target.action == DaemonAction::RestartBundled)
        {
            0
        } else if row.daemon.is_some() {
            1
        } else if !row.agents.is_empty() {
            2
        } else {
            3
        };
        (rank, row.label.to_lowercase(), row.id.clone())
    });
    Plan {
        app_version: app_version.to_owned(),
        channel: release_channel,
        target: target.to_owned(),
        app,
        machines: rows,
    }
}

fn daemon(
    machine: &Machine<'_>,
    version: Option<&str>,
    app_version: &str,
    target: &str,
    release_channel: ReleaseChannel,
    app_updates: bool,
) -> Result<Option<DaemonTarget>, Skip> {
    let recovery = machine.connection == Connection::DaemonUpdateRequired;
    let bundled = machine.local_bundle();
    if !matches!(
        machine.connection,
        Connection::DaemonUpdateRequired | Connection::ClientUpdateRequired
    ) && let Some(version) = version
        && (bundled && (version == app_version || app_updates)
            || !bundled && !behind(version, target))
    {
        return Ok(None);
    }
    match machine.connection {
        Connection::TurnedOff => return Err(Skip::TurnedOff),
        Connection::ConnectionError => return Err(Skip::ConnectionError),
        Connection::NotConnected => return Err(Skip::NotConnected),
        Connection::Loading => return Err(Skip::Loading),
        Connection::ClientUpdateRequired => return Err(Skip::ClientUpdateRequired),
        Connection::Connected | Connection::DaemonUpdateRequired => {}
    }
    let update = machine.update().ok_or(if recovery {
        Skip::ManualUpdate
    } else {
        Skip::Loading
    })?;
    if (!recovery && !machine.daemon_updates) || update.daemon_update_denied {
        return Err(Skip::NoPermission);
    }
    let observed = machine.daemon_update.filter(|_| !recovery);
    if observed_daemon_progress(observed).is_some_and(Progress::active) {
        return Err(Skip::AlreadyUpdating);
    }
    if bundled {
        return Ok(Some(DaemonTarget {
            action: DaemonAction::RestartBundled,
            version: app_version.to_owned(),
            channel: release_channel,
            staging: false,
        }));
    }
    if update.installation == Some(DaemonInstallation::AppBundled) {
        return desktop_daemon(machine, update, version, target, release_channel);
    }
    if !update.self_update || recovery && !version.is_some_and(|version| behind(version, target)) {
        return Err(Skip::ManualUpdate);
    }
    if update.channel.or_else(|| version.map(channel)) != Some(release_channel) {
        return Err(Skip::OtherChannel);
    }
    Ok(Some(DaemonTarget {
        action: DaemonAction::Update,
        version: target.to_owned(),
        channel: release_channel,
        staging: update.staging
            && !observed.is_some_and(|update| {
                update.phase == DaemonUpdatePhase::Staged && update.target_version == target
            }),
    }))
}

fn desktop_daemon(
    machine: &Machine<'_>,
    update: &UpdateCapabilities,
    version: Option<&str>,
    target: &str,
    release_channel: ReleaseChannel,
) -> Result<Option<DaemonTarget>, Skip> {
    if machine.connection != Connection::Connected {
        return Err(Skip::UpdateOnThatMachine);
    }
    let capability = machine
        .desktop_update
        .map_or(update.desktop_update, |status| status.capability);
    match capability {
        None => return Err(Skip::UpdateOnThatMachine),
        Some(DesktopUpdateCapability::Disabled) => return Err(Skip::DesktopUpdatesDisabled),
        Some(DesktopUpdateCapability::Available) => {}
    }
    if update.channel.or_else(|| version.map(channel)) != Some(release_channel) {
        return Err(Skip::OtherChannel);
    }
    if machine
        .desktop_update
        .and_then(|status| status.update.as_ref())
        .is_some_and(|state| state.phase != DesktopUpdatePhase::Failed)
    {
        return Err(Skip::AlreadyUpdating);
    }
    Ok(Some(DaemonTarget {
        action: DaemonAction::UpdateDesktop,
        version: target.to_owned(),
        channel: release_channel,
        staging: false,
    }))
}

fn agents(machine: &Machine<'_>) -> Vec<AgentTarget> {
    if machine.connection != Connection::Connected {
        return Vec::new();
    }
    let mut by_driver = BTreeMap::<_, Vec<_>>::new();
    for agent in machine.agents.iter().filter(|agent| agent.enabled) {
        if let Some(advisory) = &agent.version_advisory
            && advisory.status == VersionStatus::BehindLatest
            && let Some(latest) = &advisory.latest_version
        {
            let busy = agent.update.as_ref().is_some_and(|update| {
                matches!(
                    update.status,
                    AgentUpdateStatus::Queued | AgentUpdateStatus::Running
                )
            });
            by_driver
                .entry(agent.kind.as_str())
                .or_default()
                .push(AgentTarget {
                    id: agent.agent_id.clone(),
                    name: agent.name.clone(),
                    current: advisory.current_version.clone(),
                    latest: latest.clone(),
                    command: advisory.update_command.clone(),
                    one_click: machine.agent_updates && advisory.can_update && !busy,
                });
        }
    }
    let mut targets = Vec::new();
    for mut group in by_driver.into_values() {
        let allowed = group
            .iter()
            .all(|agent| agent.one_click && agent.command == group[0].command);
        for agent in &mut group {
            agent.one_click = allowed;
        }
        targets.extend(group);
    }
    targets
}
