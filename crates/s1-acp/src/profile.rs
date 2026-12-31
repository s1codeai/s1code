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
    GrokInitialize,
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
    AutoAsks,
    FullAccessOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpCallShape {
    CallMcpTool,
    UseTool,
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
    pub mode_launch: Option<ModeLaunch>,
    pub mcp_exposure: Option<ToolExposure>,
    pub mcp_call: Option<McpCallShape>,
    pub vendor: Option<Vendor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModeLaunch {
    Env {
        variable: &'static str,
        values: Vec<(PermissionMode, &'static str)>,
    },
    Args(Vec<(PermissionMode, Vec<&'static str>)>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub args: Vec<String>,
    pub env: Option<(&'static str, &'static str)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Grok,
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
            mode_launch: None,
            mcp_exposure: Some(ToolExposure::DeferredProxy),
            mcp_call: None,
            vendor: None,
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
            mode_launch: None,
            mcp_exposure: Some(ToolExposure::DeferredProxy),
            mcp_call: Some(McpCallShape::CallMcpTool),
            vendor: None,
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
            mode_launch: Some(ModeLaunch::Env {
                variable: "DSH_PERMISSION_MODE",
                values: vec![
                    (PermissionMode::ApprovalRequired, "read-only"),
                    (PermissionMode::AutoAcceptEdits, "workspace-write"),
                    (PermissionMode::Auto, "workspace-write"),
                    (PermissionMode::FullAccess, "danger-full-access"),
                ],
            }),
            mcp_exposure: Some(ToolExposure::DeferredProxy),
            mcp_call: None,
            vendor: None,
        }
    }

    pub fn grok() -> Self {
        Self {
            harness: "Grok Build",
            subcommand: vec!["agent".into(), "stdio".into()],
            capabilities: Capabilities::of(AgentKind::Grok),
            mode_map: Vec::new(),
            probe: ProbeStrategy::GrokInitialize,
            subagent_mirror: false,
            client_policy: ClientPolicy::AutoAsks,
            mode_launch: Some(ModeLaunch::Args(vec![
                (
                    PermissionMode::ApprovalRequired,
                    vec!["--permission-mode", "default", "agent", "stdio"],
                ),
                (
                    PermissionMode::AutoAcceptEdits,
                    vec!["--permission-mode", "default", "agent", "stdio"],
                ),
                (
                    PermissionMode::Auto,
                    vec!["--permission-mode", "auto", "agent", "stdio"],
                ),
                (
                    PermissionMode::FullAccess,
                    vec!["agent", "--always-approve", "stdio"],
                ),
            ])),
            mcp_exposure: Some(ToolExposure::DeferredProxy),
            mcp_call: Some(McpCallShape::UseTool),
            vendor: Some(Vendor::Grok),
        }
    }

    pub fn launch(&self, mode: PermissionMode) -> Launch {
        let mut launch = Launch {
            args: self.subcommand.clone(),
            env: None,
        };
        match &self.mode_launch {
            Some(ModeLaunch::Env { variable, values }) => {
                launch.env = pick(values, mode).map(|value| (*variable, *value));
            }
            Some(ModeLaunch::Args(values)) => {
                if let Some(args) = pick(values, mode) {
                    launch.args = args.iter().map(|arg| (*arg).to_owned()).collect();
                }
            }
            None => {}
        }
        launch
    }

    pub fn mode_id(&self, mode: PermissionMode) -> Option<&str> {
        pick(&self.mode_map, mode).map(String::as_str)
    }
}

fn pick<T>(values: &[(PermissionMode, T)], mode: PermissionMode) -> Option<&T> {
    values
        .iter()
        .find(|(candidate, _)| *candidate == mode)
        .map(|(_, value)| value)
}
