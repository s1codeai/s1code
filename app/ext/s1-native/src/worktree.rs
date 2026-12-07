use nsh_core::prelude::*;
use s1_client_core::workspace::{
    StorageGroup, StorageOverview, WorktreeGroup, group_worktrees, storage_overview,
};
use s1_protocol::ids::ProjectId;
use s1_protocol::ops::{
    Empty, WorktreeBulkPreview, WorktreeBulkRemove, WorktreeCleanup, WorktreeClearCaches,
    WorktreeList, WorktreeRefresh, WorktreeRemove,
};
use s1_protocol::worktree::{
    BUILD_CACHE_DIRECTORIES, ManagedWorktree, WorktreeBudgetReport, WorktreeBulkEntry,
    WorktreeBulkParams, WorktreeCacheEntry, WorktreeCacheReport, WorktreeCacheTarget,
    WorktreeCleanupReport, WorktreeCleanupRules, WorktreeDiskPressure, WorktreeMember,
    WorktreePathParams, WorktreeRemoval,
};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    WorktreeCleanupCause, WorktreeCleanupTrigger, WorktreeKeepWhen, WorktreeProtection,
    WorktreeRemovalOutcome,
};
use crate::rpc::{self, project_ref};

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorktreeCleanupRulesView {
    pub keep_when: WorktreeKeepWhen,
    pub after_days: Option<u32>,
    pub settled_after_days: Option<u32>,
    pub on_merge: bool,
    pub on_delete: bool,
    pub unchanged: bool,
    pub enabled: bool,
    pub cache_after_days: Option<u32>,
    pub storage_budget_gb: Option<u32>,
}

impl From<&WorktreeCleanupRules> for WorktreeCleanupRulesView {
    fn from(rules: &WorktreeCleanupRules) -> Self {
        Self {
            keep_when: rules.worktree_keep_when.into(),
            after_days: rules.worktree_after_days,
            settled_after_days: rules.worktree_settled_after_days,
            on_merge: rules.worktree_on_merge,
            on_delete: rules.worktree_on_delete,
            unchanged: rules.worktree_unchanged,
            enabled: rules.enabled(),
            cache_after_days: rules.cache_after_days,
            storage_budget_gb: rules.storage_budget_gb,
        }
    }
}

impl From<WorktreeCleanupRulesView> for WorktreeCleanupRules {
    fn from(rules: WorktreeCleanupRulesView) -> Self {
        Self {
            worktree_keep_when: rules.keep_when.into(),
            worktree_after_days: rules.after_days,
            worktree_settled_after_days: rules.settled_after_days,
            worktree_on_merge: rules.on_merge,
            worktree_on_delete: rules.on_delete,
            worktree_unchanged: rules.unchanged,
            cache_after_days: rules.cache_after_days,
            storage_budget_gb: rules.storage_budget_gb,
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeMemberView {
    pub thread_id: String,
    pub title: String,
}

view_from!(WorktreeMember => WorktreeMemberView { thread_id, title });

#[derive(Debug, Clone, JsObject)]
pub struct ManagedWorktreeView {
    pub path: String,
    pub branch: Option<String>,
    pub branch_verified: bool,
    pub removal_incomplete: bool,
    pub cache_protection: Option<WorktreeProtection>,
    pub allocated_bytes: Option<f64>,
    pub reclaimable_bytes: Option<f64>,
    pub threads: Vec<WorktreeMemberView>,
    pub orphan: bool,
    pub dirty_files: Option<u32>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub unmerged: Option<bool>,
    pub checked_base_ref: Option<String>,
    pub protection: Option<WorktreeProtection>,
}

view_from!(ManagedWorktree => ManagedWorktreeView {
    path,
    branch,
    branch_verified,
    removal_incomplete,
    cache_protection,
    allocated_bytes,
    reclaimable_bytes,
    threads,
    orphan,
    dirty_files,
    ahead,
    behind,
    unmerged,
    checked_base_ref,
    protection,
});

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeGroupView {
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub worktrees: Vec<ManagedWorktreeView>,
}

view_from!(WorktreeGroup => WorktreeGroupView { project_id, project_name, worktrees });

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeRemovalView {
    pub path: String,
    pub project_name: Option<String>,
    pub outcome: WorktreeRemovalOutcome,
    pub recovered_bytes: f64,
    pub detail: Option<String>,
    pub thread_titles: Vec<String>,
    pub checked_base_ref: Option<String>,
    pub reason: Option<WorktreeProtection>,
    pub cause: Option<WorktreeCleanupCause>,
}

view_from!(WorktreeRemoval => WorktreeRemovalView {
    path,
    project_name,
    outcome,
    recovered_bytes,
    detail,
    thread_titles,
    checked_base_ref,
    reason,
    cause,
});

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeCacheEntryView {
    pub path: String,
    pub recovered_bytes: f64,
    pub reason: Option<WorktreeProtection>,
    pub detail: Option<String>,
}

view_from!(WorktreeCacheEntry => WorktreeCacheEntryView { path, recovered_bytes, reason, detail });

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeCacheReportView {
    pub recovered_bytes: f64,
    pub entries: Vec<WorktreeCacheEntryView>,
}

view_from!(WorktreeCacheReport => WorktreeCacheReportView { recovered_bytes, entries });

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeBudgetReportView {
    pub limit_bytes: f64,
    pub remaining_bytes: f64,
    pub unknown_entries: u32,
    pub met: bool,
    pub blocked: Vec<WorktreeProtection>,
}

view_from!(WorktreeBudgetReport => WorktreeBudgetReportView {
    limit_bytes,
    remaining_bytes,
    unknown_entries,
    met,
    blocked,
});

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeCleanupReportView {
    pub trigger: WorktreeCleanupTrigger,
    pub at: f64,
    pub removed: u32,
    pub kept: u32,
    pub failed: u32,
    pub omitted_count: u32,
    pub recovered_bytes: f64,
    pub duration_ms: f64,
    pub caches: WorktreeCacheReportView,
    pub budget: Option<WorktreeBudgetReportView>,
    pub entries: Vec<WorktreeRemovalView>,
}

view_from!(WorktreeCleanupReport => WorktreeCleanupReportView {
    trigger,
    at,
    removed,
    kept,
    failed,
    omitted_count,
    recovered_bytes,
    duration_ms,
    caches,
    budget,
    entries,
});

#[derive(Debug, Clone, JsObject)]
pub struct StorageGroupView {
    pub reason: Option<WorktreeProtection>,
    pub bytes: f64,
    pub entries: u32,
}

view_from!(StorageGroup => StorageGroupView { reason, bytes, entries });

#[derive(Debug, Clone, JsObject)]
pub struct StorageOverviewView {
    pub total_bytes: f64,
    pub unknown_entries: u32,
    pub groups: Vec<StorageGroupView>,
}

view_from!(StorageOverview => StorageOverviewView { total_bytes, unknown_entries, groups });

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeListView {
    pub groups: Vec<WorktreeGroupView>,
    pub storage: StorageOverviewView,
    pub build_cache_directories: Vec<String>,
    pub last_run: Option<WorktreeCleanupReportView>,
    pub last_automatic_run: Option<WorktreeCleanupReportView>,
}

pub async fn list(env_id: &str, refresh_sizes: bool) -> Option<WorktreeListView> {
    let listed = if refresh_sizes {
        rpc::call::<WorktreeRefresh>(env_id, &Empty {}).await
    } else {
        rpc::call::<WorktreeList>(env_id, &Empty {}).await
    }
    .ok()?;
    let storage = storage_overview(&listed.worktrees);
    Some(WorktreeListView {
        groups: group_worktrees(listed.worktrees).bridge(),
        storage: storage.into(),
        build_cache_directories: BUILD_CACHE_DIRECTORIES
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        last_run: listed.last_run.bridge(),
        last_automatic_run: listed.last_automatic_run.bridge(),
    })
}

pub async fn remove(env_id: &str, path: String) -> Option<WorktreeRemovalView> {
    let removal = rpc::call::<WorktreeRemove>(env_id, &WorktreePathParams { path }).await;
    removal.ok().map(Into::into)
}

pub async fn cleanup(env_id: &str) -> Option<WorktreeCleanupReportView> {
    let report = rpc::call::<WorktreeCleanup>(env_id, &Empty {}).await;
    report.ok().map(Into::into)
}

pub async fn clear_caches(
    env_id: &str,
    path: Option<String>,
    project_id: Option<String>,
) -> Option<WorktreeCacheReportView> {
    let target = match (path, project_id) {
        (Some(path), None) => WorktreeCacheTarget::Path { path },
        (None, Some(project_id)) => WorktreeCacheTarget::Project {
            project_id: ProjectId::from_raw(project_id),
        },
        _ => return None,
    };
    let report = rpc::call::<WorktreeClearCaches>(env_id, &target).await;
    report.ok().map(Into::into)
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeBulkEntryView {
    pub path: String,
    pub branch: Option<String>,
    pub reason: Option<WorktreeProtection>,
    pub ticket: Option<String>,
}

view_from!(WorktreeBulkEntry => WorktreeBulkEntryView { path, branch, reason, ticket });

impl From<WorktreeBulkEntryView> for WorktreeBulkEntry {
    fn from(entry: WorktreeBulkEntryView) -> Self {
        Self {
            path: entry.path,
            branch: entry.branch,
            reason: entry.reason.map(Into::into),
            ticket: entry.ticket,
        }
    }
}

pub async fn bulk_preview(env_id: &str, project_id: String) -> Option<Vec<WorktreeBulkEntryView>> {
    let listed = rpc::call::<WorktreeBulkPreview>(env_id, &project_ref(project_id)).await;
    listed.ok().map(Bridge::bridge)
}

pub async fn bulk_remove(
    env_id: &str,
    project_id: String,
    entries: Vec<WorktreeBulkEntryView>,
) -> Option<Vec<WorktreeRemovalView>> {
    let params = WorktreeBulkParams {
        project_id: ProjectId::from_raw(project_id),
        entries: entries.into_iter().map(Into::into).collect(),
    };
    let removed = rpc::call::<WorktreeBulkRemove>(env_id, &params).await;
    removed.ok().map(Bridge::bridge)
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeDiskPressureView {
    pub path: String,
    pub free_bytes: f64,
}

view_from!(WorktreeDiskPressure => WorktreeDiskPressureView { path, free_bytes });
