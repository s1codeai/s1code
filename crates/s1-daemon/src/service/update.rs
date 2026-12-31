#[cfg(unix)]
mod ipc;
#[cfg(unix)]
mod launcher;
#[cfg(unix)]
mod prune;
#[cfg(unix)]
mod release;
#[cfg(unix)]
mod state;

#[cfg(unix)]
pub use ipc::{LAUNCHER_CONTEXT_ENV, ServiceChild};
#[cfg(unix)]
pub(super) use launcher::{install_launcher, launcher_path};
#[cfg(unix)]
pub use launcher::{launch, preflight, serve_lock};
#[cfg(unix)]
pub use prune::RuntimeStatus;
#[cfg(unix)]
pub(super) use prune::runtime_status;
#[cfg(unix)]
pub(crate) use release::{GitHub, ReleaseIndex, channel, signing_key, stage, target_version};

pub use s1_protocol::update::VERSION;

#[cfg(unix)]
const STAGING_PREFIX: &str = ".staging-";

#[cfg(not(unix))]
mod portable {
    use std::fs::{self, File};
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Arc;

    use anyhow::{Context, Result, bail};
    use s1_protocol::update::{
        DaemonInstallation, DaemonRelease, DaemonUpdateFailure, DaemonUpdatePhase, ReleaseChannel,
        UpdateOutcome,
    };

    pub const LAUNCHER_CONTEXT_ENV: &str = "S1_SERVICE_LAUNCHER_CONTEXT";

    #[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
    pub struct RuntimeStatus {
        pub disk_bytes: u64,
        pub retained_versions: Vec<String>,
    }

    #[derive(Default)]
    pub struct GitHub;

    #[derive(Default)]
    pub struct ReleaseIndex;

    impl ReleaseIndex {
        pub(crate) async fn get(
            &self,
            _source: &GitHub,
            _channel: ReleaseChannel,
        ) -> Result<Option<DaemonRelease>, DaemonUpdateFailure> {
            Ok(None)
        }
    }

    pub struct ServiceChild;

    impl ServiceChild {
        pub fn from_environment() -> Result<Option<Arc<Self>>> {
            Ok(None)
        }

        pub async fn stopped(&self) {
            std::future::pending::<()>().await;
        }

        pub async fn authorize_start(&self) -> Result<()> {
            Ok(())
        }

        pub fn is_trial(&self) -> bool {
            false
        }

        pub async fn activate(&self) -> Result<()> {
            Ok(())
        }

        pub fn protocol(&self) -> u32 {
            0
        }

        pub fn outcome(&self) -> Option<UpdateOutcome> {
            None
        }

        pub async fn request_update(
            &self,
            _version: String,
        ) -> Result<String, DaemonUpdateFailure> {
            Err(DaemonUpdateFailure::NotSupported {
                installation: DaemonInstallation::AppBundled,
            })
        }

        pub async fn restart_ready(&self, _id: String) {}
    }

    pub(crate) fn channel(_text: &str) -> Option<ReleaseChannel> {
        None
    }

    pub(crate) fn signing_key() -> Option<[u8; 32]> {
        None
    }

    pub(crate) fn target_version(
        _target: &str,
        _current: &str,
        _track: Option<ReleaseChannel>,
    ) -> Result<(), DaemonUpdateFailure> {
        Err(DaemonUpdateFailure::NotSupported {
            installation: DaemonInstallation::AppBundled,
        })
    }

    pub(crate) async fn stage(
        _source: &GitHub,
        _home: &Path,
        _database: &Path,
        _version: &str,
        _protocol: u32,
        _report: impl Fn(DaemonUpdatePhase, Option<u8>),
    ) -> Result<(), DaemonUpdateFailure> {
        Err(DaemonUpdateFailure::NotSupported {
            installation: DaemonInstallation::AppBundled,
        })
    }

    pub fn preflight(_database: &Path, _protocol: u32) -> Result<()> {
        bail!("service preflight requires macOS or Linux")
    }

    pub async fn launch(_home: &Path, _socket: &Path, _bind: Option<SocketAddr>) -> Result<()> {
        bail!("service launcher requires macOS or Linux")
    }

    pub fn serve_lock(home: &Path, _service: bool) -> Result<File> {
        let dir = home.join("run");
        fs::create_dir_all(&dir)?;
        let path = home.join(s1_protocol::platform::DAEMON_LOCK);
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        file.try_lock()
            .with_context(|| format!("another s1-daemon is already serving {}", home.display()))?;
        Ok(file)
    }
}

#[cfg(not(unix))]
pub(crate) use portable::{GitHub, ReleaseIndex, channel, signing_key, stage, target_version};
#[cfg(not(unix))]
pub use portable::{
    LAUNCHER_CONTEXT_ENV, RuntimeStatus, ServiceChild, launch, preflight, serve_lock,
};
