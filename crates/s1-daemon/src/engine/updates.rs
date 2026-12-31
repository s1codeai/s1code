mod agent;
mod desktop;

pub(super) use agent::AgentUpdates;

use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use super::Engine;
use crate::service::update::{self, GitHub, ReleaseIndex, ServiceChild, VERSION};
use crate::sync::LockExt;
use s1_protocol::event::EnvEvent;
use s1_protocol::update::{
    DaemonInstallation, DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted,
    DaemonUpdateFailure as Failure, DaemonUpdateParams, DaemonUpdatePhase as Phase,
    DaemonUpdateState, UpdateCapabilities,
};
use s1_protocol::{ErrorCode, RpcError};

impl Engine {
    pub fn set_service_child(&self, child: Arc<ServiceChild>) -> std::io::Result<()> {
        self.updates
            .child
            .set(child)
            .map_err(|_| std::io::ErrorKind::AlreadyExists.into())
    }

    fn installation(&self) -> DaemonInstallation {
        if self.updates.child.get().is_some() {
            DaemonInstallation::Service
        } else if self.supervised.load(Ordering::Relaxed) {
            DaemonInstallation::AppBundled
        } else {
            DaemonInstallation::Foreground
        }
    }

    pub(crate) fn update_capabilities(&self) -> UpdateCapabilities {
        let installation = self.installation();
        let supported =
            installation == DaemonInstallation::Service && update::signing_key().is_some();
        UpdateCapabilities {
            installation: Some(installation),
            desktop_update: self.desktop_update_status().capability,
            self_update: supported,
            staging: supported,
            agent_update: true,
            channel: update::channel(VERSION),
            ..Default::default()
        }
    }

    pub(crate) async fn daemon_release(
        &self,
        params: DaemonReleaseQuery,
    ) -> Result<Option<DaemonRelease>, RpcError> {
        self.updates
            .index
            .get(&self.updates.github, params.channel)
            .await
            .map_err(rpc_error)
    }

    pub(crate) async fn update_daemon(
        &self,
        params: DaemonUpdateParams,
    ) -> Result<DaemonUpdateAccepted, RpcError> {
        let unsupported = || {
            rpc_error(Failure::NotSupported {
                installation: self.installation(),
            })
        };
        let child = self
            .updates
            .child
            .get()
            .filter(|_| self.update_capabilities().self_update)
            .ok_or_else(unsupported)?;
        update::target_version(&params.target_version, VERSION, params.channel)
            .map_err(rpc_error)?;
        let _operation = self
            .updates
            .operation
            .try_lock()
            .map_err(|_| rpc_error(Failure::AlreadyUpdating))?;
        if self
            .updates
            .state
            .locked()
            .as_ref()
            .is_some_and(|state| state.phase == Phase::Restarting)
        {
            return Err(rpc_error(Failure::AlreadyUpdating));
        }
        let paths = self.paths.locked().clone();
        let target = params.target_version;
        let report = |phase, percent| self.publish_update(&target, phase, percent, None);
        report(Phase::Downloading, None);
        let updated = async {
            update::stage(
                &self.updates.github,
                &paths.home,
                &paths.database,
                &target,
                child.protocol(),
                report,
            )
            .await?;
            report(Phase::Staged, None);
            accept_staged(target.clone(), params.stage_only, |version| async {
                let id = child.request_update(version).await?;
                report(Phase::Restarting, None);
                Ok(id)
            })
            .await
        }
        .await;
        match updated {
            Ok(accepted) => Ok(accepted),
            Err(failure) => {
                self.publish_update(&target, Phase::Failed, None, Some(failure.clone()));
                Err(rpc_error(failure))
            }
        }
    }

    fn publish_update(
        &self,
        version: &str,
        phase: Phase,
        progress_percent: Option<u8>,
        failure: Option<Failure>,
    ) {
        let update = DaemonUpdateState {
            target_version: version.to_string(),
            phase,
            progress_percent,
            failure,
        };
        *self.updates.state.locked() = Some(update.clone());
        self.hub().publish_env(&EnvEvent::DaemonUpdateChanged {
            update: Some(update),
            desktop: None,
        });
    }

    pub(crate) async fn update_response_written(&self, id: String) {
        if let Some(child) = self.updates.child.get() {
            child.restart_ready(id).await;
        }
    }
}

#[derive(Default)]
pub(super) struct DaemonUpdates {
    desktop: Mutex<desktop::DesktopUpdates>,
    pub(super) child: OnceLock<Arc<ServiceChild>>,
    pub(super) state: Mutex<Option<DaemonUpdateState>>,
    operation: tokio::sync::Mutex<()>,
    github: GitHub,
    index: ReleaseIndex,
}

async fn accept_staged<Fut>(
    target_version: String,
    stage_only: bool,
    activate: impl FnOnce(String) -> Fut,
) -> Result<DaemonUpdateAccepted, Failure>
where
    Fut: Future<Output = Result<String, Failure>>,
{
    let update_id = if stage_only {
        None
    } else {
        Some(activate(target_version.clone()).await?)
    };
    Ok(DaemonUpdateAccepted {
        target_version,
        update_id,
        staged_only: stage_only,
    })
}

fn rpc_error(failure: Failure) -> RpcError {
    let code = if matches!(failure, Failure::NotSupported { .. }) {
        ErrorCode::UpdateUnsupported
    } else {
        ErrorCode::UpdateFailed
    };
    RpcError::new(code).with(
        "failure",
        serde_json::to_value(failure).expect("typed update failure"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn service_update_stage_only_does_not_request_activation() {
        let result = accept_staged("1.2.3".into(), true, |_| async {
            panic!("staging requested a launcher restart")
        })
        .await
        .unwrap();
        assert!(result.staged_only);
        assert!(result.update_id.is_none());
        assert_eq!(result.target_version, "1.2.3");
    }
}
