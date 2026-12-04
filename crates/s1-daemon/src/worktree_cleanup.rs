use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::model::{ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::worktree::{
    ManagedWorktree, WorktreeCleanupCause, WorktreeCleanupReport, WorktreeCleanupRules,
    WorktreeCleanupTrigger, WorktreeKeepWhen, WorktreeList, WorktreeMember, WorktreeProtection,
    WorktreeRemoval, WorktreeRemovalOutcome,
};

use crate::engine::Engine;
use crate::git::{process::GitCommand, worktree};
use crate::store::worktree::DeletedWorktree;
use crate::worktrees_directory::{managed_location, real_location, resolve};

const DAY_MS: i64 = 86_400_000;
const REPORT_LIMIT: usize = 200;
const INSPECTION_LIMIT: usize = 65_536;

#[derive(Default)]
struct Candidate {
    project: Option<ProjectSummary>,
    members: Vec<ThreadSummary>,
    deleted: Option<DeletedWorktree>,
    interrupted_branch: Option<String>,
}

struct Inspection {
    worktree: ManagedWorktree,
    unchanged: bool,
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

fn exists_or_inaccessible(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

fn read_pointer(path: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn admin_directory(path: &Path, common: &Path) -> Option<PathBuf> {
    let pointer = read_pointer(&path.join(".git"))?;
    let admin = path
        .join(pointer.trim().strip_prefix("gitdir: ")?)
        .canonicalize()
        .ok()?;
    let registrations = common.join("worktrees").canonicalize().ok()?;
    if admin.parent() != Some(&registrations) {
        return None;
    }
    let backlink = read_pointer(&admin.join("gitdir"))?;
    let gitfile = admin.join(backlink.trim());
    (gitfile.file_name()? == ".git" && gitfile.parent()?.canonicalize().ok()?.as_path() == path)
        .then_some(admin)
}

async fn inspect_files(path: &Path, rules: &WorktreeCleanupRules) -> Option<WorktreeProtection> {
    use WorktreeProtection::*;
    let untracked = if rules.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
        "--untracked-files=no"
    } else {
        "--untracked-files=all"
    };
    let mut args = vec![
        "status",
        "--porcelain=v1",
        untracked,
        "--ignore-submodules=none",
        "-z",
    ];
    if rules.worktree_keep_when == WorktreeKeepWhen::AnyLocalFiles {
        args.push("--ignored=matching");
    }
    let output = match GitCommand::new(path)
        .args(&args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .max_output_bytes(INSPECTION_LIMIT)
        .run()
        .await
    {
        Ok(output) if !output.stdout_truncated => output,
        _ => return Some(InspectionFailed),
    };
    let mut ignored = false;
    for record in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        if let Some(name) = record.strip_prefix(b"!! ") {
            ignored |= !name
                .split(|byte| *byte == b'/')
                .any(|part| part == b"node_modules");
        } else {
            return Some(Dirty);
        }
    }
    if ignored {
        return Some(IgnoredFiles);
    }
    match GitCommand::new(path)
        .args(["ls-files", "-v", "--stage", "-z"])
        .run()
        .await
    {
        Ok(index) if !index.stdout_truncated => {
            let uncertain = index.stdout.split(|byte| *byte == 0).any(|record| {
                record
                    .first()
                    .is_some_and(|flag| *flag == b'S' || flag.is_ascii_lowercase())
                    || record.get(2..9) == Some(b"160000 ")
            });
            uncertain.then_some(InspectionFailed)
        }
        _ => Some(InspectionFailed),
    }
}

impl Engine {
    pub(crate) fn managed_worktree_roots(&self) -> BTreeSet<PathBuf> {
        let settings = self.settings();
        let default = self.default_worktrees_root();
        std::iter::once("")
            .chain(std::iter::once(settings.worktrees_directory.as_str()))
            .chain(
                settings
                    .previous_worktrees_directories
                    .iter()
                    .map(String::as_str),
            )
            .filter_map(|setting| resolve(setting, &default).ok())
            .collect()
    }

    async fn worktree_candidates(&self) -> Result<BTreeMap<PathBuf, Candidate>, RpcError> {
        let roots = self.managed_worktree_roots();
        let managed = |path: &Path| {
            roots
                .iter()
                .any(|root| managed_location(path, root).is_some())
        };
        let projects = self.store().projects()?;
        let mut candidates = BTreeMap::<PathBuf, Candidate>::new();
        for project in projects.iter().filter(|project| !project.is_scratch()) {
            let root = Path::new(&project.workspace_root);
            for path in worktree::worktree_paths(root).await {
                if managed(&path) {
                    candidates.entry(path_key(&path)).or_default().project = Some(project.clone());
                }
            }
        }
        for thread in self.store().threads()? {
            let Some(path) = thread.worktree_path.as_deref().map(Path::new) else {
                continue;
            };
            if thread.worktree_removed || !managed(&path_key(path)) {
                continue;
            }
            let Some(project) = projects
                .iter()
                .find(|project| project.project_id == thread.project_id)
            else {
                continue;
            };
            if project.is_scratch() {
                continue;
            }
            let candidate = candidates.entry(path_key(path)).or_default();
            if candidate.members.is_empty() {
                candidate.project = Some(project.clone());
            }
            candidate.members.push(thread);
        }
        for deleted in self.store().deleted_worktrees()? {
            let key = path_key(Path::new(&deleted.path));
            if !managed(&key) {
                continue;
            }
            let candidate = candidates.entry(key).or_default();
            if candidate.members.is_empty()
                && let Some(project) = projects.iter().find(|project| {
                    project.project_id == deleted.project_id && !project.is_scratch()
                })
            {
                candidate.project = Some(project.clone());
            }
            candidate.deleted = Some(deleted);
        }
        let claims = self.store().worktree_claims()?;
        let pending: BTreeSet<_> = claims
            .iter()
            .filter(|claim| !claim.interrupted)
            .map(|claim| claim.tree.path.clone())
            .collect();
        for claim in claims.into_iter().filter(|claim| claim.interrupted) {
            if !managed(&claim.tree.path) {
                continue;
            }
            let candidate = candidates.entry(claim.tree.path).or_default();
            if candidate.project.is_none() {
                candidate.project = projects
                    .iter()
                    .find(|project| Path::new(&project.workspace_root) == claim.repository)
                    .cloned();
            }
            candidate.interrupted_branch = Some(claim.tree.branch);
        }
        for root in roots {
            let Ok(repositories) = std::fs::read_dir(root) else {
                continue;
            };
            for repository in repositories
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            {
                let Ok(checkouts) = std::fs::read_dir(repository.path()) else {
                    continue;
                };
                for checkout in checkouts.flatten() {
                    if checkout
                        .file_type()
                        .is_ok_and(|kind| kind.is_dir() || kind.is_symlink())
                    {
                        candidates.entry(checkout.path()).or_default();
                    }
                }
            }
        }
        candidates.retain(|path, entry| {
            (entry.interrupted_branch.is_some() || exists_or_inaccessible(path))
                && (!pending.contains(path) || !entry.members.is_empty())
                && path.to_str().is_some()
        });
        Ok(candidates)
    }

    fn owned_worktree(&self, path: &Path) -> Result<Candidate, RpcError> {
        let members: Vec<_> = self
            .store()
            .threads()?
            .into_iter()
            .filter(|thread| {
                !thread.worktree_removed
                    && thread
                        .worktree_path
                        .as_deref()
                        .is_some_and(|raw| path_key(Path::new(raw)) == path)
            })
            .collect();
        let deleted = self
            .store()
            .deleted_worktrees()?
            .into_iter()
            .find(|entry| path_key(Path::new(&entry.path)) == path);
        let project_id = members
            .first()
            .map(|thread| &thread.project_id)
            .or_else(|| deleted.as_ref().map(|thread| &thread.project_id));
        let project = project_id
            .and_then(|id| self.store().project(id).ok())
            .filter(|project| !project.is_scratch());
        let interrupted_branch = self
            .store()
            .worktree_claims()?
            .into_iter()
            .find(|claim| claim.interrupted && claim.tree.path == path)
            .map(|claim| claim.tree.branch);
        Ok(Candidate {
            project,
            members,
            deleted,
            interrupted_branch,
        })
    }

    async fn inspect_worktree(
        &self,
        path: &Path,
        candidate: &Candidate,
    ) -> Result<Inspection, RpcError> {
        use WorktreeProtection::*;
        let mut entry = ManagedWorktree {
            path: path.display().to_string(),
            project_id: candidate
                .project
                .as_ref()
                .map(|project| project.project_id.clone()),
            project_name: candidate
                .project
                .as_ref()
                .map(|project| project.name.clone()),
            branch: candidate.interrupted_branch.clone(),
            threads: candidate
                .members
                .iter()
                .map(|thread| WorktreeMember {
                    thread_id: thread.thread_id.clone(),
                    title: thread.title.clone(),
                })
                .collect(),
            orphan: candidate.members.is_empty() && candidate.deleted.is_none(),
            dirty_files: None,
            ahead: None,
            behind: None,
            unmerged: None,
            protection: None,
        };
        let mut unchanged = false;
        entry.protection = 'inspection: {
            if is_symlink(path) {
                break 'inspection Some(Symlink);
            }
            if !self
                .managed_worktree_roots()
                .iter()
                .any(|root| managed_location(path, root).is_some())
            {
                break 'inspection Some(OutsideManaged);
            }
            if candidate.interrupted_branch.is_some() {
                break 'inspection Some(CreationInterrupted);
            }
            let Some(project) = &candidate.project else {
                break 'inspection Some(Orphan);
            };
            let root = Path::new(&project.workspace_root);
            let Ok(common) = worktree::common_dir(root).await else {
                break 'inspection Some(NotLinked);
            };
            let Some(admin) = admin_directory(path, &common) else {
                break 'inspection Some(NotLinked);
            };
            let Ok(Some(status)) = self.git_at(path).live_status().await else {
                break 'inspection Some(InspectionFailed);
            };
            entry.branch = status.branch;
            entry.dirty_files = Some(status.dirty_files);
            entry.ahead = Some(status.ahead);
            entry.behind = Some(status.behind);
            let head = worktree::head(path).await.ok();
            let base = self.git_at(root).default_base().await;
            if let (Some(head), Some(base)) = (&head, &base)
                && let Ok(base) =
                    worktree::git(root, &["rev-parse", "--verify", "--end-of-options", base]).await
            {
                unchanged = head == &base;
                entry.unmerged = GitCommand::new(root)
                    .args(["merge-base", "--is-ancestor", head, &base])
                    .allow_non_zero_exit()
                    .run()
                    .await
                    .ok()
                    .and_then(|out| match out.code {
                        0 => Some(false),
                        1 => Some(true),
                        _ => None,
                    });
            }
            if candidate.members.is_empty() && candidate.deleted.is_none() {
                break 'inspection Some(Orphan);
            }
            if candidate.members.len() > 1 {
                break 'inspection Some(Shared);
            }
            for thread in &candidate.members {
                if thread.status.is_busy() || self.store().queue_len(&thread.thread_id)? > 0 {
                    entry.protection = Some(Running);
                }
            }
            if entry.protection.is_some() {
                break 'inspection entry.protection;
            }
            let members = candidate
                .members
                .iter()
                .map(|thread| &thread.thread_id)
                .chain(candidate.deleted.iter().map(|thread| &thread.thread_id))
                .collect::<Vec<_>>();
            if members
                .iter()
                .any(|id| self.mcp().rosters.get(id).is_some())
            {
                break 'inspection Some(SessionOpen);
            }
            if members.iter().any(|id| {
                self.terminals()
                    .list(id)
                    .iter()
                    .any(|terminal| terminal.exited.is_none())
            }) {
                break 'inspection Some(TerminalOpen);
            }
            if self
                .store()
                .projects()?
                .iter()
                .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path))
            {
                break 'inspection Some(ContainsProject);
            }
            if exists_or_inaccessible(&admin.join("locked")) {
                break 'inspection Some(Locked);
            }
            if [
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
            {
                break 'inspection Some(OperationInProgress);
            }
            if let Some(reason) = inspect_files(path, &self.settings().worktree_cleanup).await {
                break 'inspection Some(reason);
            }
            if entry.branch.is_none() || entry.unmerged.is_none() {
                break 'inspection Some(InspectionFailed);
            }
            if entry.unmerged == Some(true) {
                break 'inspection Some(Unmerged);
            }
            None
        };
        Ok(Inspection {
            worktree: entry,
            unchanged,
        })
    }

    pub(crate) async fn managed_worktrees(&self) -> Result<WorktreeList, RpcError> {
        let mut worktrees = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            worktrees.push(self.inspect_worktree(&path, &candidate).await?.worktree);
        }
        Ok(WorktreeList {
            worktrees,
            last_run: self.store().last_worktree_cleanup()?,
        })
    }

    pub(crate) async fn remove_managed_worktree(
        &self,
        path: &Path,
    ) -> Result<WorktreeRemoval, RpcError> {
        self.try_worktree_removal(path, false).await
    }

    async fn try_worktree_removal(
        &self,
        requested: &Path,
        apply_rules: bool,
    ) -> Result<WorktreeRemoval, RpcError> {
        use WorktreeProtection::*;
        let _guard = self.workspace_creation().lock().await;
        let path = if is_symlink(requested) {
            return Ok(kept(requested, None, Symlink));
        } else if let Some(path) = self
            .managed_worktree_roots()
            .iter()
            .find_map(|root| managed_location(requested, root))
        {
            path
        } else {
            return Ok(kept(requested, None, OutsideManaged));
        };
        let initial = self.owned_worktree(&path)?;
        let checked = self.inspect_worktree(&path, &initial).await?;
        if let Some(reason) = checked.worktree.protection {
            return Ok(kept(&path, Some(&initial), reason));
        }
        let settings = self.settings();
        let before = rule_cause(&initial, &checked, &settings.worktree_cleanup, apply_rules);
        if before.is_none() {
            return Ok(kept(&path, Some(&initial), NoRule));
        }

        let current = self.owned_worktree(&path)?;
        let rechecked = self.inspect_worktree(&path, &current).await?;
        if let Some(reason) = rechecked.worktree.protection {
            return Ok(kept(&path, Some(&current), reason));
        }
        let after = self.settings();
        let cause = rule_cause(&current, &rechecked, &after.worktree_cleanup, apply_rules);
        if cause != before
            || settings.worktree_cleanup != after.worktree_cleanup
            || settings.worktrees_directory != after.worktrees_directory
            || settings.previous_worktrees_directories != after.previous_worktrees_directories
            || checked.worktree.branch != rechecked.worktree.branch
            || checked.worktree.project_id != rechecked.worktree.project_id
            || checked.worktree.threads != rechecked.worktree.threads
        {
            return Ok(kept(&path, Some(&current), ChangedSinceCheck));
        }
        let Some(project) = &current.project else {
            return Ok(kept(&path, None, Orphan));
        };
        let as_str = path.to_string_lossy();
        let mut result = kept(&path, Some(&current), InspectionFailed);
        let mut args = vec![
            "-c",
            "status.showUntrackedFiles=normal",
            "worktree",
            "remove",
        ];
        if after.worktree_cleanup.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
            args.push("--force");
        }
        args.extend(["--", &as_str]);
        let remove = worktree::git(Path::new(&project.workspace_root), &args).await;
        if let Err(error) = remove {
            tracing::warn!(%error, path = %path.display(), "managed worktree removal failed");
            result.outcome = WorktreeRemovalOutcome::Failed;
            return Ok(result);
        }
        let mut aliases = current
            .members
            .iter()
            .filter_map(|thread| thread.worktree_path.clone())
            .collect::<Vec<_>>();
        if let Some(deleted) = current.deleted {
            aliases.push(deleted.path);
        }
        for thread in self.store().worktree_removed(&aliases)? {
            self.hub().publish_env(&EnvEvent::ThreadUpserted {
                thread: Box::new(thread),
            });
        }
        result.outcome = WorktreeRemovalOutcome::Removed;
        result.reason = None;
        result.cause = cause;
        Ok(result)
    }

    pub(crate) async fn run_worktree_cleanup(
        &self,
        trigger: WorktreeCleanupTrigger,
    ) -> Result<WorktreeCleanupReport, RpcError> {
        let mut report = WorktreeCleanupReport {
            trigger,
            at: now_ms(),
            removed: 0,
            kept: 0,
            failed: 0,
            omitted_count: 0,
            entries: Vec::new(),
        };
        for path in self.worktree_candidates().await?.into_keys() {
            let removal = self.try_worktree_removal(&path, true).await?;
            match removal.outcome {
                WorktreeRemovalOutcome::Removed => report.removed += 1,
                WorktreeRemovalOutcome::Kept => report.kept += 1,
                WorktreeRemovalOutcome::Failed => report.failed += 1,
            }
            if report.entries.len() < REPORT_LIMIT {
                report.entries.push(removal);
            } else {
                report.omitted_count += 1;
            }
        }
        self.store().save_worktree_cleanup(&report)?;
        Ok(report)
    }

    pub(crate) fn request_worktree_cleanup(&self) {
        if self.settings().worktree_cleanup.enabled() {
            self.worktree_cleanup_requested.notify_one();
        }
    }

    pub fn start_worktree_cleanup(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let requested = self.worktree_cleanup_requested.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(3600));
            loop {
                tokio::select! {
                    _ = interval.tick() => {}
                    _ = requested.notified() => {}
                }
                let Some(engine) = weak.upgrade() else { break };
                if engine.settings().worktree_cleanup.enabled()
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

fn kept(path: &Path, candidate: Option<&Candidate>, reason: WorktreeProtection) -> WorktreeRemoval {
    WorktreeRemoval {
        path: path.display().to_string(),
        project_name: candidate
            .and_then(|entry| entry.project.as_ref())
            .map(|project| project.name.clone()),
        thread_titles: candidate.map_or_else(Vec::new, |entry| {
            if entry.members.is_empty() {
                entry
                    .deleted
                    .iter()
                    .map(|thread| thread.title.clone())
                    .collect()
            } else {
                entry
                    .members
                    .iter()
                    .map(|thread| thread.title.clone())
                    .collect()
            }
        }),
        outcome: WorktreeRemovalOutcome::Kept,
        reason: Some(reason),
        cause: None,
    }
}

fn rule_cause(
    candidate: &Candidate,
    inspected: &Inspection,
    rules: &WorktreeCleanupRules,
    automatic: bool,
) -> Option<WorktreeCleanupCause> {
    use WorktreeCleanupCause::*;
    if !automatic {
        return Some(Manual);
    }
    let Some(thread) = candidate.members.first() else {
        return (candidate.deleted.is_some() && rules.worktree_on_delete).then_some(ThreadDeleted);
    };
    let now = now_ms();
    let activity = thread
        .updated_at
        .max(thread.organization.last_visited_at.unwrap_or(0));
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
    if rules.worktree_on_merge && !inspected.unchanged && inspected.worktree.unmerged == Some(false)
    {
        return Some(Merged);
    }
    if rules.worktree_unchanged
        && inspected.unchanged
        && (thread.archived || thread.organization.settled())
    {
        return Some(Unchanged);
    }
    None
}
