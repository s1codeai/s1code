use s1_protocol::model::{AgentKind, Capabilities};
use s1_protocol::permission::PermissionMode;
use s1_provider::ToolExposure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeStrategy {
    ModelsCommand {
        args: Vec<String>,
    },
    AcpHandshake {
        history: ProbeHistory,
        version: VersionSource,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionSource {
    Handshake,
    Executable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeHistory {
    AgentManaged,
    Redirected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientPolicy {
    AllModes,
    FullAccessOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpProfile {
    pub harness: &'static str,
    pub subcommand: Vec<String>,
    pub capabilities: Capabilities,
    pub mode_map: Vec<(PermissionMode, String)>,
    pub probe: ProbeStrategy,
    pub subagent_mirror: bool,
    pub client_policy: ClientPolicy,
    pub mode_env: Option<ModeEnv>,
    pub mcp_exposure: Option<ToolExposure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeEnv {
    pub variable: &'static str,
    pub values: Vec<(PermissionMode, &'static str)>,
}

impl AcpProfile {
    pub fn generic() -> Self {
        Self {
            harness: "acp",
            subcommand: Vec::new(),
            capabilities: Capabilities::of(AgentKind::Acp),
            mode_map: Vec::new(),
            probe: ProbeStrategy::AcpHandshake {
                history: ProbeHistory::AgentManaged,
                version: VersionSource::Handshake,
            },
            subagent_mirror: false,
            client_policy: ClientPolicy::AllModes,
            mode_env: None,
            mcp_exposure: Some(ToolExposure::DeferredProxy),
        }
    }

    pub fn agy() -> Self {
        Self {
            harness: "Antigravity",
            subcommand: vec!["acp".into()],
            capabilities: Capabilities::of(AgentKind::Agy),
            mode_map: vec![
                (PermissionMode::ApprovalRequired, "default".into()),
                (PermissionMode::AutoAcceptEdits, "accept-edits".into()),
                (PermissionMode::Auto, "auto".into()),
                (PermissionMode::FullAccess, "default".into()),
            ],
            probe: ProbeStrategy::ModelsCommand {
                args: vec!["models".into()],
            },
            subagent_mirror: true,
            client_policy: ClientPolicy::FullAccessOnly,
            mode_env: None,
            mcp_exposure: Some(ToolExposure::DeferredProxy),
        }
    }

    pub fn dsh() -> Self {
        Self {
            harness: "DeepSeek Harness",
            subcommand: vec!["--profile".into(), "acp".into()],
            capabilities: Capabilities::of(AgentKind::Dsh),
            mode_map: Vec::new(),
            probe: ProbeStrategy::AcpHandshake {
                history: ProbeHistory::Redirected,
                version: VersionSource::Executable,
            },
            subagent_mirror: false,
            client_policy: ClientPolicy::AllModes,
            mode_env: Some(ModeEnv {
                variable: "DSH_PERMISSION_MODE",
                values: vec![
                    (PermissionMode::ApprovalRequired, "read-only"),
                    (PermissionMode::AutoAcceptEdits, "workspace-write"),
                    (PermissionMode::Auto, "workspace-write"),
                    (PermissionMode::FullAccess, "danger-full-access"),
                ],
            }),
            mcp_exposure: Some(ToolExposure::DeferredProxy),
        }
    }

    pub fn mode_env(&self, mode: PermissionMode) -> Option<(&'static str, &'static str)> {
        let env = self.mode_env.as_ref()?;
        env.values
            .iter()
            .find(|(candidate, _)| *candidate == mode)
            .map(|(_, value)| (env.variable, *value))
    }

    pub fn mode_id(&self, mode: PermissionMode) -> Option<&str> {
        self.mode_map
            .iter()
            .find(|(candidate, _)| *candidate == mode)
            .map(|(_, id)| id.as_str())
    }
}
