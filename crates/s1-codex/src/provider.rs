use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::model::{AgentKind, Capabilities, ProviderCatalog};
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, Searched, SessionConfig,
    StartError, TextError, TextRequest,
};
use serde_json::Value;

use crate::pool::Pool;
use crate::probe;
use crate::text;

#[derive(Clone, Default)]
pub struct CodexProvider {
    pool: Arc<Pool>,
}

impl CodexProvider {
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn with_idle_timeout(idle_timeout: Duration) -> Self {
        Self {
            pool: Arc::new(Pool::new(idle_timeout)),
        }
    }
}

impl Provider for CodexProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(AgentKind::Codex)
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let pool = self.pool.clone();
        Box::pin(async move { pool.start(config).await })
    }

    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: PathBuf,
    ) -> BoxFuture<Option<ProviderCatalog>> {
        Box::pin(async move { probe::workspace_catalog(&command, &cwd).await })
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async move { probe::probe(&command).await })
    }

    fn shutdown(&self) -> BoxFuture<()> {
        let pool = self.pool.clone();
        Box::pin(async move { pool.shutdown().await })
    }

    fn text_model(&self) -> Option<&'static str> {
        Some(text::TEXT_MODEL)
    }

    fn generate(&self, request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
        Box::pin(text::generate(request))
    }

    fn goes_online(&self) -> bool {
        true
    }

    fn look_online(&self, request: TextRequest) -> BoxFuture<Result<Searched, TextError>> {
        Box::pin(text::look_online(request))
    }
}
