mod agy;
pub use agy::setup as agy_setup;
mod client_policy;
mod elicitation;
pub mod mcp;
mod media;
pub mod normalize;
mod peer;
pub mod probe;
pub mod profile;
pub mod protocol;
pub mod session;
mod updates;

use s1_protocol::model::Capabilities;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};

pub use profile::{AcpProfile, ClientPolicy, ProbeHistory, ProbeStrategy, VersionSource};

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
}

impl Provider for AcpProvider {
    fn capabilities(&self) -> Capabilities {
        self.profile.capabilities.clone()
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let profile = self.profile.clone();
        Box::pin(session::start(profile, config))
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        let profile = self.profile.clone();
        Box::pin(async move { probe::probe(&profile, command).await })
    }
}
