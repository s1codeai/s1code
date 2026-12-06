use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, ProjectId, RequestId, ThreadId};
use crate::item::{ActionCode, DelegationStatus};
use crate::macros::string_enum;
use crate::names::{from_unit_name, unit_name};
use crate::permission::{PermissionMode, SessionScope};
use crate::task::InteractionMode;

pub type Timestamp = i64;

pub fn now_ms() -> Timestamp {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as Timestamp)
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    Idle,
    Running,
    WaitingApproval,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

impl ThreadStatus {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
    }

    pub fn parse(value: &str) -> Option<Self> {
        from_unit_name(value)
    }

    pub fn is_busy(self) -> bool {
        matches!(self, Self::Running | Self::WaitingApproval)
    }
}

string_enum! {
    #[derive(Default)]
    pub enum ProjectKind {
        #[default]
        Workspace => "workspace",
        Scratch => "scratch",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub project_id: ProjectId,
    pub name: String,
    pub workspace_root: String,
    #[serde(default)]
    pub kind: ProjectKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ProjectSummary {
    pub fn is_scratch(&self) -> bool {
        self.kind == ProjectKind::Scratch
    }
}

string_enum! {
    #[derive(Default)]
    pub enum Actor {
        #[default]
        User => "user",
        Agent => "agent",
        System => "system",
    }
}

string_enum! {
    #[derive(Default)]
    pub enum CreationSource {
        #[default]
        Web => "web",
        Mobile => "mobile",
        Mcp => "mcp",
        Provider => "provider",
        Server => "server",
        SideChat => "side_chat",
    }
}

string_enum! {
    pub enum SettledOverride {
        Settled => "settled",
        Active => "active",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_order_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_override: Option<SettledOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsettled_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_snooze_wake_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_visited_at: Option<Timestamp>,
}

impl Organization {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn settled(&self) -> bool {
        self.settled_override == Some(SettledOverride::Settled)
    }

    pub fn snoozed(&self, now: Timestamp) -> bool {
        self.snoozed_until.is_some_and(|until| until > now)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub dirty_files: u32,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default)]
    pub has_upstream: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingRequestKind {
    Approval,
    Question,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRequestSummary {
    pub request_id: RequestId,
    pub kind: PendingRequestKind,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DelegationResult {
    pub status: DelegationStatus,
    pub preview: Option<String>,
    pub completed_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation_result: Option<DelegationResult>,
    pub title: String,
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub permission_mode: PermissionMode,
    #[serde(default)]
    pub interaction_mode: InteractionMode,
    pub status: ThreadStatus,
    pub last_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub worktree_removed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_recovery: Option<crate::worktree::WorktreeRecovery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_setup: Option<crate::worktree::WorktreeSetup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status: Option<GitStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_updated_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_request: Option<PendingRequestSummary>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub created_by: Actor,
    #[serde(default)]
    pub creation_source: CreationSource,
    #[serde(default, skip_serializing_if = "Organization::is_default")]
    pub organization: Organization,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceTier {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub model_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub effort_names: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_tiers: Vec<ServiceTier>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl ModelInfo {
    pub fn new(model_id: &str, name: &str) -> Self {
        Self {
            model_id: model_id.to_owned(),
            name: name.to_owned(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Acp,
    Agy,
    Claude,
    Codex,
    Dsh,
    Fake,
    Opencode,
    Pi,
}

impl AgentKind {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
    }

    pub fn home_variable(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("CLAUDE_CONFIG_DIR"),
            Self::Codex => Some("CODEX_HOME"),
            Self::Dsh => Some("DSH_HOME"),
            Self::Pi => Some("PI_CODING_AGENT_DIR"),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Acp => "Custom ACP agent",
            Self::Agy => "Gemini",
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Dsh => "DeepSeek Harness",
            Self::Fake => "Fake Agent",
            Self::Opencode => "OpenCode",
            Self::Pi => "pi",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Checking,
    Disabled,
    NotInstalled,
    Unauthenticated,
    Ready,
}

impl AgentStatus {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub permission_modes: Vec<PermissionMode>,
    pub plan: bool,
    pub steer: bool,
    pub questions: bool,
    pub attachments: Vec<crate::attachment::AttachmentKind>,
    pub reports_usage: bool,
    pub rollback: bool,
}

impl Capabilities {
    pub fn native() -> Self {
        use crate::attachment::AttachmentKind::{File, Image};
        use PermissionMode::*;
        Self {
            permission_modes: vec![ApprovalRequired, AutoAcceptEdits, Auto, FullAccess],
            plan: true,
            steer: true,
            questions: true,
            attachments: vec![File, Image],
            reports_usage: true,
            rollback: true,
        }
    }

    pub fn narrow(&self, mode: PermissionMode) -> PermissionMode {
        self.permission_modes
            .iter()
            .copied()
            .filter(|m| *m <= mode)
            .max()
            .unwrap_or(PermissionMode::ApprovalRequired)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderState {
    Ready,
    Warning,
    Error,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAuthStatus {
    Authenticated,
    Unauthenticated,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderAuth {
    pub status: ProviderAuthStatus,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatusMessage {
    CliMissing,
    SignInRequired,
    SignInUnchecked,
    CheckIncomplete,
    ShadowHomeInvalid,
    VersionUnsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHealth {
    pub state: ProviderState,
    pub installed: bool,
    pub auth: ProviderAuth,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<ProviderStatusMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    #[serde(default = "Capabilities::native")]
    pub capabilities: Capabilities,
    pub agent_id: String,
    pub name: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelInfo>,
    pub status: AgentStatus,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub kind: AgentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<ProviderHealth>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommandInput {
    pub hint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<SlashCommandInput>,
}

string_enum! {
    pub enum SkillScope {
        User => "user",
        Project => "project",
        Plugin => "plugin",
        System => "system",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderSkill {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SkillScope>,
    pub invoke: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCatalog {
    #[serde(default)]
    pub slash_commands: Vec<SlashCommand>,
    #[serde(default)]
    pub skills: Vec<ProviderSkill>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCatalog {
    pub agent_id: String,
    pub cwd: String,
    pub checked_at: Timestamp,
    #[serde(flatten)]
    pub catalog: ProviderCatalog,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCatalogParams {
    pub agent_id: String,
    #[serde(flatten)]
    pub root: crate::workbench::WorkspaceSearchRoot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingPermission {
    pub request_id: RequestId,
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<ItemId>,
    pub action: ActionCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SessionScope>,
    pub created_at: Timestamp,
}
