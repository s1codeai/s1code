use serde::{Deserialize, Serialize};

use crate::acp_registry::{AcpRegistryCatalog, AcpRegistryPrepareParams, AcpRegistryResult};
use crate::context::ThreadContext;
use crate::event::TurnTrigger;
use crate::ids::{ClientMsgId, ItemId, ProjectId, RequestId, ThreadId, TurnId};
use crate::item::Item;
use crate::model::{
    AgentInfo, PendingPermission, ProjectSummary, ThreadSummary, Timestamp, WorkspaceCatalog,
    WorkspaceCatalogParams,
};
use crate::permission::{Decision, PermissionMode};
use crate::rpc::Op;
use crate::settings::{Settings, SettingsUpdateParams};
use crate::task::InteractionMode;
use crate::version::ProtocolVersion;
use crate::workbench::{
    EditorInfo, EditorOpenParams, GitCommit, GitCommitsParams, GitDiff, GitDiffParams, GitRefs,
    GitSummary, ThreadForkParams, WorkspaceEntries, WorkspaceEntriesParams, WorkspaceSearch,
    WorkspaceSearchParams,
};

macro_rules! op {
    ($ty:ident, $name:literal, $params:ty, $output:ty) => {
        pub enum $ty {}

        impl Op for $ty {
            const NAME: &'static str = $name;
            type Params = $params;
            type Output = $output;
        }
    };
}

pub(crate) use op;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub version: ProtocolVersion,
    pub client_name: String,
    pub client_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    pub version: ProtocolVersion,
    pub daemon_name: String,
    pub daemon_version: String,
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
    #[serde(default)]
    pub worktree_cleanup: Option<Box<crate::worktree::WorktreeCleanupReport>>,
    #[serde(default)]
    pub worktree_disk_pressure: Option<Box<crate::worktree::WorktreeDiskPressure>>,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    pub thread_id: ThreadId,
    pub client_msg_id: ClientMsgId,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh_context: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<crate::context::MessageContext>,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswerParams {
    pub thread_id: ThreadId,
    pub request_id: RequestId,
    pub answers: std::collections::BTreeMap<String, Vec<String>>,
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
pub struct WorkspaceImageContent {
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

op!(Hello, "hello", HelloParams, HelloResult);
op!(EnvSubscribe, "env.subscribe", Empty, EnvSnapshot);
op!(
    ThreadSubscribe,
    "thread.subscribe",
    ThreadSubscribeParams,
    ThreadSubscription
);
op!(ThreadUnsubscribe, "thread.unsubscribe", ThreadRef, Empty);
op!(
    ThreadHistory,
    "thread.history",
    ThreadHistoryParams,
    HistoryPage
);
op!(
    ProjectCreate,
    "project.create",
    ProjectCreateParams,
    ProjectSummary
);
op!(
    ThreadCreate,
    "thread.create",
    ThreadCreateParams,
    ThreadSummary
);
op!(
    ThreadUpdate,
    "thread.update",
    ThreadUpdateParams,
    ThreadSummary
);
op!(
    MessageSend,
    "message.send",
    MessageSendParams,
    MessageAccepted
);
op!(RunCancel, "run.cancel", ThreadRef, Empty);
op!(
    PermissionResolve,
    "permission.resolve",
    PermissionResolveParams,
    Empty
);
op!(
    QuestionAnswer,
    "question.answer",
    QuestionAnswerParams,
    Empty
);
op!(AgentList, "agent.list", Empty, Vec<AgentInfo>);
op!(
    AcpRegistryList,
    "acpRegistry.list",
    Empty,
    AcpRegistryResult<AcpRegistryCatalog>
);
op!(
    AcpRegistryPrepare,
    "acpRegistry.prepare",
    AcpRegistryPrepareParams,
    AcpRegistryResult<Empty>
);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRefreshParams {
    pub instance_id: String,
}

op!(
    ProviderRefresh,
    "provider.refresh",
    ProviderRefreshParams,
    Vec<AgentInfo>
);

op!(AgentRefresh, "agent.refresh", Empty, Vec<AgentInfo>);
op!(
    AgentWorkspaceCatalog,
    "agent.workspaceCatalog",
    WorkspaceCatalogParams,
    WorkspaceCatalog
);
op!(SettingsGet, "settings.get", Empty, Settings);
op!(
    SettingsUpdate,
    "settings.update",
    SettingsUpdateParams,
    Settings
);
op!(DaemonInfoGet, "daemon.info", Empty, DaemonInfo);
op!(
    ThreadDelete,
    "thread.delete",
    ThreadRef,
    crate::worktree::ThreadDeleted
);
op!(
    ProjectUpdate,
    "project.update",
    ProjectUpdateParams,
    ProjectSummary
);
op!(ProjectRemove, "project.remove", ProjectRef, Empty);
op!(
    ProjectEnsureScratch,
    "project.ensure_scratch",
    Empty,
    ProjectSummary
);
op!(
    WorkspaceEntriesList,
    "workspace.entries",
    WorkspaceEntriesParams,
    WorkspaceEntries
);
op!(
    WorkspaceSearchQuery,
    "workspace.search",
    WorkspaceSearchParams,
    WorkspaceSearch
);
op!(ThreadContextGet, "thread.context", ThreadRef, ThreadContext);
op!(
    UsageSummaryGet,
    "usage.summary",
    UsageSummaryParams,
    UsageSummary
);
op!(GitSummaryGet, "git.summary", ThreadRef, GitSummary);
op!(
    ProjectWorktreeRefsGet,
    "project.worktree.refs",
    ProjectRef,
    crate::workbench::ProjectWorktreeRefs
);
op!(
    GitStatusRefresh,
    "git.status.refresh",
    ThreadRef,
    Option<crate::model::GitStatus>
);
op!(GitDiffGet, "git.diff", GitDiffParams, GitDiff);
op!(
    CheckpointRollback,
    "checkpoint.rollback",
    crate::checkpoint::CheckpointRollbackParams,
    crate::checkpoint::CheckpointRollbackResult
);
op!(GitRefsList, "git.refs", ThreadRef, GitRefs);
op!(
    GitCommitsList,
    "git.commits",
    GitCommitsParams,
    Vec<GitCommit>
);
op!(EditorList, "editor.list", Empty, Vec<EditorInfo>);
op!(EditorOpen, "editor.open", EditorOpenParams, Empty);
op!(ThreadFork, "thread.fork", ThreadForkParams, ThreadSummary);
op!(
    WorkspaceFileRead,
    "workspace.file.read",
    WorkspaceFileParams,
    WorkspaceFileContent
);

op!(
    WorkspaceImageRead,
    "workspace.image.read",
    WorkspaceFileParams,
    WorkspaceImageContent
);

op!(
    ToolOutputImageRead,
    "tool.output.image.read",
    ToolOutputImageParams,
    WorkspaceImageContent
);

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
    fn snapshot_without_settings_still_parses() {
        let snapshot: EnvSnapshot = serde_json::from_value(serde_json::json!({
            "env_seq": 3, "projects": [], "threads": [], "permissions": [], "agents": []
        }))
        .unwrap();
        assert_eq!(snapshot.settings, Settings::default());
    }
}

op!(
    GitActionInfoGet,
    "git.action.info",
    ThreadRef,
    crate::workbench::GitActionInfo
);
op!(
    GitCommitCreate,
    "git.commit",
    crate::workbench::GitCommitParams,
    crate::workbench::GitCommitResult
);
op!(
    GitCommitMessageGenerate,
    "git.commit.message",
    crate::workbench::GitCommitMessageParams,
    crate::workbench::GitCommitMessage
);
op!(GitPull, "git.pull", ThreadRef, Empty);
op!(
    GitPush,
    "git.push",
    crate::workbench::GitPushParams,
    crate::workbench::GitPushResult
);

op!(
    WorktreeList,
    "worktree.list",
    Empty,
    crate::worktree::WorktreeList
);
op!(
    WorktreeRefresh,
    "worktree.refresh",
    Empty,
    crate::worktree::WorktreeList
);
op!(
    WorktreeRemove,
    "worktree.remove",
    crate::worktree::WorktreePathParams,
    crate::worktree::WorktreeRemoval
);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadProvisionParams {
    #[serde(flatten)]
    pub create: ThreadCreateParams,
    #[serde(default)]
    pub initial_message: Option<String>,
}

op!(
    ThreadProvision,
    "thread.provision",
    ThreadProvisionParams,
    ThreadSummary
);
op!(
    WorktreeSetupCancel,
    "worktree.setup.cancel",
    ThreadRef,
    Empty
);
op!(WorktreeSetupRetry, "worktree.setup.retry", ThreadRef, Empty);
op!(WorktreeSetupLocal, "worktree.setup.local", ThreadRef, Empty);
op!(WorktreeRestore, "worktree.restore", ThreadRef, Empty);
op!(
    WorktreeBulkPreview,
    "worktree.bulk_preview",
    ProjectRef,
    Vec<crate::worktree::WorktreeBulkEntry>
);
op!(
    WorktreeBulkRemove,
    "worktree.bulk_remove",
    crate::worktree::WorktreeBulkParams,
    Vec<crate::worktree::WorktreeRemoval>
);
op!(
    WorktreeClearCaches,
    "worktree.clear_caches",
    crate::worktree::WorktreeCacheTarget,
    crate::worktree::WorktreeCacheReport
);
op!(
    WorktreeCleanup,
    "worktree.cleanup",
    Empty,
    crate::worktree::WorktreeCleanupReport
);
op!(
    ThreadMoveToWorktree,
    "thread.move_to_worktree",
    crate::worktree::ThreadMoveToWorktreeParams,
    crate::worktree::ThreadMovedToWorktree
);
