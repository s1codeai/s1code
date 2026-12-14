use std::{sync::Arc, time::Duration};

use s1_protocol::{
    ErrorCode, RpcError,
    event::EnvEvent,
    update::{
        DESKTOP_INSTALL_TIMEOUT, DESKTOP_PREPARE_TIMEOUT, DESKTOP_READY_TTL, DaemonInstallation,
        DesktopUpdateCapability as Capability, DesktopUpdateFailure as Failure, DesktopUpdateId,
        DesktopUpdatePhase as Phase, DesktopUpdateRegistration, DesktopUpdateReport,
        DesktopUpdateReportPhase as Report, DesktopUpdateState, DesktopUpdateStatus,
        DesktopUpdateTarget, ReleaseChannel, VERSION,
    },
};
use uuid::Uuid;

use crate::{engine::Engine, sync::LockExt};

#[derive(Default)]
pub(super) struct DesktopUpdates {
    owner: Option<Uuid>,
    status: DesktopUpdateStatus,
}

fn error(failure: Failure) -> RpcError {
    RpcError::new(ErrorCode::UpdateFailed).with("desktop_failure", failure.as_str())
}

fn newer_on_channel(target: &DesktopUpdateTarget, current: &str) -> Result<(), Failure> {
    let parse =
        |version: &str| semver::Version::parse(version).map_err(|_| Failure::ReleaseNotFound);
    let current = parse(current)?;
    let version = parse(&target.target_version)?;
    let channel = |version: &semver::Version| {
        if version.pre.is_empty() {
            Some(ReleaseChannel::Stable)
        } else if version.pre.as_str().starts_with("nightly.") {
            Some(ReleaseChannel::Nightly)
        } else {
            None
        }
    };
    if channel(&version) != Some(target.channel) || channel(&current) != Some(target.channel) {
        return Err(Failure::ReleaseNotFound);
    }
    if !version.cmp_precedence(&current).is_gt() {
        return Err(Failure::NotNewer);
    }
    Ok(())
}

fn fail(update: &mut DesktopUpdateState, failure: Failure) {
    update.phase = Phase::Failed;
    update.progress_percent = None;
    update.failure = Some(failure);
}

impl Engine {
    pub(crate) fn desktop_update_status(&self) -> DesktopUpdateStatus {
        self.updates.desktop.locked().status.clone()
    }

    fn publish_desktop_update(&self, status: &DesktopUpdateStatus) {
        self.hub().publish_env(&EnvEvent::DaemonUpdateChanged {
            update: None,
            desktop: Some(status.clone()),
        });
    }

    pub(crate) fn register_desktop_update(
        &self,
        owner: Uuid,
        registration: DesktopUpdateRegistration,
    ) -> Result<(), RpcError> {
        if self.installation() != DaemonInstallation::AppBundled || registration.version != VERSION
        {
            return Err(error(Failure::NotSupported));
        }
        let mut desktop = self.updates.desktop.locked();
        if desktop.owner.is_some_and(|registered| registered != owner) {
            return Err(error(Failure::AlreadyUpdating));
        }
        desktop.owner = Some(owner);
        if desktop.status.capability != Some(registration.capability) {
            desktop.status.capability = Some(registration.capability);
            if registration.capability == Capability::Disabled
                && let Some(update) = desktop.status.update.as_mut()
                && matches!(
                    update.phase,
                    Phase::Checking | Phase::Downloading | Phase::Ready
                )
            {
                fail(update, Failure::NotSupported);
            }
            self.publish_desktop_update(&desktop.status);
        }
        Ok(())
    }

    pub(crate) fn unregister_desktop_update(&self, owner: Uuid) {
        let mut desktop = self.updates.desktop.locked();
        if desktop.owner != Some(owner) {
            return;
        }
        desktop.owner = None;
        desktop.status.capability = None;
        if let Some(update) = desktop.status.update.as_mut()
            && !matches!(update.phase, Phase::Failed | Phase::Relaunching)
        {
            fail(update, Failure::Interrupted);
        }
        self.publish_desktop_update(&desktop.status);
    }

    pub(crate) fn prepare_desktop_update(
        self: &Arc<Self>,
        target: DesktopUpdateTarget,
    ) -> Result<DesktopUpdateId, RpcError> {
        let mut desktop = self.updates.desktop.locked();
        if desktop.status.capability != Some(Capability::Available) || *self.closing.borrow() {
            return Err(error(Failure::NotSupported));
        }
        newer_on_channel(&target, VERSION).map_err(error)?;
        if let Some(active) = &desktop.status.update {
            if active.phase == Phase::Ready && active.target == target {
                return Ok(DesktopUpdateId {
                    update_id: active.update_id.clone(),
                });
            }
            if active.phase != Phase::Failed {
                return Err(error(Failure::AlreadyUpdating));
            }
        }
        let update_id = Uuid::new_v4().to_string();
        desktop.status.update = Some(DesktopUpdateState {
            update_id: update_id.clone(),
            target,
            phase: Phase::Checking,
            progress_percent: None,
            failure: None,
        });
        self.publish_desktop_update(&desktop.status);
        self.desktop_update_deadline(
            update_id.clone(),
            DESKTOP_PREPARE_TIMEOUT,
            Deadline::Prepare,
        );
        Ok(DesktopUpdateId { update_id })
    }

    pub(crate) fn desktop_update_ready(&self, id: &DesktopUpdateId) -> Result<(), RpcError> {
        let desktop = self.updates.desktop.locked();
        let update = desktop
            .status
            .update
            .as_ref()
            .filter(|state| state.update_id == id.update_id)
            .ok_or(ErrorCode::InvalidParams)?;
        if let Some(failure) = update.failure {
            return Err(error(failure));
        }
        if !matches!(
            update.phase,
            Phase::Ready | Phase::Installing | Phase::Relaunching
        ) {
            return Err(ErrorCode::InvalidParams.into());
        }
        Ok(())
    }

    pub(crate) fn commit_desktop_update(self: &Arc<Self>, id: DesktopUpdateId) {
        let mut desktop = self.updates.desktop.locked();
        if let Some(update) = desktop.status.update.as_mut()
            && update.update_id == id.update_id
            && update.phase == Phase::Ready
        {
            update.phase = Phase::Installing;
            self.publish_desktop_update(&desktop.status);
            self.desktop_update_deadline(id.update_id, DESKTOP_INSTALL_TIMEOUT, Deadline::Install);
        }
    }

    pub(crate) fn report_desktop_update(
        self: &Arc<Self>,
        owner: Uuid,
        report: DesktopUpdateReport,
    ) -> Result<(), RpcError> {
        let mut desktop = self.updates.desktop.locked();
        if desktop.owner != Some(owner) {
            return Err(ErrorCode::LocalOwnerRequired.into());
        }
        let update = desktop
            .status
            .update
            .as_mut()
            .filter(|update| update.update_id == report.update_id && update.phase != Phase::Failed)
            .ok_or(ErrorCode::InvalidParams)?;
        match report.state {
            Report::Downloading { progress_percent }
                if matches!(update.phase, Phase::Checking | Phase::Downloading) =>
            {
                update.phase = Phase::Downloading;
                update.progress_percent = progress_percent.map(|percent| percent.min(100));
            }
            Report::Ready if update.phase == Phase::Downloading => {
                update.phase = Phase::Ready;
                update.progress_percent = None;
                self.desktop_update_deadline(report.update_id, DESKTOP_READY_TTL, Deadline::Ready);
            }
            Report::Relaunching if update.phase == Phase::Installing => {
                update.phase = Phase::Relaunching;
            }
            Report::Failed { failure } => fail(update, failure),
            Report::Downloading { .. } | Report::Ready | Report::Relaunching => {
                return Err(ErrorCode::InvalidParams.into());
            }
        }
        self.publish_desktop_update(&desktop.status);
        Ok(())
    }

    fn desktop_update_deadline(
        self: &Arc<Self>,
        id: String,
        timeout: Duration,
        deadline: Deadline,
    ) {
        let engine = Arc::downgrade(self);
        let elapsed = tokio::time::sleep(timeout);
        tokio::spawn(async move {
            elapsed.await;
            if let Some(engine) = engine.upgrade() {
                engine.expire_desktop_update(&id, deadline);
            }
        });
    }

    fn expire_desktop_update(&self, id: &str, deadline: Deadline) {
        let mut desktop = self.updates.desktop.locked();
        let disconnected = desktop.owner.is_none();
        if let Some(update) = desktop.status.update.as_mut()
            && update.update_id == id
            && deadline.applies(update.phase)
        {
            fail(update, deadline.failure(disconnected));
            self.publish_desktop_update(&desktop.status);
        }
    }
}

#[derive(Clone, Copy)]
enum Deadline {
    Prepare,
    Ready,
    Install,
}

impl Deadline {
    fn failure(self, disconnected: bool) -> Failure {
        if disconnected {
            return Failure::Interrupted;
        }
        match self {
            Self::Prepare | Self::Install => Failure::Timeout,
            Self::Ready => Failure::PreparationExpired,
        }
    }

    fn applies(self, phase: Phase) -> bool {
        match self {
            Self::Prepare => matches!(phase, Phase::Checking | Phase::Downloading),
            Self::Ready => phase == Phase::Ready,
            Self::Install => matches!(phase, Phase::Installing | Phase::Relaunching),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Arc<Engine> {
        let launcher = crate::agent::launcher::Launcher::new(
            s1_provider::AgentRegistry::empty(),
            s1_provider::Env::new(),
        );
        Engine::new(
            Arc::new(crate::store::Store::open_in_memory().unwrap()),
            Arc::new(launcher),
            "desktop-update",
        )
    }

    fn target() -> DesktopUpdateTarget {
        let current = semver::Version::parse(VERSION).unwrap();
        let channel = if current.pre.is_empty() {
            ReleaseChannel::Stable
        } else {
            ReleaseChannel::Nightly
        };
        let suffix = if channel == ReleaseChannel::Stable {
            ""
        } else {
            "-nightly.20991231.1"
        };
        DesktopUpdateTarget {
            target_version: format!("{}.0.0{suffix}", current.major + 1),
            channel,
        }
    }

    fn register(engine: &Engine, owner: Uuid, capability: Capability) -> Result<(), RpcError> {
        engine.register_desktop_update(
            owner,
            DesktopUpdateRegistration {
                capability,
                version: VERSION.into(),
            },
        )
    }

    fn report(
        engine: &Arc<Engine>,
        owner: Uuid,
        id: &DesktopUpdateId,
        state: Report,
    ) -> Result<(), RpcError> {
        engine.report_desktop_update(
            owner,
            DesktopUpdateReport {
                update_id: id.update_id.clone(),
                state,
            },
        )
    }

    #[tokio::test]
    async fn desktop_update_snapshot_and_events_follow_the_registered_owner_and_commit() {
        let engine = engine();
        let owner = Uuid::new_v4();
        assert_eq!(
            register(&engine, owner, Capability::Available),
            Err(error(Failure::NotSupported))
        );
        engine.set_supervised(true);
        register(&engine, owner, Capability::Disabled).unwrap();
        assert_eq!(
            engine.prepare_desktop_update(target()),
            Err(error(Failure::NotSupported))
        );
        let other = Uuid::new_v4();
        assert_eq!(
            register(&engine, other, Capability::Available),
            Err(error(Failure::AlreadyUpdating))
        );
        register(&engine, owner, Capability::Available).unwrap();
        let id = engine.prepare_desktop_update(target()).unwrap();
        assert!(engine.desktop_update_ready(&id).is_err());
        assert_eq!(
            report(&engine, other, &id, Report::Ready).unwrap_err().code,
            ErrorCode::LocalOwnerRequired
        );
        let mut events = engine.hub().subscribe_env();
        report(
            &engine,
            owner,
            &id,
            Report::Downloading {
                progress_percent: Some(34),
            },
        )
        .unwrap();
        let event = events.recv().await.unwrap().env_event().unwrap();
        let snapshot = engine
            .env_snapshot(0)
            .await
            .unwrap()
            .desktop_update
            .unwrap();
        assert_eq!(snapshot.update.as_ref().unwrap().progress_percent, Some(34));
        assert!(
            matches!(event, EnvEvent::DaemonUpdateChanged { desktop: Some(status), .. } if status == snapshot)
        );
        report(&engine, owner, &id, Report::Ready).unwrap();
        engine.desktop_update_ready(&id).unwrap();
        engine.commit_desktop_update(id.clone());
        assert_eq!(
            engine.desktop_update_status().update.unwrap().phase,
            Phase::Installing
        );
        report(&engine, owner, &id, Report::Relaunching).unwrap();
        engine.unregister_desktop_update(owner);
        let status = engine.desktop_update_status();
        assert!(status.capability.is_none());
        assert_eq!(status.update.unwrap().phase, Phase::Relaunching);
        let restarted = self::engine();
        assert_eq!(
            restarted.desktop_update_status(),
            DesktopUpdateStatus::default()
        );
    }

    #[tokio::test]
    async fn desktop_update_rpc_accepts_host_reports_only_from_the_local_owner() {
        use crate::rpc::server::{self, Principal, SessionRef};
        use s1_client_core::net::DaemonClient;
        use s1_protocol::{
            ops::{
                DesktopUpdateCommit, DesktopUpdatePrepare, DesktopUpdateRegister,
                DesktopUpdateReport as ReportOp, Empty, EnvSubscribe,
            },
            remote::{Grants, Scope},
        };
        use s1_transport::{Connection, LocalListener};

        let engine = engine();
        engine.set_supervised(true);
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("s");
        let listener = LocalListener::bind(&socket).await.unwrap();
        let server = tokio::spawn(server::serve(engine.clone(), listener));
        let (owner, mut owner_events) = DaemonClient::connect(&socket).await.unwrap();
        owner.hello("desktop").await.unwrap();
        let reg = DesktopUpdateRegistration {
            capability: Capability::Available,
            version: VERSION.into(),
        };
        owner.request::<DesktopUpdateRegister>(&reg).await.unwrap();
        owner.request::<EnvSubscribe>(&Empty {}).await.unwrap();

        let paired = |scopes: &[Scope]| {
            let (client, conn) = tokio::io::duplex(16_384);
            let principal = Principal::PairedClient {
                grants: Grants::from_scopes(scopes),
                session: SessionRef::new("paired-test".into()),
            };
            tokio::spawn(server::handle_as(
                engine.clone(),
                Connection::new(conn),
                principal,
                std::future::pending(),
            ));
            DaemonClient::over(Connection::new(client)).0
        };
        let observer = paired(&[Scope::Read]);
        assert!(
            observer
                .hello("observer")
                .await
                .unwrap()
                .update
                .daemon_update_denied
        );
        assert_eq!(
            observer
                .request::<DesktopUpdatePrepare>(&target())
                .await
                .unwrap_err()
                .code,
            ErrorCode::InsufficientScope
        );
        let maintainer = paired(&[Scope::Maintain, Scope::Read]);
        let hello = maintainer.hello("maintainer").await.unwrap();
        assert_eq!(hello.update.desktop_update, Some(Capability::Available));
        assert_eq!(
            maintainer
                .request::<DesktopUpdateRegister>(&reg)
                .await
                .unwrap_err()
                .code,
            ErrorCode::LocalOwnerRequired
        );

        let id = maintainer
            .request::<DesktopUpdatePrepare>(&target())
            .await
            .unwrap();
        assert!(matches!(
            owner_events.recv().await.unwrap().env_event(),
            Some(EnvEvent::DaemonUpdateChanged { desktop: Some(status), .. })
                if status.update.as_ref().is_some_and(|update| update.update_id == id.update_id && update.phase == Phase::Checking)
        ));
        let progress = DesktopUpdateReport {
            update_id: id.update_id.clone(),
            state: Report::Downloading {
                progress_percent: Some(62),
            },
        };
        assert_eq!(
            maintainer
                .request::<ReportOp>(&progress)
                .await
                .unwrap_err()
                .code,
            ErrorCode::LocalOwnerRequired
        );
        owner.request::<ReportOp>(&progress).await.unwrap();
        owner
            .request::<ReportOp>(&DesktopUpdateReport {
                update_id: id.update_id.clone(),
                state: Report::Ready,
            })
            .await
            .unwrap();
        let recovered = maintainer
            .request::<EnvSubscribe>(&Empty {})
            .await
            .unwrap()
            .desktop_update
            .unwrap()
            .update
            .unwrap();
        assert_eq!(recovered.update_id, id.update_id);
        assert_eq!(recovered.phase, Phase::Ready);
        assert_eq!(
            observer
                .request::<DesktopUpdateCommit>(&id)
                .await
                .unwrap_err()
                .code,
            ErrorCode::InsufficientScope
        );
        maintainer
            .request::<DesktopUpdateCommit>(&id)
            .await
            .unwrap();
        loop {
            let event = owner_events.recv().await.unwrap().env_event();
            if matches!(event, Some(EnvEvent::DaemonUpdateChanged { desktop: Some(status), .. })
                if status.update.as_ref().is_some_and(|update| update.update_id == id.update_id && update.phase == Phase::Installing))
            {
                break;
            }
        }
        server.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn desktop_update_ready_lease_has_a_distinct_failure_and_can_be_renewed() {
        let engine = engine();
        engine.set_supervised(true);
        let owner = Uuid::new_v4();
        register(&engine, owner, Capability::Available).unwrap();
        let first = engine.prepare_desktop_update(target()).unwrap();
        report(
            &engine,
            owner,
            &first,
            Report::Downloading {
                progress_percent: None,
            },
        )
        .unwrap();
        report(&engine, owner, &first, Report::Ready).unwrap();
        assert_eq!(engine.prepare_desktop_update(target()).unwrap(), first);

        let mut events = engine.hub().subscribe_env();
        tokio::time::advance(DESKTOP_READY_TTL).await;
        if engine.desktop_update_ready(&first).is_ok() {
            events.recv().await.unwrap();
        }
        let error = engine.desktop_update_ready(&first).unwrap_err();
        assert_eq!(error.params["desktop_failure"], "preparation_expired");
        assert_ne!(engine.prepare_desktop_update(target()).unwrap(), first);
    }

    #[tokio::test(start_paused = true)]
    async fn desktop_update_deadlines_and_disconnect_end_the_current_attempt() {
        let engine = engine();
        engine.set_supervised(true);
        let owner = Uuid::new_v4();
        register(&engine, owner, Capability::Available).unwrap();
        let mut events = engine.hub().subscribe_env();
        let first = engine.prepare_desktop_update(target()).unwrap();
        events.recv().await.unwrap();
        tokio::time::advance(DESKTOP_PREPARE_TIMEOUT).await;
        events.recv().await.unwrap();
        assert_eq!(
            engine.desktop_update_ready(&first),
            Err(error(Failure::Timeout))
        );
        let second = engine.prepare_desktop_update(target()).unwrap();
        assert_ne!(first, second);
        assert!(report(&engine, owner, &first, Report::Ready).is_err());
        engine.unregister_desktop_update(owner);
        assert_eq!(
            engine.desktop_update_ready(&second),
            Err(error(Failure::Interrupted))
        );

        register(&engine, owner, Capability::Available).unwrap();
        let third = engine.prepare_desktop_update(target()).unwrap();
        report(
            &engine,
            owner,
            &third,
            Report::Downloading {
                progress_percent: None,
            },
        )
        .unwrap();
        report(&engine, owner, &third, Report::Ready).unwrap();
        engine.commit_desktop_update(third.clone());
        tokio::time::advance(DESKTOP_INSTALL_TIMEOUT).await;
        let mut events = engine.hub().subscribe_env();
        if engine.desktop_update_ready(&third).is_ok() {
            events.recv().await.unwrap();
        }
        assert_eq!(
            engine.desktop_update_ready(&third),
            Err(error(Failure::Timeout))
        );
    }
}
