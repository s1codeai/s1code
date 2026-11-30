use std::ffi::OsString;
use std::path::Path;

use s1_acp::AgentProcess;
use s1_acp::jsonrpc::{Incoming, RpcPeer, Tap};
use s1_acp::registry::{AgentRegistry, AgentSpec};
use tokio::sync::mpsc;

pub struct Launched {
    pub peer: RpcPeer,
    pub incoming: mpsc::UnboundedReceiver<Incoming>,
    pub process: Option<AgentProcess>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("agent {0} is not registered")]
    Unknown(String),
    #[error("agent command {0} not found")]
    NotInstalled(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub trait AgentLauncher: Send + Sync + 'static {
    fn launch(&self, agent_id: &str, cwd: &Path, tap: Option<Tap>)
    -> Result<Launched, LaunchError>;
    fn registry(&self) -> &AgentRegistry;
}

pub struct ProcessLauncher {
    registry: AgentRegistry,
    path: Option<OsString>,
}

impl ProcessLauncher {
    pub fn new(registry: AgentRegistry) -> Self {
        Self {
            registry,
            path: std::env::var_os("PATH"),
        }
    }

    pub fn path(&self) -> Option<&std::ffi::OsStr> {
        self.path.as_deref()
    }

    fn spec(&self, agent_id: &str) -> Result<&AgentSpec, LaunchError> {
        self.registry
            .get(agent_id)
            .ok_or_else(|| LaunchError::Unknown(agent_id.to_owned()))
    }
}

impl AgentLauncher for ProcessLauncher {
    fn launch(
        &self,
        agent_id: &str,
        cwd: &Path,
        tap: Option<Tap>,
    ) -> Result<Launched, LaunchError> {
        let spec = self.spec(agent_id)?;
        let resolved = self
            .registry
            .resolve(spec, self.path.as_deref())
            .ok_or_else(|| LaunchError::NotInstalled(spec.command.clone()))?;
        let (process, peer, incoming) =
            AgentProcess::spawn(&spec.command(Some(&resolved)), cwd, tap)?;
        Ok(Launched {
            peer,
            incoming,
            process: Some(process),
        })
    }

    fn registry(&self) -> &AgentRegistry {
        &self.registry
    }
}
