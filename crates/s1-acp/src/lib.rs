mod agy;
pub use agy::setup as agy_setup;
mod client_policy;
mod elicitation;
mod grok;
pub use grok::cloud as grok_cloud;
pub use grok::setup as grok_setup;
pub mod mcp;
mod media;
pub mod normalize;
mod peer;
pub mod probe;
pub mod profile;
pub mod protocol;
pub mod session;
mod updates;

use std::path::PathBuf;

use s1_protocol::model::{Capabilities, ProviderCatalog};
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};

pub use profile::{
    AcpProfile, ClientPolicy, Launch, ModeLaunch, ProbeHistory, ProbeStrategy, Vendor,
    VersionSource,
};

#[derive(Clone, Debug)]
pub struct AcpProvider {
    profile: AcpProfile,
}

impl AcpProvider {
    pub fn new(profile: AcpProfile) -> Self {
        Self { profile }
    }

    pub fn generic() -> Self {
        Self::new(AcpProfile::generic())
    }

    pub fn agy() -> Self {
        Self::new(AcpProfile::agy())
    }

    pub fn dsh() -> Self {
        Self::new(AcpProfile::dsh())
    }

    pub fn grok() -> Self {
        Self::new(AcpProfile::grok())
    }
}

impl Provider for AcpProvider {
    fn capabilities(&self) -> Capabilities {
        self.profile.capabilities.clone()
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let profile = self.profile.clone();
        if !config.cloud {
            return Box::pin(session::start(profile, config));
        }
        Box::pin(async move {
            match profile.vendor {
                Some(Vendor::Grok) => Ok(grok::cloud::start(config, grok::cloud::POLL)),
                None => Err(StartError::Failed(format!(
                    "{} has no cloud agents",
                    profile.harness
                ))),
            }
        })
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        let profile = self.profile.clone();
        Box::pin(async move { probe::probe(&profile, command).await })
    }

    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: PathBuf,
    ) -> BoxFuture<Option<ProviderCatalog>> {
        let profile = self.profile.clone();
        Box::pin(async move {
            match profile.vendor {
                Some(Vendor::Grok) => grok::catalog::read(&profile, &command, &cwd).await,
                None => Some(ProviderCatalog::default()),
            }
        })
    }
}
