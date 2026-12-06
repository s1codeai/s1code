use super::*;

fn unchecked_entry(path: &Path, candidate: &Candidate) -> ManagedWorktree {
    ManagedWorktree {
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
        branch_verified: false,
        removal_incomplete: candidate.removal_incomplete,
        cache_protection: None,
        allocated_bytes: None,
        reclaimable_bytes: None,
        provisioned: false,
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
        checked_base_ref: None,
        protection: None,
    }
}

async fn is_unmerged(root: &Path, head: &str, base: &str) -> Option<bool> {
    GitCommand::new(root)
        .args(["merge-base", "--is-ancestor", head, base])
        .allow_non_zero_exit()
        .run()
        .await
        .ok()
        .and_then(|out| match out.code {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        })
}

pub(crate) async fn inspect_repositories(path: &Path) -> Option<WorktreeProtection> {
    use WorktreeProtection::*;
    let path = path.to_owned();
    match tokio::task::spawn_blocking(move || scan_checkout(&path, false)).await {
        Ok(Ok(scan)) => scan.nested.then_some(NestedRepository),
        Ok(Err(reason)) => Some(reason),
        Err(_) => Some(InspectionFailed),
    }
}

pub(super) async fn inspect_files(
    path: &Path,
    rules: &WorktreeCleanupRules,
) -> Option<WorktreeProtection> {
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
            ignored |= !(name == b"node_modules/" || name.ends_with(b"/node_modules/"));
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
    fn thread_protection(
        &self,
        candidate: &Candidate,
    ) -> Result<Option<WorktreeProtection>, RpcError> {
        use WorktreeProtection::*;
        if candidate.members.len() > 1 && lineage_owner(&candidate.members).is_none() {
            return Ok(Some(Shared));
        }
        for thread in &candidate.members {
            if thread.worktree_setup.is_some()
                || thread.status.is_busy()
                || self.store().queue_len(&thread.thread_id)? > 0
            {
                return Ok(Some(Running));
            }
        }
        let open = candidate
            .members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(candidate.deleted.iter().map(|thread| &thread.thread_id))
            .any(|id| {
                self.terminals()
                    .list(id)
                    .iter()
                    .any(|terminal| terminal.exited.is_none())
            });
        Ok(open.then_some(TerminalOpen))
    }

    pub(super) async fn inspect_worktree(
        &self,
        path: &Path,
        candidate: &Candidate,
        intent: RemovalIntent<'_>,
    ) -> Result<Inspection, RpcError> {
        let mut inspection = Inspection {
            worktree: unchecked_entry(path, candidate),
            same_head: false,
            identity: None,
        };
        match self
            .inspect_checkout(path, candidate, intent, &mut inspection)
            .await
        {
            Ok(identity) => inspection.identity = Some(identity),
            Err(Halt::Stop(reason)) => inspection.worktree.protection = Some(reason),
            Err(Halt::Failed(error)) => return Err(error),
        }
        Ok(inspection)
    }

    async fn inspect_checkout(
        &self,
        path: &Path,
        candidate: &Candidate,
        intent: RemovalIntent<'_>,
        inspection: &mut Inspection,
    ) -> Result<CheckoutIdentity, Halt<WorktreeProtection>> {
        let sweep = matches!(intent, RemovalIntent::Sweep);
        let rules = self.settings().worktree_cleanup;
        if sweep && !inspection.worktree.orphan {
            self.sweep_eligibility(candidate, &rules)?;
        }
        let project = self.location_check(path, candidate)?;
        let root = Path::new(&project.workspace_root);
        let Ok(common) = worktree::common_dir(root).await else {
            return stop(WorktreeProtection::NotLinked);
        };
        let Some(admin) = worktree::admin_directory(path, &common) else {
            return stop(WorktreeProtection::NotLinked);
        };
        self.read_checkout_status(path, &mut inspection.worktree)
            .await?;
        if candidate.members.is_empty() && candidate.deleted.is_none() {
            return stop(WorktreeProtection::Orphan);
        }
        let registration = self.owned_registration(path, &common, &admin)?;
        inspection.worktree.provisioned = true;
        self.activity_check(path, candidate, intent, &admin)?;
        let (head, base) = self
            .compare_with_base(path, root, &mut inspection.worktree)
            .await?;
        inspection.same_head = head == base;
        inspection.worktree.unmerged = is_unmerged(root, &head, &base).await;
        self.content_check(path, candidate, intent, rules, inspection)
            .await?;
        Ok(CheckoutIdentity {
            common,
            registration,
            head,
            base,
        })
    }

    fn sweep_eligibility(
        &self,
        candidate: &Candidate,
        rules: &WorktreeCleanupRules,
    ) -> Result<(), Halt<WorktreeProtection>> {
        if candidate.members.is_empty() && !rules.worktree_on_delete {
            return stop(WorktreeProtection::NoRule);
        }
        if let Some(reason) = self.thread_protection(candidate)? {
            return stop(reason);
        }
        let git_rule = lineage_owner(&candidate.members).is_some_and(|thread| {
            rules.worktree_on_merge
                || rules.worktree_unchanged && (thread.archived || thread.organization.settled())
        });
        if !git_rule && retention_cause(candidate, rules).is_none() {
            return stop(WorktreeProtection::NoRule);
        }
        Ok(())
    }

    fn location_check<'a>(
        &self,
        path: &Path,
        candidate: &'a Candidate,
    ) -> Result<&'a ProjectSummary, Halt<WorktreeProtection>> {
        use WorktreeProtection::*;
        if is_symlink(path) {
            return stop(Symlink);
        }
        if !is_managed(&self.managed_worktree_roots(), path) {
            return stop(OutsideManaged);
        }
        if candidate.interrupted_branch.is_some() {
            return stop(CreationInterrupted);
        }
        if candidate.removal_incomplete && !exists_or_inaccessible(path) {
            return stop(RemovalIncomplete);
        }
        match &candidate.project {
            Some(project) => Ok(project),
            None => stop(Orphan),
        }
    }

    async fn read_checkout_status(
        &self,
        path: &Path,
        entry: &mut ManagedWorktree,
    ) -> Result<(), Halt<WorktreeProtection>> {
        let Ok(Some(status)) = self.git_at(path).live_status().await else {
            return stop(WorktreeProtection::InspectionFailed);
        };
        entry.branch = status.branch;
        entry.branch_verified = true;
        entry.dirty_files = Some(status.dirty_files);
        entry.ahead = Some(status.ahead);
        entry.behind = Some(status.behind);
        Ok(())
    }

    fn owned_registration(
        &self,
        path: &Path,
        common: &Path,
        admin: &Path,
    ) -> Result<Registration, Halt<WorktreeProtection>> {
        let Some(owner) = self.store().worktree_provision(path)? else {
            return stop(WorktreeProtection::External);
        };
        let Some(registration) = registration(path, common, &owner.identity) else {
            return stop(WorktreeProtection::External);
        };
        if registration.admin != admin {
            return stop(WorktreeProtection::ChangedSinceCheck);
        }
        Ok(registration)
    }

    fn activity_check(
        &self,
        path: &Path,
        candidate: &Candidate,
        intent: RemovalIntent<'_>,
        admin: &Path,
    ) -> Result<(), Halt<WorktreeProtection>> {
        use WorktreeProtection::*;
        if !matches!(intent, RemovalIntent::Sweep)
            && let Some(reason) = self.thread_protection(candidate)?
        {
            return stop(reason);
        }
        if self
            .store()
            .projects()?
            .iter()
            .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path))
        {
            return stop(ContainsProject);
        }
        if exists_or_inaccessible(&admin.join("locked")) {
            return stop(Locked);
        }
        if operation_in_progress(admin) {
            return stop(OperationInProgress);
        }
        Ok(())
    }

    async fn compare_with_base(
        &self,
        path: &Path,
        root: &Path,
        entry: &mut ManagedWorktree,
    ) -> Result<(String, String), Halt<WorktreeProtection>> {
        let Ok(head) = worktree::head(path).await else {
            return stop(WorktreeProtection::InspectionFailed);
        };
        let Ok(default) = self.git_at(root).default_branch(true).await else {
            return stop(WorktreeProtection::DefaultBranchUnknown);
        };
        let reference = default.reference();
        entry.checked_base_ref = Some(reference.clone());
        let base = if let Some(remote) = &default.remote {
            worktree::fetch_remote_base(root, remote, &default.name)
                .await
                .map(|(oid, _)| oid)
        } else {
            worktree::resolve_commit(root, &reference).await
        };
        let Ok(base) = base else {
            return stop(WorktreeProtection::DefaultBranchUnknown);
        };
        Ok((head, base))
    }

    async fn content_check(
        &self,
        path: &Path,
        candidate: &Candidate,
        intent: RemovalIntent<'_>,
        mut rules: WorktreeCleanupRules,
        inspection: &Inspection,
    ) -> Result<(), Halt<WorktreeProtection>> {
        use WorktreeProtection::*;
        let unmerged = inspection.worktree.unmerged;
        if matches!(intent, RemovalIntent::Sweep)
            && rule_cause(candidate, inspection.same_head, unmerged, &rules).is_none()
        {
            return stop(NoRule);
        }
        if intent.non_force() && rules.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
            rules.worktree_keep_when = WorktreeKeepWhen::UncommittedChanges;
        }
        if let Some(reason) = inspect_files(path, &rules).await {
            return stop(reason);
        }
        if candidate
            .members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(candidate.deleted.iter().map(|thread| &thread.thread_id))
            .any(|id| self.mcp().rosters.get(id).is_some())
        {
            return stop(SessionOpen);
        }
        if let Some(reason) = inspect_repositories(path).await {
            return stop(reason);
        }
        match unmerged {
            Some(false) => Ok(()),
            Some(true) => stop(Unmerged),
            None => stop(InspectionFailed),
        }
    }

    pub(crate) async fn managed_worktrees(&self) -> Result<WorktreeList, RpcError> {
        let mut worktrees = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            let mut entry = self
                .inspect_worktree(&path, &candidate, RemovalIntent::Manual)
                .await?
                .worktree;
            if entry.removal_incomplete && entry.protection.is_none() {
                entry.protection = Some(WorktreeProtection::RemovalIncomplete);
            }
            if let Some(usage) = self.worktree_sizes.get(&path, entry.provisioned).await {
                entry.allocated_bytes = Some(usage.allocated);
                entry.reclaimable_bytes = usage.reclaimable;
            }
            if entry.reclaimable_bytes.is_some_and(|bytes| bytes > 0) {
                entry.cache_protection = if candidate.removal_incomplete {
                    Some(WorktreeProtection::RemovalIncomplete)
                } else {
                    self.cache_checkout_protection(&path, &candidate).await?
                };
            }
            worktrees.push(entry);
        }
        Ok(WorktreeList {
            worktrees,
            last_run: self.store().last_worktree_cleanup()?,
            last_automatic_run: self.store().last_automatic_worktree_cleanup()?,
        })
    }
}
