mod background;
mod forms;
pub mod http;
mod limits;
pub mod normalize;
mod permissions;
mod policy;
pub mod probe;
mod recovery;
pub mod server;
pub mod session;
pub mod setup;
mod turn;

use std::sync::Arc;

use s1_protocol::model::{AgentKind, Capabilities};
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};
use tokio::sync::Mutex;

use crate::server::{Lease, ManagedServer};

#[derive(Clone, Default)]
pub struct OpencodeProvider {
    shared: Arc<Mutex<Option<SharedServer>>>,
}

struct SharedServer {
    launch: LaunchCommand,
    server: Arc<ManagedServer>,
}

impl OpencodeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    async fn ensure_server(
        &self,
        command: &LaunchCommand,
        version: Option<&str>,
    ) -> Result<(Arc<ManagedServer>, Lease), StartError> {
        let mut slot = self.shared.lock().await;
        if let Some(existing) = slot.as_ref()
            && existing.launch == *command
            && let Some(lease) = existing.server.borrow()
        {
            return Ok((existing.server.clone(), lease));
        }
        if version.is_none()
            && let Some(version) = probe::opencode_version(command).await
            && !probe::supported(&version)
        {
            return Err(probe::unsupported(&version));
        }
        let spawned = ManagedServer::spawn(command).await?;
        let lease = spawned.lease()?;
        *slot = Some(SharedServer {
            launch: command.clone(),
            server: spawned.clone(),
        });
        Ok((spawned, lease))
    }

    pub async fn shutdown(&self) {
        let server = self.shared.lock().await.take();
        if let Some(server) = server {
            server.server.shutdown().await;
        }
    }
}

impl Provider for OpencodeProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(AgentKind::Opencode)
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let provider = self.clone();
        Box::pin(async move {
            let launch = LaunchCommand {
                program: config.program.clone(),
                args: config.args.clone(),
                env: config.env.clone(),
            };
            let (server, _lease) = provider.ensure_server(&launch, None).await?;
            session::start_with_server(server, config).await
        })
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        let provider = self.clone();
        Box::pin(async move {
            let Some(version) = probe::opencode_version(&command).await else {
                return ProviderStatus::default();
            };
            if !probe::supported(&version) {
                return ProviderStatus {
                    version_unsupported: true,
                    ..ProviderStatus::installed(Some(version))
                };
            }
            match provider.ensure_server(&command, Some(&version)).await {
                Ok((server, _lease)) => probe::server_status(&server, &command.env).await,
                Err(_) => ProviderStatus::installed(Some(version)),
            }
        })
    }

    fn shutdown(&self) -> BoxFuture<()> {
        let provider = self.clone();
        Box::pin(async move { OpencodeProvider::shutdown(&provider).await })
    }
}
