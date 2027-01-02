use serde::{Deserialize, Serialize};

use crate::acp_registry::{AcpRegistryCatalog, AcpRegistryPrepareParams, AcpRegistryResult};
use crate::asset::{AssetLocation, AssetUrlParams};
use crate::checkpoint::{CheckpointRollbackParams, CheckpointRollbackResult};
use crate::context::ThreadContext;
use crate::event::TurnTrigger;
use crate::git_action::{
    GitActionProgressEvent, GitRunStackedActionParams, GitRunStackedActionResult, VcsInitParams,
};
use crate::ids::{ClientMsgId, ItemId, ProjectId, RequestId, ThreadId, TurnId};
use crate::item::Item;
use crate::macros::op_table;
use crate::model::{
    AgentInfo, GitStatus, PendingPermission, ProjectSummary, ProjectTrackedFolder, ThreadSummary,
    Timestamp, WorkspaceCatalog, WorkspaceCatalogParams,
};
use crate::permission::{Decision, PermissionMode};
use crate::project_clone::{
    ProjectCloneActionParams, ProjectCloneActionResult, ProjectCloneSnapshot,
    ProjectCloneStartParams, ProjectCloneStartResult,
};
use crate::pull_request::panel::{
    PanelStackTarget, PullRequestPanel, PullRequestPanelActionRequest,
    PullRequestPanelActionResult, PullRequestPanelRequest, PullRequestPanelStack,
    PullRequestStackRebaseRequest,
};
use crate::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadResult, GitPullRequestRefInput,
    GitResolvePullRequestResult, PullRequestRef, PullRequestStack, ThreadLinkPullRequestParams,
    ThreadUnlinkPullRequestParams,
};
use crate::rpc::Op;
use crate::settings::{Settings, SettingsUpdateParams};
use crate::source_control::{
    SourceControlAppAccess, SourceControlAppAccessInput, SourceControlDiscoveryResult,
    SourceControlPublishPreview, SourceControlPublishPreviewInput,
    SourceControlPublishRepositoryInput, SourceControlPublishRepositoryResult,
    SourceControlRepositoryInfo, SourceControlRepositoryLookupInput,
    SourceControlRepositorySearchInput, SourceControlRepositorySearchResult,
    SourceControlSignInInput, SourceControlSignInPrompt, SourceControlSignInResult,
};
use crate::task::InteractionMode;
use crate::terminal::{
    ProviderLoginParams, TerminalAttachParams, TerminalAttachment, TerminalOpenParams, TerminalRef,
    TerminalResizeParams, TerminalSummary, TerminalWriteParams,
};
use crate::version::ProtocolVersion;
use crate::workbench::{
    EditorInfo, EditorOpenParams, FilesystemBrowseParams, FilesystemBrowseResult, GitActionInfo,
    GitCommit, GitCommitMessage, GitCommitMessageParams, GitCommitsParams, GitDiff, GitDiffParams,
    GitPullResult, GitRefs, GitSummary, ProjectWorktreeRefs, ThreadForkParams,
    ThreadSelectBranchParams, VcsCreateRefParams, VcsCreateRefResult, VcsListRefsParams,
    VcsListRefsResult, VcsSwitchRefParams, VcsSwitchRefResult, WorkspaceEntries,
    WorkspaceEntriesParams, WorkspaceSearch, WorkspaceSearchParams,
};
use crate::worktree::{
    ThreadDeleted, ThreadMoveToWorktreeParams, ThreadMovedToWorktree, WorktreeBulkEntry,
    WorktreeBulkParams, WorktreeCacheReport, WorktreeCacheTarget, WorktreeCleanupReport,
    WorktreeRemoval, WorktreeRemoveParams,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRefreshParams {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limits_only: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub version: ProtocolVersion,
    pub client_name: String,
    pub client_version: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joins_parts: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeAccess {
    pub manage_links: bool,
    pub source_control: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_access: Option<crate::remote::SessionAccess>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forge_access: Option<ForgeAccess>,
    #[serde(default)]
    pub capabilities: crate::remote::Capabilities,
    #[serde(default)]
    pub settings_write: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    pub version: ProtocolVersion,
    pub daemon_name: String,
    pub daemon_version: String,
    #[serde(
        default,
        skip_serializing_if = "crate::update::UpdateCapabilities::is_empty"
    )]
    pub update: crate::update::UpdateCapabilities,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_outcome: Option<crate::update::UpdateOutcome>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvSnapshot {
    pub env_seq: u64,
    pub projects: Vec<ProjectSummary>,
    pub threads: Vec<ThreadSummary>,
    pub permissions: Vec<PendingPermission>,
    pub agents: Vec<AgentInfo>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_clones: Vec<ProjectCloneSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review_guide_runs: Vec<crate::review_guide::GuideRun>,
    #[serde(default)]
    pub worktree_cleanup: Option<Box<crate::worktree::WorktreeCleanupReport>>,
    #[serde(default)]
    pub host_pressure: Box<crate::host::HostPressure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_update: Option<crate::update::DaemonUpdateState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_update: Option<crate::update::DesktopUpdateStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSubscribeParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnSummary {
    pub turn_id: TurnId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<crate::event::StopReason>,
    pub trigger: TurnTrigger,
    pub started_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_files: Option<Vec<crate::checkpoint::CheckpointFile>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ThreadSubscription {
    Catchup {
        from_seq: u64,
    },
    Snapshot {
        snapshot_seq: u64,
        items: Vec<Item>,
        turns: Vec<TurnSummary>,
        has_more: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        git_action_progress: Vec<GitActionProgressEvent>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSummaryParams {
    pub since: Timestamp,
    #[serde(default)]
    pub history_since: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bucket_starts: Vec<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_starts: Vec<Timestamp>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_source: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBucket {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub hour: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Timestamp>,
    pub turns: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub timed_turns: u64,
    #[serde(default)]
    pub cache_savings_nanos: Option<i64>,
    #[serde(default)]
    pub unrated_cache_reads: u64,
    pub stream_ms: u64,
    pub stream_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_nanos: Option<u64>,
    #[serde(default)]
    pub priced_turns: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageDay {
    pub day: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Timestamp>,
    pub tokens: u64,
    pub turns: u64,
    pub cost_nanos: Option<u64>,
    pub priced_turns: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSummary {
    #[serde(default)]
    pub buckets: Vec<UsageBucket>,
    #[serde(default)]
    pub history: Vec<UsageDay>,
    #[serde(default)]
    pub sessions: std::collections::BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<UsageSources>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSources {
    pub read_at: Timestamp,
    pub logs: Vec<UsageSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSource {
    pub id: String,
    pub path: String,
    pub agent_id: String,
    pub status: UsageSourceStatus,
    pub session_ids: Vec<String>,
    pub buckets: Vec<UsageBucket>,
    pub history: Vec<UsageDay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSourceStatus {
    Ok,
    Partial,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRef {
    pub thread_id: ThreadId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadHistoryParams {
    pub thread_id: ThreadId,
    pub before_item: ItemId,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadTurnParams {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_asks: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_cards: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_news: bool,
}

#[derive(Clone, Copy)]
pub struct HistoryWindow {
    pub items: u32,
    pub turn_items: u32,
    pub bytes: usize,
    prompts: usize,
}

impl HistoryWindow {
    pub const RECENT: Self = Self {
        items: 75,
        turn_items: 500,
        bytes: 1024 * 1024,
        prompts: 10,
    };
    pub const EARLIER: Self = Self {
        items: 150,
        turn_items: 1000,
        bytes: 2 * 1024 * 1024,
        prompts: 40,
    };
    pub const LEAD: Self = Self {
        items: 75,
        turn_items: 75,
        bytes: 1024 * 1024,
        prompts: usize::MAX,
    };

    pub fn row_limit(self, items: u32, holds_prompt: bool) -> u32 {
        if holds_prompt {
            items.max(self.turn_items)
        } else {
            items
        }
    }

    pub fn turns(self) -> HistoryTurns {
        HistoryTurns {
            limit: self.prompts,
            seen: Default::default(),
        }
    }
}

pub struct HistoryTurns {
    limit: usize,
    seen: std::collections::HashSet<TurnId>,
}

impl HistoryTurns {
    pub fn full(&self) -> bool {
        self.seen.len() >= self.limit
    }

    pub fn includes(&self, turn: &TurnId) -> bool {
        !self.full() || self.seen.contains(turn)
    }

    pub fn record(&mut self, item: &Item) {
        if matches!(item.body, crate::item::ItemBody::UserMsg { .. }) {
            self.seen.insert(item.turn_id.clone());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<TurnSummary>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCreateParams {
    pub workspace_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_folders: Vec<ProjectTrackedFolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAddCheckoutParams {
    pub project: ProjectCreateParams,
    pub repository_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceStrategy {
    Root {
        branch: Option<String>,
    },
    ExistingWorktree {
        worktree_path: String,
        branch: Option<String>,
    },
    #[serde(rename_all = "snake_case")]
    PullRequest {
        branch: String,
        worktree_path: Option<String>,
        pull_request: Box<crate::pull_request::GitResolvedPullRequest>,
    },
    Worktree {
        base_ref: crate::worktree::WorktreeBaseRef,
        branch: Option<String>,
        start_from_origin: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadCreateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_strategy: Option<WorkspaceStrategy>,
    pub project_id: ProjectId,
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction_mode: Option<InteractionMode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSendParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<crate::settings::FollowUp>,
    pub thread_id: ThreadId,
    pub client_msg_id: ClientMsgId,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_seed: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh_context: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<crate::context::MessageContext>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::attachment::Attachment>,
}

impl MessageSendParams {
    pub fn replace_attachments(&mut self, files: Vec<crate::attachment::Attachment>) {
        if let Some(context) = &mut self.context {
            context.remap_attachments(&self.attachments, &files);
        }
        self.attachments = files;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentUploadParams {
    pub name: String,
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentPrepareParams {
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentStoreParams {
    pub attachment: crate::attachment::Attachment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentDiscardParams {
    pub attachment_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentImageParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub attachment_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageAccepted {
    pub item_id: ItemId,
    pub queued: bool,
    pub duplicate: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadUpdateParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction_mode: Option<InteractionMode>,
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Timestamp>,
    #[serde(
        default,
        rename = "settled",
        alias = "done",
        skip_serializing_if = "Option::is_none"
    )]
    pub done: Option<bool>,
}

impl ThreadUpdateParams {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            agent_id: None,
            archived: None,
            interaction_mode: None,
            pinned: None,
            pinned_at: None,
            done: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    pub project_id: ProjectId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectUpdateParams {
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::settings::deserialize_nullable_update"
    )]
    pub worktree_sparse_patterns_path: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracked_folders: Option<Vec<ProjectTrackedFolder>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCreateNewParams {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_folders: Vec<ProjectTrackedFolder>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCreateNewResult {
    pub project_id: ProjectId,
    pub workspace_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_error: Option<crate::RpcError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub daemon_name: String,
    pub daemon_version: String,
    pub protocol: ProtocolVersion,
    pub pid: u32,
    pub started_at: Timestamp,
    pub home: String,
    pub socket: String,
    pub settings_path: String,
    pub database_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart_unavailable: Option<crate::ErrorCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_unavailable: Option<crate::ErrorCode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswerParams {
    pub thread_id: ThreadId,
    pub request_id: RequestId,
    pub answers: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionDismissParams {
    pub thread_id: ThreadId,
    pub request_id: RequestId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretAnswerParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
    pub answer: SecretReply,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SecretReply {
    Save {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        values: Option<std::collections::BTreeMap<String, String>>,
    },
    Decline,
}

impl std::fmt::Debug for SecretReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Save { values, .. } => f
                .debug_struct("Save")
                .field(
                    "fields",
                    &values
                        .as_ref()
                        .map(|values| values.keys().collect::<Vec<_>>()),
                )
                .finish_non_exhaustive(),
            Self::Decline => f.write_str("Decline"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFileParams {
    pub thread_id: ThreadId,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFileContent {
    pub path: String,
    pub text: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HtmlRenderParams {
    pub thread_id: ThreadId,
    pub attachment_id: String,
    #[serde(default)]
    pub offset: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HtmlRenderContent {
    pub html: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceImageContent {
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewedImageParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolOutputImageParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionResolveParams {
    pub request_id: RequestId,
    pub decision: Decision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRefreshParams {
    pub instance_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadProvisionParams {
    #[serde(flatten)]
    pub create: ThreadCreateParams,
    #[serde(default)]
    pub initial_message: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generate_title: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideLaunchParams {
    pub command_id: ClientMsgId,
    #[serde(flatten)]
    pub fork: ThreadForkParams,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadLaunchParams {
    pub command_id: ClientMsgId,
    #[serde(flatten)]
    pub provision: ThreadProvisionParams,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageDispatchParams {
    pub configuration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<ModelTransition>,
    #[serde(flatten)]
    pub message: MessageSendParams,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTransition {
    pub selection: crate::model_selection::ModelSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_turn: Option<TurnId>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueAction {
    Edit,
    Remove,
    Restore,
    Send,
    Steer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueUpdateParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
    pub action: QueueAction,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub target: Option<TurnId>,
}

use crate::onboarding as welcome;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimelineParams<T> {
    #[serde(flatten)]
    pub read: T,
    #[serde(default)]
    pub compact_commands: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coalesce_events: bool,
    #[serde(
        default,
        alias = "lead_messages",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub lead_outline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_asks: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_cards: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_news: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EditParams<T> {
    #[serde(flatten)]
    pub change: T,
    pub receipt_only: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EditReceipt<T> {
    Applied { applied_seq: u64 },
    Legacy(Box<T>),
}

pub type SettingsReceipt = EditReceipt<Settings>;
pub type ProjectReceipt = EditReceipt<ProjectSummary>;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct EnvWatch {
    #[serde(default)]
    pub background_repositories: bool,
}

impl EnvWatch {
    pub const LIVE: Self = Self {
        background_repositories: true,
    };
}

impl Op for EnvWatch {
    const NAME: &'static str = EnvSubscribe::NAME;
    type Params = Self;
    type Output = EnvSnapshot;
}

pub struct EnvEdit<O>(std::marker::PhantomData<O>);

impl<O: Op> Op for EnvEdit<O> {
    const NAME: &'static str = O::NAME;
    type Params = EditParams<O::Params>;
    type Output = EditReceipt<O::Output>;
}

pub struct Timeline<O>(std::marker::PhantomData<O>);

impl<O: Op> Op for Timeline<O> {
    const NAME: &'static str = O::NAME;
    type Params = TimelineParams<O::Params>;
    type Output = O::Output;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CancelTurnParams {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandOutputParams {
    pub thread_id: ThreadId,
    pub item_id: ItemId,
}

pub enum AgentWorkspaceCatalog {}
impl Op for AgentWorkspaceCatalog {
    const NAME: &'static str = AgentCatalog::NAME;
    type Params = WorkspaceCatalogParams;
    type Output = WorkspaceCatalog;
}

op_table! {
    Hello = "hello": HelloParams => HelloResult;
    DaemonInfoGet = "daemon.info": Empty => DaemonInfo;
    EnvironmentDescribe = "remote.descriptor": Empty => crate::remote::Descriptor;
    RemoteEcho = "remote.echo": Empty => Empty;
    ConnectWait = "connect.wait": String => Empty;
    ConnectProof = "connect.proof": crate::connect::LinkChallenge => String;
    ConnectInstall = "connect.install": crate::connect::Link => Empty;
    ConnectHost = "connect.host": crate::connect::HostAction => crate::connect::HostStatus;
    PeerRead = "peer.thread": crate::peer::ThreadRead => Result<crate::peer::ThreadPage, crate::peer::Failure>;
    PeerClose = "peer.close": crate::peer::CloseRead => Empty;
    PeerHandoffOptions = "peer.handoff.options": crate::handoff::OptionsRequest => Result<crate::handoff::Options,crate::handoff::Problem>;
    PeerHandoff = "peer.handoff": crate::handoff::Decision => Result<Option<String>,crate::handoff::Problem>;
    PeerAnswer = "peer.answer": crate::peer::Answer => Empty;
    PeerPair = "peer.client_pairing": crate::peer::PairClient => Result<crate::peer::Pairing, crate::peer::Failure>;
    PeerIssue = "peer.issue": crate::peer::Issue => crate::remote::PairingGrant;
    PeerNames = "peer.names": Empty => Vec<crate::peer::MachineName>;
    PeerList = "peer.list": Empty => Vec<crate::peer::Summary>;
    PeerCreate = "peer.create": crate::peer::Create => Result<crate::peer::Summary, crate::peer::Failure>;
    PeerRemove = "peer.remove": crate::peer::Remove => crate::peer::Removed;
    PairIssue = "remote.pair": crate::remote::PairOptions => crate::remote::PairingGrant;
    ComputerInvite = "remote.computer.invite": Empty => crate::remote::PairingGrant;
    ComputerClaim = "remote.computer.claim": crate::remote::ComputerClaim => Empty;
    ComputerWait = "remote.computer.wait": crate::remote::DeviceRef => crate::remote::ComputerReply;
    ComputerRespond = "remote.computer.respond": crate::remote::ComputerReply => bool;
    ComputerFinish = "remote.computer.finish": crate::remote::ComputerReceipt => Empty;
    NetworkAccessConfigure = "remote.network_access.configure": crate::remote::NetworkAccessOptions => Empty;
    TailnetAccessConfigure = "remote.tailnet_access.configure": crate::remote::NetworkAccessOptions => Empty;
    ServeConfigure = "remote.serve.configure": crate::remote::ServeOptions => Empty;
    AccessGet = "remote.access": Empty => crate::remote::AccessSnapshot;
    PairRevoke = "remote.link.revoke": crate::remote::DeviceRef => Empty;
    SessionRevoke = "remote.session.revoke": crate::remote::SessionRevocation => Empty;
    OtherSessionsRevoke = "remote.sessions.revokeOthers": Empty => Empty;
    DevicesList = "remote.devices": Empty => Vec<crate::remote::Device>;
    DeviceRevoke = "remote.revoke": crate::remote::DeviceRef => Empty;
    DeviceAccessSet = "remote.device.access": crate::remote::DeviceAccess => Empty;
    SharingConfigure = "remote.sharing.configure": crate::remote::SharingOptions => Empty;
    DeviceLeave = "remote.leave": Empty => Empty;
    DaemonStop = "daemon.stop": Empty => Empty;
    DaemonRestart = "daemon.restart": Empty => Empty;
    DaemonReleaseGet = "daemon.release": crate::update::DaemonReleaseQuery => Option<crate::update::DaemonRelease>;
    DaemonUpdate = "daemon.update": crate::update::DaemonUpdateParams => crate::update::DaemonUpdateAccepted;
    DesktopUpdateRegister = "desktopUpdate.register": crate::update::DesktopUpdateRegistration => Empty;
    DesktopUpdateReport = "desktopUpdate.report": crate::update::DesktopUpdateReport => Empty;
    DesktopUpdatePrepare = "desktopUpdate.prepare": crate::update::DesktopUpdateTarget => crate::update::DesktopUpdateId;
    DesktopUpdateCommit = "desktopUpdate.commit": crate::update::DesktopUpdateId => Empty;
    EnvSync = "env.sync": crate::env_sync::Resume => crate::env_sync::SnapshotDelta;
    EnvSubscribe = "env.subscribe": Empty => EnvSnapshot;
    HostLoadGet = "host.load": Empty => crate::host::HostLoad;

    SettingsGet = "settings.get": Empty => Settings;
    SettingsUpdate = "settings.update": SettingsUpdateParams => Settings;
    ForgePullRequestRunAction = "sourceControl.pullRequest.runAction": crate::review::PullRequestWrite<crate::review::RunAction> => Empty;
    ForgePullRequestUpdate = "sourceControl.pullRequest.update": crate::review::PullRequestWrite<crate::review::PullRequestUpdate> => Empty;
    ForgePullRequestComment = "sourceControl.pullRequest.comment": crate::review::PullRequestWrite<crate::review::PullRequestComment> => Empty;
    ForgePullRequestSubmitReview = "sourceControl.pullRequest.submitReview": crate::review::PullRequestWrite<crate::review::SubmitReview> => Empty;
    ForgePullRequestReplyToThread = "sourceControl.pullRequest.replyToThread": crate::review::PullRequestWrite<crate::review::ThreadReply> => Empty;
    ForgePullRequestSetThreadResolution = "sourceControl.pullRequest.setThreadResolution": crate::review::PullRequestWrite<crate::review::ThreadResolution> => Empty;
    ForgePullRequestSetReaction = "sourceControl.pullRequest.setReaction": crate::review::PullRequestWrite<crate::review::SetReaction> => Empty;
    ForgePullRequestRequestReviewers = "sourceControl.pullRequest.requestReviewers": crate::review::PullRequestWrite<crate::review::RequestReviewers> => Empty;
    ForgePullRequestSetLabels = "sourceControl.pullRequest.setLabels": crate::review::PullRequestWrite<crate::review::SetLabels> => Empty;
    ForgePullRequestSetFilesViewed = "sourceControl.pullRequest.setFilesViewed": crate::review::PullRequestWrite<crate::review::SetFilesViewed> => Empty;
    ForgeIssueComment = "sourceControl.issue.comment": crate::review::IssueWrite<crate::review::IssueCommentInput> => Empty;
    ForgeIssueUpdate = "sourceControl.issue.update": crate::review::IssueWrite<crate::review::IssueUpdate> => Empty;
    ForgeIssueSetState = "sourceControl.issue.setState": crate::review::IssueWrite<crate::review::IssueSetState> => Empty;
    ForgeIssueSetReaction = "sourceControl.issue.setReaction": crate::review::IssueWrite<crate::review::SetReaction> => Empty;
    ForgePullRequestReviewerCandidates = "sourceControl.pullRequest.reviewerCandidates": crate::review::CandidatesInput => crate::review::ForgeCandidates;
    ForgePullRequestLabelCandidates = "sourceControl.pullRequest.labelCandidates": crate::review::CandidatesInput => crate::review::ForgeCandidates;
    ForgePullRequestFilesViewed = "sourceControl.pullRequest.filesViewed": crate::forge_list::ForgeListTarget => crate::review::FilesViewed;
    ForgePullRequestReviewGuide = "sourceControl.pullRequest.reviewGuide": crate::forge_list::ForgeListTarget => crate::review_guide::ReviewGuideResult;
    ForgePullRequestGenerateReviewGuide = "sourceControl.pullRequest.generateReviewGuide": crate::forge_list::ForgeListTarget => crate::review_guide::ReviewGuideResult;
    ForgePullRequestCheckLogs = "sourceControl.pullRequest.checkLogs": crate::review::CheckLogsInput => crate::review::CheckLogs;
    ForgePullRequestActivity = "sourceControl.pullRequest.activity": crate::review::ActivityInput => crate::review::PullRequestActivity, content;
    ForgePullRequestDiff = "sourceControl.pullRequest.diff": crate::review::DiffInput => crate::review::PullRequestDiff;
    ForgePullRequestLinkedThreads = "sourceControl.pullRequest.linkedThreads": crate::forge_list::ForgeListTarget => crate::review::ForgeLinkedThreads;
    ForgeIssueCandidates = "sourceControl.issue.candidates": crate::review::CandidatesInput => crate::review::ForgeCandidates;
    ForgeIssueLinkedThreads = "sourceControl.issue.linkedThreads": crate::forge_list::ForgeListTarget => crate::review::ForgeLinkedThreads;
    ForgeIssueTimeline = "sourceControl.issue.timeline": crate::forge_list::ForgeListTarget => crate::review::IssueTimeline, content;
    ForgeFilterCandidates = "sourceControl.filterCandidates": crate::forge_list::ForgeFilterInput => crate::review::ForgeCandidates;
    ForgeList = "sourceControl.list": crate::forge_list::ForgeListInput => crate::forge_list::ForgeListPage;
    ForgePullRequestGet = "sourceControl.pullRequest.get": crate::forge_list::ForgePullRequestInput => Box<crate::pull_request::panel::PullRequestPanel>, panel;
    ForgeIssueGet = "sourceControl.issue.get": crate::forge_list::ForgeListTarget => Box<crate::issue::IssueDetail>, content;
    SourceControlDiscover = "server.discoverSourceControl": Empty => SourceControlDiscoveryResult;
    SourceControlSignInStart = "sourceControl.signInStart": SourceControlSignInInput => SourceControlSignInPrompt;
    SourceControlSignInWait = "sourceControl.signInWait": SourceControlSignInInput => SourceControlSignInResult;
    SourceControlSignInCancel = "sourceControl.signInCancel": SourceControlSignInInput => Empty;
    SourceControlSignOut = "sourceControl.signOut": SourceControlSignInInput => Empty;
    SourceControlAppAccessGet = "sourceControl.appAccess": SourceControlAppAccessInput => SourceControlAppAccess;
    UsageSummaryGet = "usage.summary": UsageSummaryParams => UsageSummary;

    AgentList = "agent.list": Empty => Vec<AgentInfo>;
    AgentRefresh = "agent.refresh": AgentRefreshParams => Vec<AgentInfo>;
    AgentCatalog = "agent.workspaceCatalog": welcome::CatalogQuery => welcome::CatalogResult;
    AgentSessionImport = "agent.sessionImport": welcome::ImportParams => welcome::ImportResult;
    ProviderInstallStart = "provider.install.start": ProviderRefreshParams => welcome::InstallState;
    ProviderInstallState = "provider.install.state": welcome::StateQuery => welcome::InstallState;
    ProviderInstallCancel = "provider.install.cancel": welcome::InstallCancel => welcome::InstallState;
    ProviderSetupTerminal = "provider.setup.terminal": welcome::SetupTerminal => TerminalSummary;
    ProviderAuthStart = "provider.auth.start": welcome::AuthStart => welcome::AuthState;
    ProviderAuthState = "provider.auth.state": welcome::StateQuery => welcome::AuthState;
    ProviderAuthRespond = "provider.auth.respond": welcome::AuthRespond => welcome::AuthState;
    ProviderAuthComplete = "provider.auth.complete": welcome::AuthComplete => welcome::AuthState;
    ProviderAuthCancel = "provider.auth.cancel": welcome::AuthFlow => welcome::AuthState;
    ProviderRefresh = "provider.refresh": ProviderRefreshParams => Vec<AgentInfo>;
    AgentUpdate = "agent.update": crate::update::AgentUpdateParams => crate::update::AgentUpdateResult;
    ProviderLogin = "provider.login": ProviderLoginParams => TerminalSummary;
    AcpRegistryList = "acpRegistry.list": Empty => AcpRegistryResult<AcpRegistryCatalog>;
    AcpRegistryPrepare = "acpRegistry.prepare": AcpRegistryPrepareParams => AcpRegistryResult<Empty>;

    ProjectCreate = "project.create": ProjectCreateParams => ProjectSummary;
    ProjectAddCheckout = "project.add_checkout": ProjectAddCheckoutParams => ProjectSummary;
    ProjectUpdate = "project.update": ProjectUpdateParams => ProjectSummary;
    ProjectRemove = "project.remove": ProjectRef => Empty;
    ProjectEnsureScratch = "project.ensure_scratch": Empty => ProjectSummary;
    ProjectWorktreeRefsGet = "project.worktree.refs": ProjectRef => ProjectWorktreeRefs;
    ProjectCreateNew = "projects.createNew": ProjectCreateNewParams => ProjectCreateNewResult;
    SourceControlLookupRepository = "sourceControl.lookupRepository": SourceControlRepositoryLookupInput => SourceControlRepositoryInfo;
    SourceControlSearchRepositories = "sourceControl.searchRepositories": SourceControlRepositorySearchInput => SourceControlRepositorySearchResult;
    SourceControlPublishPreviewGet = "sourceControl.publishPreview": SourceControlPublishPreviewInput => SourceControlPublishPreview;
    SourceControlPublishRepository = "sourceControl.publishRepository": SourceControlPublishRepositoryInput => SourceControlPublishRepositoryResult;
    ProjectCloneStart = "projectClone.start": ProjectCloneStartParams => ProjectCloneStartResult;
    ProjectCloneCancel = "projectClone.cancel": ProjectCloneActionParams => ProjectCloneActionResult;
    ProjectCloneRetry = "projectClone.retry": ProjectCloneActionParams => ProjectCloneActionResult;

    ThreadCreate = "thread.create": ThreadCreateParams => ThreadSummary;
    CommandOutputRead = "command.output": CommandOutputParams => crate::item::CommandOutput;
    SideLaunch = "thread.launchSide": SideLaunchParams => ThreadSummary;
    SideDiscard = "thread.discardUnusedSide": ThreadRef => Empty;
    ThreadLaunch = "thread.launch": ThreadLaunchParams => ThreadSummary;
    MessageDispatch = "message.dispatch": MessageDispatchParams => MessageAccepted;
    QueueUpdate = "message.queue.update": QueueUpdateParams => Empty;
    ThreadProvision = "thread.provision": ThreadProvisionParams => ThreadSummary;
    ThreadFork = "thread.fork": ThreadForkParams => ThreadSummary;
    ThreadUpdate = "thread.update": ThreadUpdateParams => ThreadSummary;
    WorkstreamCreate = "workstream.create": crate::workstream::WorkstreamCreateParams => ThreadSummary;
    WorkstreamUpdate = "workstream.update": crate::workstream::WorkstreamUpdateParams => ThreadSummary;
    WorkstreamChat = "workstream.chat": crate::workstream::WorkstreamChatParams => ThreadSummary;
    WorkstreamContentsGet = "workstream.contents": ThreadRef => crate::workstream::folder::WorkstreamContents;
    WorkstreamBriefWrite = "workstream.brief.write": crate::workstream::folder::BriefWriteParams => crate::workstream::folder::WorkstreamContents;
    WorkstreamMemoryRead = "workstream.memory.read": crate::workstream::folder::MemoryFileParams => crate::workstream::folder::MemoryText;
    WorkstreamMemoryEdit = "workstream.memory.edit": crate::workstream::folder::MemoryEditParams => crate::workstream::folder::WorkstreamContents;
    WorkstreamFileAdd = "workstream.file.add": crate::workstream::folder::FileAddParams => crate::workstream::folder::WorkstreamContents;
    WorkstreamFileEdit = "workstream.file.edit": crate::workstream::folder::FileEditParams => crate::workstream::folder::WorkstreamContents;
    WorkstreamFeedGet = "workstream.feed": crate::workstream::feed::FeedParams => crate::workstream::feed::WorkstreamFeed;
    WorkstreamFeedSeen = "workstream.feed.seen": crate::workstream::feed::FeedSeenParams => Empty;
    WorkstreamPostEdit = "workstream.post.edit": crate::workstream::feed::PostEditParams => crate::workstream::feed::WorkstreamFeed;
    WorkstreamRoutinesGet = "workstream.routines": ThreadRef => crate::workstream::routine::WorkstreamRoutines;
    WorkstreamRoutineEdit = "workstream.routine.edit": crate::workstream::routine::RoutineEditParams => crate::workstream::routine::WorkstreamRoutines;
    WorkstreamTasksGet = "workstream.tasks": crate::workstream::task::TasksParams => crate::workstream::task::ProjectTasks;
    WorkstreamTaskEdit = "workstream.task.edit": crate::workstream::task::TaskEditParams => crate::workstream::task::ProjectTasks;
    WorkstreamWatchesGet = "workstream.watches": ThreadRef => crate::workstream::watch::WorkstreamWatches;
    WorkstreamWatchEdit = "workstream.watch.edit": crate::workstream::watch::WatchEditParams => crate::workstream::watch::WorkstreamWatches;
    ThreadDelete = "thread.delete": ThreadRef => ThreadDeleted;
    ThreadMoveToWorktree = "thread.move_to_worktree": ThreadMoveToWorktreeParams => ThreadMovedToWorktree;
    ThreadSubscribe = "thread.subscribe": ThreadSubscribeParams => ThreadSubscription;
    ThreadUnsubscribe = "thread.unsubscribe": ThreadRef => Empty;
    ThreadHistory = "thread.history": ThreadHistoryParams => HistoryPage;
    ThreadTurn = "thread.turn": ThreadTurnParams => HistoryPage;
    ThreadContextGet = "thread.context": ThreadRef => ThreadContext;

    MessageSend = "message.send": MessageSendParams => MessageAccepted;
    AttachmentUpload = "attachment.upload": AttachmentUploadParams => crate::attachment::Attachment;
    AttachmentPrepare = "attachment.prepare": AttachmentPrepareParams => crate::attachment::UploadGrant;
    AttachmentStore = "attachment.store": AttachmentStoreParams => crate::attachment::Attachment;
    AttachmentDiscard = "attachment.discard": AttachmentDiscardParams => Empty;
    AssetUrl = "asset.url": AssetUrlParams => AssetLocation;
    AssetCover = "asset.cover": AssetUrlParams => AssetLocation;
    AttachmentImageRead = "attachment.image.read": AttachmentImageParams => WorkspaceImageContent;
    HtmlRenderRead = "html_render.read": HtmlRenderParams => HtmlRenderContent;
    CancelTurn = "turn.cancel": CancelTurnParams => Empty;
    RunCancel = "run.cancel": ThreadRef => Empty;
    PermissionResolve = "permission.resolve": PermissionResolveParams => Empty;
    QuestionAnswer = "question.answer": QuestionAnswerParams => Empty;
    QuestionDismiss = "question.dismiss": QuestionDismissParams => Empty;
    SecretAnswer = "secret.answer": SecretAnswerParams => Empty;
    CheckpointRollback = "checkpoint.rollback": CheckpointRollbackParams => CheckpointRollbackResult;

    FilesystemBrowse = "filesystem.browse": FilesystemBrowseParams => FilesystemBrowseResult;
    WorkspaceEntriesList = "workspace.entries": WorkspaceEntriesParams => WorkspaceEntries, content;
    WorkspaceSearchQuery = "workspace.search": WorkspaceSearchParams => WorkspaceSearch;
    WorkspaceFileRead = "workspace.file.read": WorkspaceFileParams => WorkspaceFileContent, content;
    WorkspaceImageRead = "workspace.image.read": WorkspaceFileParams => WorkspaceImageContent, content;
    ViewedImageRead = "tool.viewed.image.read": ViewedImageParams => WorkspaceImageContent;
    ToolOutputImageRead = "tool.output.image.read": ToolOutputImageParams => WorkspaceImageContent;
    EditorList = "editor.list": Empty => Vec<EditorInfo>;
    EditorOpen = "editor.open": EditorOpenParams => Empty;

    GitSummaryGet = "git.summary": ThreadRef => GitSummary;
    GitStatusRefresh = "git.status.refresh": ThreadRef => Option<GitStatus>;
    GitDiffGet = "git.diff": GitDiffParams => GitDiff;
    GitRefsList = "git.refs": ThreadRef => GitRefs;
    GitCommitsList = "git.commits": GitCommitsParams => Vec<GitCommit>;
    GitHistoryGet = "git.history": crate::git_history::GitHistoryParams => crate::git_history::GitHistory;
    GitActionInfoGet = "git.action.info": ThreadRef => GitActionInfo;
    GitCommitMessageGenerate = "git.commit.message": GitCommitMessageParams => GitCommitMessage;
    GitPull = "git.pull": ThreadRef => GitPullResult;
    VcsListRefs = "vcs.listRefs": VcsListRefsParams => VcsListRefsResult;
    VcsSwitchRef = "vcs.switchRef": VcsSwitchRefParams => VcsSwitchRefResult;
    VcsCreateRef = "vcs.createRef": VcsCreateRefParams => VcsCreateRefResult;
    ThreadSelectBranch = "thread.select_branch": ThreadSelectBranchParams => VcsSwitchRefResult;
    GitRunStackedAction = "git.runStackedAction": GitRunStackedActionParams => GitRunStackedActionResult;
    VcsInit = "vcs.init": VcsInitParams => Empty;
    GitResolvePullRequest = "git.resolvePullRequest": GitPullRequestRefInput => GitResolvePullRequestResult;
    GitPreparePullRequestThread = "git.preparePullRequestThread": GitPreparePullRequestThreadInput => GitPreparePullRequestThreadResult;
    PullRequestStackGet = "pullRequests.stack": PullRequestRef => Option<PullRequestStack>;
    ThreadLinkPullRequest = "thread.pull_request.link": ThreadLinkPullRequestParams => Empty;
    ThreadWatchPullRequest = "thread.pull_request.watch": crate::pull_request::ThreadWatchPullRequestParams => Empty;
    ThreadUnlinkPullRequest = "thread.pull_request.unlink": ThreadUnlinkPullRequestParams => Empty;
    PullRequestPanelGet = "pull_request.panel": PullRequestPanelRequest => Box<PullRequestPanel>, panel;
    PullRequestPanelAct = "pull_request.act": PullRequestPanelActionRequest => PullRequestPanelActionResult;
    PullRequestPanelStackGet = "pull_request.panel_stack": PanelStackTarget => Option<PullRequestPanelStack>;
    PullRequestStackRebase = "pull_request.stack_rebase": PullRequestStackRebaseRequest => u32;
    ThreadLinkIssue = "thread.issue.link": crate::issue::LinkThreadIssueParams => Empty;
    ThreadUnlinkIssue = "thread.issue.unlink": crate::issue::ThreadIssueRef => Empty;
    IssueCommentsGet = "sourceControl.issue.comments": crate::issue::IssueCommentsRequest => crate::issue::IssueCommentsPage;
    ThreadIssueGet = "thread.issue.get": crate::issue::ThreadIssueRef => Box<crate::issue::IssueDetail>, content;
    ThreadIssueSetState = "thread.issue.set_state": crate::issue::SetThreadIssueStateParams => Empty;

    WorktreeList = "worktree.list": Empty => crate::worktree::WorktreeList;
    WorktreeRefresh = "worktree.refresh": Empty => crate::worktree::WorktreeList;
    WorktreeRemove = "worktree.remove": WorktreeRemoveParams => WorktreeRemoval;
    WorktreeRestore = "worktree.restore": ThreadRef => Empty;
    WorktreeSetupCancel = "worktree.setup.cancel": ThreadRef => Empty;
    WorktreeSetupRetry = "worktree.setup.retry": ThreadRef => Empty;
    WorktreeSetupLocal = "worktree.setup.local": ThreadRef => Empty;
    WorktreeBulkPreview = "worktree.bulk_preview": ProjectRef => Vec<WorktreeBulkEntry>;
    WorktreeBulkRemove = "worktree.bulk_remove": WorktreeBulkParams => Vec<WorktreeRemoval>;
    WorktreeClearCaches = "worktree.clear_caches": WorktreeCacheTarget => WorktreeCacheReport;
    WorktreeCleanup = "worktree.cleanup": Empty => WorktreeCleanupReport;

    BrowserRuntime = "browser.runtime": crate::browser::RuntimeAction => crate::browser::RuntimeStatus;
    PreviewSubscribe = "preview.subscribe": ThreadRef => Empty;
    PreviewUnsubscribe = "preview.unsubscribe": ThreadRef => Empty;
    ForwardSubscribe = "preview.forward.subscribe": Empty => Empty;
    ForwardUnsubscribe = "preview.forward.unsubscribe": Empty => Empty;
    ForwardOpen = "preview.forward.open": crate::browser::ForwardPort => Empty;
    ForwardRead = "preview.forward.read": crate::browser::ForwardStream => String;
    ForwardWrite = "preview.forward.write": crate::browser::ForwardData => Empty;
    ForwardClose = "preview.forward.close": crate::browser::ForwardStream => Empty;
    TerminalOpen = "terminal.open": TerminalOpenParams => TerminalSummary;
    TerminalList = "terminal.list": ThreadRef => Vec<TerminalSummary>;
    TerminalWrite = "terminal.write": TerminalWriteParams => Empty;
    TerminalResize = "terminal.resize": TerminalResizeParams => Empty;
    TerminalClose = "terminal.close": TerminalRef => Empty;
    TerminalAttach = "terminal.attach": TerminalAttachParams => TerminalAttachment;
    TerminalDetach = "terminal.detach": TerminalRef => Empty;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::Request;

    #[test]
    fn empty_params_accept_null_and_missing() {
        let req = Request {
            id: "1".into(),
            op: EnvSubscribe::NAME.into(),
            params: serde_json::Value::Null,
        };
        assert_eq!(req.params::<EnvSubscribe>().unwrap(), Empty {});
    }

    #[test]
    fn subscription_is_tagged_by_mode() {
        let value = serde_json::to_value(ThreadSubscription::Catchup { from_seq: 7 }).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "mode": "catchup", "from_seq": 7 })
        );
    }

    #[test]
    fn thread_create_defaults_leave_modes_to_the_daemon() {
        let params: ThreadCreateParams = serde_json::from_value(serde_json::json!({
            "project_id": "prj_1", "agent_id": "claude"
        }))
        .unwrap();
        assert!(params.interaction_mode.is_none());
        assert!(params.permission_mode.is_none());
        assert!(params.effort.is_none());
    }

    #[test]
    fn projects_without_a_kind_are_workspaces() {
        let project: ProjectSummary = serde_json::from_value(serde_json::json!({
            "project_id": "prj_1", "name": "a", "workspace_root": "/a",
            "created_at": 1, "updated_at": 1
        }))
        .unwrap();
        assert_eq!(project.kind, crate::model::ProjectKind::Workspace);
        let mut scratch = project.clone();
        scratch.kind = crate::model::ProjectKind::Scratch;
        let value = serde_json::to_value(&scratch).unwrap();
        assert_eq!(value["kind"], "scratch");
        assert!(scratch.is_scratch());
    }

    #[test]
    fn op_names_are_unique() {
        let mut names = NAMES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), NAMES.len());
    }

    #[test]
    fn git_status_accepts_snapshots_before_refs_revisions() {
        let mut status: GitStatus = serde_json::from_value(serde_json::json!({
            "branch": "main", "dirty_files": 0
        }))
        .unwrap();
        assert!(status.refs_revision.is_none());
        assert!(
            serde_json::to_value(&status)
                .unwrap()
                .get("refs_revision")
                .is_none()
        );
        status.refs_revision = Some(24);
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["refs_revision"], 24);
        assert_eq!(serde_json::from_value::<GitStatus>(value).unwrap(), status);
    }

    #[test]
    fn snapshot_without_settings_still_parses() {
        let snapshot: EnvSnapshot = serde_json::from_value(serde_json::json!({
            "env_seq": 3, "projects": [], "threads": [], "permissions": [], "agents": []
        }))
        .unwrap();
        assert_eq!(snapshot.settings, Settings::default());
    }
}
