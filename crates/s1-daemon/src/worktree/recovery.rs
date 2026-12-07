use crate::worktree::directory::available_target;
use std::path::{Path, PathBuf};

use s1_protocol::ids::ThreadId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::worktree::WorktreeRecovery;
use s1_protocol::{ErrorCode, RpcError};

use crate::engine::Engine;
use crate::git::repo;
use crate::store::worktree::WorktreeProvision;
use crate::worktree::registration::{self, Worktree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestoreRequest {
    Automatic,
    Explicit,
}

struct RestorePlan {
    branch: String,
    oid: String,
    create_branch: bool,
    stale_registration: bool,
}

pub(crate) fn unavailable(path: &str, status: WorktreeRecovery) -> RpcError {
    RpcError::new(ErrorCode::WorktreeUnavailable)
        .with("path", path.to_owned())
        .with("status", serde_json::to_value(status).unwrap_or_default())
}

async fn plan(
    repository: &Path,
    path: &Path,
    branch: Option<&str>,
    provision: WorktreeProvision,
) -> Result<RestorePlan, WorktreeRecovery> {
    use WorktreeRecovery::*;
    let branch = branch.ok_or(Failed)?;
    let base = provision.base_oid.ok_or(Missing)?;
    if !available_target(path) {
        return Err(Failed);
    }
    let reference = format!("refs/heads/{branch}");
    let entries = registration::registered(repository)
        .await
        .map_err(|_| Failed)?;
    let mut stale_registration = false;
    for entry in entries {
        if crate::worktree::directory::real_location(&entry.path).as_deref() == Some(path) {
            if !entry.prunable {
                return Err(Failed);
            }
            stale_registration = true;
        } else if entry.branch.as_deref() == Some(reference.as_str()) {
            return Err(BranchInUse);
        }
    }
    if let Ok(oid) = repo::resolve_commit(repository, &reference).await {
        return Ok(RestorePlan {
            branch: branch.to_owned(),
            oid,
            create_branch: false,
            stale_registration,
        });
    }
    let oid = if let Some(published) = provision.published_ref
        && let Ok(oid) = repo::resolve_commit(repository, &published).await
    {
        oid
    } else {
        let remotes = repo::remotes(repository).await;
        let mut published = None;
        for remote in remotes {
            let candidate = format!("refs/remotes/{remote}/{branch}");
            if let Ok(oid) = repo::resolve_commit(repository, &candidate).await {
                if published.as_ref().is_some_and(|prior| *prior != oid) {
                    return Err(Failed);
                }
                published = Some(oid);
            }
        }
        match published {
            Some(oid) => oid,
            None => repo::resolve_commit(repository, &base)
                .await
                .map_err(|_| Failed)?,
        }
    };
    Ok(RestorePlan {
        branch: branch.to_owned(),
        oid,
        create_branch: true,
        stale_registration,
    })
}

impl Engine {
    pub(crate) fn publish_worktree_recovery(
        &self,
        path: &str,
        status: Option<WorktreeRecovery>,
    ) -> Result<(), RpcError> {
        for thread in self.store().set_worktree_recovery(path, status)? {
            self.reload(&thread.thread_id);
            if status.is_none() {
                self.wake(&thread.thread_id);
            }
            self.hub().thread_upserted(&thread);
        }
        Ok(())
    }

    pub(crate) fn verify_worktree_present(&self, thread: &ThreadSummary) -> Result<(), RpcError> {
        let Some(raw) = &thread.worktree_path else {
            return Ok(());
        };
        if thread.worktree_removed {
            return Err(unavailable(
                raw,
                thread
                    .worktree_recovery
                    .unwrap_or(WorktreeRecovery::Missing),
            ));
        }
        if !Path::new(raw).join(".git").exists()
            && !self.store().project(&thread.project_id)?.is_scratch()
        {
            self.publish_worktree_recovery(raw, Some(WorktreeRecovery::Missing))?;
            return Err(unavailable(raw, WorktreeRecovery::Missing));
        }
        Ok(())
    }

    async fn recovery_plan(
        &self,
        thread: &ThreadSummary,
    ) -> Result<Option<Result<RestorePlan, WorktreeRecovery>>, RpcError> {
        let Some(raw) = &thread.worktree_path else {
            return Ok(None);
        };
        let project = self.store().project(&thread.project_id)?;
        if project.is_scratch() {
            return Ok(None);
        }
        let path = Path::new(raw);
        let repository = Path::new(&project.workspace_root);
        let provision = self.store().worktree_provision(path)?;
        if provision
            .as_ref()
            .is_some_and(|owner| owner.removal_incomplete)
        {
            return Ok(Some(Err(WorktreeRecovery::Failed)));
        }
        if provision.is_none() && path == repository && repo::is_repository(path).await {
            return Ok(None);
        }
        if path.join(".git").is_file()
            && let Ok(common) = repo::common_dir(repository).await
            && let Some(admin) = registration::admin_directory(path, &common)
            && provision
                .as_ref()
                .is_none_or(|persisted| registration::has_provision(&admin, &persisted.identity))
        {
            return Ok(None);
        }
        let Some(provision) = provision else {
            return Ok(Some(Err(WorktreeRecovery::Missing)));
        };
        let managed = self.is_managed_checkout(path);
        if !managed {
            return Ok(Some(Err(WorktreeRecovery::Missing)));
        }
        Ok(Some(
            plan(repository, path, thread.branch.as_deref(), provision).await,
        ))
    }

    pub(crate) async fn reconcile_worktree(&self, id: &ThreadId) -> Result<(), RpcError> {
        let thread = self.store().thread(id)?;
        let Some(path) = &thread.worktree_path else {
            return Ok(());
        };
        let status = self
            .recovery_plan(&thread)
            .await?
            .map(|plan| plan.err().unwrap_or(WorktreeRecovery::Restorable));
        self.publish_worktree_recovery(path, status)?;
        match status {
            Some(status) => Err(unavailable(path, status)),
            None => Ok(()),
        }
    }

    pub async fn reconcile_worktrees_on_startup(&self) -> Result<(), RpcError> {
        for thread in self.store().threads()? {
            if thread.worktree_setup.is_some() {
                continue;
            }
            let (_, _reservation) = self.reserve_thread(&thread.thread_id).await?;
            if let Err(error) = self.reconcile_worktree(&thread.thread_id).await
                && error.code != ErrorCode::WorktreeUnavailable
            {
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) async fn restore_worktree(&self, id: &ThreadId) -> Result<(), RpcError> {
        let (_, _reservation) = self.reserve_thread(id).await?;
        self.restore_reserved_worktree(id, RestoreRequest::Explicit)
            .await
    }

    pub(crate) async fn restore_reserved_worktree(
        &self,
        id: &ThreadId,
        request: RestoreRequest,
    ) -> Result<(), RpcError> {
        let thread = self.store().thread(id)?;
        if thread.worktree_setup.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if request == RestoreRequest::Automatic
            && let Some(status @ (WorktreeRecovery::Failed | WorktreeRecovery::BranchInUse)) =
                thread.worktree_recovery
        {
            return Err(unavailable(
                thread.worktree_path.as_deref().unwrap_or_default(),
                status,
            ));
        }
        let project = self.store().project(&thread.project_id)?;
        let repository = Path::new(&project.workspace_root);
        let common = repo::common_dir(repository).await.ok();
        let _repo = match &common {
            Some(common) => Some(self.checkout_lock(common).lock_owned().await),
            None => None,
        };
        let Some(path) = &thread.worktree_path else {
            return Err(RpcError::not_found("worktree", id));
        };
        let Some(plan) = self.recovery_plan(&thread).await? else {
            return self.publish_worktree_recovery(path, None);
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(status) => {
                self.publish_worktree_recovery(path, Some(status))?;
                return Err(unavailable(path, status));
            }
        };
        if self.store().threads()?.iter().any(|member| {
            member.worktree_path.as_ref() == Some(path)
                && (member.status.is_busy()
                    || self
                        .terminals()
                        .list(&member.thread_id)
                        .iter()
                        .any(|terminal| terminal.exited.is_none()))
        }) {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }

        let tree = Worktree::new(PathBuf::from(path), plan.branch);
        let patterns = super::sparse::read_patterns(
            repository,
            &plan.oid,
            project.worktree_sparse_patterns_path.as_deref(),
        )
        .await?;
        let preserved_base = self
            .store()
            .worktree_provision(&tree.path)?
            .and_then(|record| record.base_oid)
            .ok_or_else(|| unavailable(path, WorktreeRecovery::Missing))?;
        self.publish_worktree_recovery(path, Some(WorktreeRecovery::Restoring))?;
        let result = async {
            if plan.stale_registration {
                let common = repo::common_dir(repository).await?;
                registration::clear_stale_registration(&tree.path, &common)?;
            }
            self.store()
                .claim_worktree(repository, &tree, &preserved_base, &plan.oid)
                .map_err(|error| repo::GitError::Failed(error.to_string()))?;
            let added = if plan.create_branch {
                registration::add(repository, &tree, &plan.oid, None, patterns.as_deref()).await
            } else {
                registration::add_registered(repository, &tree, patterns.as_deref()).await
            };
            if let Err(error) = added {
                self.store()
                    .mark_worktree_claim_interrupted(&tree, true)
                    .map_err(|error| repo::GitError::Failed(error.to_string()))?;
                return Err(error);
            }
            drop(_repo);
            self.finish_restored_worktree(repository, &tree, common.as_deref())
                .await
        }
        .await;
        if let Err(error) = result {
            tracing::warn!(%error, %path, "worktree restore failed");
            let status = match self.recovery_plan(&thread).await? {
                Some(Err(WorktreeRecovery::BranchInUse)) => WorktreeRecovery::BranchInUse,
                _ => WorktreeRecovery::Failed,
            };
            self.publish_worktree_recovery(path, Some(status))?;
            return Err(unavailable(path, status));
        }
        self.publish_worktree_recovery(path, None)?;
        let _ = crate::git::thread_status::refresh_thread(self.runtime_shared(), id).await;
        Ok(())
    }

    async fn finish_restored_worktree(
        &self,
        repository: &Path,
        tree: &Worktree,
        common: Option<&Path>,
    ) -> Result<(), repo::GitError> {
        if let Some(common) = common {
            self.prepare_submodules(&tree.path, common, None)
                .await
                .map_err(|error| repo::GitError::Failed(error.to_string()))?;
        }
        if !self.release_worktree_claim(repository, tree).await {
            return Err(repo::GitError::Failed(
                "worktree ownership could not be finalized".into(),
            ));
        }
        Ok(())
    }
}
