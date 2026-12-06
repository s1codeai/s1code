use s1_protocol::model::Capabilities;
use s1_protocol::permission::PermissionMode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeStrategy {
    ModelsCommand { args: Vec<String> },
    AcpHandshake { dsh_temp_patch: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpProfile {
    pub subcommand: Vec<String>,
    pub capabilities: Capabilities,
    pub mode_map: Vec<(PermissionMode, String)>,
    pub probe: ProbeStrategy,
    pub subagent_mirror: bool,
    pub enforce_client_policy: bool,
}

impl AcpProfile {
    pub fn generic() -> Self {
        Self {
            subcommand: Vec::new(),
            capabilities: Capabilities {
                permission_modes: vec![
                    PermissionMode::ApprovalRequired,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::Auto,
                    PermissionMode::FullAccess,
                ],
                ..Capabilities::default()
            },
            mode_map: Vec::new(),
            probe: ProbeStrategy::AcpHandshake {
                dsh_temp_patch: false,
            },
            subagent_mirror: false,
            enforce_client_policy: true,
        }
    }

    pub fn agy() -> Self {
        Self {
            subcommand: vec!["acp".into()],
            capabilities: Capabilities {
                permission_modes: vec![
                    PermissionMode::ApprovalRequired,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::Auto,
                ],
                ..Capabilities::default()
            },
            mode_map: vec![
                (PermissionMode::ApprovalRequired, "default".into()),
                (PermissionMode::AutoAcceptEdits, "accept-edits".into()),
                (PermissionMode::Auto, "auto".into()),
            ],
            probe: ProbeStrategy::ModelsCommand {
                args: vec!["models".into()],
            },
            subagent_mirror: true,
            enforce_client_policy: false,
        }
    }

    pub fn dsh() -> Self {
        Self {
            subcommand: vec!["--profile".into(), "acp".into()],
            capabilities: Capabilities {
                permission_modes: vec![
                    PermissionMode::ApprovalRequired,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::Auto,
                    PermissionMode::FullAccess,
                ],
                ..Capabilities::default()
            },
            mode_map: Vec::new(),
            probe: ProbeStrategy::AcpHandshake {
                dsh_temp_patch: true,
            },
            subagent_mirror: false,
            enforce_client_policy: true,
        }
    }

    pub fn mode_id(&self, mode: PermissionMode) -> Option<&str> {
        self.mode_map
            .iter()
            .find(|(candidate, _)| *candidate == mode)
            .map(|(_, id)| id.as_str())
    }
}
