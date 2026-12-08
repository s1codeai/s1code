use std::cell::RefCell;

use futures::{FutureExt, channel::oneshot, future::join_all, stream};
use nsh_core::prelude::*;
use s1_client_core::{
    Link, OfflineReason,
    net::{SessionHandle, remote::Failure},
    updates::{self as core, Connection, Event, Handshake, Plan, Problem, Progress, Run, RunPhase},
};
use s1_protocol::{
    ErrorCode, Op, PROTOCOL_VERSION, RpcError,
    ops::{AgentRefresh, AgentUpdate, DaemonReleaseGet, DaemonRestart, DaemonUpdate, Empty},
    update::{
        AgentUpdateFailure, AgentUpdateParams, AgentUpdateResult, DaemonInstallation,
        DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted, DaemonUpdateFailure,
        DaemonUpdateParams, ProtocolMismatchData, RollbackReason,
    },
};
use tokio::sync::watch;

use crate::{
    bridge::ActionResult,
    codes::{
        AgentMaintenanceStatus, FailureCode, UpdateChannel, UpdateDaemonAction, UpdateProgress,
        UpdateRunPhase, UpdateSelection, UpdateSkip,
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

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdateRunView {
    pub id: u32,
    pub phase: UpdateRunPhase,
    pub machines: Vec<UpdateRunMachineView>,
    pub restart_at: Option<f64>,
    pub retry: bool,
    pub failed: bool,
    pub done: u32,
    pub agents_updated: u32,
    pub daemons_updated: u32,
    pub app_error: Option<UpdateFailureView>,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct UpdatesView {
    pub app_version: String,
    pub app_target: Option<String>,
    pub channel: UpdateChannel,
    pub target: String,
    pub machines: Vec<UpdateMachineView>,
    pub run: Option<UpdateRunView>,
    pub has_updates: bool,
    pub has_agents: bool,
    pub has_daemons: bool,
    pub loading_release: bool,
    pub connected: bool,
    pub release_failure: Option<UpdateFailureView>,
}

struct Fleet {
    release: Option<DaemonRelease>,
    loading_release: bool,
    run: Option<Run>,
    run_id: u32,
    release_failure: Option<Problem>,
    changed: watch::Sender<()>,
    later: Option<oneshot::Sender<()>>,
}

impl Default for Fleet {
    fn default() -> Self {
        Self {
            release: None,
            loading_release: false,
            run: None,
            run_id: 0,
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

fn connection(live: &Live, maintenance: Option<&ProtocolMismatchData>) -> Connection {
    let remote = live.remote.as_ref().map(|entry| &entry.status);
    if remote.is_some_and(|status| !status.preferences.enabled) {
        return Connection::TurnedOff;
    }
    if let Some(connection) = maintenance.and_then(|data| {
        Connection::incompatible(PROTOCOL_VERSION.major, data.protocol_version.major)
    }) {
        return connection;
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
            let connection = connection(live, maintenance);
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
                bundled_here: id == LOCAL && cfg!(target_os = "macos"),
                agent_updates: handshake
                    .is_some_and(|h| h.update.agent_update && !h.update.agent_update_denied),
                daemon_updates: handshake.is_some_and(|h| !h.update.daemon_update_denied),
                daemon_update: store.env().daemon_update(),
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
    core::plan(VERSION, None, fleet.release.as_ref(), &machines)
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
            Link::Offline(OfflineReason::Rejected(code)) => Some(code.into()),
            Link::Online
            | Link::Connecting
            | Link::Offline(
                OfflineReason::Disconnected
                | OfflineReason::DaemonUnreachable
                | OfflineReason::DaemonMissing
                | OfflineReason::DaemonStartFailed
                | OfflineReason::DaemonStartTimeout,
            ) => None,
        })
}

fn live_daemon_update(live: &Live) -> Option<&s1_protocol::update::DaemonUpdateState> {
    live.store
        .env()
        .daemon_update()
        .filter(|_| live.link == Link::Online)
}

fn machine_view(
    machine: core::MachinePlan,
    target: &str,
    live: Option<&Live>,
    run: Option<&Run>,
) -> UpdateMachineView {
    let env = live.map(|live| live.store.env());
    let observed = live.and_then(live_daemon_update);
    let row = run.and_then(|run| {
        run.machines
            .iter()
            .find(|row| row.id == machine.id && row.target.is_some() && !row.superseded(observed))
    });
    let progress = row.map_or_else(
        || core::observed_daemon_progress(observed),
        |row| row.daemon_progress(observed),
    );
    let failure = if progress == Some(Progress::Failed) {
        row.and_then(|row| row.daemon_failure.clone()).or_else(|| {
            observed
                .and_then(|update| update.failure.clone())
                .map(Problem::Daemon)
        })
    } else {
        None
    };
    let retry = run.is_some_and(|run| run.phase == RunPhase::Finished)
        && row.is_some_and(core::MachineRun::retryable);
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
            .or_else(|| machine.update_available.then(|| target.to_owned())),
        skip: machine.skip.map(Into::into),
        connection_error: live.and_then(connection_error),
        channel: machine.channel.map(Into::into),
        agents,
        running: machine.running,
        mismatch: machine.mismatch,
        update_available: machine.update_available,
        progress: progress.map(Into::into),
        percent: observed
            .and_then(|update| update.progress_percent)
            .map(u32::from),
        started_at: row.map(|row| row.started_at as f64),
        failure: failure.map(Into::into),
        retry,
    }
}

pub fn view() -> UpdatesView {
    STATE.with_borrow(|state| {
        FLEET.with_borrow(|fleet| {
            let plan = plan(state, fleet);
            let has_updates = plan.has_updates();
            let has_agents = plan
                .machines
                .iter()
                .any(|machine| machine.agents.iter().any(|agent| agent.one_click));
            let has_daemons = plan.machines.iter().any(|machine| machine.daemon.is_some());
            let run = fleet.run.as_ref().map(|run| UpdateRunView {
                id: fleet.run_id,
                phase: run.phase.into(),
                machines: run
                    .machines
                    .iter()
                    .map(|row| {
                        let observed = state.slots.get(&row.id).and_then(live_daemon_update);
                        UpdateRunMachineView {
                            env_id: row.id.clone(),
                            label: row.label.clone(),
                            progress: row.progress(observed).into(),
                            started_at: row.started_at as f64,
                            percent: observed
                                .and_then(|update| update.progress_percent)
                                .map(u32::from),
                            daemon_error: row.daemon_failure.clone().map(Into::into),
                            agent_error: row.agent_failure.clone().map(Into::into),
                        }
                    })
                    .collect(),
                restart_at: run.restart_at.map(|time| time as f64),
                retry: run.phase == RunPhase::Finished
                    && run.machines.iter().any(core::MachineRun::retryable),
                failed: run.failed(),
                agents_updated: run.machines.iter().map(|row| row.agents_updated).sum(),
                daemons_updated: run.machines.iter().filter(|row| row.daemon_updated).count()
                    as u32,
                app_error: run.app_failure.clone().map(Into::into),
                done: run
                    .machines
                    .iter()
                    .filter(|machine| machine.progress == Progress::Done)
                    .count() as u32,
            });
            UpdatesView {
                app_version: plan.app_version,
                app_target: plan.app.map(|app| app.version),
                channel: plan.channel.into(),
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
                has_agents,
                has_daemons,
                loading_release: fleet.loading_release,
                connected: state.slots.values().any(release_host),
                release_failure: fleet.release_failure.clone().map(Into::into),
            }
        })
    })
}

pub fn changed() {
    FLEET.with_borrow(|fleet| fleet.changed.send_replace(()));
    topics::post_updates();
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
        state.slots.get(env).is_some_and(|live| {
            connection(live, maintenance(state, live)) == Connection::DaemonUpdateRequired
        })
    })
}

pub fn check(refresh_agents: bool) {
    if refresh_agents {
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
        background_update(async move {
            join_all(ids.iter().map(|id| async move {
                if let Err(error) = request::<AgentRefresh>(id, &Empty {}).await {
                    eprintln!("agent update check failed for {id}: {}", error.code);
                }
            }))
            .await;
        });
    }
    if FLEET.with_borrow_mut(|fleet| std::mem::replace(&mut fleet.loading_release, true)) {
        return;
    }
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
        FLEET.with_borrow_mut(|fleet| fleet.loading_release = false);
        changed();
        return;
    }
    changed();
    background_update(async move {
        let result = core::check_release(hosts, |id| async move {
            let epoch = handshake(&id).epoch;
            let params = DaemonReleaseQuery {
                channel: core::channel(VERSION),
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
        .await;
        FLEET.with_borrow_mut(|fleet| {
            fleet.loading_release = false;
            match result {
                Ok(release) => {
                    fleet.release = release;
                    fleet.release_failure = None;
                }
                Err(error) => fleet.release_failure = Some(error),
            }
        });
        changed();
    });
}

fn busy(fleet: &Fleet) -> bool {
    fleet
        .run
        .as_ref()
        .is_some_and(|run| run.phase != RunPhase::Finished)
}

pub fn start(
    selection: UpdateSelection,
    env: Option<String>,
    agent: Option<String>,
) -> ActionResult {
    let selected = STATE.with_borrow(|state| {
        FLEET.with_borrow(|fleet| {
            if busy(fleet) {
                return Err(ErrorCode::AlreadyExists);
            }
            let plan =
                plan(state, fleet).select(selection.into(), env.as_deref(), agent.as_deref());
            if !plan.has_updates() {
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
        fleet.run = Some(Run::new(&plan, now()));
    });
    changed();
    background_update(async move { core::execute(&Host, &plan).await });
    ActionResult::ok()
}

pub fn retry(env: Option<String>) -> ActionResult {
    let targets = FLEET.with_borrow_mut(|fleet| {
        let run = fleet.run.as_mut()?;
        let targets = run.retry(now(), env.as_deref());
        if targets.is_empty() {
            return None;
        }
        fleet.run_id = fleet.run_id.wrapping_add(1);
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
        }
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
        core::wait_for_agent(observations(|| agent_observation(env, id)), &previous).await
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
        FLEET.with_borrow_mut(|fleet| {
            if let Some(run) = &mut fleet.run {
                run.apply(event, now());
            }
        });
        changed();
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
}
