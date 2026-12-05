pub mod http;
pub mod normalize;
pub mod probe;
pub mod server;
pub mod session;

use std::sync::Arc;

use s1_protocol::attachment::AttachmentKind;
use s1_protocol::model::Capabilities;
use s1_protocol::permission::PermissionMode;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};
use tokio::sync::Mutex;

use crate::server::ManagedServer;

#[derive(Clone, Default)]
pub struct OpencodeProvider {
    shared: Arc<Mutex<Option<Arc<ManagedServer>>>>,
}

impl OpencodeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    async fn ensure_server(
        &self,
        command: &LaunchCommand,
    ) -> Result<Arc<ManagedServer>, StartError> {
        let mut slot = self.shared.lock().await;
        if let Some(existing) = slot.as_ref()
            && existing.is_alive()
        {
            return Ok(existing.clone());
        }
        let spawned = ManagedServer::spawn(command).await?;
        *slot = Some(spawned.clone());
        Ok(spawned)
    }

    pub async fn shutdown(&self) {
        let server = self.shared.lock().await.take();
        if let Some(server) = server {
            server.shutdown().await;
        }
    }
}

impl Provider for OpencodeProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            permission_modes: vec![
                PermissionMode::ApprovalRequired,
                PermissionMode::AutoAcceptEdits,
                PermissionMode::FullAccess,
            ],
            plan: true,
            steer: true,
            questions: true,
            attachments: vec![AttachmentKind::File, AttachmentKind::Image],
            reports_usage: true,
            rollback: false,
        }
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let provider = self.clone();
        Box::pin(async move {
            let launch = LaunchCommand {
                program: config.program.clone(),
                args: config.args.clone(),
                env: config.env.clone(),
            };
            let server = provider.ensure_server(&launch).await?;
            session::start_with_server(server, config).await
        })
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(probe::probe(command))
    }

    fn shutdown(&self) -> BoxFuture<()> {
        let provider = self.clone();
        Box::pin(async move { OpencodeProvider::shutdown(&provider).await })
    }
}
