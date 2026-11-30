pub mod launch;
pub mod normalize;
pub mod probe;
pub mod session;
pub mod tail;
pub mod tools;
pub mod wire;

use s1_provider::{DriverHandle, Env, ProviderStatus, SessionConfig, StartError};

#[derive(Clone, Default)]
pub struct ClaudeProvider {
    _private: (),
}

impl ClaudeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn probe(&self, env: &Env, program: &str) -> ProviderStatus {
        probe::check_status(env, program).await
    }

    pub async fn start(&self, config: SessionConfig) -> Result<DriverHandle, StartError> {
        session::start(config).await
    }
}

impl s1_provider::Provider for ClaudeProvider {
    fn start(
        &self,
        config: SessionConfig,
    ) -> s1_provider::BoxFuture<Result<DriverHandle, StartError>> {
        Box::pin(session::start(config))
    }

    fn probe(&self, env: Env, program: String) -> s1_provider::BoxFuture<ProviderStatus> {
        Box::pin(async move { probe::check_status(&env, &program).await })
    }
}
