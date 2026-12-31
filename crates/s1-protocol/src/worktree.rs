use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ThreadId};
use crate::model::Timestamp;

crate::string_enum! {
    pub enum WorktreeSetup {
        FetchingBase => "fetching_base",
        Creating => "creating",
        Submodules => "submodules",
        Naming => "naming",
        Cancelling => "cancelling",
        Cancelled => "cancelled",
        Failed => "failed",
        SparsePatternsUnavailable => "sparse_patterns_unavailable",
    }
}

impl WorktreeSetup {
    pub fn is_stopped(self) -> bool {
        matches!(
            self,
            Self::Cancelled | Self::Failed | Self::SparsePatternsUnavailable
        )
    }
}

pub const BUILD_CACHE_DIRECTORIES: &[&str] = &[
    "target",
    "node_modules",
    ".next",
    ".nuxt",
    ".svelte-kit",
    "dist",
    "build",
    "out",
    ".turbo",
    ".parcel-cache",
    ".gradle",
    ".build",
    "DerivedData",
    "__pycache__",
    ".pytest_cache",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorktreeBaseRef {
    Exact(ExactWorktreeBase),
    Legacy(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ExactWorktreeBase {
    Local { ref_name: String },
    Remote { ref_name: String },
}

impl ExactWorktreeBase {
    pub fn ref_name(&self) -> &str {
        match self {
            Self::Local { ref_name } | Self::Remote { ref_name } => ref_name,
        }
    }
}

impl std::fmt::Display for WorktreeBaseRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Exact(base) => base.ref_name(),
            Self::Legacy(name) => name,
        })
    }
}

impl From<&str> for WorktreeBaseRef {
    fn from(name: &str) -> Self {
        Self::Legacy(name.to_owned())
    }
}

impl From<String> for WorktreeBaseRef {
    fn from(name: String) -> Self {
        Self::Legacy(name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeRecovery {
    Missing,
    Restorable,
    Restoring,
    BranchInUse,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeKeepWhen {
    AnyLocalFiles,
    #[default]
    UncommittedChanges,
    TrackedChanges,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorktreeCleanupRules {
    pub auto: bool,
    pub worktree_keep_when: WorktreeKeepWhen,
    pub worktree_after_days: Option<u32>,
    #[serde(
        rename = "worktree_settled_after_days",
        alias = "worktree_done_after_days"
    )]
    pub worktree_done_after_days: Option<u32>,
    pub worktree_on_merge: bool,
    pub worktree_on_delete: bool,
    pub worktree_unchanged: bool,
    pub cache_after_days: Option<u32>,
    pub storage_budget_gb: Option<u32>,
}

impl Default for WorktreeCleanupRules {
    fn default() -> Self {
        Self {
            auto: true,
            worktree_on_merge: true,
            worktree_on_delete: true,
            worktree_unchanged: true,
            cache_after_days: Some(8),
            ..Self::none()
        }
    }
}

impl WorktreeCleanupRules {
    pub fn none() -> Self {
        Self {
            auto: false,
            worktree_keep_when: WorktreeKeepWhen::default(),
            worktree_after_days: None,
            worktree_done_after_days: None,
            worktree_on_merge: false,
            worktree_on_delete: false,
            worktree_unchanged: false,
            cache_after_days: None,
            storage_budget_gb: None,
        }
    }

    pub fn check(&self) -> Result<(), &'static str> {
        for (field, value, range) in [
            ("worktree_after_days", self.worktree_after_days, 1..=3650),
            (
                "worktree_done_after_days",
                self.worktree_done_after_days,
                0..=3650,
            ),
            ("cache_after_days", self.cache_after_days, 1..=3650),
            ("storage_budget_gb", self.storage_budget_gb, 1..=1_000_000),
        ] {
            if value.is_some_and(|value| !range.contains(&value)) {
                return Err(field);
            }
        }
        Ok(())
    }

    pub fn automatic(&self) -> bool {
        self.auto && self.enabled()
    }

    pub fn deletes_with_thread(&self) -> bool {
        self.auto && self.worktree_on_delete
    }

    pub fn enabled(&self) -> bool {
        self.worktree_after_days.is_some()
            || self.worktree_done_after_days.is_some()
            || self.worktree_on_merge
            || self.worktree_on_delete
            || self.worktree_unchanged
            || self.cache_after_days.is_some()
            || self.storage_budget_gb.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeProtection {
    Symlink,
    OutsideManaged,
    NotLinked,
    External,
    NestedRepository,
    Submodules,
    Dirty,
    IgnoredFiles,
    Running,
    SessionOpen,
    TerminalOpen,
    Shared,
    Unmerged,
    DefaultBranchUnknown,
    OperationInProgress,
    Locked,
    Orphan,
    ContainsProject,
    InspectionFailed,
    NoRule,
    ChangedSinceCheck,
    CreationInterrupted,
    RemovalIncomplete,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeMember {
    pub thread_id: ThreadId,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedWorktree {
    pub path: String,
    pub project_id: Option<ProjectId>,
    pub project_name: Option<String>,
    pub branch: Option<String>,
    #[serde(default)]
    pub branch_verified: bool,
    #[serde(default)]
    pub removal_incomplete: bool,
    #[serde(default)]
    pub cache_protection: Option<WorktreeProtection>,
    #[serde(default)]
    pub allocated_bytes: Option<u64>,
    #[serde(default)]
    pub reclaimable_bytes: Option<u64>,
    #[serde(default)]
    pub provisioned: bool,
    pub threads: Vec<WorktreeMember>,
    pub orphan: bool,
    pub dirty_files: Option<u32>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub unmerged: Option<bool>,
    #[serde(default)]
    pub checked_base_ref: Option<String>,
    pub protection: Option<WorktreeProtection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeRemoveParams {
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub close_sessions: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDeleted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeRemovalOutcome {
    Removed,
    Kept,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeCleanupCause {
    Manual,
    ThreadDeleted,
    Inactive,
    Budget,
    #[serde(rename = "settled", alias = "done")]
    Done,
    Merged,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeRemoval {
    pub path: String,
    pub project_name: Option<String>,
    pub outcome: WorktreeRemovalOutcome,
    #[serde(default)]
    pub recovered_bytes: u64,
    #[serde(default)]
    pub detail: Option<String>,
    pub thread_titles: Vec<String>,
    #[serde(default)]
    pub checked_base_ref: Option<String>,
    pub reason: Option<WorktreeProtection>,
    pub cause: Option<WorktreeCleanupCause>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeCleanupTrigger {
    Automatic,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeCleanupReport {
    pub trigger: WorktreeCleanupTrigger,
    pub at: Timestamp,
    pub removed: u32,
    pub kept: u32,
    pub failed: u32,
    pub omitted_count: u32,
    #[serde(default)]
    pub recovered_bytes: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub caches: WorktreeCacheReport,
    #[serde(default)]
    pub budget: Option<WorktreeBudgetReport>,
    pub entries: Vec<WorktreeRemoval>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeBudgetReport {
    pub limit_bytes: u64,
    pub remaining_bytes: u64,
    pub unknown_entries: u32,
    pub met: bool,
    pub blocked: Vec<WorktreeProtection>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeList {
    pub worktrees: Vec<ManagedWorktree>,
    pub last_run: Option<WorktreeCleanupReport>,
    #[serde(default)]
    pub last_automatic_run: Option<WorktreeCleanupReport>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeBulkEntry {
    pub path: String,
    pub branch: Option<String>,
    pub reason: Option<WorktreeProtection>,
    pub ticket: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeBulkParams {
    pub project_id: ProjectId,
    pub entries: Vec<WorktreeBulkEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorktreeCacheTarget {
    Path { path: String },
    Project { project_id: ProjectId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeCacheEntry {
    pub path: String,
    pub recovered_bytes: u64,
    pub reason: Option<WorktreeProtection>,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeCacheReport {
    pub recovered_bytes: u64,
    pub entries: Vec<WorktreeCacheEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadMoveToWorktreeParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base_ref: Option<String>,
    #[serde(default)]
    pub start_from_origin: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadMovedToWorktree {
    pub worktree_path: String,
    pub branch: String,
    pub base_ref: String,
    pub started_from_origin: bool,
}
