mod desktop;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use futures::{
    FutureExt, StreamExt,
    channel::{mpsc, oneshot},
    future::join_all,
    stream,
};
use nsh_core::prelude::*;
use s1_client_core::{
    Link, OfflineReason,
    net::{SessionHandle, remote::Failure},
    updates::{
        self as core, Connection, Event, Handshake, Plan, Problem, Progress, Run, RunPhase,
        Selection,
    },
};
use s1_protocol::{
    ErrorCode, Op, RpcError,
    ops::{AgentRefresh, AgentUpdate, DaemonReleaseGet, DaemonRestart, DaemonUpdate, Empty},
    update::{
        AgentUpdateFailure, AgentUpdateParams, AgentUpdateResult, DaemonInstallation,
        DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted, DaemonUpdateFailure,
        DaemonUpdateParams, DesktopUpdateFailure, DesktopUpdateId, DesktopUpdateState,
        DesktopUpdateTarget, ProtocolMismatchData, ReleaseChannel, RollbackReason,
    },
};
use tokio::sync::watch;

use crate::{
    bridge::ActionResult,
    codes::{
        AgentMaintenanceStatus, AppUpdateKind, FailureCode, UpdateChannel, UpdateDaemonAction,
        UpdateProgress, UpdateRunPhase, UpdateSelection, UpdateSkip,
    },
    live::Live,
    state::{LOCAL, STATE, State},
    topics,
};

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct AgentMaintenanceView {
    pub agent_id: String,
    pub name: String,
    pub current: Option<String>,
    pub latest: Option<String>,
    pub command: Option<String>,
    pub one_click: bool,
    pub status: Option<AgentMaintenanceStatus>,
    pub progress: Option<String>,
    pub output: Option<String>,
    pub failure: Option<UpdateFailureView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum UpdateFailureKind {
    Rpc,
    AgentNotUpdatable,
    InstallationChanged,
    CommandFailed,
    StillOutdated,
    Interrupted,
    DesktopInterrupted,
    DesktopWrongVersion,
    DesktopNotApplied,
    DesktopUpdatesDisabled,
    NotSupported,
    NotNewer,
    ReleaseNotFound,
    DownloadFailed,
    ChecksumMismatch,
    SignatureInvalid,
    PreflightFailed,
    DatabaseAhead,
    InsufficientDisk,
    AlreadyUpdating,
    LauncherRejected,
    RolledBack,
    OutcomeFailed,
    InvalidReply,
    WrongVersion,
    Timeout,
    CheckFailed,
    InstallFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum UpdateRollbackKind {
    CandidateExited,
    PreparedTimeout,
    InvalidPrepared,
    DatabaseBackupFailed,
    CandidateStartFailed,
    TargetRuntimeMissing,
    RollbackInterrupted,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdateFailureView {
    pub kind: UpdateFailureKind,
    pub rpc: Option<FailureCode>,
    pub exit_code: Option<f64>,
    pub rollback: Option<UpdateRollbackKind>,
}

impl From<Problem> for UpdateFailureView {
    fn from(problem: Problem) -> Self {
        use UpdateFailureKind as Kind;
        let mut rpc = None;
        let mut exit_code = None;
        let mut rollback = None;
        let kind = match problem {
            Problem::Rpc(code) => {
                rpc = Some(code.into());
                Kind::Rpc
            }
            Problem::Agent(failure) => match failure {
                AgentUpdateFailure::NotUpdatable => Kind::AgentNotUpdatable,
                AgentUpdateFailure::InstallationChanged => Kind::InstallationChanged,
                AgentUpdateFailure::CommandFailed { exit_code: code } => {
                    exit_code = code.map(f64::from);
                    Kind::CommandFailed
                }
                AgentUpdateFailure::StillOutdated => Kind::StillOutdated,
                AgentUpdateFailure::Interrupted => Kind::Interrupted,
            },
            Problem::Daemon(failure) => match failure {
                DaemonUpdateFailure::NotSupported { installation: _ } => Kind::NotSupported,
                DaemonUpdateFailure::NotNewer => Kind::NotNewer,
                DaemonUpdateFailure::ReleaseNotFound => Kind::ReleaseNotFound,
                DaemonUpdateFailure::DownloadFailed => Kind::DownloadFailed,
                DaemonUpdateFailure::ChecksumMismatch => Kind::ChecksumMismatch,
                DaemonUpdateFailure::SignatureInvalid => Kind::SignatureInvalid,
                DaemonUpdateFailure::PreflightFailed => Kind::PreflightFailed,
                DaemonUpdateFailure::DatabaseAhead => Kind::DatabaseAhead,
                DaemonUpdateFailure::InsufficientDisk => Kind::InsufficientDisk,
                DaemonUpdateFailure::AlreadyUpdating => Kind::AlreadyUpdating,
                DaemonUpdateFailure::LauncherRejected => Kind::LauncherRejected,
            },
            Problem::Desktop(failure) => match failure {
                DesktopUpdateFailure::NotSupported => Kind::DesktopUpdatesDisabled,
                DesktopUpdateFailure::NotNewer => Kind::NotNewer,
                DesktopUpdateFailure::AlreadyUpdating => Kind::AlreadyUpdating,
                DesktopUpdateFailure::ReleaseNotFound => Kind::ReleaseNotFound,
                DesktopUpdateFailure::WrongVersion => Kind::DesktopWrongVersion,
                DesktopUpdateFailure::NotApplied => Kind::DesktopNotApplied,
                DesktopUpdateFailure::CheckFailed => Kind::CheckFailed,
                DesktopUpdateFailure::DownloadFailed => Kind::DownloadFailed,
                DesktopUpdateFailure::InstallFailed => Kind::InstallFailed,
                DesktopUpdateFailure::SignatureInvalid => Kind::SignatureInvalid,
                DesktopUpdateFailure::ChecksumMismatch => Kind::ChecksumMismatch,
                DesktopUpdateFailure::Interrupted => Kind::DesktopInterrupted,
                DesktopUpdateFailure::Timeout | DesktopUpdateFailure::PreparationExpired => {
                    Kind::Timeout
                }
            },
            Problem::RolledBack(ref reason) | Problem::OutcomeFailed(ref reason) => {
                rollback = reason.as_ref().map(|reason| match reason {
                    RollbackReason::CandidateExited { exit_code: code } => {
                        exit_code = code.map(f64::from);
                        UpdateRollbackKind::CandidateExited
                    }
                    RollbackReason::PreparedTimeout => UpdateRollbackKind::PreparedTimeout,
                    RollbackReason::InvalidPrepared => UpdateRollbackKind::InvalidPrepared,
                    RollbackReason::DatabaseBackupFailed => {
                        UpdateRollbackKind::DatabaseBackupFailed
                    }
                    RollbackReason::CandidateStartFailed => {
                        UpdateRollbackKind::CandidateStartFailed
                    }
                    RollbackReason::TargetRuntimeMissing => {
                        UpdateRollbackKind::TargetRuntimeMissing
                    }
                    RollbackReason::RollbackInterrupted => UpdateRollbackKind::RollbackInterrupted,
                });
                if matches!(problem, Problem::RolledBack(_)) {
                    Kind::RolledBack
                } else {
                    Kind::OutcomeFailed
                }
            }
            Problem::InvalidReply => Kind::InvalidReply,
            Problem::WrongVersion => Kind::WrongVersion,
            Problem::Timeout => Kind::Timeout,
            Problem::CheckFailed => Kind::CheckFailed,
            Problem::InstallFailed => Kind::InstallFailed,
        };
        Self {
            kind,
            rpc,
            exit_code,
            rollback,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdateMachineView {
    pub env_id: String,
    pub label: String,
    pub current: Option<String>,
    pub target: Option<String>,
    pub action: Option<UpdateDaemonAction>,
    pub skip: Option<UpdateSkip>,
    pub connection_error: Option<FailureCode>,
    pub channel: Option<UpdateChannel>,
    pub agents: Vec<AgentMaintenanceView>,
    pub running: u32,
    pub mismatch: bool,
    pub update_available: bool,
    pub progress: Option<UpdateProgress>,
    pub percent: Option<u32>,
    pub started_at: Option<f64>,
    pub failure: Option<UpdateFailureView>,
    pub retry: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdateRunMachineView {
    pub env_id: String,
    pub label: String,
    pub progress: UpdateProgress,
    pub started_at: f64,
    pub percent: Option<u32>,
    pub daemon_error: Option<UpdateFailureView>,
    pub agent_error: Option<UpdateFailureView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum AppUpdateOpKind {
    Check,
    Download,
    Install,
    CancelDownload,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct AppUpdateOffer {
    pub version: String,
    pub kind: AppUpdateKind,
    pub build: Option<f64>,
    pub notes: Option<String>,
    pub url: String,
    pub can_install: bool,
    pub shell: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct AppUpdateOp {
    pub id: u32,
    pub op: AppUpdateOpKind,
    pub channel: UpdateChannel,
    pub kind: Option<AppUpdateKind>,
    pub release_version: Option<String>,
    pub desktop: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdateRunView {
    pub id: u32,
    pub phase: UpdateRunPhase,
    pub machines: Vec<UpdateRunMachineView>,
    pub restart_at: Option<f64>,
    pub retry: bool,
    pub failed: bool,
    pub postponed: bool,
    pub done: u32,
    pub agents_updated: u32,
    pub daemons_updated: u32,
    pub desktops_updated: u32,
    pub app_target: Option<String>,
    pub app_percent: Option<u32>,
    pub app_error: Option<UpdateFailureView>,
    pub detached: bool,
    pub can_detach: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdatesView {
    pub app_version: String,
    pub shell_version: String,
    pub app_target: Option<String>,
    pub app_notes: Option<String>,
    pub app_url: Option<String>,
    pub app_can_install: bool,
    pub app_kind: Option<AppUpdateKind>,
    pub app_build: Option<f64>,
    pub app_shell: bool,
    pub interrupted: u32,
    pub channel: UpdateChannel,
    pub can_switch_channel: bool,
    pub target: String,
    pub machines: Vec<UpdateMachineView>,
    pub run: Option<UpdateRunView>,
    pub has_updates: bool,
    pub update_keys: Vec<String>,
    pub has_agents: bool,
    pub has_daemons: bool,
    pub needs_confirm: bool,
    pub checked_at: Option<f64>,
    pub loading_agents: bool,
    pub agent_failure: Option<UpdateFailureView>,
    pub loading_release: bool,
    pub loading_app: bool,
    pub connected: bool,
    pub release_failure: Option<UpdateFailureView>,
    pub app_failure: Option<UpdateFailureView>,
}

struct Fleet {
    channel: s1_protocol::update::ReleaseChannel,
    release: Option<DaemonRelease>,
    loading_agents: bool,
    agent_failure: Option<Problem>,
    loading_release: bool,
    app: Option<core::AppUpdate>,
    loading_app: bool,
    app_check: u32,
    quiet: bool,
    checked_at: Option<i64>,
    wake: Option<mpsc::UnboundedSender<()>>,
    hosts: BTreeMap<String, u64>,
    app_failure: Option<Problem>,
    can_switch_channel: bool,
    upgraded_to: Option<String>,
    auto_restarted: Option<String>,
    app_driver: Option<Callback<AppUpdateOp>>,
    app_op_id: u32,
    pending_app_ops: HashMap<u32, PendingAppOp>,
    desktop_job: bool,
    desktop_check: Option<desktop::PendingCheck>,
    desktop_installable: bool,
    desktop_not_applied: Option<String>,
    run: Option<Run>,
    run_app_target: Option<String>,
    run_id: u32,
    detached: bool,
    release_failure: Option<Problem>,
    changed: watch::Sender<()>,
    later: Option<oneshot::Sender<()>>,
}

impl Default for Fleet {
    fn default() -> Self {
        Self {
            channel: core::channel(VERSION),
            release: None,
            loading_agents: false,
            agent_failure: None,
            loading_release: false,
            app: None,
            loading_app: false,
            app_check: 0,
            quiet: false,
            checked_at: None,
            wake: None,
            hosts: BTreeMap::new(),
            app_failure: None,
            can_switch_channel: false,
            upgraded_to: None,
            auto_restarted: None,
            app_driver: None,
            app_op_id: 0,
            pending_app_ops: HashMap::new(),
            desktop_job: false,
            desktop_check: None,
            desktop_installable: true,
            desktop_not_applied: None,
            run: None,
            run_app_target: None,
            run_id: 0,
            detached: false,
            release_failure: None,
            changed: watch::channel(()).0,
            later: None,
        }
    }
}

thread_local! {
    static FLEET: RefCell<Fleet> = RefCell::new(Fleet::default());
}

pub use s1_protocol::update::VERSION;

const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
const CHECK_RETRY: Duration = Duration::from_secs(2 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(90);

fn now() -> i64 {
    nsh_core::time::unix_ms() as i64
}

fn hello<'a>(state: &'a State, live: &'a Live) -> Option<&'a s1_protocol::ops::HelloResult> {
    live.remote
        .as_ref()
        .map_or(state.primary.as_ref(), |remote| {
            remote.status.hello.as_deref()
        })
}

fn connection(live: &Live) -> Connection {
    let remote = live.remote.as_ref().map(|entry| &entry.status);
    if remote.is_some_and(|status| !status.preferences.enabled) {
        return Connection::TurnedOff;
    }
    if let Some(failure) = remote.and_then(|status| status.failure) {
        if failure == Failure::ClientUpdateRequired {
            return Connection::ClientUpdateRequired;
        }
        if failure == Failure::DaemonUpdateRequired {
            return Connection::DaemonUpdateRequired;
        }
    }
    match live.link {
        Link::Online => Connection::Connected,
        Link::Connecting => Connection::Loading,
        Link::Offline(_) if remote.is_some_and(|status| status.failure.is_some()) => {
            Connection::ConnectionError
        }
        Link::Offline(OfflineReason::DaemonUpdateRequired) => Connection::DaemonUpdateRequired,
        Link::Offline(OfflineReason::ClientUpdateRequired) => Connection::ClientUpdateRequired,
        Link::Offline(OfflineReason::Disconnected) => Connection::NotConnected,
        Link::Offline(_) => Connection::ConnectionError,
    }
}

fn maintenance<'a>(state: &'a State, live: &'a Live) -> Option<&'a ProtocolMismatchData> {
    live.remote
        .as_ref()
        .map_or(state.primary_mismatch.as_ref(), |entry| {
            entry.status.maintenance.as_ref()
        })
}

fn plan(state: &State, fleet: &Fleet) -> Plan {
    let machines = state
        .slots
        .iter()
        .map(|(id, live)| {
            let handshake = hello(state, live);
            let remote = live.remote.as_ref().map(|entry| &entry.status);
            let maintenance = maintenance(state, live);
            let connection = connection(live);
            let store = &live.store;
            core::Machine {
                id,
                label: remote
                    .map(|status| status.label.as_str())
                    .or_else(|| handshake.map(|h| h.daemon_name.as_str()))
                    .unwrap_or(id),
                connection,
                version: remote.and_then(|status| status.server_version.as_deref()),
                hello: handshake,
                maintenance: maintenance.filter(|data| {
                    remote.is_some()
                        || data.update.installation == Some(DaemonInstallation::AppBundled)
                }),
                bundled_here: id == LOCAL && cfg!(any(target_os = "macos", windows)),
                agent_updates: handshake
                    .is_some_and(|h| h.update.agent_update && !h.update.agent_update_denied),
                daemon_updates: handshake.is_some_and(|h| !h.update.daemon_update_denied),
                daemon_update: store.env().daemon_update(),
                desktop_update: Some(store.env().desktop_update()),
                agents: store.env().agents(),
                running: if connection == Connection::DaemonUpdateRequired {
                    0
                } else {
                    store
                        .env()
                        .threads()
                        .filter(|thread| !thread.archived && store.status(thread).is_busy())
                        .count() as u32
                },
            }
        })
        .collect::<Vec<_>>();
    core::plan(
        VERSION,
        fleet.channel,
        fleet.app.clone(),
        fleet.release.as_ref(),
        &machines,
    )
}

fn connected(state: &State, id: &str) -> bool {
    state
        .slots
        .get(id)
        .is_some_and(|live| live.link == Link::Online)
}

fn handshake(env: &str) -> Handshake {
    STATE.with_borrow(|state| {
        let live = state.slots.get(env);
        Handshake {
            epoch: live
                .and_then(|live| live.remote.as_ref())
                .map_or(state.primary_epoch, |remote| remote.status.connection_epoch),
            online: connected(state, env),
            hello: live.and_then(|live| hello(state, live)).cloned(),
        }
    })
}

fn connection_error(live: &Live) -> Option<FailureCode> {
    live.remote
        .as_ref()
        .and_then(|entry| entry.status.failure)
        .map(crate::live::remote::code)
        .or(match live.link {
            Link::Offline(reason) => crate::view::env::offline(reason).1,
            Link::Online | Link::Connecting => None,
        })
}

fn live_daemon_update(live: &Live) -> Option<&s1_protocol::update::DaemonUpdateState> {
    live.store
        .env()
        .daemon_update()
        .filter(|_| live.link == Link::Online)
}

fn live_desktop_update(live: &Live) -> Option<&DesktopUpdateState> {
    live.store
        .env()
        .desktop_update()
        .update
        .as_ref()
        .filter(|_| live.link == Link::Online)
}

fn update_percent(
    daemon: Option<&s1_protocol::update::DaemonUpdateState>,
    desktop: Option<&DesktopUpdateState>,
) -> Option<u32> {
    daemon
        .and_then(|update| update.progress_percent)
        .or_else(|| desktop.and_then(|update| update.progress_percent))
        .map(u32::from)
}

fn machine_update_result(
    row: Option<&core::MachineRun>,
    daemon: Option<&s1_protocol::update::DaemonUpdateState>,
    desktop: Option<&DesktopUpdateState>,
) -> (Option<Progress>, Option<Problem>) {
    let desktop_progress = desktop
        .map(core::observed_desktop_progress)
        .filter(|progress| progress.active() || row.is_none_or(|row| !row.progress.active()));
    let progress = row
        .and_then(|row| row.daemon_progress(daemon))
        .or(desktop_progress)
        .or_else(|| core::observed_daemon_progress(daemon));
    let failure = (progress == Some(Progress::Failed))
        .then(|| {
            row.and_then(|row| row.daemon_failure.clone())
                .or_else(|| {
                    desktop
                        .and_then(|update| update.failure)
                        .map(Problem::Desktop)
                })
                .or_else(|| {
                    daemon
                        .and_then(|update| update.failure.clone())
                        .map(Problem::Daemon)
                })
        })
        .flatten();
    (progress, failure)
}

fn machine_view(
    machine: core::MachinePlan,
    target: &str,
    live: Option<&Live>,
    run: Option<&Run>,
) -> UpdateMachineView {
    let env = live.map(|live| live.store.env());
    let observed = live.and_then(live_daemon_update);
    let desktop = live.and_then(live_desktop_update);
    let row = run.and_then(|run| {
        run.machines
            .iter()
            .find(|row| row.id == machine.id && row.target.is_some() && !row.superseded(observed))
    });
    let (progress, failure) = machine_update_result(row, observed, desktop);
    let retry = run.is_some_and(|run| run.phase == RunPhase::Finished)
        && row.is_some_and(|row| {
            row.retryable()
                && row.target.as_ref().is_some_and(|target| {
                    target.action != core::DaemonAction::UpdateDesktop || machine.daemon.is_some()
                })
        });
    let agents = env
        .into_iter()
        .flat_map(s1_client_core::EnvState::agents)
        .filter_map(|agent| {
            let candidate = machine
                .agents
                .iter()
                .find(|candidate| candidate.id == agent.agent_id);
            let update = agent.update.as_ref();
            if candidate.is_none() && update.is_none() {
                return None;
            }
            Some(AgentMaintenanceView {
                agent_id: agent.agent_id.clone(),
                name: agent.name.clone(),
                current: candidate
                    .and_then(|target| target.current.clone())
                    .or_else(|| agent.version.clone()),
                latest: candidate.map(|target| target.latest.clone()),
                command: candidate.and_then(|target| target.command.clone()),
                one_click: candidate.is_some_and(|target| target.one_click),
                status: update.map(|update| update.status.into()),
                progress: update.and_then(|update| update.progress.clone()),
                output: update.and_then(|update| update.output.clone()),
                failure: update
                    .and_then(|update| update.failure.clone())
                    .map(Problem::Agent)
                    .map(Into::into),
            })
        })
        .collect();
    UpdateMachineView {
        env_id: machine.id,
        label: machine.label,
        current: machine.current,
        action: machine.daemon.as_ref().map(|target| target.action.into()),
        target: machine
            .daemon
            .map(|target| target.version)
            .or_else(|| desktop.map(|update| update.target.target_version.clone()))
            .or_else(|| machine.update_available.then(|| target.to_owned())),
        skip: machine.skip.map(Into::into),
        connection_error: live.and_then(connection_error),
        channel: machine.channel.map(Into::into),
        agents,
        running: machine.running,
        mismatch: machine.mismatch,
        update_available: machine.update_available,
        progress: progress.map(Into::into),
        percent: update_percent(observed, desktop),
        started_at: row.map(|row| row.started_at as f64),
        failure: failure.map(Into::into),
        retry,
    }
}

fn updated_machines(run: &Run, desktop: bool) -> u32 {
    run.machines
        .iter()
        .filter(|row| {
            row.daemon_updated
                && row.target.as_ref().is_some_and(|target| {
                    (target.action == core::DaemonAction::UpdateDesktop) == desktop
                })
        })
        .count() as u32
}

fn run_view(state: &State, fleet: &Fleet, run: &Run) -> UpdateRunView {
    UpdateRunView {
        id: fleet.run_id,
        phase: run.phase.into(),
        machines: run
            .machines
            .iter()
            .map(|row| {
                let live = state.slots.get(&row.id);
                let observed = live.and_then(live_daemon_update);
                let desktop = live.and_then(live_desktop_update).filter(|update| {
                    row.target.as_ref().is_some_and(|target| {
                        target.action == core::DaemonAction::UpdateDesktop
                            && target.version == update.target.target_version
                    })
                });
                let progress = if row.progress == Progress::Waiting {
                    desktop
                        .map(core::observed_desktop_progress)
                        .filter(|progress| progress.active())
                        .unwrap_or_else(|| row.progress(observed))
                } else {
                    row.progress(observed)
                };
                UpdateRunMachineView {
                    env_id: row.id.clone(),
                    label: row.label.clone(),
                    progress: progress.into(),
                    started_at: row.started_at as f64,
                    percent: update_percent(observed, desktop),
                    daemon_error: row.daemon_failure.clone().map(Into::into),
                    agent_error: row
                        .agent_failures
                        .first()
                        .map(|(_, error)| error.clone().into()),
                }
            })
            .collect(),
        restart_at: run.restart_at.map(|time| time as f64),
        retry: run.phase == RunPhase::Finished
            && run.machines.iter().any(core::MachineRun::retryable),
        failed: run.failed(),
        postponed: run.postponed,
        agents_updated: run.machines.iter().map(|row| row.agents_updated).sum(),
        daemons_updated: updated_machines(run, false),
        desktops_updated: updated_machines(run, true),
        app_target: fleet.run_app_target.clone(),
        app_percent: run.app_percent.map(u32::from),
        app_error: run.app_failure.clone().map(Into::into),
        detached: fleet.detached,
        can_detach: detachable(fleet, run),
        done: run
            .machines
            .iter()
            .filter(|machine| machine.progress == Progress::Done)
            .count() as u32,
    }
}

pub fn view() -> UpdatesView {
    selected_view(Selection::Everything, None, None)
}

pub fn selected_view(selection: Selection, env: Option<&str>, agent: Option<&str>) -> UpdatesView {
    STATE.with_borrow(|state| {
        FLEET.with_borrow(|fleet| {
            let scope = selection.scope(fleet.run.as_ref());
            let mut plan = plan(state, fleet);
            if selection != Selection::Everything {
                plan = plan.select(selection, env, agent, fleet.run.as_ref());
            }
            let interrupted = plan.interrupted();
            let update_keys = plan.update_keys();
            let has_updates = !update_keys.is_empty();
            let has_agents = plan
                .machines
                .iter()
                .any(|machine| machine.agents.iter().any(|agent| agent.one_click));
            let has_daemons = plan.machines.iter().any(|machine| machine.daemon.is_some());
            let needs_confirm = plan.needs_confirmation(LOCAL);
            let loading = |flag: bool| flag && !fleet.quiet;
            let run = fleet.run.as_ref().map(|run| run_view(state, fleet, run));
            let app = plan.app;
            UpdatesView {
                app_version: plan.app_version.clone(),
                shell_version: plan.app_version,
                app_target: app.as_ref().map(|item| item.version.clone()),
                app_notes: app.as_ref().and_then(|item| item.notes.clone()),
                app_url: app
                    .as_ref()
                    .filter(|item| !item.url.is_empty())
                    .map(|item| item.url.clone()),
                app_can_install: app.as_ref().is_some_and(|item| item.can_install),
                app_kind: app.as_ref().map(|item| item.kind.into()),
                app_build: app
                    .as_ref()
                    .and_then(|item| item.build)
                    .map(|build| build as f64),
                app_shell: app.as_ref().is_some_and(|item| item.shell),
                interrupted,
                channel: plan.channel.into(),
                can_switch_channel: fleet.can_switch_channel,
                machines: plan
                    .machines
                    .into_iter()
                    .map(|machine| {
                        let live = state.slots.get(&machine.id);
                        machine_view(machine, &plan.target, live, fleet.run.as_ref())
                    })
                    .collect(),
                target: plan.target,
                run,
                has_updates,
                update_keys,
                has_agents,
                has_daemons,
                needs_confirm,
                checked_at: fleet.checked_at.map(|time| time as f64),
                loading_agents: scope.providers && loading(fleet.loading_agents),
                agent_failure: (selection == Selection::Everything)
                    .then(|| fleet.agent_failure.clone())
                    .flatten()
                    .map(Into::into),
                loading_release: scope.daemons && loading(fleet.loading_release),
                loading_app: scope.app && loading(fleet.loading_app),
                connected: state.slots.values().any(release_host),
                release_failure: scope
                    .daemons
                    .then(|| fleet.release_failure.clone())
                    .flatten()
                    .map(Into::into),
                app_failure: scope
                    .app
                    .then(|| fleet.app_failure.clone())
                    .flatten()
                    .map(Into::into),
            }
        })
    })
}

pub fn changed() {
    let arrived = arrived_hosts();
    FLEET.with_borrow(|fleet| fleet.changed.send_replace(()));
    topics::post_updates();
    for env in arrived {
        came_online(&env);
    }
}

fn arrived_hosts() -> Vec<String> {
    let hosts = STATE.with_borrow(|state| {
        state
            .slots
            .iter()
            .filter(|(_, live)| release_host(live))
            .map(|(id, live)| {
                let epoch = live
                    .remote
                    .as_ref()
                    .map_or(state.primary_epoch, |remote| remote.status.connection_epoch);
                (id.clone(), epoch)
            })
            .collect::<BTreeMap<_, _>>()
    });
    FLEET.with_borrow_mut(|fleet| {
        let arrived = hosts
            .iter()
            .filter(|(id, epoch)| fleet.hosts.get(*id) != Some(*epoch))
            .map(|(id, _)| id.clone())
            .collect();
        fleet.hosts = hosts;
        arrived
    })
}

async fn request<O: Op>(env: &str, params: &O::Params) -> Result<O::Output, s1_protocol::RpcError> {
    if !STATE.with_borrow(|state| connected(state, env)) {
        return Err(ErrorCode::Disconnected.into());
    }
    crate::live::session(env)
        .ok_or(ErrorCode::Disconnected)?
        .request::<O>(params)
        .await
}

fn release_host(live: &Live) -> bool {
    live.link == Link::Online
        || live
            .remote
            .as_ref()
            .is_some_and(|entry| entry.status.maintenance.is_some())
}

fn maintenance_session(env: &str) -> Result<SessionHandle, RpcError> {
    match crate::live::session(env) {
        Some(crate::live::Session::Network(session)) => Ok(session),
        #[cfg(target_arch = "wasm32")]
        Some(crate::live::Session::Dev(_)) => Err(ErrorCode::UpdateUnsupported.into()),
        None => Err(ErrorCode::Disconnected.into()),
    }
}

fn recovery_required(env: &str) -> bool {
    STATE.with_borrow(|state| {
        state
            .slots
            .get(env)
            .is_some_and(|live| connection(live) == Connection::DaemonUpdateRequired)
    })
}

fn problem_from_kind(kind: UpdateFailureKind) -> Problem {
    use s1_protocol::update::{AgentUpdateFailure, DaemonUpdateFailure};
    match kind {
        UpdateFailureKind::Rpc => Problem::Rpc(ErrorCode::UpdateFailed),
        UpdateFailureKind::AgentNotUpdatable => Problem::Agent(AgentUpdateFailure::NotUpdatable),
        UpdateFailureKind::InstallationChanged => {
            Problem::Agent(AgentUpdateFailure::InstallationChanged)
        }
        UpdateFailureKind::CommandFailed => {
            Problem::Agent(AgentUpdateFailure::CommandFailed { exit_code: None })
        }
        UpdateFailureKind::StillOutdated => Problem::Agent(AgentUpdateFailure::StillOutdated),
        UpdateFailureKind::Interrupted => Problem::Agent(AgentUpdateFailure::Interrupted),
        UpdateFailureKind::DesktopInterrupted => {
            Problem::Desktop(DesktopUpdateFailure::Interrupted)
        }
        UpdateFailureKind::DesktopWrongVersion => {
            Problem::Desktop(DesktopUpdateFailure::WrongVersion)
        }
        UpdateFailureKind::DesktopNotApplied => Problem::Desktop(DesktopUpdateFailure::NotApplied),
        UpdateFailureKind::DesktopUpdatesDisabled => {
            Problem::Desktop(DesktopUpdateFailure::NotSupported)
        }
        UpdateFailureKind::NotSupported => Problem::Daemon(DaemonUpdateFailure::NotSupported {
            installation: DaemonInstallation::AppBundled,
        }),
        UpdateFailureKind::NotNewer => Problem::Daemon(DaemonUpdateFailure::NotNewer),
        UpdateFailureKind::ReleaseNotFound => Problem::Daemon(DaemonUpdateFailure::ReleaseNotFound),
        UpdateFailureKind::DownloadFailed => Problem::Daemon(DaemonUpdateFailure::DownloadFailed),
        UpdateFailureKind::ChecksumMismatch => {
            Problem::Daemon(DaemonUpdateFailure::ChecksumMismatch)
        }
        UpdateFailureKind::SignatureInvalid => {
            Problem::Daemon(DaemonUpdateFailure::SignatureInvalid)
        }
        UpdateFailureKind::PreflightFailed => Problem::Daemon(DaemonUpdateFailure::PreflightFailed),
        UpdateFailureKind::DatabaseAhead => Problem::Daemon(DaemonUpdateFailure::DatabaseAhead),
        UpdateFailureKind::InsufficientDisk => {
            Problem::Daemon(DaemonUpdateFailure::InsufficientDisk)
        }
        UpdateFailureKind::AlreadyUpdating => Problem::Daemon(DaemonUpdateFailure::AlreadyUpdating),
        UpdateFailureKind::LauncherRejected => {
            Problem::Daemon(DaemonUpdateFailure::LauncherRejected)
        }
        UpdateFailureKind::RolledBack => Problem::RolledBack(None),
        UpdateFailureKind::OutcomeFailed => Problem::OutcomeFailed(None),
        UpdateFailureKind::InvalidReply => Problem::InvalidReply,
        UpdateFailureKind::WrongVersion => Problem::WrongVersion,
        UpdateFailureKind::Timeout => Problem::Timeout,
        UpdateFailureKind::CheckFailed => Problem::CheckFailed,
        UpdateFailureKind::InstallFailed => Problem::InstallFailed,
    }
}

pub fn install_app_updater(
    can_switch_channel: bool,
    upgraded_to: Option<String>,
    desktop_not_applied: Option<String>,
    driver: Callback<AppUpdateOp>,
) {
    FLEET.with_borrow_mut(|fleet| {
        fleet.can_switch_channel = can_switch_channel;
        fleet.upgraded_to = upgraded_to.filter(|value| !value.is_empty());
        fleet.app_driver = Some(driver);
        fleet.desktop_not_applied = desktop_not_applied;
    });
    changed();
    maybe_auto_restart_bundled();
    schedule_checks();
    desktop::serve();
}

fn schedule_checks() {
    let (send, mut wakes) = mpsc::unbounded();
    if FLEET.with_borrow_mut(|fleet| fleet.wake.replace(send).is_some()) {
        return;
    }
    background_update(async move {
        let mut retried = false;
        let mut delay = CHECK_INTERVAL;
        loop {
            let elapsed = nsh_core::element::timer(delay).fuse();
            futures::pin_mut!(elapsed);
            futures::select_biased! {
                woke = wakes.next() => if woke.is_none() { return },
                () = elapsed => {},
            }
            let failed = background_check().await;
            (delay, retried) = if failed && !retried {
                (CHECK_RETRY, true)
            } else {
                (CHECK_INTERVAL, false)
            };
        }
    });
}

async fn background_check() -> bool {
    check_with(Selection::Everything, true, true);
    let changes = observations(|| FLEET.with_borrow(|fleet| !checking(fleet)));
    let settled = async move {
        futures::pin_mut!(changes);
        while let Some(false) = changes.next().await {}
    }
    .fuse();
    let timeout = nsh_core::element::timer(CHECK_TIMEOUT * 2).fuse();
    futures::pin_mut!(settled, timeout);
    futures::select_biased! {
        () = settled => {},
        () = timeout => return true,
    }
    FLEET.with_borrow(|fleet| {
        fleet.app_failure.is_some()
            || fleet.release_failure.is_some()
            || fleet.agent_failure.is_some()
    })
}

fn checking(fleet: &Fleet) -> bool {
    fleet.loading_app || fleet.loading_release || fleet.loading_agents
}

fn settle(fleet: &mut Fleet) {
    if checking(fleet) {
        return;
    }
    fleet.quiet = false;
    if fleet.app_failure.is_none()
        && fleet.release_failure.is_none()
        && fleet.agent_failure.is_none()
    {
        fleet.checked_at = Some(now());
    }
}

pub fn woke() {
    FLEET.with_borrow(|fleet| {
        if let Some(wake) = &fleet.wake {
            let _queued = wake.unbounded_send(());
        }
    });
}

fn came_online(env: &str) {
    let newer = STATE.with_borrow(|state| {
        state
            .slots
            .get(env)
            .and_then(|live| hello(state, live))
            .is_some_and(|hello| core::behind(VERSION, &hello.daemon_version))
    });
    check_with(Selection::Daemons, false, true);
    if newer {
        check_with(Selection::App, false, true);
    }
}

pub fn newer_than_app(version: &str) -> bool {
    core::behind(VERSION, version)
}

pub fn set_channel(channel: UpdateChannel) -> ActionResult {
    let target: s1_protocol::update::ReleaseChannel = channel.into();
    let changed_channel = FLEET.with_borrow_mut(|fleet| {
        if busy(fleet) || fleet.loading_app && !fleet.quiet {
            return Err(ErrorCode::AlreadyExists);
        }
        if fleet.channel == target {
            return Ok(false);
        }
        fleet.channel = target;
        fleet.loading_app = false;
        fleet.loading_release = false;
        fleet.release = None;
        fleet.release_failure = None;
        fleet.app = None;
        fleet.app_failure = None;
        Ok(true)
    });
    match changed_channel {
        Ok(changed) => {
            check_with(Selection::Everything, false, !changed);
            ActionResult::ok()
        }
        Err(code) => ActionResult::failed(code),
    }
}

pub fn report_app_check(
    id: u32,
    offer: Option<AppUpdateOffer>,
    failure: Option<UpdateFailureKind>,
) {
    let (offer, failure) = match desktop::report_check(id, offer, failure) {
        Some(result) => result,
        None => return,
    };
    let current = FLEET.with_borrow_mut(|fleet| {
        if fleet.app_check != id || !fleet.loading_app {
            return false;
        }
        fleet.loading_app = false;
        match (offer, failure) {
            (_, Some(kind)) => {
                fleet.app_failure = Some(problem_from_kind(kind));
            }
            (Some(offer), None) => {
                if offer.kind == AppUpdateKind::App {
                    fleet.desktop_installable = offer.can_install;
                }
                fleet.app = Some(core::AppUpdate {
                    version: offer.version,
                    build: offer.build.map(|build| build as u64),
                    kind: offer.kind.into(),
                    notes: offer.notes,
                    url: offer.url,
                    can_install: offer.can_install,
                    shell: offer.shell,
                });
                fleet.app_failure = None;
            }
            (None, None) => {
                fleet.app = None;
                fleet.app_failure = None;
            }
        }
        settle(fleet);
        true
    });
    if current {
        changed();
    }
}

pub fn report_app_progress(id: u32, percent: Option<u32>) {
    let clamped = percent.map(|value| value.min(100) as u8);
    let local = FLEET.with_borrow_mut(|fleet| {
        let Some(op) = fleet.pending_app_ops.get(&id) else {
            return false;
        };
        if let Some(progress) = &op.progress {
            progress.send_if_modified(|current| {
                if *current == clamped {
                    return false;
                }
                *current = clamped;
                true
            });
            return false;
        }
        if let Some(run) = &mut fleet.run {
            run.apply(Event::AppProgress(clamped), now());
        }
        true
    });
    if local {
        changed();
    }
}

pub fn finish_app_op(id: u32, ok: bool, failure: Option<UpdateFailureKind>) {
    let waiter = FLEET.with_borrow_mut(|fleet| fleet.pending_app_ops.remove(&id));
    if let Some(op) = waiter {
        let result = if ok {
            Ok(())
        } else {
            Err(problem_from_kind(
                failure.unwrap_or(UpdateFailureKind::DownloadFailed),
            ))
        };
        let _ = op.finish.send(result);
    }
}

fn dispatch_app_check(channel: s1_protocol::update::ReleaseChannel) {
    let driver = FLEET.with_borrow_mut(|fleet| {
        let driver = fleet.app_driver.clone()?;
        fleet.app_op_id = fleet.app_op_id.wrapping_add(1);
        Some((driver, fleet.app_op_id))
    });
    if let Some((driver, id)) = driver {
        FLEET.with_borrow_mut(|fleet| fleet.app_check = id);
        changed();
        driver.post(AppUpdateOp {
            id,
            op: AppUpdateOpKind::Check,
            channel: channel.into(),
            kind: None,
            release_version: None,
            desktop: false,
        });
        background_update(async move {
            nsh_core::element::timer(CHECK_TIMEOUT).await;
            let late = FLEET.with_borrow(|fleet| fleet.loading_app && fleet.app_check == id);
            if late {
                report_app_check(id, None, Some(UpdateFailureKind::Timeout));
            }
        });
    } else {
        FLEET.with_borrow_mut(|fleet| {
            fleet.loading_app = false;
            settle(fleet);
        });
        changed();
    }
}

pub fn maybe_auto_restart_bundled() {
    if !cfg!(any(target_os = "macos", windows)) {
        return;
    }
    let key = STATE.with_borrow(|state| {
        let live = state.slots.get(LOCAL)?;
        let conn = connection(live);
        let handshake = hello(state, live);
        let mismatch = maintenance(state, live);
        let (daemon_version, installation) = if conn == Connection::DaemonUpdateRequired {
            let data = mismatch?;
            (data.daemon_version.as_str(), data.update.installation)
        } else {
            let h = handshake?;
            (h.daemon_version.as_str(), h.update.installation)
        };
        let running = if conn == Connection::DaemonUpdateRequired {
            0
        } else {
            live.store
                .env()
                .threads()
                .filter(|thread| !thread.archived && live.store.status(thread).is_busy())
                .count() as u32
        };
        FLEET.with_borrow(|fleet| {
            if busy(fleet) {
                return None;
            }
            if !core::should_auto_restart_bundled(
                VERSION,
                daemon_version,
                installation,
                conn,
                running,
                fleet.upgraded_to.as_deref(),
            ) {
                return None;
            }
            let key = format!("{VERSION}:{daemon_version}");
            (fleet.auto_restarted.as_deref() != Some(key.as_str())).then_some(key)
        })
    });
    let Some(key) = key else {
        return;
    };
    FLEET.with_borrow_mut(|fleet| {
        fleet.auto_restarted = Some(key);
        fleet.upgraded_to = None;
    });
    background_update(async move {
        if let Err(error) = core::UpdateHost::restart(&Host, LOCAL).await {
            eprintln!("bundled daemon auto-restart failed: {error}");
        }
    });
}

fn refresh_providers() {
    if FLEET.with_borrow_mut(|fleet| std::mem::replace(&mut fleet.loading_agents, true)) {
        return;
    }
    let ids = STATE.with_borrow(|state| {
        state
            .slots
            .iter()
            .filter(|(_, live)| {
                live.link == Link::Online
                    && hello(state, live).is_some_and(|hello| !hello.update.agent_update_denied)
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    });
    changed();
    background_update(async move {
        let refreshed = join_all(ids.iter().map(|id| async move {
            request::<AgentRefresh>(id, &Default::default())
                .await
                .map_err(|error| {
                    eprintln!("agent update check failed for {id}: {}", error.code);
                    Problem::from(error)
                })
        }))
        .fuse();
        let timeout = nsh_core::element::timer(CHECK_TIMEOUT).fuse();
        futures::pin_mut!(refreshed, timeout);
        let failure = futures::select_biased! {
            results = refreshed => results.into_iter().find_map(Result::err),
            () = timeout => Some(Problem::Timeout),
        };
        FLEET.with_borrow_mut(|fleet| {
            fleet.loading_agents = false;
            fleet.agent_failure = failure;
            settle(fleet);
        });
        changed();
    });
}

pub fn check(selection: Selection, refresh_agents: bool) {
    check_with(selection, refresh_agents, false);
}

fn check_with(selection: Selection, refresh_agents: bool, quiet: bool) {
    if FLEET.with_borrow(busy) {
        return;
    }
    FLEET.with_borrow_mut(|fleet| {
        fleet.quiet = if checking(fleet) {
            fleet.quiet && quiet
        } else {
            quiet
        };
    });
    if refresh_agents && selection == Selection::Everything {
        refresh_providers();
    }
    let (channel, app, release) = FLEET.with_borrow_mut(|fleet| {
        let scope = selection.scope(fleet.run.as_ref());
        let app = scope.app && fleet.can_switch_channel && !fleet.loading_app;
        if app {
            fleet.loading_app = true;
        }
        let release = scope.daemons && !std::mem::replace(&mut fleet.loading_release, true);
        (fleet.channel, app, release)
    });
    if app {
        dispatch_app_check(channel);
    }
    if release {
        check_daemons(channel);
    } else {
        changed();
    }
}

fn finish_release(active_channel: ReleaseChannel, result: Result<Option<DaemonRelease>, Problem>) {
    FLEET.with_borrow_mut(|fleet| {
        if fleet.channel != active_channel {
            return;
        }
        fleet.loading_release = false;
        match result {
            Ok(release) => {
                fleet.release = release;
                fleet.release_failure = None;
            }
            Err(error) => fleet.release_failure = Some(error),
        }
        settle(fleet);
    });
    changed();
}

fn check_daemons(active_channel: ReleaseChannel) {
    let mut hosts = STATE.with_borrow(|state| {
        state
            .slots
            .iter()
            .filter(|(_, live)| release_host(live))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    });
    hosts.sort_by_key(|id| (recovery_required(id), id != LOCAL));
    if hosts.is_empty() {
        finish_release(active_channel, Ok(None));
        return;
    }
    changed();
    background_update(async move {
        let query = core::check_release(hosts, |id| async move {
            let epoch = handshake(&id).epoch;
            let params = DaemonReleaseQuery {
                channel: active_channel,
            };
            let release = if recovery_required(&id) {
                maintenance_session(&id)?
                    .maintenance_release(&params)
                    .await?
            } else {
                request::<DaemonReleaseGet>(&id, &params).await?
            };
            if handshake(&id).epoch != epoch {
                return Err(ErrorCode::Disconnected.into());
            }
            Ok(release)
        })
        .fuse();
        let timeout = nsh_core::element::timer(CHECK_TIMEOUT).fuse();
        futures::pin_mut!(query, timeout);
        let result = futures::select_biased! {
            result = query => result,
            () = timeout => Err(Problem::Timeout),
        };
        finish_release(active_channel, result);
    });
}

fn busy(fleet: &Fleet) -> bool {
    fleet.desktop_job
        || fleet
            .run
            .as_ref()
            .is_some_and(|run| run.phase != RunPhase::Finished)
}

pub fn start(
    selection: UpdateSelection,
    env: Option<String>,
    agent: Option<String>,
    keys: &[String],
    interrupted: u32,
) -> ActionResult {
    let selection = Selection::from(selection);
    let selected = STATE.with_borrow(|state| {
        FLEET.with_borrow(|fleet| {
            let scope = selection.scope(fleet.run.as_ref());
            let loading = !fleet.quiet
                && (scope.app && fleet.loading_app
                    || scope.daemons && fleet.loading_release
                    || scope.providers && fleet.loading_agents);
            if busy(fleet) || loading {
                return Err(ErrorCode::AlreadyExists);
            }
            let plan = plan(state, fleet).select(
                selection,
                env.as_deref(),
                agent.as_deref(),
                fleet.run.as_ref(),
            );
            if keys.is_empty() || plan.update_keys() != keys || plan.interrupted() > interrupted {
                return Err(ErrorCode::UpdateUnsupported);
            }
            Ok(plan)
        })
    });
    let plan = match selected {
        Ok(plan) => plan,
        Err(code) => return ActionResult::failed(code),
    };
    FLEET.with_borrow_mut(|fleet| {
        fleet.run_id = fleet.run_id.wrapping_add(1);
        fleet.detached = false;
        fleet.run_app_target = plan
            .app
            .as_ref()
            .filter(|app| app.can_install)
            .map(|app| app.version.clone());
        fleet.run = Some(Run::new(&plan, now()));
    });
    changed();
    background_update(async move { core::execute(&Host, &plan).await });
    ActionResult::ok()
}

pub fn retry(env: Option<String>) -> ActionResult {
    let targets = FLEET.with_borrow_mut(|fleet| {
        if busy(fleet) {
            return None;
        }
        let run = fleet.run.as_mut()?;
        if run.machines.iter().any(|row| {
            row.retryable()
                && env.as_deref().is_none_or(|id| id == row.id)
                && row
                    .target
                    .as_ref()
                    .is_some_and(|target| target.action == core::DaemonAction::UpdateDesktop)
        }) {
            return None;
        }
        let targets = run.retry(now(), env.as_deref());
        if targets.is_empty() {
            return None;
        }
        fleet.run_id = fleet.run_id.wrapping_add(1);
        fleet.run_app_target = None;
        Some(targets)
    });
    let Some(targets) = targets else {
        return ActionResult::failed(ErrorCode::UpdateUnsupported);
    };
    changed();
    background_update(async move {
        let borrowed = targets
            .iter()
            .map(|(id, target)| (id.as_str(), target))
            .collect::<Vec<_>>();
        core::retry_daemons(&Host, &borrowed).await;
    });
    ActionResult::ok()
}

pub fn dismiss() {
    FLEET.with_borrow_mut(|fleet| {
        if !busy(fleet) {
            fleet.run = None;
            fleet.run_app_target = None;
        }
    });
    changed();
}

fn detachable(fleet: &Fleet, run: &Run) -> bool {
    let waiting = |machine: &&core::MachineRun| machine.progress == Progress::Agents;
    run.phase == RunPhase::Updating
        && fleet.run_app_target.is_none()
        && run.machines.iter().any(|machine| waiting(&machine))
        && run
            .machines
            .iter()
            .filter(waiting)
            .all(|machine| machine.target.is_none())
}

pub fn detach() {
    FLEET.with_borrow_mut(|fleet| {
        let allowed = fleet.run.as_ref().is_some_and(|run| detachable(fleet, run));
        fleet.detached |= allowed;
    });
    changed();
}

pub fn later() {
    if let Some(later) = FLEET.with_borrow_mut(|fleet| fleet.later.take()) {
        let _ = later.send(());
    }
}

fn background_update(task: impl Future<Output = ()> + 'static) {
    nsh_core::element::Owner::detached().run(|| spawn(task));
}

fn agent_observation(env: &str, id: &str) -> core::AgentObservation {
    let connection = handshake(env);
    STATE.with_borrow(|state| {
        let live = state.slots.get(env);
        let enabled = live.is_some_and(|live| {
            live.remote
                .as_ref()
                .is_none_or(|remote| remote.status.preferences.enabled)
        });
        let agent = live.and_then(|live| {
            live.store
                .env()
                .agents()
                .iter()
                .find(|row| row.agent_id == id)
        });
        core::AgentObservation::from_snapshot(connection.epoch, connection.online, enabled, agent)
    })
}

fn observations<T>(read: impl Fn() -> T) -> impl futures::Stream<Item = T> {
    use futures::StreamExt;
    let watch = FLEET.with_borrow(|fleet| fleet.changed.subscribe());
    let current = stream::once(std::future::ready(read()));
    let changes = stream::unfold((watch, read), |(mut watch, read)| async {
        watch.changed().await.ok()?;
        Some((read(), (watch, read)))
    });
    current.chain(changes)
}

async fn until_detached() {
    let changes = observations(|| FLEET.with_borrow(|fleet| fleet.detached));
    futures::pin_mut!(changes);
    while let Some(detached) = changes.next().await {
        if detached {
            return;
        }
    }
    std::future::pending::<()>().await;
}

struct Host;

impl core::UpdateHost for Host {
    async fn agent(&self, env: &str, id: &str) -> Result<AgentUpdateResult, ErrorCode> {
        request::<AgentUpdate>(
            env,
            &AgentUpdateParams {
                agent_id: id.to_owned(),
            },
        )
        .await
        .map_err(|error| error.code)
    }

    fn agent_observation(&self, env: &str, id: &str) -> core::AgentObservation {
        agent_observation(env, id)
    }

    async fn wait_agent(
        &self,
        env: &str,
        id: &str,
        previous: core::AgentObservation,
    ) -> Result<bool, Problem> {
        let finished =
            core::wait_for_agent(observations(|| agent_observation(env, id)), &previous).fuse();
        let detached = until_detached().fuse();
        futures::pin_mut!(finished, detached);
        futures::select_biased! {
            result = finished => result,
            () = detached => Ok(false),
        }
    }

    async fn daemon(
        &self,
        env: &str,
        params: DaemonUpdateParams,
    ) -> Result<DaemonUpdateAccepted, Problem> {
        if recovery_required(env) {
            maintenance_session(env)?.maintenance_update(&params).await
        } else {
            request::<DaemonUpdate>(env, &params).await
        }
        .map_err(Problem::from)
    }

    async fn prepare_desktop(
        &self,
        env: &str,
        target: DesktopUpdateTarget,
    ) -> Result<DesktopUpdateId, Problem> {
        desktop::prepare(env, target).await
    }

    async fn commit_desktop(
        &self,
        env: &str,
        update: DesktopUpdateId,
        target: &str,
    ) -> Result<(), Problem> {
        desktop::commit(env, update, target).await
    }

    async fn restart(&self, env: &str) -> Result<(), ErrorCode> {
        if recovery_required(env) {
            maintenance_session(env)
                .map_err(|error| error.code)?
                .maintenance_restart()
                .await
        } else {
            request::<DaemonRestart>(env, &Empty {}).await.map(|_| ())
        }
        .map_err(|error| error.code)
    }

    fn handshake(&self, env: &str) -> Handshake {
        handshake(env)
    }

    async fn wait(
        &self,
        env: &str,
        epoch: u64,
        target: &str,
        update_id: Option<&str>,
    ) -> Result<(), Problem> {
        core::wait_for_restart(
            observations(|| handshake(env)),
            nsh_core::element::timer(core::RECONNECT_TIMEOUT),
            epoch,
            target,
            update_id,
        )
        .await
    }

    fn event(&self, event: Event<'_>) {
        let finished = matches!(event, Event::Finished(_));
        FLEET.with_borrow_mut(|fleet| {
            if let Some(run) = &mut fleet.run {
                run.apply(event, now());
            }
        });
        changed();
        if finished {
            check_with(Selection::Everything, false, true);
        }
    }

    async fn restart_now(&self) -> bool {
        let (send, receive) = oneshot::channel();
        FLEET.with_borrow_mut(|fleet| fleet.later = Some(send));
        let elapsed = nsh_core::element::timer(core::RESTART_DELAY).fuse();
        futures::pin_mut!(elapsed);
        let restart = futures::select_biased! {
            _later = receive.fuse() => false,
            () = elapsed => true,
        };
        FLEET.with_borrow_mut(|fleet| fleet.later = None);
        restart
    }

    async fn download_app(&self, app: &core::AppUpdate) -> Result<(), Problem> {
        run_app_op(AppUpdateOpKind::Download, app).await
    }

    async fn install_app(&self, app: &core::AppUpdate) -> Result<(), Problem> {
        run_app_op(AppUpdateOpKind::Install, app).await
    }
}

struct PendingAppOp {
    finish: oneshot::Sender<Result<(), Problem>>,
    progress: Option<watch::Sender<Option<u8>>>,
}

async fn run_app_op(op: AppUpdateOpKind, app: &core::AppUpdate) -> Result<(), Problem> {
    let channel = FLEET.with_borrow(|fleet| fleet.channel);
    let (_, reply) = dispatch_app_op(op, &app.version, app.kind.into(), channel, false, None)?;
    reply.await.unwrap_or(Err(Problem::InvalidReply))
}

type AppOpReply = oneshot::Receiver<Result<(), Problem>>;

fn dispatch_app_op(
    op: AppUpdateOpKind,
    version: &str,
    kind: AppUpdateKind,
    channel: ReleaseChannel,
    desktop: bool,
    progress: Option<watch::Sender<Option<u8>>>,
) -> Result<(u32, AppOpReply), Problem> {
    let (finish, receive) = oneshot::channel();
    let (driver, id) = FLEET.with_borrow_mut(|fleet| {
        let driver = fleet
            .app_driver
            .clone()
            .ok_or(Problem::Rpc(ErrorCode::UpdateUnsupported))?;
        fleet.app_op_id = fleet.app_op_id.wrapping_add(1);
        let id = fleet.app_op_id;
        fleet
            .pending_app_ops
            .insert(id, PendingAppOp { finish, progress });
        Ok::<_, Problem>((driver, id))
    })?;
    driver.post(AppUpdateOp {
        id,
        op,
        channel: channel.into(),
        kind: Some(kind),
        release_version: Some(version.to_owned()),
        desktop,
    });
    Ok((id, receive))
}

#[cfg(test)]
mod tests;
