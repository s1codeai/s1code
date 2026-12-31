pub mod launch;
pub mod normalize;
pub mod probe;
mod process;
mod rpc;
pub mod session;
pub mod setup;

use s1_protocol::model::{AgentKind, Capabilities};
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};

pub use rpc::Dialect;

#[derive(Clone, Default)]
pub struct PiProvider;

impl PiProvider {
    pub fn new() -> Self {
        Self
    }
}

impl Provider for PiProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(AgentKind::Pi)
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        Box::pin(session::start(config))
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(probe::probe(command))
    }

    fn efforts(&self) -> Vec<String> {
        normalize::THINKING_LEVELS
            .iter()
            .map(|level| (*level).to_owned())
            .collect()
    }
}
