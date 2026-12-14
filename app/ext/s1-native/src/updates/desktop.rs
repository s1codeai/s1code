use std::{future::Future, time::Duration};

use futures::{FutureExt, Stream, StreamExt, channel::oneshot};
use s1_protocol::{
    ErrorCode,
    ops::{DesktopUpdateCommit, DesktopUpdatePrepare, DesktopUpdateRegister, DesktopUpdateReport},
    update::{
        DESKTOP_INSTALL_TIMEOUT, DESKTOP_PREPARE_TIMEOUT, DESKTOP_READY_TTL, DaemonInstallation,
        DesktopUpdateCapability as Capability, DesktopUpdateFailure as Failure, DesktopUpdateId,
        DesktopUpdatePhase as Phase, DesktopUpdateRegistration,
        DesktopUpdateReport as ReportParams, DesktopUpdateReportPhase as Report,
        DesktopUpdateState, DesktopUpdateTarget,
    },
};

use super::{
    AppOpReply, AppUpdateKind, AppUpdateOffer, AppUpdateOp, AppUpdateOpKind, CHECK_TIMEOUT, FLEET,
    Problem, UpdateFailureKind, VERSION, background_update, busy, changed, core, dispatch_app_op,
    handshake, live_desktop_update, observations, problem_from_kind, request,
};

use crate::state::{LOCAL, STATE};

const MAX_CHECKS: usize = 2;
const MAX_DOWNLOADS: usize = 3;

type CheckResult = Result<Option<AppUpdateOffer>, Problem>;

pub(super) struct PendingCheck {
    id: u32,
    reply: oneshot::Sender<CheckResult>,
}

pub(super) fn report_check(
    id: u32,
    offer: Option<AppUpdateOffer>,
    failure: Option<UpdateFailureKind>,
) -> Option<(Option<AppUpdateOffer>, Option<UpdateFailureKind>)> {
    let pending = FLEET.with_borrow_mut(|fleet| {
        if fleet
            .desktop_check
            .as_ref()
            .is_some_and(|check| check.id == id)
        {
            fleet.desktop_check.take()
        } else {
            None
        }
    });
    if let Some(check) = pending {
        let _ = check
            .reply
            .send(failure.map_or(Ok(offer), |kind| Err(problem_from_kind(kind))));
        return None;
    }
    Some((offer, failure))
}

fn observation(env: &str) -> (core::Handshake, Option<DesktopUpdateState>) {
    let state =
        STATE.with_borrow(|state| state.slots.get(env).and_then(live_desktop_update).cloned());
    (handshake(env), state)
}

pub(super) async fn prepare(
    env: &str,
    target: DesktopUpdateTarget,
) -> Result<DesktopUpdateId, Problem> {
    let epoch = handshake(env).epoch;
    let id = request::<DesktopUpdatePrepare>(env, &target).await?;
    if id.update_id.is_empty() {
        return Err(Problem::InvalidReply);
    }
    core::wait_for_desktop_update(
        observations(|| observation(env)),
        nsh_core::element::timer(DESKTOP_PREPARE_TIMEOUT),
        epoch,
        &id,
        core::DesktopUpdateWait::Phase(Phase::Ready),
    )
    .await?;
    Ok(id)
}

pub(super) async fn commit(env: &str, id: DesktopUpdateId, target: &str) -> Result<(), Problem> {
    let epoch = handshake(env).epoch;
    let session = crate::live::session(env).ok_or(Problem::Rpc(ErrorCode::Disconnected))?;
    match session.request_resilient::<DesktopUpdateCommit>(&id).await {
        Ok(_) => {}
        Err(error)
            if matches!(
                error.code,
                ErrorCode::Disconnected | ErrorCode::InvalidParams
            ) => {}
        Err(error) => return Err(error.into()),
    }
    core::wait_for_desktop_update(
        observations(|| observation(env)),
        nsh_core::element::timer(core::RECONNECT_TIMEOUT),
        epoch,
        &id,
        core::DesktopUpdateWait::Version(target),
    )
    .await
}

fn local_host() -> Option<(u64, Capability)> {
    let local = handshake(LOCAL);
    local.hello.filter(|hello| {
        hello.daemon_version == VERSION
            && hello.update.installation == Some(DaemonInstallation::AppBundled)
    })?;
    let enabled = FLEET.with_borrow(|fleet| fleet.can_switch_channel && fleet.desktop_installable);
    local.online.then_some((
        local.epoch,
        if enabled {
            Capability::Available
        } else {
            Capability::Disabled
        },
    ))
}

type HostRegistration = (u64, Capability);

#[derive(Default)]
struct Registration {
    observed: Option<(HostRegistration, Option<Capability>)>,
    registered: Option<HostRegistration>,
}

impl Registration {
    fn needs_registration(
        &mut self,
        host: HostRegistration,
        published: Option<Capability>,
    ) -> bool {
        let observed = (host, published);
        let changed = self.observed.replace(observed) != Some(observed);
        self.registered != Some(host) && changed
    }
}

fn published_capability() -> Option<Capability> {
    STATE.with_borrow(|state| {
        state
            .slots
            .get(LOCAL)?
            .store
            .env()
            .desktop_update()
            .capability
    })
}

pub(super) fn serve() {
    if !cfg!(any(target_os = "macos", windows)) {
        return;
    }
    background_update(async {
        let changes = observations(|| (local_host(), published_capability(), observation(LOCAL).1));
        futures::pin_mut!(changes);
        let mut registration = Registration::default();
        let mut seen = None;
        while let Some((host, published, update)) = changes.next().await {
            let Some((epoch, capability)) = host else {
                registration = Registration::default();
                continue;
            };
            if registration.needs_registration((epoch, capability), published) {
                let result = request::<DesktopUpdateRegister>(
                    LOCAL,
                    &DesktopUpdateRegistration {
                        capability,
                        version: VERSION.to_owned(),
                    },
                )
                .await;
                if let Err(error) = result {
                    eprintln!("desktop update registration failed: {}", error.code);
                    continue;
                }
                registration.registered = host;
            }
            if registration.registered == host
                && let Some(update) = update
                && update.phase == Phase::Checking
                && seen.as_ref() != Some(&update.update_id)
            {
                seen = Some(update.update_id.clone());
                handle(epoch, update).await;
            }
        }
    });
}

async fn handle(epoch: u64, update: DesktopUpdateState) {
    let admitted = FLEET.with_borrow_mut(|fleet| {
        if fleet.desktop_not_applied.as_deref() == Some(&update.target.target_version) {
            return Err(Failure::NotApplied);
        }
        if busy(fleet) {
            return Err(Failure::AlreadyUpdating);
        }
        fleet.desktop_job = true;
        Ok(())
    });
    let outcome = match admitted {
        Ok(()) => {
            changed();
            let result = drive(epoch, &update).await;
            FLEET.with_borrow_mut(|fleet| fleet.desktop_job = false);
            changed();
            result
        }
        Err(failure) => Err(failure),
    };
    if let Err(failure) = outcome {
        background_update(async move {
            let send = report(epoch, &update.update_id, Report::Failed { failure }).fuse();
            let elapsed = nsh_core::element::timer(CHECK_TIMEOUT).fuse();
            futures::pin_mut!(send, elapsed);
            futures::select_biased! {
                result = send => if let Err(error) = result && error != Failure::Interrupted {
                    eprintln!("desktop update failure report was rejected: {error}");
                },
                () = elapsed => eprintln!("desktop update failure report timed out"),
            }
        });
    }
}

async fn run_job_stage<T>(
    work: impl Future<Output = Result<T, Failure>>,
    elapsed: impl Future<Output = ()>,
    abandoned: impl Future<Output = Failure>,
) -> Result<T, Failure> {
    let (work, elapsed, abandoned) = (work.fuse(), elapsed.fuse(), abandoned.fuse());
    futures::pin_mut!(work, elapsed, abandoned);
    futures::select_biased! {
        failure = abandoned => Err(failure),
        result = work => result,
        () = elapsed => Err(Failure::Timeout),
    }
}

async fn abandonment(
    changes: impl Stream<Item = (core::Handshake, Option<DesktopUpdateState>)>,
    epoch: u64,
    id: &str,
) -> Failure {
    futures::pin_mut!(changes);
    while let Some((local, active)) = changes.next().await {
        if !local.online || local.epoch != epoch {
            return Failure::Interrupted;
        }
        match active.filter(|state| state.update_id == id) {
            Some(state) if state.phase != Phase::Failed => {}
            Some(state) => return state.failure.unwrap_or(Failure::Interrupted),
            None => return Failure::Interrupted,
        }
    }
    Failure::Interrupted
}

async fn host_stage<T>(
    epoch: u64,
    update: &DesktopUpdateState,
    timeout: Duration,
    work: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Failure> {
    run_job_stage(
        work,
        nsh_core::element::timer(timeout),
        abandonment(
            observations(|| observation(LOCAL)),
            epoch,
            &update.update_id,
        ),
    )
    .await
}

async fn drive(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    host_stage(
        epoch,
        update,
        DESKTOP_PREPARE_TIMEOUT,
        prepare_on_host(epoch, update),
    )
    .await?;
    let id = DesktopUpdateId {
        update_id: update.update_id.clone(),
    };
    host_stage(epoch, update, DESKTOP_READY_TTL, async {
        core::wait_for_desktop_update(
            observations(|| observation(LOCAL)),
            std::future::pending(),
            epoch,
            &id,
            core::DesktopUpdateWait::Phase(Phase::Installing),
        )
        .await
        .map_err(|error| operation_failure(error, Failure::InstallFailed))
    })
    .await
    .map_err(|failure| {
        if failure == Failure::Timeout {
            Failure::PreparationExpired
        } else {
            failure
        }
    })?;
    host_stage(
        epoch,
        update,
        DESKTOP_INSTALL_TIMEOUT,
        install_on_host(epoch, update),
    )
    .await
}

async fn prepare_on_host(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    let checks = observations(|| FLEET.with_borrow(|fleet| fleet.loading_app));
    futures::pin_mut!(checks);
    while let Some(true) = checks.next().await {}
    check_target(epoch, update).await?;
    download(epoch, update).await?;
    report(epoch, &update.update_id, Report::Ready).await
}

async fn install_on_host(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    report(epoch, &update.update_id, Report::Relaunching).await?;
    let (_pending, reply) = dispatch_desktop_op(AppUpdateOpKind::Install, update, None)
        .map_err(|error| operation_failure(error, Failure::InstallFailed))?;
    reply
        .await
        .map_err(|_| Failure::Interrupted)?
        .map_err(|error| operation_failure(error, Failure::InstallFailed))
}

struct PendingDesktopOp {
    id: u32,
    op: AppUpdateOpKind,
}

impl Drop for PendingDesktopOp {
    fn drop(&mut self) {
        let cancel = FLEET.with_borrow_mut(|fleet| {
            if fleet
                .desktop_check
                .as_ref()
                .is_some_and(|check| check.id == self.id)
            {
                fleet.desktop_check = None;
            }
            let pending = fleet.pending_app_ops.remove(&self.id);
            if pending.is_some() && self.op == AppUpdateOpKind::Download {
                return fleet
                    .app_driver
                    .clone()
                    .map(|driver| (driver, fleet.channel));
            }
            None
        });
        if let Some((driver, channel)) = cancel {
            driver.post(AppUpdateOp {
                id: self.id,
                op: AppUpdateOpKind::CancelDownload,
                channel: channel.into(),
                kind: None,
                release_version: None,
                desktop: true,
            });
        }
    }
}

fn dispatch_desktop_op(
    op: AppUpdateOpKind,
    update: &DesktopUpdateState,
    progress: Option<tokio::sync::watch::Sender<Option<u8>>>,
) -> Result<(PendingDesktopOp, AppOpReply), Problem> {
    let (id, reply) = dispatch_app_op(
        op,
        &update.target.target_version,
        AppUpdateKind::App,
        update.target.channel,
        true,
        progress,
    )?;
    Ok((PendingDesktopOp { id, op }, reply))
}

fn require_phase(epoch: u64, update: &DesktopUpdateState, phase: Phase) -> Result<(), Failure> {
    let (local, active) = observation(LOCAL);
    if !local.online || local.epoch != epoch {
        return Err(Failure::Interrupted);
    }
    match active.filter(|state| state.update_id == update.update_id) {
        Some(state) if state.phase == phase => Ok(()),
        Some(state) => Err(state.failure.unwrap_or(Failure::Interrupted)),
        None => Err(Failure::Interrupted),
    }
}

async fn check_target(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    let target = &update.target;
    for attempt in 1..=MAX_CHECKS {
        require_phase(epoch, update, Phase::Checking)?;
        match check_offer(target).await {
            Ok(Some(offer))
                if offer.kind != AppUpdateKind::App || offer.version != target.target_version =>
            {
                return Err(Failure::WrongVersion);
            }
            Ok(Some(offer)) if !offer.can_install => {
                FLEET.with_borrow_mut(|fleet| fleet.desktop_installable = false);
                return Err(Failure::NotSupported);
            }
            Ok(Some(_)) => return Ok(()),
            Ok(None) => return Err(Failure::ReleaseNotFound),
            Err(Failure::CheckFailed | Failure::Timeout) if attempt < MAX_CHECKS => {}
            Err(error) => return Err(error),
        }
    }
    Err(Failure::CheckFailed)
}

fn reserve_check(fleet: &mut super::Fleet, reply: oneshot::Sender<CheckResult>) -> u32 {
    fleet.app_op_id = fleet.app_op_id.wrapping_add(1);
    let id = fleet.app_op_id;
    fleet.desktop_check = Some(PendingCheck { id, reply });
    id
}

async fn check_offer(target: &DesktopUpdateTarget) -> Result<Option<AppUpdateOffer>, Failure> {
    let (reply, receive) = oneshot::channel();
    let (driver, id) = FLEET.with_borrow_mut(|fleet| {
        let driver = fleet.app_driver.clone().ok_or(Failure::NotSupported)?;
        let id = reserve_check(fleet, reply);
        Ok((driver, id))
    })?;
    let _pending = PendingDesktopOp {
        id,
        op: AppUpdateOpKind::Check,
    };
    driver.post(AppUpdateOp {
        id,
        op: AppUpdateOpKind::Check,
        channel: target.channel.into(),
        kind: Some(AppUpdateKind::App),
        release_version: Some(target.target_version.clone()),
        desktop: true,
    });
    receive
        .await
        .map_err(|_| Failure::Interrupted)?
        .map_err(|error| operation_failure(error, Failure::CheckFailed))
}

async fn download(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    for attempt in 1..=MAX_DOWNLOADS {
        report(
            epoch,
            &update.update_id,
            Report::Downloading {
                progress_percent: None,
            },
        )
        .await?;
        match download_once(epoch, update).await {
            Err(Failure::DownloadFailed | Failure::Timeout) if attempt < MAX_DOWNLOADS => {}
            result => return result,
        }
    }
    Err(Failure::DownloadFailed)
}

async fn download_once(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    let (send, mut progress) = tokio::sync::watch::channel(None);
    let (_pending, finish) = dispatch_desktop_op(AppUpdateOpKind::Download, update, Some(send))
        .map_err(|error| operation_failure(error, Failure::DownloadFailed))?;
    let finish = finish.fuse();
    futures::pin_mut!(finish);
    loop {
        let value = futures::select_biased! {
            result = finish => return result.map_err(|_| Failure::Interrupted)?
                .map_err(|error| operation_failure(error, Failure::DownloadFailed)),
            current = progress.changed().fuse() => current,
        };
        if value.is_err() {
            return finish
                .await
                .map_err(|_| Failure::Interrupted)?
                .map_err(|error| operation_failure(error, Failure::DownloadFailed));
        }
        let progress_percent = *progress.borrow_and_update();
        if report(
            epoch,
            &update.update_id,
            Report::Downloading { progress_percent },
        )
        .await
        .is_err()
        {
            return Err(Failure::Interrupted);
        }
    }
}

async fn report(epoch: u64, id: &str, state: Report) -> Result<(), Failure> {
    let local = handshake(LOCAL);
    if !local.online || local.epoch != epoch {
        return Err(Failure::Interrupted);
    }
    request::<DesktopUpdateReport>(
        LOCAL,
        &ReportParams {
            update_id: id.to_owned(),
            state,
        },
    )
    .await
    .map(|_| ())
    .map_err(|error| match error.code {
        ErrorCode::Disconnected | ErrorCode::InvalidParams => Failure::Interrupted,
        _other => Failure::NotSupported,
    })
}

fn operation_failure(error: Problem, fallback: Failure) -> Failure {
    use s1_protocol::update::DaemonUpdateFailure as Daemon;
    match error {
        Problem::Daemon(Daemon::ReleaseNotFound) => Failure::ReleaseNotFound,
        Problem::Daemon(Daemon::NotNewer) => Failure::NotNewer,
        Problem::Daemon(Daemon::NotSupported { .. }) => Failure::NotSupported,
        Problem::Daemon(Daemon::SignatureInvalid) => Failure::SignatureInvalid,
        Problem::Daemon(Daemon::ChecksumMismatch) => Failure::ChecksumMismatch,
        Problem::Desktop(failure) => failure,
        Problem::Timeout => Failure::Timeout,
        Problem::WrongVersion => Failure::WrongVersion,
        _other => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::future::{Either, pending, ready, select};

    #[test]
    fn desktop_registration_retries_when_the_previous_owner_leaves() {
        let mut registration = Registration::default();
        let host = (2, Capability::Available);
        assert!(registration.needs_registration(host, Some(Capability::Available)));
        assert!(!registration.needs_registration(host, Some(Capability::Available)));
        assert!(registration.needs_registration(host, None));
        registration.registered = Some(host);
        assert!(!registration.needs_registration(host, Some(Capability::Available)));
    }

    #[test]
    fn desktop_signature_failure_keeps_the_local_offer() {
        let app = core::AppUpdate::app("2.0.0");
        let (reply, result) = oneshot::channel();
        let id = FLEET.with_borrow_mut(|fleet| {
            fleet.app = Some(app.clone());
            reserve_check(fleet, reply)
        });
        assert!(report_check(id, None, Some(UpdateFailureKind::SignatureInvalid)).is_none());
        let outcome = futures::executor::block_on(result).unwrap();
        assert!(matches!(
            outcome,
            Err(Problem::Daemon(
                s1_protocol::update::DaemonUpdateFailure::SignatureInvalid
            ))
        ));
        assert_eq!(FLEET.with_borrow_mut(|fleet| fleet.app.take()), Some(app));
    }

    #[test]
    fn desktop_expiry_and_disconnect_release_pending_callbacks() {
        use s1_protocol::update::ReleaseChannel;

        for (online, phase, failure) in [
            (false, Phase::Downloading, Failure::Interrupted),
            (true, Phase::Failed, Failure::PreparationExpired),
        ] {
            let (finish, reply) = oneshot::channel::<Result<(), Problem>>();
            let pending_op = PendingDesktopOp {
                id: 1,
                op: AppUpdateOpKind::Download,
            };
            FLEET.with_borrow_mut(|fleet| {
                fleet.pending_app_ops.insert(
                    pending_op.id,
                    super::super::PendingAppOp {
                        finish,
                        progress: None,
                    },
                );
            });
            let work = async move {
                let _pending = pending_op;
                reply.await.unwrap().map_err(|_| Failure::DownloadFailed)
            };
            let local = core::Handshake {
                epoch: 2,
                online,
                hello: None,
            };
            let update = DesktopUpdateState {
                update_id: "transfer".to_owned(),
                target: DesktopUpdateTarget {
                    target_version: "2.0.0".to_owned(),
                    channel: ReleaseChannel::Stable,
                },
                phase,
                progress_percent: None,
                failure: (phase == Phase::Failed).then_some(failure),
            };
            let lost = abandonment(
                futures::stream::iter([(local, Some(update))]),
                2,
                "transfer",
            );
            assert_eq!(
                futures::executor::block_on(run_job_stage(work, pending(), lost)),
                Err(failure)
            );
            assert!(FLEET.with_borrow(|fleet| fleet.pending_app_ops.is_empty()));
        }
    }

    #[test]
    fn desktop_job_stage_ends_even_if_the_download_callback_never_returns() {
        let elapsed = run_job_stage(pending::<Result<(), Failure>>(), ready(()), pending());
        let abandoned = run_job_stage(
            pending::<Result<(), Failure>>(),
            pending(),
            ready(Failure::Interrupted),
        );
        assert!(matches!(
            futures::executor::block_on(select(Box::pin(elapsed), ready(()))),
            Either::Left((Err(Failure::Timeout), _))
        ));
        assert!(matches!(
            futures::executor::block_on(select(Box::pin(abandoned), ready(()))),
            Either::Left((Err(Failure::Interrupted), _))
        ));
    }
}
