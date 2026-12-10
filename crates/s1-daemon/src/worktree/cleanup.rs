use std::collections::{BTreeMap, BTreeSet};
#[cfg(unix)]
use std::ffi::OsStr;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

#[cfg(unix)]
use nix::dir::{Dir, Type};
#[cfg(unix)]
use nix::fcntl::{AtFlags, OFlag, openat};
#[cfg(unix)]
use nix::sys::stat::{Mode, SFlag, fstat, fstatat};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::settings::Settings;
use s1_protocol::worktree::{
    BUILD_CACHE_DIRECTORIES, ManagedWorktree, WorktreeBudgetReport, WorktreeBulkEntry,
    WorktreeBulkParams, WorktreeCacheEntry, WorktreeCacheReport, WorktreeCacheTarget,
    WorktreeCleanupCause, WorktreeCleanupReport, WorktreeCleanupRules, WorktreeCleanupTrigger,
    WorktreeDiskPressure, WorktreeKeepWhen, WorktreeList, WorktreeMember, WorktreeProtection,
    WorktreeRemoval, WorktreeRemovalOutcome,
};
use s1_protocol::{ErrorCode, RpcError};
use sha2::{Digest, Sha256};

use crate::engine::Engine;
use crate::git::{RemoteLookup, process::GitCommand, repo};
use crate::store::worktree::DeletedWorktree;
use crate::sync::LockExt;
use crate::worktree::directory::{
    available_target, exists_or_inaccessible, managed_location, real_location, resolve,
};
use crate::worktree::registration;

mod budget;
mod caches;
mod candidates;
mod disk;
mod inspect;
mod removal;

use budget::*;
use caches::*;
use candidates::is_managed;
pub(crate) use candidates::is_managed_checkout_in;
use disk::*;
use inspect::*;

pub(crate) use disk::WorktreeSizes;
pub(crate) use inspect::inspect_repositories;

const DAY_MS: i64 = 86_400_000;
const REPORT_LIMIT: usize = 200;
const INSPECTION_LIMIT: usize = 65_536;
#[cfg(unix)]
const DIRECTORY_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_CLOEXEC)
    .union(OFlag::O_DIRECTORY)
    .union(OFlag::O_NOFOLLOW);

pub(crate) type CleanupRequest =
    tokio::sync::oneshot::Sender<Result<WorktreeCleanupReport, RpcError>>;

#[derive(Default)]
struct Candidate {
    project: Option<ProjectSummary>,
    members: Vec<ThreadSummary>,
    deleted: Option<DeletedWorktree>,
    interrupted_branch: Option<String>,
    removal_incomplete: bool,
}

impl Candidate {
    fn thread_ids(&self) -> impl Iterator<Item = &ThreadId> {
        self.members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(self.deleted.iter().map(|thread| &thread.thread_id))
    }
}

impl Engine {
    fn has_running_member(&self, candidate: &Candidate) -> Result<bool, RpcError> {
        for thread in &candidate.members {
            if thread.worktree_setup.is_some()
                || thread.status.is_busy()
                || self.store().queue_len(&thread.thread_id)? > 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn has_open_terminal(&self, thread: &ThreadId) -> bool {
        self.terminals()
            .list(thread)
            .iter()
            .any(|terminal| terminal.exited.is_none())
    }

    fn contains_project(&self, path: &Path) -> Result<bool, RpcError> {
        Ok(self
            .store()
            .projects()?
            .iter()
            .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path)))
    }
}

#[derive(Clone, Copy)]
struct BulkSelection<'a> {
    project: &'a ProjectId,
    ticket: Option<&'a str>,
}

#[derive(Clone, Copy)]
enum RemovalIntent<'a> {
    Manual,
    Sweep,
    Bulk(BulkSelection<'a>),
    Budget(u32),
}

impl RemovalIntent<'_> {
    fn non_force(self) -> bool {
        matches!(self, Self::Manual | Self::Bulk(_))
    }

    fn keep_rules(self, rules: &WorktreeCleanupRules) -> WorktreeCleanupRules {
        let mut rules = rules.clone();
        if self.non_force() && rules.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
            rules.worktree_keep_when = WorktreeKeepWhen::UncommittedChanges;
        }
        rules
    }

    fn cause(
        self,
        candidate: &Candidate,
        inspection: &Inspection,
        rules: &WorktreeCleanupRules,
    ) -> Option<WorktreeCleanupCause> {
        match self {
            Self::Manual | Self::Bulk(_) => Some(WorktreeCleanupCause::Manual),
            Self::Sweep => rule_cause(
                candidate,
                inspection.same_head,
                inspection.worktree.unmerged,
                rules,
            ),
            Self::Budget(expected) => {
                (rules.storage_budget_gb == Some(expected)).then_some(WorktreeCleanupCause::Budget)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum CacheAuthorization<'a> {
    Manual(Option<&'a ProjectId>),
    Idle(u32),
    Budget(u32),
}

impl CacheAuthorization<'_> {
    fn matches(self, candidate: &Candidate, rules: &WorktreeCleanupRules) -> bool {
        match self {
            Self::Manual(project) => project.is_none_or(|expected| {
                candidate
                    .project
                    .as_ref()
                    .is_some_and(|project| &project.project_id == expected)
            }),
            Self::Idle(days) => {
                rules.cache_after_days == Some(days)
                    && candidate_activity(candidate).is_some_and(|activity| {
                        now_ms().saturating_sub(activity) >= i64::from(days) * DAY_MS
                    })
            }
            Self::Budget(gb) => rules.storage_budget_gb == Some(gb),
        }
    }
}

struct Inspection {
    worktree: ManagedWorktree,
    same_head: bool,
    identity: Option<CheckoutIdentity>,
}

impl Inspection {
    fn ticket(&self) -> Option<String> {
        let identity = self.identity.as_ref()?;
        let mut hash = Sha256::new();
        for part in [
            self.worktree.path.as_str(),
            self.worktree.branch.as_deref().unwrap_or_default(),
            self.worktree
                .checked_base_ref
                .as_deref()
                .unwrap_or_default(),
            identity.head.as_str(),
            identity.base.as_str(),
            identity.registration.owner.as_str(),
        ] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        for member in &self.worktree.threads {
            hash.update(member.thread_id.as_str().as_bytes());
            hash.update([0]);
        }
        for (device, inode) in [
            identity.registration.admin_id,
            identity.registration.checkout_id,
        ] {
            hash.update(device.to_be_bytes());
            hash.update(inode.to_be_bytes());
        }
        Some(format!("{:x}", hash.finalize()))
    }
}

enum Halt<T> {
    Stop(T),
    Failed(RpcError),
}

impl<T> From<RpcError> for Halt<T> {
    fn from(error: RpcError) -> Self {
        Self::Failed(error)
    }
}

impl<T> From<crate::store::StoreError> for Halt<T> {
    fn from(error: crate::store::StoreError) -> Self {
        Self::Failed(error.into())
    }
}

fn stop<T, U>(reason: U) -> Result<T, Halt<U>> {
    Err(Halt::Stop(reason))
}

#[derive(PartialEq, Eq)]
struct CheckoutIdentity {
    common: PathBuf,
    registration: Registration,
    head: String,
    base: String,
}

#[derive(PartialEq, Eq)]
struct Registration {
    admin: PathBuf,
    admin_id: DirectoryIdentity,
    checkout_id: DirectoryIdentity,
    owner: String,
}

#[cfg(unix)]
type DirectoryIdentity = (u64, u64);
#[cfg(windows)]
type DirectoryIdentity = (u64, u128);

fn path_identity(path: &Path) -> std::io::Result<DirectoryIdentity> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((metadata.dev(), metadata.ino()))
    }
    #[cfg(windows)]
    {
        if disk::is_reparse_or_symlink(&metadata) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        match file_id::get_file_id(path)? {
            file_id::FileId::HighRes {
                volume_serial_number,
                file_id,
            } => Ok((volume_serial_number, file_id)),
            file_id::FileId::LowRes {
                volume_serial_number,
                file_index,
            } => Ok((u64::from(volume_serial_number), u128::from(file_index))),
            file_id::FileId::Inode { .. } => Err(std::io::ErrorKind::InvalidData.into()),
        }
    }
}

fn registration(path: &Path, common: &Path, owner: &str) -> Option<Registration> {
    let admin = registration::admin_directory(path, common)?;
    if !registration::has_provision(&admin, owner) {
        return None;
    }
    Some(Registration {
        admin_id: path_identity(&admin).ok()?,
        checkout_id: path_identity(path).ok()?,
        admin,
        owner: owner.to_owned(),
    })
}

fn lineage_owner(members: &[ThreadSummary]) -> Option<&ThreadSummary> {
    let by_id: BTreeMap<_, _> = members
        .iter()
        .map(|thread| (&thread.thread_id, thread))
        .collect();
    let mut roots = members.iter().filter(|thread| {
        thread
            .parent_thread_id
            .as_ref()
            .is_none_or(|parent| !by_id.contains_key(parent))
    });
    let owner = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    for member in members {
        let mut current = member;
        let mut visited = BTreeSet::new();
        while current.thread_id != owner.thread_id {
            if !matches!(
                current.creation_source,
                CreationSource::SideChat | CreationSource::Mcp | CreationSource::Provider
            ) || !visited.insert(&current.thread_id)
            {
                return None;
            }
            current = by_id.get(current.parent_thread_id.as_ref()?)?;
        }
    }
    Some(owner)
}

fn disk_severe(free: u64, total: u64, already_severe: bool) -> bool {
    let limit = (5 * 1024 * 1024 * 1024).min(total / 20);
    let threshold = if already_severe { limit * 5 / 4 } else { limit };
    free < threshold
}

#[cfg(unix)]
fn filesystem_usage(path: &Path) -> Option<(u64, u64)> {
    let stats = nix::sys::statvfs::statvfs(path).ok()?;
    let block_size = stats.fragment_size();
    Some((
        allocated_blocks(stats.blocks_available(), block_size),
        allocated_blocks(stats.blocks(), block_size),
    ))
}

#[cfg(windows)]
fn filesystem_usage(path: &Path) -> Option<(u64, u64)> {
    let stats = fs4::statvfs(path).ok()?;
    Some((stats.available_space(), stats.total_space()))
}

fn sample_disk_pressure(
    roots: BTreeSet<PathBuf>,
    previous: Option<&WorktreeDiskPressure>,
) -> Option<WorktreeDiskPressure> {
    #[cfg(all(debug_assertions, feature = "fake-agent"))]
    if std::env::var_os("S1_FAKE_AGENT").is_some()
        && std::env::var_os("S1_FAKE_DISK_PRESSURE").is_some()
    {
        return roots.first().map(|path| WorktreeDiskPressure {
            path: path.display().to_string(),
            free_bytes: 2 * 1024 * 1024 * 1024,
        });
    }
    roots
        .iter()
        .filter_map(|root| {
            let path = root.ancestors().find(|path| path.is_dir())?;
            let (free, total) = filesystem_usage(path)?;
            let path = root.to_string_lossy().into_owned();
            disk_severe(
                free,
                total,
                previous.is_some_and(|prior| prior.path == path),
            )
            .then_some(WorktreeDiskPressure {
                path,
                free_bytes: free,
            })
        })
        .min_by_key(|pressure| pressure.free_bytes)
}

fn path_key(path: &Path) -> PathBuf {
    if is_symlink(path) {
        return path.to_owned();
    }
    real_location(path).unwrap_or_else(|| path.to_owned())
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink())
}

fn operation_in_progress(admin: &Path) -> bool {
    [
        "MERGE_HEAD",
        "MERGE_AUTOSTASH",
        "rebase-merge",
        "rebase-apply",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "sequencer",
    ]
    .iter()
    .any(|state| exists_or_inaccessible(&admin.join(state)))
}

impl Engine {
    pub(crate) async fn run_manual_worktree_cleanup(
        &self,
    ) -> Result<WorktreeCleanupReport, RpcError> {
        let sender = self.manual_worktree_cleanup.locked().clone();
        if let Some(sender) = sender {
            let (reply, response) = tokio::sync::oneshot::channel();
            sender
                .send(reply)
                .await
                .map_err(|_| RpcError::new(ErrorCode::Internal))?;
            return response
                .await
                .map_err(|_| RpcError::new(ErrorCode::Internal))?;
        }
        self.run_worktree_cleanup(WorktreeCleanupTrigger::Manual)
            .await
    }

    async fn run_worktree_cleanup(
        &self,
        trigger: WorktreeCleanupTrigger,
    ) -> Result<WorktreeCleanupReport, RpcError> {
        let _sweep = self.worktree_sweep.lock().await;
        let started = Instant::now();
        let mut report = WorktreeCleanupReport {
            trigger,
            at: now_ms(),
            removed: 0,
            kept: 0,
            failed: 0,
            omitted_count: 0,
            recovered_bytes: 0,
            duration_ms: 0,
            caches: Default::default(),
            budget: None,
            entries: Vec::new(),
        };
        let limit = self.settings().worktree_cleanup.storage_budget_gb;
        let attempted = if let Some(limit) = limit {
            self.enforce_storage_budget(limit, &mut report).await?
        } else {
            BTreeSet::new()
        };
        let cache_after_days = self.settings().worktree_cleanup.cache_after_days;
        for (path, candidate) in self.worktree_candidates().await? {
            if attempted.contains(&path) {
                continue;
            }
            if let Some(days) = cache_after_days
                && let Some(activity) = candidate_activity(&candidate)
                && now_ms().saturating_sub(activity) >= i64::from(days) * DAY_MS
            {
                push_cache_entry(
                    &mut report.caches,
                    self.clear_cache_path(&path, CacheAuthorization::Idle(days))
                        .await?,
                );
            }
            let removal = self
                .try_worktree_removal(&path, RemovalIntent::Sweep)
                .await?;
            report.entries.push(removal);
        }
        if let Some(budget) = &mut report.budget {
            let remaining = self.budget_inventory().await?;
            budget.remaining_bytes = budget_bytes(&remaining);
            budget.unknown_entries = remaining
                .iter()
                .filter(|checkout| checkout.usage.is_none())
                .count() as u32;
            budget.met =
                budget.remaining_bytes <= budget.limit_bytes && budget.unknown_entries == 0;
        }
        for removal in &report.entries {
            match removal.outcome {
                WorktreeRemovalOutcome::Removed => report.removed += 1,
                WorktreeRemovalOutcome::Kept => report.kept += 1,
                WorktreeRemovalOutcome::Failed => report.failed += 1,
            }
            report.recovered_bytes = report
                .recovered_bytes
                .saturating_add(removal.recovered_bytes);
        }
        report.recovered_bytes = report
            .recovered_bytes
            .saturating_add(report.caches.recovered_bytes);
        report.entries.sort_by_key(|entry| match entry.outcome {
            WorktreeRemovalOutcome::Failed => 0,
            WorktreeRemovalOutcome::Removed => 1,
            WorktreeRemovalOutcome::Kept => 2,
        });
        report.omitted_count = report.entries.len().saturating_sub(REPORT_LIMIT) as u32;
        report.entries.truncate(REPORT_LIMIT);
        report.duration_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        self.store().save_worktree_cleanup(&report)?;
        if let Some(retained) = self.store().last_worktree_cleanup()? {
            self.hub()
                .publish_env(&EnvEvent::WorktreeCleanupUpdated { report: retained });
        }
        Ok(report)
    }

    pub(crate) fn request_worktree_cleanup(&self) {
        self.worktree_cleanup_requested.notify_one();
    }

    async fn refresh_external_worktrees(&self) -> Result<(), RpcError> {
        let mut visited = BTreeSet::new();
        for thread in self.store().threads()? {
            if thread.worktree_setup.is_some() {
                continue;
            }
            let Some(path) = thread.worktree_path.as_deref().map(Path::new) else {
                continue;
            };
            if self.store().project(&thread.project_id)?.is_scratch()
                || !visited.insert(path.to_owned())
            {
                continue;
            }
            let physical = registration::linked_branch_hint(path);
            if thread.worktree_removed && physical.is_some()
                || !thread.worktree_removed && !path.is_dir()
            {
                if let Ok(_reservation) = self.checkout_lock(path).try_lock_owned()
                    && let Err(error) = self.reconcile_worktree(&thread.thread_id).await
                    && error.code != ErrorCode::WorktreeUnavailable
                {
                    return Err(error);
                }
            } else if let Some(branch) = physical
                && branch.as_ref()
                    != thread
                        .git_status
                        .as_ref()
                        .map_or(thread.branch.as_ref(), |status| status.branch.as_ref())
            {
                let _ = crate::git::thread_status::refresh_thread(
                    self.runtime_shared(),
                    &thread.thread_id,
                )
                .await;
            }
        }
        Ok(())
    }

    async fn refresh_worktree_disk_pressure(&self) {
        let roots = self.managed_worktree_roots();
        let previous = self.disk_pressure.locked().clone();
        let prior = previous.clone();
        let next = tokio::task::spawn_blocking(move || sample_disk_pressure(roots, prior.as_ref()))
            .await
            .ok()
            .flatten();
        if previous != next {
            *self.disk_pressure.locked() = next.clone();
            self.hub()
                .publish_env(&EnvEvent::WorktreeDiskPressureChanged { pressure: next });
        }
    }

    pub fn start_worktree_cleanup(self: &Arc<Self>) {
        let mut worker = self.manual_worktree_cleanup.locked();
        if worker.is_some() {
            return;
        }
        let (request, mut manual) = tokio::sync::mpsc::channel::<CleanupRequest>(8);
        *worker = Some(request);
        drop(worker);
        let weak = Arc::downgrade(self);
        let requested = self.worktree_cleanup_requested.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(3600));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut pressure = tokio::time::interval(Duration::from_secs(5));
            pressure.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let reply = tokio::select! {
                    reply = manual.recv() => match reply {
                        Some(reply) => Some(reply),
                        None => break,
                    },
                    _ = interval.tick() => None,
                    _ = requested.notified() => None,
                    _ = pressure.tick() => {
                        let Some(engine) = weak.upgrade() else { break };
                        engine.refresh_worktree_disk_pressure().await;
                        if let Err(error) = engine.refresh_external_worktrees().await {
                            tracing::debug!(%error, "worktree status refresh failed");
                        }
                        continue;
                    }
                };
                let Some(engine) = weak.upgrade() else { break };
                if let Some(reply) = reply {
                    let result = engine
                        .run_worktree_cleanup(WorktreeCleanupTrigger::Manual)
                        .await;
                    let _ = reply.send(result);
                } else if engine.settings().worktree_cleanup.enabled()
                    && let Err(error) = engine
                        .run_worktree_cleanup(WorktreeCleanupTrigger::Automatic)
                        .await
                {
                    tracing::warn!(%error, "automatic worktree cleanup failed");
                }
            }
        });
    }
}

fn candidate_activity(candidate: &Candidate) -> Option<i64> {
    candidate
        .members
        .iter()
        .map(|member| {
            member
                .updated_at
                .max(member.organization.last_visited_at.unwrap_or(0))
        })
        .max()
}

fn retention_cause(
    candidate: &Candidate,
    rules: &WorktreeCleanupRules,
) -> Option<WorktreeCleanupCause> {
    use WorktreeCleanupCause::*;
    let Some(thread) = lineage_owner(&candidate.members) else {
        return (candidate.deleted.is_some() && rules.worktree_on_delete).then_some(ThreadDeleted);
    };
    let now = now_ms();
    let activity = candidate_activity(candidate).unwrap_or(thread.updated_at);
    if rules
        .worktree_after_days
        .is_some_and(|days| now - activity >= i64::from(days) * DAY_MS)
    {
        return Some(Inactive);
    }
    if let Some(settled) = thread.organization.settled_at
        && rules
            .worktree_settled_after_days
            .is_some_and(|days| now - settled.max(activity) >= i64::from(days) * DAY_MS)
    {
        return Some(Settled);
    }
    None
}

fn rule_cause(
    candidate: &Candidate,
    same_head: bool,
    unmerged: Option<bool>,
    rules: &WorktreeCleanupRules,
) -> Option<WorktreeCleanupCause> {
    use WorktreeCleanupCause::*;
    if let Some(cause) = retention_cause(candidate, rules) {
        return Some(cause);
    }
    let thread = lineage_owner(&candidate.members)?;
    if rules.worktree_on_merge && !same_head && unmerged == Some(false) {
        return Some(Merged);
    }
    if rules.worktree_unchanged
        && unmerged == Some(false)
        && (thread.archived || thread.organization.settled())
    {
        return Some(Unchanged);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severe_disk_pressure_uses_the_smaller_limit_and_hysteresis() {
        const GIB: u64 = 1024 * 1024 * 1024;
        assert!(disk_severe(4 * GIB, 200 * GIB, false));
        assert!(!disk_severe(4 * GIB, 64 * GIB, false));
        assert!(!disk_severe(5 * GIB, 200 * GIB, false));
        assert!(disk_severe(6 * GIB, 200 * GIB, true));
        assert!(!disk_severe(7 * GIB, 200 * GIB, true));
    }
}
