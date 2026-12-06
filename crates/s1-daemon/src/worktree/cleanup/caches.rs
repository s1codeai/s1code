use super::*;

pub(super) fn push_cache_entry(report: &mut WorktreeCacheReport, entry: WorktreeCacheEntry) {
    report.recovered_bytes = report.recovered_bytes.saturating_add(entry.recovered_bytes);
    if report.entries.len() < REPORT_LIMIT {
        report.entries.push(entry);
    }
}

impl Engine {
    pub(super) async fn cache_checkout_protection(
        &self,
        path: &Path,
        candidate: &Candidate,
    ) -> Result<Option<WorktreeProtection>, RpcError> {
        use WorktreeProtection::*;
        if is_symlink(path) {
            return Ok(Some(Symlink));
        }
        if !self.is_managed_checkout(path) {
            return Ok(Some(OutsideManaged));
        }
        if candidate.interrupted_branch.is_some() {
            return Ok(Some(CreationInterrupted));
        }
        let Some(project) = &candidate.project else {
            return Ok(Some(Orphan));
        };
        let Some(owner) = self.store().worktree_provision(path)? else {
            return Ok(Some(External));
        };
        let common = worktree::common_dir(Path::new(&project.workspace_root))
            .await
            .ok();
        let Some(registration) = common
            .as_deref()
            .and_then(|common| registration(path, common, &owner.identity))
        else {
            return Ok(Some(NotLinked));
        };
        if exists_or_inaccessible(&registration.admin.join("locked")) {
            return Ok(Some(Locked));
        }
        if self
            .store()
            .projects()?
            .iter()
            .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path))
        {
            return Ok(Some(ContainsProject));
        }
        for member in &candidate.members {
            if member.worktree_setup.is_some()
                || member.status.is_busy()
                || self.store().queue_len(&member.thread_id)? != 0
            {
                return Ok(Some(Running));
            }
        }
        let members = candidate
            .members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(candidate.deleted.iter().map(|thread| &thread.thread_id));
        for id in members {
            if self.mcp().rosters.get(id).is_some() {
                return Ok(Some(SessionOpen));
            }
            if self
                .terminals()
                .list(id)
                .iter()
                .any(|terminal| terminal.exited.is_none())
            {
                return Ok(Some(TerminalOpen));
            }
        }
        Ok(None)
    }

    pub(super) async fn clear_cache_path(
        &self,
        requested: &Path,
        authorization: CacheAuthorization<'_>,
    ) -> Result<WorktreeCacheEntry, RpcError> {
        use WorktreeProtection::*;
        let path = path_key(requested);
        let candidate = self.owned_worktree(&path)?;
        let mut entry = WorktreeCacheEntry {
            path: path.display().to_string(),
            recovered_bytes: 0,
            reason: None,
            detail: None,
        };
        if candidate.removal_incomplete {
            entry.reason = Some(RemovalIncomplete);
            return Ok(entry);
        }
        if !authorization.matches(&candidate, &self.settings().worktree_cleanup) {
            entry.reason = Some(ChangedSinceCheck);
            return Ok(entry);
        }
        if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
            entry.reason = Some(reason);
            return Ok(entry);
        }
        let root = path.clone();
        let scan = tokio::task::spawn_blocking(move || scan_checkout(&root, true))
            .await
            .ok()
            .and_then(Result::ok);
        let folders = if let Some(scan) = scan {
            ignored_caches(&path, scan.caches).await
        } else {
            None
        };
        let Some(folders) = folders else {
            entry.reason = Some(InspectionFailed);
            return Ok(entry);
        };
        let _checkout = self.checkout_lock(&path).lock_owned().await;
        let candidate = self.owned_worktree(&path)?;
        if candidate.removal_incomplete {
            entry.reason = Some(RemovalIncomplete);
            return Ok(entry);
        }
        if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
            entry.reason = Some(reason);
            return Ok(entry);
        }
        if !authorization.matches(&candidate, &self.settings().worktree_cleanup) {
            entry.reason = Some(ChangedSinceCheck);
            return Ok(entry);
        }
        let Some(folders) = ignored_caches(&path, folders).await else {
            entry.reason = Some(InspectionFailed);
            return Ok(entry);
        };
        let root = path.clone();
        let removed = tokio::task::spawn_blocking(
            move || -> Result<(u64, Option<WorktreeProtection>), WorktreeProtection> {
                let fd = nix::fcntl::open(root.as_path(), DIRECTORY_FLAGS, Mode::empty())
                    .map_err(|_| InspectionFailed)?;
                let mut contents = 0u64;
                let mut failure = None;
                for folder in folders {
                    if let Err(reason) = remove_cache_directory(&fd, &folder, &mut contents) {
                        failure = Some(reason);
                    }
                }
                Ok((contents, failure))
            },
        )
        .await
        .ok()
        .and_then(Result::ok);
        if let Some((bytes, failure)) = removed {
            entry.recovered_bytes = bytes;
            entry.reason = failure;
        } else {
            entry.reason = Some(InspectionFailed);
        }
        self.worktree_sizes.invalidate(&path);
        Ok(entry)
    }

    pub(crate) async fn clear_worktree_caches(
        &self,
        target: WorktreeCacheTarget,
    ) -> Result<WorktreeCacheReport, RpcError> {
        let mut result = WorktreeCacheReport::default();
        match target {
            WorktreeCacheTarget::Path { path } => {
                push_cache_entry(
                    &mut result,
                    self.clear_cache_path(Path::new(&path), CacheAuthorization::Manual(None))
                        .await?,
                );
            }
            WorktreeCacheTarget::Project { project_id } => {
                for (path, candidate) in self.worktree_candidates().await? {
                    if candidate
                        .project
                        .as_ref()
                        .is_some_and(|project| project.project_id == project_id)
                    {
                        push_cache_entry(
                            &mut result,
                            self.clear_cache_path(
                                &path,
                                CacheAuthorization::Manual(Some(&project_id)),
                            )
                            .await?,
                        );
                    }
                }
            }
        }
        Ok(result)
    }
}
