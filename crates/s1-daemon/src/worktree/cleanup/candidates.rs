use super::*;

pub(super) fn is_managed(roots: &BTreeSet<PathBuf>, path: &Path) -> bool {
    roots
        .iter()
        .any(|root| managed_location(path, root).is_some())
}

pub(crate) fn is_managed_checkout_in(roots: &BTreeSet<PathBuf>, path: &Path) -> bool {
    roots
        .iter()
        .any(|root| managed_location(path, root).as_deref() == Some(path))
}

async fn add_registered_checkouts(
    roots: &BTreeSet<PathBuf>,
    projects: &[ProjectSummary],
    candidates: &mut BTreeMap<PathBuf, Candidate>,
) {
    for project in projects.iter().filter(|project| !project.is_scratch()) {
        let root = Path::new(&project.workspace_root);
        for path in registration::worktree_paths(root).await {
            if is_managed(roots, &path) {
                candidates.entry(path_key(&path)).or_default().project = Some(project.clone());
            }
        }
    }
}

fn add_directory_checkouts(
    roots: &BTreeSet<PathBuf>,
    candidates: &mut BTreeMap<PathBuf, Candidate>,
) {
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

    pub(crate) fn is_managed_checkout(&self, path: &Path) -> bool {
        is_managed_checkout_in(&self.managed_worktree_roots(), path)
    }

    pub(super) fn managed_checkout(&self, path: &Path) -> Option<PathBuf> {
        self.managed_worktree_roots()
            .iter()
            .find_map(|root| managed_location(path, root))
    }

    pub(super) async fn worktree_candidates(
        &self,
    ) -> Result<BTreeMap<PathBuf, Candidate>, RpcError> {
        let roots = self.managed_worktree_roots();
        let projects = self.store().projects()?;
        let mut candidates = BTreeMap::<PathBuf, Candidate>::new();
        add_registered_checkouts(&roots, &projects, &mut candidates).await;
        self.add_thread_checkouts(&roots, &projects, &mut candidates)?;
        self.add_deleted_checkouts(&roots, &projects, &mut candidates)?;
        let pending = self.add_interrupted_claims(&roots, &projects, &mut candidates)?;
        add_directory_checkouts(&roots, &mut candidates);
        candidates.retain(|path, entry| {
            (entry.removal_incomplete
                || entry.interrupted_branch.is_some()
                || exists_or_inaccessible(path))
                && (!pending.contains(path) || !entry.members.is_empty())
                && path.to_str().is_some()
        });
        Ok(candidates)
    }

    pub(super) fn removal_incomplete(&self, path: &Path) -> Result<bool, RpcError> {
        Ok(self
            .store()
            .worktree_provision(path)?
            .is_some_and(|owner| owner.removal_incomplete))
    }

    fn add_thread_checkouts(
        &self,
        roots: &BTreeSet<PathBuf>,
        projects: &[ProjectSummary],
        candidates: &mut BTreeMap<PathBuf, Candidate>,
    ) -> Result<(), RpcError> {
        for thread in self.store().threads()? {
            let Some(path) = thread.worktree_path.as_deref().map(Path::new) else {
                continue;
            };
            let key = path_key(path);
            let incomplete = self.removal_incomplete(&key)?;
            if (thread.worktree_removed && !incomplete) || !is_managed(roots, &key) {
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
            let candidate = candidates.entry(key).or_default();
            candidate.removal_incomplete = incomplete;
            if candidate.members.is_empty() {
                candidate.project = Some(project.clone());
            }
            candidate.members.push(thread);
        }
        Ok(())
    }

    fn add_deleted_checkouts(
        &self,
        roots: &BTreeSet<PathBuf>,
        projects: &[ProjectSummary],
        candidates: &mut BTreeMap<PathBuf, Candidate>,
    ) -> Result<(), RpcError> {
        for deleted in self.store().deleted_worktrees()? {
            let key = path_key(Path::new(&deleted.path));
            if !is_managed(roots, &key) {
                continue;
            }
            let incomplete = self.removal_incomplete(&key)?;
            let candidate = candidates.entry(key).or_default();
            candidate.removal_incomplete = incomplete;
            if candidate.members.is_empty()
                && let Some(project) = projects.iter().find(|project| {
                    project.project_id == deleted.project_id && !project.is_scratch()
                })
            {
                candidate.project = Some(project.clone());
            }
            candidate.deleted = Some(deleted);
        }
        Ok(())
    }

    fn add_interrupted_claims(
        &self,
        roots: &BTreeSet<PathBuf>,
        projects: &[ProjectSummary],
        candidates: &mut BTreeMap<PathBuf, Candidate>,
    ) -> Result<BTreeSet<PathBuf>, RpcError> {
        let claims = self.store().worktree_claims()?;
        let pending: BTreeSet<_> = claims
            .iter()
            .filter(|claim| !claim.interrupted)
            .map(|claim| claim.tree.path.clone())
            .collect();
        for claim in claims.into_iter().filter(|claim| claim.interrupted) {
            if !is_managed(roots, &claim.tree.path) {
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
        Ok(pending)
    }

    pub(super) fn owned_worktree(&self, path: &Path) -> Result<Candidate, RpcError> {
        let removal_incomplete = self.removal_incomplete(path)?;
        let members: Vec<_> = self
            .store()
            .threads()?
            .into_iter()
            .filter(|thread| {
                (!thread.worktree_removed || removal_incomplete)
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
            removal_incomplete,
        })
    }
}
