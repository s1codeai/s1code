use nsh_core::prelude::*;
use s1_protocol::ops::{
    Empty, WorktreeBulkPreview, WorktreeBulkRemove, WorktreeCleanup, WorktreeClearCaches,
    WorktreeList, WorktreeRefresh, WorktreeRemove,
};
use s1_protocol::worktree::{
    ManagedWorktree, WorktreeBudgetReport, WorktreeBulkEntry, WorktreeBulkParams,
    WorktreeCacheReport, WorktreeCacheTarget, WorktreeCleanupReport, WorktreeCleanupRules,
    WorktreePathParams, WorktreeRemoval,
};

use crate::codes::{
    WorktreeCleanupCause, WorktreeCleanupTrigger, WorktreeKeepWhen, WorktreeProtection,
    WorktreeRemovalOutcome,
};
use crate::session;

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

impl From<ManagedWorktree> for ManagedWorktreeView {
    fn from(entry: ManagedWorktree) -> Self {
        Self {
            path: entry.path,
            branch: entry.branch,
            branch_verified: entry.branch_verified,
            removal_incomplete: entry.removal_incomplete,
            cache_protection: entry.cache_protection.map(Into::into),
            allocated_bytes: entry.allocated_bytes.map(|size| size as f64),
            reclaimable_bytes: entry.reclaimable_bytes.map(|size| size as f64),
            threads: entry
                .threads
                .into_iter()
                .map(|thread| WorktreeMemberView {
                    thread_id: thread.thread_id.to_string(),
                    title: thread.title,
                })
                .collect(),
            orphan: entry.orphan,
            dirty_files: entry.dirty_files,
            ahead: entry.ahead,
            behind: entry.behind,
            unmerged: entry.unmerged,
            checked_base_ref: entry.checked_base_ref,
            protection: entry.protection.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeGroupView {
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub worktrees: Vec<ManagedWorktreeView>,
}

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

impl From<WorktreeRemoval> for WorktreeRemovalView {
    fn from(removal: WorktreeRemoval) -> Self {
        Self {
            path: removal.path,
            project_name: removal.project_name,
            outcome: removal.outcome.into(),
            recovered_bytes: removal.recovered_bytes as f64,
            detail: removal.detail,
            thread_titles: removal.thread_titles,
            checked_base_ref: removal.checked_base_ref,
            reason: removal.reason.map(Into::into),
            cause: removal.cause.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeCacheEntryView {
    pub path: String,
    pub recovered_bytes: f64,
    pub reason: Option<WorktreeProtection>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeCacheReportView {
    pub recovered_bytes: f64,
    pub entries: Vec<WorktreeCacheEntryView>,
}

impl From<WorktreeCacheReport> for WorktreeCacheReportView {
    fn from(report: WorktreeCacheReport) -> Self {
        Self {
            recovered_bytes: report.recovered_bytes as f64,
            entries: report
                .entries
                .into_iter()
                .map(|entry| WorktreeCacheEntryView {
                    path: entry.path,
                    recovered_bytes: entry.recovered_bytes as f64,
                    reason: entry.reason.map(Into::into),
                    detail: entry.detail,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeBudgetReportView {
    pub limit_bytes: f64,
    pub remaining_bytes: f64,
    pub unknown_entries: u32,
    pub met: bool,
    pub blocked: Vec<WorktreeProtection>,
}

impl From<WorktreeBudgetReport> for WorktreeBudgetReportView {
    fn from(report: WorktreeBudgetReport) -> Self {
        Self {
            limit_bytes: report.limit_bytes as f64,
            remaining_bytes: report.remaining_bytes as f64,
            unknown_entries: report.unknown_entries,
            met: report.met,
            blocked: report.blocked.into_iter().map(Into::into).collect(),
        }
    }
}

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

impl From<WorktreeCleanupReport> for WorktreeCleanupReportView {
    fn from(report: WorktreeCleanupReport) -> Self {
        Self {
            trigger: report.trigger.into(),
            at: report.at as f64,
            removed: report.removed,
            kept: report.kept,
            failed: report.failed,
            omitted_count: report.omitted_count,
            recovered_bytes: report.recovered_bytes as f64,
            duration_ms: report.duration_ms as f64,
            caches: report.caches.into(),
            budget: report.budget.map(Into::into),
            entries: report.entries.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct StorageGroupView {
    pub reason: Option<WorktreeProtection>,
    pub bytes: f64,
    pub entries: u32,
}

#[derive(Debug, Clone, JsObject)]
pub struct StorageOverviewView {
    pub total_bytes: f64,
    pub unknown_entries: u32,
    pub groups: Vec<StorageGroupView>,
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeListView {
    pub groups: Vec<WorktreeGroupView>,
    pub storage: StorageOverviewView,
    pub build_cache_directories: Vec<String>,
    pub last_run: Option<WorktreeCleanupReportView>,
    pub last_automatic_run: Option<WorktreeCleanupReportView>,
}

pub async fn list(refresh_sizes: bool) -> Option<WorktreeListView> {
    let session = session::current()?;
    let listed = if refresh_sizes {
        session.request::<WorktreeRefresh>(&Empty {}).await.ok()?
    } else {
        session.request::<WorktreeList>(&Empty {}).await.ok()?
    };
    let storage = s1_client_core::workspace::storage_overview(&listed.worktrees);
    let groups = s1_client_core::workspace::group_worktrees(listed.worktrees);
    Some(WorktreeListView {
        groups: groups
            .into_iter()
            .map(|group| WorktreeGroupView {
                project_id: group.project_id.map(|id| id.to_string()),
                project_name: group.project_name,
                worktrees: group.worktrees.into_iter().map(Into::into).collect(),
            })
            .collect(),
        storage: StorageOverviewView {
            total_bytes: storage.total_bytes as f64,
            unknown_entries: storage.unknown_entries,
            groups: storage
                .groups
                .into_iter()
                .map(|group| StorageGroupView {
                    reason: group.reason.map(Into::into),
                    bytes: group.bytes as f64,
                    entries: group.entries,
                })
                .collect(),
        },
        build_cache_directories: s1_protocol::worktree::BUILD_CACHE_DIRECTORIES
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        last_run: listed.last_run.map(Into::into),
        last_automatic_run: listed.last_automatic_run.map(Into::into),
    })
}

pub async fn remove(path: String) -> Option<WorktreeRemovalView> {
    session::current()?
        .request::<WorktreeRemove>(&WorktreePathParams { path })
        .await
        .ok()
        .map(Into::into)
}

pub async fn cleanup() -> Option<WorktreeCleanupReportView> {
    session::current()?
        .request::<WorktreeCleanup>(&Empty {})
        .await
        .ok()
        .map(Into::into)
}

pub async fn clear_caches(
    path: Option<String>,
    project_id: Option<String>,
) -> Option<WorktreeCacheReportView> {
    let target = match (path, project_id) {
        (Some(path), None) => WorktreeCacheTarget::Path { path },
        (None, Some(project_id)) => WorktreeCacheTarget::Project {
            project_id: s1_protocol::ids::ProjectId::from_raw(project_id),
        },
        _ => return None,
    };
    session::current()?
        .request::<WorktreeClearCaches>(&target)
        .await
        .ok()
        .map(Into::into)
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeBulkEntryView {
    pub path: String,
    pub branch: Option<String>,
    pub reason: Option<WorktreeProtection>,
    pub ticket: Option<String>,
}

pub async fn bulk_preview(project_id: String) -> Option<Vec<WorktreeBulkEntryView>> {
    let project_id = s1_protocol::ids::ProjectId::from_raw(project_id);
    let listed = session::current()?
        .request::<WorktreeBulkPreview>(&s1_protocol::ops::ProjectRef { project_id })
        .await
        .ok()?;
    Some(
        listed
            .into_iter()
            .map(|entry| WorktreeBulkEntryView {
                path: entry.path,
                branch: entry.branch,
                reason: entry.reason.map(Into::into),
                ticket: entry.ticket,
            })
            .collect(),
    )
}

pub async fn bulk_remove(
    project_id: String,
    entries: Vec<WorktreeBulkEntryView>,
) -> Option<Vec<WorktreeRemovalView>> {
    let project_id = s1_protocol::ids::ProjectId::from_raw(project_id);
    let entries = entries
        .into_iter()
        .map(|entry| WorktreeBulkEntry {
            path: entry.path,
            branch: entry.branch,
            reason: entry.reason.map(Into::into),
            ticket: entry.ticket,
        })
        .collect();
    let removed = session::current()?
        .request::<WorktreeBulkRemove>(&WorktreeBulkParams {
            project_id,
            entries,
        })
        .await
        .ok()?;
    Some(removed.into_iter().map(Into::into).collect())
}

#[derive(Debug, Clone, JsObject)]
pub struct WorktreeDiskPressureView {
    pub path: String,
    pub free_bytes: f64,
}

impl From<&s1_protocol::worktree::WorktreeDiskPressure> for WorktreeDiskPressureView {
    fn from(pressure: &s1_protocol::worktree::WorktreeDiskPressure) -> Self {
        Self {
            path: pressure.path.clone(),
            free_bytes: pressure.free_bytes as f64,
        }
    }
}
