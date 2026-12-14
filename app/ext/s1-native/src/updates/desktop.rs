use futures::{FutureExt, StreamExt, channel::oneshot};
use s1_protocol::{
    ErrorCode,
    ops::{DesktopUpdateCommit, DesktopUpdatePrepare, DesktopUpdateRegister, DesktopUpdateReport},
    update::{
        DESKTOP_PREPARE_TIMEOUT, DESKTOP_READY_TTL, DaemonInstallation,
        DesktopUpdateCapability as Capability, DesktopUpdateFailure as Failure, DesktopUpdateId,
        DesktopUpdatePhase as Phase, DesktopUpdateRegistration,
        DesktopUpdateReport as ReportParams, DesktopUpdateReportPhase as Report,
        DesktopUpdateState, DesktopUpdateTarget,
    },
};

use super::{
    AppUpdateKind, AppUpdateOffer, AppUpdateOp, AppUpdateOpKind, FLEET, Problem, UpdateFailureKind,
    VERSION, background_update, busy, changed, core, dispatch_app_op, handshake,
    live_desktop_update, observations, problem_from_kind, request,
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

pub(super) fn serve() {
    if !cfg!(any(target_os = "macos", windows)) {
        return;
    }
    background_update(async {
        let changes = observations(|| (local_host(), observation(LOCAL).1));
        futures::pin_mut!(changes);
        let mut attempted = None;
        let mut registered = None;
        let mut seen = None;
        while let Some((host, update)) = changes.next().await {
            let Some((epoch, capability)) = host else {
                attempted = None;
                registered = None;
                continue;
            };
            if attempted != host {
                attempted = host;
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
                registered = host;
            }
            if registered == host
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
    if let Err(failure) = outcome
        && let Err(error) = report(epoch, &update.update_id, Report::Failed { failure }).await
        && !matches!(error, Failure::Interrupted)
    {
        eprintln!("desktop update failure report was rejected: {error}");
    }
}

async fn drive(epoch: u64, update: &DesktopUpdateState) -> Result<(), Failure> {
    let checks = observations(|| FLEET.with_borrow(|fleet| fleet.loading_app));
    futures::pin_mut!(checks);
    while let Some(true) = checks.next().await {}
    check_target(epoch, update).await?;
    download(epoch, update).await?;
    report(epoch, &update.update_id, Report::Ready).await?;
    let id = DesktopUpdateId {
        update_id: update.update_id.clone(),
    };
    core::wait_for_desktop_update(
        observations(|| observation(LOCAL)),
        nsh_core::element::timer(DESKTOP_READY_TTL),
        epoch,
        &id,
        core::DesktopUpdateWait::Phase(Phase::Installing),
    )
    .await
    .map_err(|error| operation_failure(error, Failure::InstallFailed))?;
    report(epoch, &update.update_id, Report::Relaunching).await?;
    dispatch_app_op(
        AppUpdateOpKind::Install,
        &update.target.target_version,
        AppUpdateKind::App,
        update.target.channel,
        true,
        None,
    )
    .map_err(|error| operation_failure(error, Failure::InstallFailed))?
    .await
    .map_err(|_| Failure::Interrupted)?
    .map_err(|error| operation_failure(error, Failure::InstallFailed))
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

async fn check_offer(target: &DesktopUpdateTarget) -> Result<Option<AppUpdateOffer>, Failure> {
    let (reply, receive) = oneshot::channel();
    let (driver, id) = FLEET.with_borrow_mut(|fleet| {
        let driver = fleet.app_driver.clone().ok_or(Failure::NotSupported)?;
        fleet.app = None;
        fleet.app_op_id = fleet.app_op_id.wrapping_add(1);
        let id = fleet.app_op_id;
        fleet.desktop_check = Some(PendingCheck { id, reply });
        Ok((driver, id))
    })?;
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
    let finish = dispatch_app_op(
        AppUpdateOpKind::Download,
        &update.target.target_version,
        AppUpdateKind::App,
        update.target.channel,
        true,
        Some(send),
    )
    .map_err(|error| operation_failure(error, Failure::DownloadFailed))?
    .fuse();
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
            let _ = finish.await;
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
