use serde::{Deserialize, Serialize};

use crate::event::StopReason;
use crate::ids::{ItemId, ProjectId, RequestId, ThreadId};
use crate::item::{ActionCode, DelegationStatus};
use crate::permission::{PermissionMode, SessionScope};
use crate::string_enum;
use crate::task::InteractionMode;

pub type Timestamp = i64;

pub fn parse_timestamp(value: &str) -> Option<Timestamp> {
    let at =
        time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).ok()?;
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

pub fn format_timestamp(at: Timestamp) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000_000)
        .ok()
        .and_then(|date| {
            date.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_owned())
}

pub fn now_ms() -> Timestamp {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as Timestamp)
        .unwrap_or_default()
}

string_enum! {
    pub enum ThreadStatus {
        Idle => "idle",
        Running => "running",
        WaitingApproval => "waiting_approval",
        Completed => "completed",
        Failed => "failed",
        Cancelled => "cancelled",
        Interrupted => "interrupted",
    }
}

impl ThreadStatus {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Running | Self::WaitingApproval)
    }
}

impl From<StopReason> for ThreadStatus {
    fn from(stop: StopReason) -> Self {
        match stop {
            StopReason::Cancelled => Self::Cancelled,
            StopReason::Failed => Self::Failed,
            StopReason::EndTurn
            | StopReason::MaxTokens
            | StopReason::MaxTurnRequests
            | StopReason::Refusal => Self::Completed,
        }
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
    pub repository_identity: Option<RepositoryIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_sparse_patterns_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_folders: Vec<ProjectTrackedFolder>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub const PROJECT_TRACKED_FOLDERS_MAX: usize = 128;
pub const PROJECT_TRACKED_FOLDER_NAME_MAX: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTrackedFolder {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryIdentity {
    pub canonical_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_key: Option<String>,
    pub root_path: String,
}

impl RepositoryIdentity {
    pub fn checkout_key(&self) -> &str {
        self.origin_key.as_deref().unwrap_or(&self.canonical_key)
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DoneMark {
    #[serde(rename = "settled", alias = "done")]
    Done,
    #[serde(rename = "active", alias = "open")]
    Open,
}

impl DoneMark {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Open => "open",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "done" => Some(Self::Done),
            "open" => Some(Self::Open),
            _ => None,
        }
    }
}

string_enum! {
    pub enum DoneBlocker {
        Archived => "archived",
        PendingRequest => "pending_request",
        Running => "running",
        QueuedMessage => "queued_message",
        BackgroundWork => "background_work",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub configuration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_order_key: Option<String>,
    #[serde(
        default,
        rename = "settled_override",
        alias = "done_mark",
        skip_serializing_if = "Option::is_none"
    )]
    pub done_mark: Option<DoneMark>,
    #[serde(
        default,
        rename = "settled_at",
        alias = "done_at",
        skip_serializing_if = "Option::is_none"
    )]
    pub done_at: Option<Timestamp>,
    #[serde(
        default,
        rename = "unsettled_at",
        alias = "reopened_at",
        skip_serializing_if = "Option::is_none"
    )]
    pub reopened_at: Option<Timestamp>,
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

    pub fn is_done(&self) -> bool {
        self.done_mark == Some(DoneMark::Done)
    }

    pub fn mark_done(&mut self, now: Timestamp) {
        let keep = self.is_done() && self.pinned_at.is_none();
        self.done_mark = Some(DoneMark::Done);
        self.done_at = if keep {
            self.done_at.or(Some(now))
        } else {
            Some(now)
        };
        self.pinned_at = None;
        self.pin_order_key = None;
        self.snoozed_until = None;
        self.snoozed_at = None;
        self.reopened_at = None;
    }

    pub fn reopen(&mut self, now: Timestamp) -> bool {
        let already = self.done_mark == Some(DoneMark::Open);
        self.done_mark = Some(DoneMark::Open);
        self.done_at = None;
        if !already {
            self.reopened_at = Some(now);
        }
        !already
    }

    pub fn snoozed(&self, now: Timestamp) -> bool {
        self.snoozed_until.is_some_and(|until| until > now)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    pub dirty_files: u32,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default)]
    pub has_upstream: bool,
    #[serde(default)]
    pub has_primary_remote: bool,
    #[serde(default)]
    pub is_default_ref: bool,
    #[serde(default)]
    pub ahead_of_default: u32,
    #[serde(default)]
    pub pr: Option<Box<crate::pull_request::GitStatusPullRequest>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pr_lookup_failed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_tree: Option<GitLineChanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_changes: Option<GitBranchChanges>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLineChanges {
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBranchChanges {
    pub base_ref: Option<String>,
    #[serde(flatten)]
    pub lines: GitLineChanges,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DelegationResult {
    pub status: DelegationStatus,
    pub preview: Option<String>,
    pub completed_at: Timestamp,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudRun {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

pub const CLOUD_AGENTS_PAGE: &str = "https://cursor.com/agents";

impl CloudRun {
    pub fn page(&self) -> &str {
        self.url.as_deref().unwrap_or(CLOUD_AGENTS_PAGE)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteParent {
    pub environment_id: String,
    pub thread_id: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_parent: Option<RemoteParent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation_result: Option<DelegationResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<CloudRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workstream: Option<Box<crate::workstream::Workstream>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_slot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_chat: Option<Box<crate::workstream::ProjectChat>>,
    pub title: String,
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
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
    pub handoff: Option<Box<crate::handoff::State>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_recovery: Option<crate::worktree::WorktreeRecovery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_setup: Option<crate::worktree::WorktreeSetup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_checkout_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status: Option<GitStatus>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<crate::pull_request::ThreadPullRequestLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<crate::issue::ThreadIssueLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_updated_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_request: Option<PendingRequestSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub background: Vec<crate::task::BackgroundWork>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<Timestamp>,
    #[serde(default)]
    pub created_by: Actor,
    #[serde(default)]
    pub creation_source: CreationSource,
    #[serde(default, skip_serializing_if = "Organization::is_default")]
    pub organization: Organization,
    pub created_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_user_message_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_started_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replied_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

impl ThreadSummary {
    pub fn child_permission_cap(&self) -> PermissionMode {
        self.workstream
            .as_ref()
            .map_or(self.permission_mode, |stream| stream.child_permission)
    }

    pub fn provider_workspace_parent(&self) -> Option<&ThreadId> {
        self.parent_thread_id
            .as_ref()
            .filter(|_| self.cloud.is_none() && self.creation_source == CreationSource::Provider)
    }

    pub fn is_subagent(&self) -> bool {
        self.parent_thread_id.is_some() || self.remote_parent.is_some()
    }

    pub fn handoff_frozen(&self) -> bool {
        self.handoff
            .as_ref()
            .is_some_and(|state| state.phase.frozen())
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub effort_names: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub effort_descriptions: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_tiers: Vec<ServiceTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_service_tier: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audio_input: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legacy: bool,
}

impl AgentInfo {
    pub fn chosen_model(&self, id: Option<&str>, configured: Option<&str>) -> Option<&ModelInfo> {
        let named = |id: &str| self.models.iter().find(|model| model.model_id == id);
        match id.filter(|id| !id.is_empty()) {
            Some(id) => named(id),
            None => configured
                .and_then(named)
                .or_else(|| {
                    self.models
                        .iter()
                        .find(|model| model.is_default && !model.hidden)
                })
                .or_else(|| self.models.iter().find(|model| !model.hidden)),
        }
    }
}

impl ModelInfo {
    pub fn add_effort(&mut self, id: &str, name: Option<&str>, description: Option<&str>) {
        if id.trim().is_empty() || self.efforts.iter().any(|level| level == id) {
            return;
        }
        self.efforts.push(id.to_owned());
        if let Some(name) = name.filter(|name| *name != id) {
            self.effort_names.insert(id.to_owned(), name.to_owned());
        }
        if let Some(description) = description {
            self.effort_descriptions
                .insert(id.to_owned(), description.to_owned());
        }
    }

    pub fn service_tier_ids(&self) -> impl Iterator<Item = &str> {
        use crate::model_selection::STANDARD_TIER;
        (!self.service_tiers.is_empty())
            .then_some(STANDARD_TIER)
            .into_iter()
            .chain(
                self.service_tiers
                    .iter()
                    .map(|tier| tier.id.as_str())
                    .filter(|id| *id != STANDARD_TIER),
            )
    }

    pub fn default_tier(&self) -> Option<&str> {
        self.default_service_tier
            .as_deref()
            .filter(|tier| self.supports_tier(tier))
            .or_else(|| self.service_tier_ids().next())
    }

    pub fn supports_tier(&self, tier: &str) -> bool {
        self.service_tier_ids().any(|id| id == tier)
    }

    pub fn new(model_id: &str, name: &str) -> Self {
        Self {
            model_id: model_id.to_owned(),
            name: name.to_owned(),
            ..Self::default()
        }
    }
}

string_enum! {
    pub enum AgentKind {
        Acp => "acp",
        Agy => "agy",
        Claude => "claude",
        Codex => "codex",
        Dsh => "dsh",
        Fake => "fake",
        Grok => "grok",
        Opencode => "opencode",
        Pi => "pi",
    }
}

impl AgentKind {
    pub fn home_variable(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("CLAUDE_CONFIG_DIR"),
            Self::Codex => Some("CODEX_HOME"),
            Self::Dsh => Some("DSH_HOME"),
            Self::Grok => Some("GROK_HOME"),
            Self::Pi => Some("PI_CODING_AGENT_DIR"),
            Self::Opencode => Some("XDG_DATA_HOME"),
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
            Self::Grok => "Grok Build",
            Self::Opencode => "OpenCode",
            Self::Pi => "pi",
        }
    }
}

string_enum! {
    pub enum AgentStatus {
        Checking => "checking",
        Disabled => "disabled",
        NotInstalled => "not_installed",
        Unauthenticated => "unauthenticated",
        Ready => "ready",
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
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub auto_compact: bool,
    #[serde(default)]
    pub stop_subagent: bool,
    #[serde(default)]
    pub cloud: bool,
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
            compact: true,
            auto_compact: true,
            stop_subagent: true,
            cloud: false,
        }
    }

    pub fn of(kind: AgentKind) -> Self {
        use PermissionMode::*;
        let native = Self::native();
        match kind {
            AgentKind::Claude => native,
            AgentKind::Fake => Self {
                cloud: true,
                ..native
            },
            AgentKind::Codex => Self {
                auto_compact: false,
                stop_subagent: false,
                ..native
            },
            AgentKind::Acp => Self {
                permission_modes: native.permission_modes,
                questions: true,
                attachments: native.attachments,
                ..Self::default()
            },
            AgentKind::Dsh => Self {
                permission_modes: native.permission_modes,
                attachments: native.attachments,
                ..Self::default()
            },
            AgentKind::Agy => Self {
                permission_modes: native.permission_modes,
                questions: true,
                attachments: native.attachments,
                compact: true,
                ..Self::default()
            },
            AgentKind::Grok => Self {
                permission_modes: vec![ApprovalRequired, Auto, FullAccess],
                plan: true,
                steer: true,
                questions: true,
                attachments: native.attachments,
                reports_usage: true,
                rollback: true,
                compact: true,
                cloud: true,
                ..Self::default()
            },
            AgentKind::Pi => Self {
                permission_modes: vec![ApprovalRequired, AutoAcceptEdits, FullAccess],
                steer: true,
                attachments: native.attachments,
                compact: true,
                ..Self::default()
            },
            AgentKind::Opencode => Self {
                rollback: false,
                auto_compact: false,
                stop_subagent: false,
                ..native
            },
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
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
    pub text_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_advisory: Option<crate::update::VersionAdvisory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<crate::update::AgentUpdateState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelInfo>,
    pub status: AgentStatus,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub probe_pending: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<UsageLimits>,
}

string_enum! {
    #[derive(PartialOrd, Ord)]
    pub enum LimitWindowKind {
        Session => "session",
        FiveHour => "five_hour",
        Weekly => "weekly",
        Monthly => "monthly",
        Budget => "budget",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitBudget {
    pub id: String,
    pub shared: bool,
    pub most_used: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitWindow {
    pub kind: LimitWindowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<LimitBudget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub used_percent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<LimitWindow>,
    pub updated_at: Timestamp,
}

impl LimitWindow {
    pub fn new(kind: LimitWindowKind, used_percent: f64, reset_epoch: Option<i64>) -> Self {
        Self {
            kind,
            duration_minutes: None,
            budget: None,
            scope: None,
            used_percent: used_percent.round().clamp(0.0, 100.0) as u8,
            resets_at: reset_epoch
                .filter(|at| *at > 0)
                .map(|at| if at < 100_000_000_000 { at * 1000 } else { at }),
        }
    }
}

impl UsageLimits {
    pub fn from_windows(plan: Option<String>, windows: Vec<LimitWindow>, now: Timestamp) -> Self {
        let mut limits = Self {
            plan,
            windows: Vec::new(),
            updated_at: now,
        };
        limits.merge(Self {
            plan: None,
            windows,
            updated_at: now,
        });
        limits
    }

    pub fn merge(&mut self, incoming: UsageLimits) {
        for window in incoming.windows {
            match self.windows.iter_mut().find(|w| {
                w.kind == window.kind
                    && w.scope == window.scope
                    && w.duration_minutes == window.duration_minutes
                    && w.budget.as_ref().map(|b| &b.id) == window.budget.as_ref().map(|b| &b.id)
            }) {
                Some(existing) => *existing = window,
                None => self.windows.push(window),
            }
        }
        self.windows.sort_by_key(|w| w.kind);
        if incoming.plan.is_some() {
            self.plan = incoming.plan;
        }
        self.updated_at = self.updated_at.max(incoming.updated_at);
    }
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
    #[serde(default)]
    pub can_delegate: bool,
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

#[cfg(test)]
mod tests {
    use super::{
        AgentKind, Capabilities, DoneMark, LimitWindow, LimitWindowKind, Organization, UsageLimits,
    };

    #[test]
    fn machines_on_either_release_agree_on_which_chats_are_done() {
        let mut done = Organization::default();
        done.mark_done(5);
        let sent = serde_json::to_value(&done).unwrap();
        assert_eq!(sent["settled_override"], "settled");
        assert_eq!(sent["settled_at"], 5);
        let read = |value| serde_json::from_value::<Organization>(value).unwrap();
        assert_eq!(read(sent), done);
        assert_eq!(
            read(serde_json::json!({ "revision": 0, "done_mark": "done", "done_at": 5 })),
            done
        );
        done.reopen(6);
        assert_eq!(done.done_mark, Some(DoneMark::Open));
        assert_eq!(read(serde_json::to_value(&done).unwrap()), done);
    }

    #[test]
    fn every_driver_declares_only_what_its_agent_supports() {
        use crate::attachment::AttachmentKind::{File, Image};
        use crate::permission::PermissionMode::*;
        let every_mode = vec![ApprovalRequired, AutoAcceptEdits, Auto, FullAccess];
        let native = Capabilities {
            permission_modes: every_mode.clone(),
            plan: true,
            steer: true,
            questions: true,
            attachments: vec![File, Image],
            reports_usage: true,
            rollback: true,
            compact: true,
            auto_compact: true,
            stop_subagent: true,
            cloud: false,
        };
        let acp = Capabilities {
            permission_modes: every_mode.clone(),
            plan: false,
            steer: false,
            questions: false,
            attachments: vec![File, Image],
            reports_usage: false,
            rollback: false,
            compact: false,
            auto_compact: false,
            stop_subagent: false,
            cloud: false,
        };
        let expected = [
            (AgentKind::Claude, native.clone()),
            (
                AgentKind::Fake,
                Capabilities {
                    cloud: true,
                    ..native.clone()
                },
            ),
            (
                AgentKind::Codex,
                Capabilities {
                    auto_compact: false,
                    stop_subagent: false,
                    ..native.clone()
                },
            ),
            (
                AgentKind::Acp,
                Capabilities {
                    questions: true,
                    ..acp.clone()
                },
            ),
            (AgentKind::Dsh, acp.clone()),
            (
                AgentKind::Agy,
                Capabilities {
                    questions: true,
                    compact: true,
                    ..acp.clone()
                },
            ),
            (
                AgentKind::Grok,
                Capabilities {
                    permission_modes: vec![ApprovalRequired, Auto, FullAccess],
                    plan: true,
                    steer: true,
                    questions: true,
                    reports_usage: true,
                    rollback: true,
                    compact: true,
                    cloud: true,
                    ..acp.clone()
                },
            ),
            (
                AgentKind::Pi,
                Capabilities {
                    permission_modes: vec![ApprovalRequired, AutoAcceptEdits, FullAccess],
                    steer: true,
                    compact: true,
                    ..acp
                },
            ),
            (
                AgentKind::Opencode,
                Capabilities {
                    permission_modes: every_mode,
                    plan: true,
                    steer: true,
                    questions: true,
                    attachments: vec![File, Image],
                    reports_usage: true,
                    rollback: false,
                    compact: true,
                    auto_compact: false,
                    stop_subagent: false,
                    cloud: false,
                },
            ),
        ];
        assert_eq!(expected.len(), AgentKind::ALL.len());
        for (kind, capabilities) in expected {
            assert_eq!(Capabilities::of(kind), capabilities, "{kind}");
        }
    }

    #[test]
    fn usage_limits_merge_keeps_windows_the_update_omits() {
        let mut limits = UsageLimits {
            plan: Some("pro".into()),
            windows: vec![
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 40,
                    resets_at: Some(9),
                },
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 10,
                    resets_at: None,
                },
            ],
            updated_at: 1,
        };
        limits.merge(UsageLimits {
            plan: None,
            windows: vec![LimitWindow {
                kind: LimitWindowKind::Weekly,
                duration_minutes: None,
                budget: None,
                scope: None,
                used_percent: 93,
                resets_at: Some(10),
            }],
            updated_at: 2,
        });
        assert_eq!(limits.plan.as_deref(), Some("pro"));
        assert_eq!(limits.updated_at, 2);
        assert_eq!(
            limits
                .windows
                .iter()
                .map(|w| (w.kind, w.used_percent))
                .collect::<Vec<_>>(),
            vec![
                (LimitWindowKind::FiveHour, 10),
                (LimitWindowKind::Weekly, 93)
            ]
        );
    }
}
