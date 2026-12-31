use s1_protocol::ids::ProjectId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::settings::ThreadEnvMode;
use s1_protocol::workbench::{GitRef, ProjectWorktreeRefs};
use s1_protocol::worktree::WorktreeRecovery;

use crate::EnvState;

pub fn worktree_recovery(thread: &ThreadSummary) -> Option<WorktreeRecovery> {
    thread
        .worktree_recovery
        .or_else(|| thread.worktree_removed.then_some(WorktreeRecovery::Missing))
}

pub struct WorktreeSeed {
    pub path: String,
    pub branch: Option<String>,
}

pub struct WorktreeOptions {
    pub available: bool,
    pub base_ref: Option<GitRef>,
    pub prefer_worktree: bool,
    pub start_from_origin: bool,
    pub previous: Option<WorktreeSeed>,
}

pub fn worktree_options(
    env: &EnvState,
    project_id: &ProjectId,
    refs: &ProjectWorktreeRefs,
) -> WorktreeOptions {
    let settings = env.settings().project_worktree_launch(project_id);
    let base_ref = [
        (refs.refs.default_base.as_ref(), refs.default_remote),
        (refs.current_branch.as_ref(), false),
    ]
    .into_iter()
    .filter_map(|(name, remote)| name.map(|name| (name, remote)))
    .find_map(|(name, remote)| {
        refs.refs
            .branches
            .iter()
            .find(|branch| branch.name == *name && branch.remote == remote)
    })
    .cloned();
    let previous = env
        .threads_in(project_id)
        .into_iter()
        .filter(|thread| !thread.archived && worktree_recovery(thread).is_none())
        .filter_map(|thread| {
            let path = thread.worktree_path.as_ref()?;
            let physical = refs.worktree_aliases.get(path).unwrap_or(path);
            refs.worktree_paths
                .contains(physical)
                .then_some((thread, physical))
        })
        .max_by_key(|(thread, _)| thread.updated_at)
        .map(|(thread, path)| WorktreeSeed {
            path: path.clone(),
            branch: thread.branch.clone(),
        });
    WorktreeOptions {
        available: refs.repository,
        prefer_worktree: refs.repository
            && !refs.refs.branches.is_empty()
            && settings.mode == Some(ThreadEnvMode::Worktree),
        start_from_origin: refs.has_remote && settings.start_from_origin.unwrap_or(true),
        base_ref,
        previous,
    }
}

pub struct WorktreeGroup {
    pub project_id: Option<ProjectId>,
    pub project_name: Option<String>,
    pub worktrees: Vec<s1_protocol::worktree::ManagedWorktree>,
}

pub fn group_worktrees(
    worktrees: Vec<s1_protocol::worktree::ManagedWorktree>,
) -> Vec<WorktreeGroup> {
    let mut groups = std::collections::BTreeMap::new();
    for worktree in worktrees {
        groups
            .entry((worktree.project_name.clone(), worktree.project_id.clone()))
            .or_insert_with(Vec::new)
            .push(worktree);
    }
    groups
        .into_iter()
        .map(|((project_name, project_id), worktrees)| WorktreeGroup {
            project_id,
            project_name,
            worktrees,
        })
        .collect()
}

#[derive(Default)]
pub struct StorageOverview {
    pub total_bytes: u64,
    pub unknown_entries: u32,
    pub groups: Vec<StorageGroup>,
}

pub struct StorageGroup {
    pub reason: Option<s1_protocol::worktree::WorktreeProtection>,
    pub bytes: u64,
    pub entries: u32,
}

pub fn storage_overview(worktrees: &[s1_protocol::worktree::ManagedWorktree]) -> StorageOverview {
    let mut overview = StorageOverview::default();
    for entry in worktrees {
        let bytes = entry.allocated_bytes.unwrap_or(0);
        overview.total_bytes = overview.total_bytes.saturating_add(bytes);
        overview.unknown_entries += u32::from(entry.allocated_bytes.is_none());
        if let Some(group) = overview
            .groups
            .iter_mut()
            .find(|group| group.reason == entry.protection)
        {
            group.bytes = group.bytes.saturating_add(bytes);
            group.entries += 1;
        } else {
            overview.groups.push(StorageGroup {
                reason: entry.protection,
                bytes,
                entries: 1,
            });
        }
    }
    overview
        .groups
        .sort_by_key(|group| std::cmp::Reverse(group.bytes));
    overview
}
