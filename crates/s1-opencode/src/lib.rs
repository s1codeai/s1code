pub mod http;
pub mod normalize;
mod policy;
pub mod probe;
mod recovery;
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
    ) -> Result<(Arc<ManagedServer>, Lease), StartError> {
        let mut slot = self.shared.lock().await;
        if let Some(existing) = slot.as_ref()
            && existing.launch == *command
            && let Some(lease) = existing.server.borrow()
        {
            return Ok((existing.server.clone(), lease));
        }
        let spawned = ManagedServer::spawn(command).await?;
        let lease = spawned
            .borrow()
            .ok_or_else(|| StartError::Failed("OpenCode server exited".into()))?;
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
        Capabilities {
            permission_modes: vec![
                PermissionMode::ApprovalRequired,
                PermissionMode::AutoAcceptEdits,
                PermissionMode::Auto,
                PermissionMode::FullAccess,
            ],
            plan: true,
            steer: true,
            questions: false,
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
            let (server, _lease) = provider.ensure_server(&launch).await?;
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
