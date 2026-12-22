use super::*;

pub(super) type Kept = Box<WorktreeRemoval>;

fn refuse<T>(removal: WorktreeRemoval) -> Result<T, Halt<Kept>> {
    Err(Halt::Stop(Box::new(removal)))
}

struct RemovalCheck {
    candidate: Candidate,
    inspection: Inspection,
    pub(super) settings: Settings,
    cause: Option<WorktreeCleanupCause>,
}

impl RemovalCheck {
    pub(super) fn removal(&self, path: &Path, reason: WorktreeProtection) -> WorktreeRemoval {
        inspected_removal(path, &self.candidate, &self.inspection, reason)
    }

    fn changed_before(&self, later: &RemovalCheck) -> bool {
        let (before, after) = (&self.inspection, &later.inspection);
        later.cause != self.cause
            || self.settings.worktree_cleanup != later.settings.worktree_cleanup
            || self.settings.worktrees_directory != later.settings.worktrees_directory
            || self.settings.previous_worktrees_directories
                != later.settings.previous_worktrees_directories
            || before.identity != after.identity
            || before.worktree.checked_base_ref != after.worktree.checked_base_ref
            || before.worktree.branch != after.worktree.branch
            || before.worktree.project_id != after.worktree.project_id
            || before.worktree.threads != after.worktree.threads
    }
}

async fn erase_checkout(
    path: &Path,
    project: &ProjectSummary,
    identity: &CheckoutIdentity,
) -> Result<(), String> {
    let directory = path.to_owned();
    let expected = identity.registration.checkout_id;
    tokio::task::spawn_blocking(move || erase_worktree(&directory, expected))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    registration::remove_registration(Path::new(&project.workspace_root), &path.to_string_lossy())
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn inspected_removal(
    path: &Path,
    candidate: &Candidate,
    inspection: &Inspection,
    reason: WorktreeProtection,
) -> WorktreeRemoval {
    let mut result = kept(path, Some(candidate), reason);
    result.checked_base_ref = inspection.worktree.checked_base_ref.clone();
    result
}

pub(super) fn kept(
    path: &Path,
    candidate: Option<&Candidate>,
    reason: WorktreeProtection,
) -> WorktreeRemoval {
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
        recovered_bytes: 0,
        detail: None,
        checked_base_ref: None,
        reason: Some(reason),
        cause: None,
    }
}

async fn repair_deleted_files(path: &Path) {
    let _ = GitCommand::new(path)
        .args(["checkout-index", "--all", "--quiet"])
        .allow_non_zero_exit()
        .run()
        .await;
}

impl Engine {
    pub(crate) async fn offer_worktree_after_delete(&self, path: &Path) -> Result<bool, RpcError> {
        if self.settings().worktree_cleanup.deletes_with_thread()
            || is_symlink(path)
            || !self.is_managed_checkout(path)
        {
            return Ok(false);
        }
        let candidate = self.owned_worktree(path)?;
        if !candidate.members.is_empty() || candidate.deleted.is_none() {
            return Ok(false);
        }
        let Some(project) = candidate.project else {
            return Ok(false);
        };
        let Some(owner) = self.store().worktree_provision(path)? else {
            return Ok(false);
        };
        let Ok(common) = repo::common_dir(Path::new(&project.workspace_root)).await else {
            return Ok(false);
        };
        Ok(registration(path, &common, &owner.identity).is_some())
    }

    pub(crate) async fn remove_managed_worktree(
        &self,
        path: &Path,
        close_sessions: bool,
    ) -> Result<WorktreeRemoval, RpcError> {
        let path = path_key(path);
        let owner = self.store().worktree_provision(&path)?;
        if owner.as_ref().is_some_and(|owner| owner.removal_incomplete) {
            if !path.join(".git").is_file() {
                return self.finish_missing_removal(&path).await;
            }
            if let Some(reason) = inspect_repositories(&path).await {
                return Ok(kept(&path, None, reason));
            }
            {
                let _checkout = self.checkout_lock(&path).lock_owned().await;
                let candidate = self.owned_worktree(&path)?;
                if !candidate.removal_incomplete {
                    return Ok(kept(
                        &path,
                        Some(&candidate),
                        WorktreeProtection::ChangedSinceCheck,
                    ));
                }
                if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
                    return Ok(kept(&path, Some(&candidate), reason));
                }
                repair_deleted_files(&path).await;
            }
        }
        let removal = self
            .try_worktree_removal(&path, RemovalIntent::Manual)
            .await?;
        if !close_sessions || removal.reason != Some(WorktreeProtection::SessionOpen) {
            return Ok(removal);
        }
        self.close_idle_sessions(&path).await?;
        self.try_worktree_removal(&path, RemovalIntent::Manual)
            .await
    }

    async fn close_idle_sessions(&self, path: &Path) -> Result<(), RpcError> {
        for member in self.owned_worktree(path)?.members {
            let (_, _reservation) = self.reserve_thread(&member.thread_id).await?;
            if !self.store().thread(&member.thread_id)?.status.is_busy() {
                self.stop_runtime(&member.thread_id).await;
            }
        }
        Ok(())
    }

    async fn finish_missing_removal(&self, path: &Path) -> Result<WorktreeRemoval, RpcError> {
        use WorktreeProtection::*;
        let _checkout = self.checkout_lock(path).lock_owned().await;
        let candidate = self.owned_worktree(path)?;
        let mut result = kept(path, Some(&candidate), RemovalIncomplete);
        let still_exists = exists_or_inaccessible(path);
        if !available_target(path)
            || !candidate.removal_incomplete
            || !self.is_managed_checkout(path)
        {
            return Ok(kept(path, Some(&candidate), ChangedSinceCheck));
        }
        let Some(project) = &candidate.project else {
            return Ok(result);
        };
        let root = Path::new(&project.workspace_root);
        let Ok(common) = repo::common_dir(root).await else {
            return Ok(result);
        };
        let _repo = self.checkout_lock(&common).lock_owned().await;
        let Ok(entries) = registration::registered(root).await else {
            return Ok(result);
        };
        let registered = entries
            .iter()
            .any(|entry| real_location(&entry.path).as_deref() == Some(path));
        if registered {
            let Some(admin) = registration::stale_admin_directory(path, &common) else {
                return Ok(result);
            };
            if registration::has_submodule_metadata(&admin) {
                return Ok(kept(path, Some(&candidate), Submodules));
            }
            if self
                .store()
                .worktree_provision(path)?
                .is_none_or(|owner| !registration::has_provision(&admin, &owner.identity))
            {
                return Ok(result);
            }
        }
        if still_exists && std::fs::remove_dir(path).is_err() {
            return Ok(result);
        }
        if registered
            && let Err(error) =
                registration::remove_registration(root, &path.to_string_lossy()).await
        {
            result.outcome = WorktreeRemovalOutcome::Failed;
            result.detail = Some(error.to_string());
            return Ok(result);
        }
        self.complete_worktree_removal(path, candidate)?;
        result.reason = None;
        result.outcome = WorktreeRemovalOutcome::Removed;
        result.cause = Some(WorktreeCleanupCause::Manual);
        Ok(result)
    }

    fn complete_worktree_removal(&self, path: &Path, candidate: Candidate) -> Result<(), RpcError> {
        let mut aliases = candidate
            .members
            .iter()
            .filter_map(|thread| thread.worktree_path.clone())
            .collect::<Vec<_>>();
        if let Some(deleted) = candidate.deleted {
            aliases.push(deleted.path);
        }
        aliases.push(path.to_string_lossy().into_owned());
        for thread in self.store().worktree_removed(&aliases)? {
            self.hub().thread_upserted(&thread);
        }
        self.worktree_sizes.invalidate(path);
        Ok(())
    }

    pub(super) async fn try_worktree_removal(
        &self,
        requested: &Path,
        intent: RemovalIntent<'_>,
    ) -> Result<WorktreeRemoval, RpcError> {
        match self.remove_checked_worktree(requested, intent).await {
            Ok(removal) => Ok(removal),
            Err(Halt::Stop(removal)) => Ok(*removal),
            Err(Halt::Failed(error)) => Err(error),
        }
    }

    async fn remove_checked_worktree(
        &self,
        requested: &Path,
        intent: RemovalIntent<'_>,
    ) -> Result<WorktreeRemoval, Halt<Kept>> {
        let path = self.removal_target(requested, intent)?;
        let first = self.first_removal_check(&path, intent).await?;
        self.worktree_sizes.invalidate(&path);
        let bytes = self
            .worktree_sizes
            .get(&path, false)
            .await
            .map_or(0, |usage| usage.allocated);
        let second = self.second_removal_check(&path, intent, &first).await?;
        let Some(project) = &second.candidate.project else {
            return refuse(kept(&path, None, WorktreeProtection::Orphan));
        };
        let Some(identity) = &second.inspection.identity else {
            return refuse(kept(
                &path,
                Some(&second.candidate),
                WorktreeProtection::InspectionFailed,
            ));
        };
        let _checkout = self.checkout_lock(&path).lock_owned().await;
        let _repo = self.checkout_lock(&identity.common).lock_owned().await;
        self.final_removal_check(&path, intent, &second, identity)
            .await?;
        let mut result = second.removal(&path, WorktreeProtection::RemovalIncomplete);
        self.store().begin_worktree_removal(&path)?;
        if let Err(error) = erase_checkout(&path, project, identity).await {
            self.worktree_sizes.invalidate(&path);
            tracing::warn!(%error, path = %path.display(), "managed worktree removal incomplete");
            if path.join(".git").is_file() {
                repair_deleted_files(&path).await;
            }
            for member in &second.candidate.members {
                if let Some(alias) = &member.worktree_path {
                    self.publish_worktree_recovery(
                        alias,
                        Some(s1_protocol::worktree::WorktreeRecovery::Failed),
                    )?;
                }
            }
            result.outcome = WorktreeRemovalOutcome::Failed;
            result.detail = Some(error);
            return Ok(result);
        }
        self.complete_worktree_removal(&path, second.candidate)?;
        result.outcome = WorktreeRemovalOutcome::Removed;
        result.recovered_bytes = bytes;
        result.reason = None;
        result.cause = second.cause;
        Ok(result)
    }

    fn removal_target(
        &self,
        requested: &Path,
        intent: RemovalIntent<'_>,
    ) -> Result<PathBuf, Halt<Kept>> {
        if matches!(intent, RemovalIntent::Sweep) {
            return Ok(path_key(requested));
        }
        if is_symlink(requested) {
            return refuse(kept(requested, None, WorktreeProtection::Symlink));
        }
        match self.managed_checkout(requested) {
            Some(path) => Ok(path),
            None => refuse(kept(requested, None, WorktreeProtection::OutsideManaged)),
        }
    }

    async fn first_removal_check(
        &self,
        path: &Path,
        intent: RemovalIntent<'_>,
    ) -> Result<RemovalCheck, Halt<Kept>> {
        use WorktreeProtection::*;
        let candidate = self.owned_worktree(path)?;
        if let RemovalIntent::Bulk(bulk) = intent
            && candidate
                .project
                .as_ref()
                .is_none_or(|project| &project.project_id != bulk.project)
        {
            return refuse(kept(path, Some(&candidate), ChangedSinceCheck));
        }
        let inspection = self.inspect_worktree(path, &candidate, intent).await?;
        let settings = self.settings();
        let cause = intent.cause(&candidate, &inspection, &settings.worktree_cleanup);
        let check = RemovalCheck {
            candidate,
            inspection,
            settings,
            cause,
        };
        if let Some(reason) = check.inspection.worktree.protection {
            return refuse(check.removal(path, reason));
        }
        if let RemovalIntent::Bulk(bulk) = intent
            && (bulk.ticket.is_none() || check.inspection.ticket().as_deref() != bulk.ticket)
        {
            return refuse(check.removal(path, ChangedSinceCheck));
        }
        if check.cause.is_none() {
            return refuse(check.removal(path, NoRule));
        }
        Ok(check)
    }

    async fn second_removal_check(
        &self,
        path: &Path,
        intent: RemovalIntent<'_>,
        first: &RemovalCheck,
    ) -> Result<RemovalCheck, Halt<Kept>> {
        use WorktreeProtection::*;
        let candidate = self.owned_worktree(path)?;
        let inspection = self.inspect_worktree(path, &candidate, intent).await?;
        let settings = self.settings();
        let cause = intent.cause(&candidate, &inspection, &settings.worktree_cleanup);
        let check = RemovalCheck {
            candidate,
            inspection,
            settings,
            cause,
        };
        if let Some(reason) = check.inspection.worktree.protection {
            let reason = if reason == Dirty {
                ChangedSinceCheck
            } else {
                reason
            };
            return refuse(check.removal(path, reason));
        }
        if first.changed_before(&check) {
            return refuse(check.removal(path, ChangedSinceCheck));
        }
        Ok(check)
    }

    async fn final_removal_check(
        &self,
        path: &Path,
        intent: RemovalIntent<'_>,
        second: &RemovalCheck,
        identity: &CheckoutIdentity,
    ) -> Result<(), Halt<Kept>> {
        use WorktreeProtection::*;
        let current = &second.candidate;
        let latest = self.owned_worktree(path)?;
        if latest.members != current.members
            || latest.project != current.project
            || latest.members.iter().any(|thread| thread.status.is_busy())
            || second.settings.worktree_cleanup != self.settings().worktree_cleanup
        {
            return refuse(inspected_removal(
                path,
                &latest,
                &second.inspection,
                ChangedSinceCheck,
            ));
        }
        if let Some(reason) = self.cache_checkout_protection(path, &latest).await? {
            return refuse(inspected_removal(path, &latest, &second.inspection, reason));
        }
        let branch = repo::current_branch(path).await;
        let head = repo::head(path).await.ok();
        let registration = self
            .store()
            .worktree_provision(path)?
            .and_then(|owner| registration(path, &identity.common, &owner.identity));
        if is_symlink(path)
            || branch != second.inspection.worktree.branch
            || head.as_ref() != Some(&identity.head)
            || registration.as_ref() != Some(&identity.registration)
            || registration::is_locked(&identity.registration.admin)
        {
            return refuse(second.removal(path, ChangedSinceCheck));
        }
        let keep = intent.keep_rules(&second.settings.worktree_cleanup);
        if inspect_files(path, &identity.registration.admin, &keep)
            .await
            .is_some()
            || inspect_repositories(path).await.is_some()
            || operation_in_progress(&identity.registration.admin)
        {
            return refuse(second.removal(path, ChangedSinceCheck));
        }
        Ok(())
    }

    pub(crate) async fn preview_bulk_worktree_removal(
        &self,
        project: &ProjectId,
    ) -> Result<Vec<WorktreeBulkEntry>, RpcError> {
        let mut preview = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            if candidate
                .project
                .as_ref()
                .is_some_and(|candidate| &candidate.project_id == project)
            {
                let checked = self
                    .inspect_worktree(&path, &candidate, RemovalIntent::Manual)
                    .await?;
                let ticket = checked.ticket();
                preview.push(WorktreeBulkEntry {
                    path: checked.worktree.path,
                    branch: checked.worktree.branch,
                    reason: checked.worktree.protection,
                    ticket,
                });
            }
        }
        Ok(preview)
    }

    pub(crate) async fn remove_previewed_worktrees(
        &self,
        params: WorktreeBulkParams,
    ) -> Result<Vec<WorktreeRemoval>, RpcError> {
        let mut report = Vec::new();
        let mut paths_seen = BTreeSet::new();
        for entry in &params.entries {
            if !paths_seen.insert(&entry.path) {
                continue;
            }
            let selection = BulkSelection {
                project: &params.project_id,
                ticket: entry.ticket.as_deref(),
            };
            let removal = self
                .try_worktree_removal(Path::new(&entry.path), RemovalIntent::Bulk(selection))
                .await?;
            report.push(removal);
        }
        Ok(report)
    }
}
