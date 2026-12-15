use std::{future::Future, time::Duration};

use futures::{
    FutureExt, Stream, StreamExt, channel::oneshot, future::join_all, pin_mut, select_biased,
};
use s1_protocol::{
    ErrorCode,
    ops::HelloResult,
    update::{
        AgentUpdateFailure, AgentUpdateResult, AgentUpdateState, AgentUpdateStatus,
        DaemonUpdateAccepted, DaemonUpdateFailure, DaemonUpdateParams, DaemonUpdatePhase,
        DaemonUpdateState, DesktopUpdateFailure, DesktopUpdateId, DesktopUpdateTarget,
        RollbackReason, UpdateOutcomeStatus,
    },
};

use super::{AppUpdate, DaemonAction, DaemonTarget, MachinePlan, Plan};

pub const RECONNECT_TIMEOUT: Duration = Duration::from_secs(32 * 60);
pub const RESTART_DELAY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    Rpc(ErrorCode),
    Agent(AgentUpdateFailure),
    Daemon(DaemonUpdateFailure),
    Desktop(DesktopUpdateFailure),
    RolledBack(Option<RollbackReason>),
    OutcomeFailed(Option<RollbackReason>),
    InvalidReply,
    WrongVersion,
    Timeout,
    CheckFailed,
    InstallFailed,
}

impl From<s1_protocol::RpcError> for Problem {
    fn from(mut error: s1_protocol::RpcError) -> Self {
        if matches!(
            error.code,
            ErrorCode::UpdateFailed | ErrorCode::UpdateUnsupported
        ) && let Some(failure) = error.params.remove("failure")
        {
            return serde_json::from_value(failure).map_or(Self::InvalidReply, Self::Daemon);
        }
        if error.code == ErrorCode::UpdateFailed
            && let Some(failure) = error.params.remove("desktop_failure")
        {
            return serde_json::from_value(failure).map_or(Self::InvalidReply, Self::Desktop);
        }
        Self::Rpc(error.code)
    }
}

pub async fn check_release<T, F>(
    hosts: impl IntoIterator<Item = T>,
    query: impl Fn(T) -> F,
) -> Result<Option<s1_protocol::update::DaemonRelease>, Problem>
where
    F: Future<Output = Result<Option<s1_protocol::update::DaemonRelease>, s1_protocol::RpcError>>,
{
    let mut result = Err(Problem::Rpc(ErrorCode::Disconnected));
    for host in hosts {
        match query(host).await {
            Ok(Some(release)) => return Ok(Some(release)),
            Ok(None) => result = Ok(None),
            Err(error) => result = result.map_err(|_| Problem::from(error)),
        }
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Agents,
    Waiting,
    Downloading,
    Restarting,
    Done,
    Failed,
}

impl Progress {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Agents | Self::Waiting | Self::Downloading | Self::Restarting
        )
    }
}

#[derive(Clone, Debug)]
pub struct MachineRun {
    pub id: String,
    pub label: String,
    pub target: Option<DaemonTarget>,
    pub started_at: i64,
    pub progress: Progress,
    pub agents_updated: u32,
    pub agent_failures: Vec<(String, Problem)>,
    pub daemon_updated: bool,
    pub daemon_failure: Option<Problem>,
}

impl MachineRun {
    fn matching<'a>(
        &self,
        observed: Option<&'a DaemonUpdateState>,
    ) -> Option<&'a DaemonUpdateState> {
        observed.filter(|state| {
            self.target
                .as_ref()
                .is_some_and(|target| state.target_version == target.version)
        })
    }

    pub fn superseded(&self, observed: Option<&DaemonUpdateState>) -> bool {
        !self.progress.active()
            && observed.is_some()
            && (self.matching(observed).is_none()
                || observed_daemon_progress(observed).is_some_and(Progress::active))
    }

    pub fn progress(&self, observed: Option<&DaemonUpdateState>) -> Progress {
        let matching = self.matching(observed);
        if self.progress == Progress::Waiting
            && let Some(progress) =
                observed_daemon_progress(matching).filter(|progress| progress.active())
        {
            return progress;
        }
        self.progress
    }

    pub fn daemon_progress(&self, observed: Option<&DaemonUpdateState>) -> Option<Progress> {
        self.target.as_ref()?;
        if self.superseded(observed) {
            return observed_daemon_progress(observed);
        }
        match self.progress {
            Progress::Done | Progress::Failed => Some(if self.daemon_failure.is_some() {
                Progress::Failed
            } else {
                Progress::Done
            }),
            Progress::Agents | Progress::Waiting => {
                observed_daemon_progress(self.matching(observed))
                    .filter(|progress| progress.active())
            }
            Progress::Downloading | Progress::Restarting => Some(self.progress),
        }
    }

    pub fn retryable(&self) -> bool {
        self.target.is_some() && self.daemon_failure.is_some()
    }
}

pub fn observed_daemon_progress(observed: Option<&DaemonUpdateState>) -> Option<Progress> {
    match observed?.phase {
        DaemonUpdatePhase::Downloading
        | DaemonUpdatePhase::Preflight
        | DaemonUpdatePhase::Verifying => Some(Progress::Downloading),
        DaemonUpdatePhase::Restarting => Some(Progress::Restarting),
        DaemonUpdatePhase::Failed => Some(Progress::Failed),
        DaemonUpdatePhase::Staged => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunPhase {
    Updating,
    Countdown,
    Installing,
    Finished,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub phase: RunPhase,
    pub restart_at: Option<i64>,
    pub machines: Vec<MachineRun>,
    pub app_percent: Option<u8>,
    pub postponed: bool,
    pub app_failure: Option<Problem>,
}

pub enum Event<'a> {
    Progress(&'a str, Progress),
    AgentsFinished(&'a str, u32, Vec<(String, Problem)>),
    DaemonFinished(&'a str, Result<bool, Problem>),
    AppProgress(Option<u8>),
    Countdown,
    Installing,
    Postponed,
    Finished(Option<Problem>),
}

impl Run {
    pub fn new(plan: &Plan, now: i64) -> Self {
        Self {
            phase: RunPhase::Updating,
            restart_at: None,
            machines: plan
                .machines
                .iter()
                .filter(|machine| machine.actionable())
                .map(|machine| MachineRun {
                    id: machine.id.clone(),
                    label: machine.label.clone(),
                    target: machine.daemon.clone(),
                    started_at: now,
                    progress: if machine.agents.iter().any(|agent| agent.one_click) {
                        Progress::Agents
                    } else {
                        Progress::Waiting
                    },
                    agents_updated: 0,
                    agent_failures: Vec::new(),
                    daemon_updated: false,
                    daemon_failure: None,
                })
                .collect(),
            app_percent: None,
            postponed: false,
            app_failure: None,
        }
    }

    pub fn apply(&mut self, event: Event<'_>, now: i64) {
        match event {
            Event::Progress(id, progress) => {
                if let Some(machine) = self.machine_mut(id) {
                    if machine.progress != progress {
                        machine.started_at = now;
                    }
                    machine.progress = progress;
                }
            }
            Event::AgentsFinished(id, updated, failure) => {
                if let Some(machine) = self.machine_mut(id) {
                    machine.agents_updated = updated;
                    machine.agent_failures = failure;
                    machine.progress = if machine.target.is_some() {
                        Progress::Waiting
                    } else {
                        settled(machine)
                    };
                    machine.started_at = now;
                }
            }
            Event::DaemonFinished(id, result) => {
                if let Some(machine) = self.machine_mut(id) {
                    machine.daemon_updated = result == Ok(true);
                    machine.daemon_failure = result.err();
                    machine.progress = settled(machine);
                    machine.started_at = now;
                }
            }
            Event::AppProgress(percent) => {
                self.app_percent = percent;
            }
            Event::Countdown => {
                self.phase = RunPhase::Countdown;
                self.restart_at = Some(now + RESTART_DELAY.as_millis() as i64);
            }
            Event::Installing => {
                self.phase = RunPhase::Installing;
                self.restart_at = None;
            }
            Event::Finished(failure) => {
                self.phase = RunPhase::Finished;
                self.restart_at = None;
                if failure.is_some() {
                    self.app_failure = failure;
                }
            }
            Event::Postponed => {
                self.postponed = true;
                self.machines.retain_mut(|machine| {
                    if !machine.progress.active() {
                        return true;
                    }
                    machine.target = None;
                    machine.progress = settled(machine);
                    machine.agents_updated > 0 || !machine.agent_failures.is_empty()
                });
            }
        }
    }

    fn machine_mut(&mut self, id: &str) -> Option<&mut MachineRun> {
        self.machines.iter_mut().find(|machine| machine.id == id)
    }

    pub fn retry(&mut self, now: i64, env: Option<&str>) -> Vec<(String, DaemonTarget)> {
        if self.phase != RunPhase::Finished {
            return Vec::new();
        }
        let targets: Vec<_> = self
            .machines
            .iter_mut()
            .filter(|machine| machine.retryable() && env.is_none_or(|id| id == machine.id))
            .filter_map(|machine| {
                machine.daemon_failure = None;
                machine.progress = Progress::Waiting;
                machine.started_at = now;
                machine
                    .target
                    .clone()
                    .map(|target| (machine.id.clone(), target))
            })
            .collect();
        if !targets.is_empty() {
            self.postponed = false;
            self.phase = RunPhase::Updating;
        }
        targets
    }

    pub fn failed(&self) -> bool {
        self.app_failure.is_some()
            || self
                .machines
                .iter()
                .any(|machine| machine.progress == Progress::Failed)
    }
}

fn settled(machine: &MachineRun) -> Progress {
    if machine.daemon_failure.is_some() || !machine.agent_failures.is_empty() {
        Progress::Failed
    } else {
        Progress::Done
    }
}

#[derive(Clone, Debug)]
pub struct Handshake {
    pub epoch: u64,
    pub online: bool,
    pub hello: Option<HelloResult>,
}

pub async fn wait_for_restart(
    changes: impl Stream<Item = Handshake>,
    timeout: impl Future<Output = ()>,
    previous: u64,
    target: &str,
    update_id: Option<&str>,
) -> Result<(), Problem> {
    pin_mut!(changes);
    let timeout = timeout.fuse();
    pin_mut!(timeout);
    loop {
        let next = select_biased! {
            next = changes.next().fuse() => next.ok_or(Problem::Rpc(ErrorCode::Disconnected))?,
            () = timeout => return Err(Problem::Timeout),
        };
        if !next.online || next.epoch == previous {
            continue;
        }
        let Some(hello) = next.hello else { continue };
        if let Some(id) = update_id {
            let Some(outcome) = hello.update_outcome.filter(|outcome| outcome.id == id) else {
                continue;
            };
            match outcome.status {
                UpdateOutcomeStatus::Committed if outcome.target_version == target => {}
                UpdateOutcomeStatus::Committed => return Err(Problem::WrongVersion),
                UpdateOutcomeStatus::RolledBack => return Err(Problem::RolledBack(outcome.reason)),
                UpdateOutcomeStatus::Failed => return Err(Problem::OutcomeFailed(outcome.reason)),
            }
        }
        return if hello.daemon_version == target {
            Ok(())
        } else {
            Err(Problem::WrongVersion)
        };
    }
}

#[derive(Clone, Debug)]
pub struct AgentObservation {
    pub epoch: u64,
    pub online: bool,
    pub enabled: bool,
    pub state: Option<AgentUpdateState>,
}

impl AgentObservation {
    pub fn from_snapshot(
        epoch: u64,
        online: bool,
        enabled: bool,
        agent: Option<&s1_protocol::model::AgentInfo>,
    ) -> Self {
        Self {
            epoch,
            online,
            enabled: enabled && (!online || agent.is_some()),
            state: agent.and_then(|row| row.update.clone()),
        }
    }
}

fn agent_result(update: &AgentUpdateState) -> Option<Result<bool, Problem>> {
    match update.status {
        AgentUpdateStatus::Succeeded => Some(Ok(true)),
        AgentUpdateStatus::Unchanged => Some(Ok(false)),
        AgentUpdateStatus::Failed => Some(Err(update
            .failure
            .clone()
            .map_or(Problem::InvalidReply, Problem::Agent))),
        AgentUpdateStatus::Idle | AgentUpdateStatus::Queued | AgentUpdateStatus::Running => None,
    }
}

pub async fn wait_for_agent(
    changes: impl Stream<Item = AgentObservation>,
    previous: &AgentObservation,
) -> Result<bool, Problem> {
    pin_mut!(changes);
    while let Some(current) = changes.next().await {
        if !current.enabled {
            return Err(Problem::Agent(AgentUpdateFailure::Interrupted));
        }
        if !current.online {
            continue;
        }
        if let Some(state) = &current.state
            && current.state != previous.state
            && let Some(result) = agent_result(state)
        {
            return result;
        }
        if current.epoch != previous.epoch && current.state.is_none() {
            return Err(Problem::Agent(AgentUpdateFailure::Interrupted));
        }
    }
    Err(Problem::Rpc(ErrorCode::Disconnected))
}

pub trait UpdateHost {
    fn agent(
        &self,
        env: &str,
        id: &str,
    ) -> impl Future<Output = Result<AgentUpdateResult, ErrorCode>>;
    fn agent_observation(&self, env: &str, id: &str) -> AgentObservation;
    fn wait_agent(
        &self,
        env: &str,
        id: &str,
        previous: AgentObservation,
    ) -> impl Future<Output = Result<bool, Problem>>;
    fn daemon(
        &self,
        env: &str,
        params: DaemonUpdateParams,
    ) -> impl Future<Output = Result<DaemonUpdateAccepted, Problem>>;
    fn prepare_desktop(
        &self,
        env: &str,
        target: DesktopUpdateTarget,
    ) -> impl Future<Output = Result<DesktopUpdateId, Problem>> {
        let _ = (env, target);
        std::future::ready(Err(Problem::Rpc(ErrorCode::UpdateUnsupported)))
    }
    fn commit_desktop(
        &self,
        env: &str,
        update: DesktopUpdateId,
        target: &str,
    ) -> impl Future<Output = Result<(), Problem>> {
        let _ = (env, update, target);
        std::future::ready(Err(Problem::Rpc(ErrorCode::UpdateUnsupported)))
    }
    fn restart(&self, env: &str) -> impl Future<Output = Result<(), ErrorCode>>;
    fn handshake(&self, env: &str) -> Handshake;
    fn wait(
        &self,
        env: &str,
        epoch: u64,
        target: &str,
        update_id: Option<&str>,
    ) -> impl Future<Output = Result<(), Problem>>;
    fn event(&self, event: Event<'_>);
    fn restart_now(&self) -> impl Future<Output = bool>;
    fn download_app(&self, app: &AppUpdate) -> impl Future<Output = Result<(), Problem>> {
        let _ = app;
        std::future::ready(Err(Problem::Rpc(ErrorCode::UpdateUnsupported)))
    }
    fn install_app(&self, app: &AppUpdate) -> impl Future<Output = Result<(), Problem>> {
        let _ = app;
        std::future::ready(Err(Problem::Rpc(ErrorCode::UpdateUnsupported)))
    }
}

fn params(target: &DaemonTarget, stage_only: bool) -> DaemonUpdateParams {
    DaemonUpdateParams {
        target_version: target.version.clone(),
        stage_only,
        channel: Some(target.channel),
    }
}

pub(crate) fn accepted_update_id<'a>(
    accepted: &'a DaemonUpdateAccepted,
    target: &str,
) -> Option<&'a str> {
    accepted
        .update_id
        .as_deref()
        .filter(|id| !id.is_empty() && !accepted.staged_only && accepted.target_version == target)
}

async fn update_daemon(
    host: &impl UpdateHost,
    id: &str,
    target: &DaemonTarget,
) -> Result<bool, Problem> {
    let before = host.handshake(id);
    match target.action {
        DaemonAction::Update => {
            if before.online
                && before
                    .hello
                    .as_ref()
                    .is_some_and(|h| h.daemon_version == target.version)
            {
                return Ok(false);
            }
            host.event(Event::Progress(id, Progress::Downloading));
            let accepted = host.daemon(id, params(target, false)).await?;
            let update_id =
                accepted_update_id(&accepted, &target.version).ok_or(Problem::InvalidReply)?;
            host.event(Event::Progress(id, Progress::Restarting));
            host.wait(id, before.epoch, &target.version, Some(update_id))
                .await
                .map(|()| true)
        }
        DaemonAction::UpdateDesktop => {
            host.event(Event::Progress(id, Progress::Downloading));
            let prepared = prepare_desktop(host, id, target).await?;
            commit_desktop(host, id, prepared, target).await
        }
        DaemonAction::RestartBundled => {
            host.event(Event::Progress(id, Progress::Restarting));
            host.restart(id).await.map_err(Problem::Rpc)?;
            host.wait(id, before.epoch, &target.version, None)
                .await
                .map(|()| true)
        }
    }
}

async fn prepare_desktop(
    host: &impl UpdateHost,
    id: &str,
    target: &DaemonTarget,
) -> Result<DesktopUpdateId, Problem> {
    host.prepare_desktop(
        id,
        DesktopUpdateTarget {
            target_version: target.version.clone(),
            channel: target.channel,
        },
    )
    .await
}

async fn commit_desktop(
    host: &impl UpdateHost,
    id: &str,
    prepared: DesktopUpdateId,
    target: &DaemonTarget,
) -> Result<bool, Problem> {
    host.event(Event::Progress(id, Progress::Restarting));
    let result = host.commit_desktop(id, prepared, &target.version).await;
    if result == Err(Problem::Desktop(DesktopUpdateFailure::PreparationExpired)) {
        host.event(Event::Progress(id, Progress::Downloading));
        let prepared = prepare_desktop(host, id, target).await?;
        host.event(Event::Progress(id, Progress::Restarting));
        host.commit_desktop(id, prepared, &target.version).await?;
    } else {
        result?;
    }
    Ok(true)
}

async fn stage_daemon(
    host: &impl UpdateHost,
    id: &str,
    target: &DaemonTarget,
) -> Result<Option<DesktopUpdateId>, Problem> {
    match target.action {
        DaemonAction::Update if target.staging => {
            let _stage = host.daemon(id, params(target, true)).await;
            Ok(None)
        }
        DaemonAction::UpdateDesktop => prepare_desktop(host, id, target).await.map(Some),
        DaemonAction::Update | DaemonAction::RestartBundled => Ok(None),
    }
}

async fn update_agents(host: &impl UpdateHost, machine: &MachinePlan) {
    let env = &machine.id;
    let targets = machine.agents.iter().filter(|agent| agent.one_click);
    let outcomes = join_all(targets.clone().map(|agent| async {
        let id = &agent.id;
        let before = host.agent_observation(env, id);
        let result = host.agent(env, id).await.map_err(Problem::Rpc)?;
        let update = result
            .agents
            .iter()
            .find(|row| row.agent_id == *id)
            .and_then(|row| row.update.as_ref())
            .ok_or(Problem::InvalidReply)?;
        if let Some(result) = agent_result(update) {
            return result;
        }
        host.wait_agent(env, id, before).await
    }))
    .await;
    if !outcomes.is_empty() {
        let updated = outcomes
            .iter()
            .filter(|outcome| **outcome == Ok(true))
            .count() as u32;
        host.event(Event::AgentsFinished(
            env,
            updated,
            targets
                .zip(outcomes)
                .filter_map(|(agent, result)| result.err().map(|error| (agent.id.clone(), error)))
                .collect(),
        ));
    }
}

pub async fn execute(host: &impl UpdateHost, plan: &Plan) {
    let mut staging = Vec::new();
    let mut remotes = Vec::new();
    let mut bundled = Vec::new();
    for machine in &plan.machines {
        if let Some(target) = &machine.daemon {
            match target.action {
                DaemonAction::Update | DaemonAction::UpdateDesktop => {
                    let (send, receive) = oneshot::channel();
                    staging.push(async move {
                        let result = stage_daemon(host, &machine.id, target).await;
                        let _receiver = send.send(result);
                    });
                    remotes.push(async move {
                        let result = match receive.await {
                            Ok(Ok(Some(prepared))) => {
                                commit_desktop(host, &machine.id, prepared, target).await
                            }
                            Ok(Ok(None)) => update_daemon(host, &machine.id, target).await,
                            Ok(Err(error)) => Err(error),
                            Err(_) => Err(Problem::InvalidReply),
                        };
                        host.event(Event::DaemonFinished(&machine.id, result));
                    });
                }
                DaemonAction::RestartBundled => bundled.push((machine.id.as_str(), target)),
            }
        }
    }
    let fleet = async {
        join_all(
            plan.machines
                .iter()
                .map(|machine| update_agents(host, machine)),
        )
        .await;
        join_all(remotes).await;
    };
    let installable_app = plan.app.as_ref().filter(|app| app.can_install);
    let download = async {
        if let Some(app) = installable_app {
            host.download_app(app).await
        } else {
            Ok(())
        }
    };
    let (_, _, mut app_result) = futures::join!(join_all(staging), fleet, download);
    let needs_restart = !bundled.is_empty() || installable_app.is_some() && app_result.is_ok();
    if needs_restart && confirm_restart(host).await {
        run_daemons(host, &bundled).await;
        if let Some(app) = installable_app
            && app_result.is_ok()
        {
            app_result = host.install_app(app).await;
        }
    }
    host.event(Event::Finished(app_result.err()));
}

async fn confirm_restart(host: &impl UpdateHost) -> bool {
    host.event(Event::Countdown);
    if host.restart_now().await {
        host.event(Event::Installing);
        true
    } else {
        host.event(Event::Postponed);
        false
    }
}

async fn run_daemons(host: &impl UpdateHost, targets: &[(&str, &DaemonTarget)]) {
    join_all(targets.iter().map(|(id, target)| async {
        let result = update_daemon(host, id, target).await;
        host.event(Event::DaemonFinished(id, result));
    }))
    .await;
}

pub async fn retry_daemons(host: &impl UpdateHost, targets: &[(&str, &DaemonTarget)]) {
    let (bundled, remotes): (Vec<_>, Vec<_>) = targets
        .iter()
        .copied()
        .partition(|(_, target)| target.action == DaemonAction::RestartBundled);
    run_daemons(host, &remotes).await;
    if !bundled.is_empty() && confirm_restart(host).await {
        run_daemons(host, &bundled).await;
    }
    host.event(Event::Finished(None));
}
