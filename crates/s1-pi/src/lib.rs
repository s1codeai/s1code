pub mod extension;
mod launch;
pub mod normalize;
pub mod probe;
pub mod session;

use s1_protocol::attachment::AttachmentKind;
use s1_protocol::model::Capabilities;
use s1_protocol::permission::PermissionMode;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};

#[derive(Clone, Default)]
pub struct PiProvider;

impl PiProvider {
    pub fn new() -> Self {
        Self
    }
}

impl Provider for PiProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            permission_modes: vec![
                PermissionMode::ApprovalRequired,
                PermissionMode::AutoAcceptEdits,
                PermissionMode::FullAccess,
            ],
            plan: false,
            steer: true,
            questions: false,
            attachments: vec![AttachmentKind::Image],
            reports_usage: false,
            rollback: false,
            compact: false,
            auto_compact: false,
        }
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
