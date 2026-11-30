use std::path::Path;

use s1_acp::jsonrpc::{RpcPeer, Tap};
use s1_acp::registry::AgentRegistry;
use s1_daemon::launcher::{AgentLauncher, LaunchError, Launched};
use s1_fake_agent::{Frame, ReplayOptions, replay};

pub struct FakeLauncher {
    pub registry: AgentRegistry,
    pub frames: Vec<Frame>,
    pub options: ReplayOptions,
}

impl AgentLauncher for FakeLauncher {
    fn launch(
        &self,
        _agent_id: &str,
        _cwd: &Path,
        tap: Option<Tap>,
    ) -> Result<Launched, LaunchError> {
        let (client_side, agent_side) = tokio::io::duplex(1 << 16);
        let (agent_r, agent_w) = tokio::io::split(agent_side);
        let frames = self.frames.clone();
        let options = self.options;
        tokio::spawn(async move {
            let _ = replay(&frames, agent_r, agent_w, options).await;
        });
        let (client_r, client_w) = tokio::io::split(client_side);
        let (peer, incoming) = RpcPeer::start(client_r, client_w, tap);
        Ok(Launched {
            peer,
            incoming,
            process: None,
        })
    }

    fn registry(&self) -> &AgentRegistry {
        &self.registry
    }
}
