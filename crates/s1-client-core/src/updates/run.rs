use std::{collections::BTreeMap, future::Future, time::Duration};

use futures::{FutureExt, Stream, StreamExt, future::join_all, pin_mut, select_biased};
use s1_protocol::{
    ErrorCode,
    ops::HelloResult,
    update::{
        AgentUpdateFailure, DaemonUpdateAccepted, DaemonUpdateFailure, DaemonUpdateParams,
        DaemonUpdatePhase, DaemonUpdateState, DesktopUpdateFailure, DesktopUpdateId,
        DesktopUpdateTarget, RollbackReason, UpdateOutcomeStatus,
    },
};

use super::{AppUpdate, DaemonAction, DaemonTarget, Plan};

pub const RECONNECT_TIMEOUT: Duration = Duration::from_secs(32 * 60);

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Waiting,
    Ready,
    Downloading,
    Restarting,
    Done,
    Failed,
}

impl Progress {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Waiting | Self::Ready | Self::Downloading | Self::Restarting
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
            Progress::Waiting => observed_daemon_progress(self.matching(observed))
                .filter(|progress| progress.active()),
            Progress::Ready | Progress::Downloading | Progress::Restarting => Some(self.progress),
        }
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
    Ready,
    Installing,
    Finished,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub phase: RunPhase,
    pub machines: Vec<MachineRun>,
    pub app_percent: Option<u8>,
    pub app_failure: Option<Problem>,
}

pub enum Event<'a> {
    Progress(&'a str, Progress),
    DaemonFinished(&'a str, Result<bool, Problem>),
    AppProgress(Option<u8>),
    Ready,
    Installing,
    Finished(Option<Problem>),
}

impl Run {
    pub fn new(plan: &Plan, now: i64) -> Self {
        Self {
            phase: RunPhase::Updating,
            machines: plan
                .machines
                .iter()
                .filter(|machine| machine.daemon.is_some())
                .map(|machine| MachineRun {
                    id: machine.id.clone(),
                    label: machine.label.clone(),
                    target: machine.daemon.clone(),
                    started_at: now,
                    progress: Progress::Waiting,
                    daemon_updated: false,
                    daemon_failure: None,
                })
                .collect(),
            app_percent: None,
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
            Event::DaemonFinished(id, result) => {
                if let Some(machine) = self.machine_mut(id) {
                    machine.daemon_updated = result == Ok(true);
                    machine.daemon_failure = result.err();
                    machine.progress = if machine.daemon_failure.is_some() {
                        Progress::Failed
                    } else {
                        Progress::Done
                    };
                    machine.started_at = now;
                }
            }
            Event::AppProgress(percent) => {
                self.app_percent = percent;
            }
            Event::Ready => {
                self.phase = RunPhase::Ready;
                for machine in &mut self.machines {
                    if machine.progress == Progress::Waiting {
                        machine.progress = Progress::Ready;
                    }
                }
            }
            Event::Installing => self.phase = RunPhase::Installing,
            Event::Finished(failure) => {
                self.phase = RunPhase::Finished;
                self.app_failure = failure;
            }
        }
    }

    fn machine_mut(&mut self, id: &str) -> Option<&mut MachineRun> {
        self.machines.iter_mut().find(|machine| machine.id == id)
    }

    pub fn resume(&mut self, now: i64) {
        self.phase = RunPhase::Updating;
        if self.app_failure.take().is_some() {
            self.app_percent = None;
        }
        for row in &mut self.machines {
            if row.progress == Progress::Failed {
                row.progress = Progress::Waiting;
                row.daemon_failure = None;
                row.started_at = now;
            }
        }
    }

    pub fn failed(&self) -> bool {
        self.app_failure.is_some()
            || self
                .machines
                .iter()
                .any(|machine| machine.progress == Progress::Failed)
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

pub trait UpdateHost {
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
    prepared: Option<DesktopUpdateId>,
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
            if before.online
                && before
                    .hello
                    .as_ref()
                    .is_some_and(|h| h.daemon_version == target.version)
            {
                return Ok(false);
            }
            commit_desktop(host, id, prepared.ok_or(Problem::InvalidReply)?, target).await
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
            let staged = host.daemon(id, params(target, true)).await?;
            if !staged.staged_only || staged.target_version != target.version {
                return Err(Problem::InvalidReply);
            }
            Ok(None)
        }
        DaemonAction::UpdateDesktop => prepare_desktop(host, id, target).await.map(Some),
        DaemonAction::Update | DaemonAction::RestartBundled => Ok(None),
    }
}

pub struct Batch {
    plan: Plan,
    staged: BTreeMap<String, Option<DesktopUpdateId>>,
    app_ready: bool,
}

impl Batch {
    pub fn new(mut plan: Plan) -> Self {
        plan.app = plan.app.filter(|app| app.can_install);
        Self {
            plan,
            staged: BTreeMap::new(),
            app_ready: false,
        }
    }

    pub fn restart_ids(&self) -> impl Iterator<Item = &str> {
        self.plan
            .machines
            .iter()
            .filter(|machine| machine.daemon.is_some() || machine.restarts_with_app)
            .map(|machine| machine.id.as_str())
    }

    pub fn interrupted(&self, live: &Plan) -> u32 {
        self.restart_ids()
            .filter_map(|id| live.machines.iter().find(|row| row.id == id))
            .map(|row| row.running)
            .sum()
    }

    pub async fn prepare(&mut self, host: &impl UpdateHost) -> Event<'static> {
        let targets = self.plan.machines.iter().filter_map(|machine| {
            let target = machine.daemon.as_ref()?;
            let id = &machine.id;
            if self.staged.contains_key(id) {
                host.event(Event::Progress(id, Progress::Ready));
                return None;
            }
            Some(async move {
                host.event(Event::Progress(id, Progress::Downloading));
                let result = stage_daemon(host, id, target).await;
                match &result {
                    Ok(_) => host.event(Event::Progress(id, Progress::Ready)),
                    Err(error) => host.event(Event::DaemonFinished(id, Err(error.clone()))),
                }
                (id, result)
            })
        });
        let download = async {
            if !self.app_ready
                && let Some(app) = &self.plan.app
            {
                host.download_app(app).await?;
            }
            Ok(())
        };
        let (staged, app) = futures::join!(join_all(targets), download);
        self.app_ready = app.is_ok();
        let mut failed = false;
        for (id, result) in staged {
            if let Ok(token) = result {
                self.staged.insert(id.clone(), token);
            } else {
                failed = true;
            }
        }
        if failed || app.is_err() {
            Event::Finished(app.err())
        } else {
            Event::Ready
        }
    }

    pub async fn install(&mut self, host: &impl UpdateHost) -> Event<'static> {
        if !self.app_ready
            || self
                .plan
                .machines
                .iter()
                .any(|machine| machine.daemon.is_some() && !self.staged.contains_key(&machine.id))
        {
            return Event::Finished(Some(Problem::InvalidReply));
        }
        for bundled in [false, true] {
            let jobs = self.plan.machines.iter_mut().filter_map(|machine| {
                let target = machine.daemon.clone()?;
                if (target.action == DaemonAction::RestartBundled) != bundled {
                    return None;
                }
                let prepared = self.staged.remove(&machine.id);
                Some(async move {
                    let result = match prepared {
                        Some(token) => update_daemon(host, &machine.id, &target, token).await,
                        None => Err(Problem::InvalidReply),
                    };
                    let installed = result.is_ok();
                    host.event(Event::DaemonFinished(&machine.id, result));
                    if installed {
                        machine.daemon = None;
                    }
                })
            });
            join_all(jobs).await;
        }
        let Some(app) = &self.plan.app else {
            return Event::Finished(None);
        };
        self.app_ready = false;
        let failure = host.install_app(app).await.err();
        if failure.is_none() {
            self.plan.app = None;
        }
        Event::Finished(failure)
    }
}
