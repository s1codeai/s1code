use std::path::Path;

use s1_protocol::RpcError;

use crate::engine::Engine;
use crate::git::repo;
use crate::worktree::registration::{self, Worktree};

impl Engine {
    pub(super) fn finish_worktree_claim(&self, tree: &Worktree) {
        if let Err(error) = self.store().finish_worktree_claim(tree) {
            tracing::warn!(%error, path = %tree.path.display(), "failed to clear the worktree creation record");
        }
    }

    pub(crate) async fn release_worktree_claim(&self, repository: &Path, tree: &Worktree) -> bool {
        if registration::mark_provision(repository, tree).await {
            if let Err(error) = self.store().record_worktree_provision(tree) {
                tracing::warn!(%error, path = %tree.path.display(), "failed to persist worktree ownership");
                return false;
            }
            if !registration::unlock(repository, tree).await {
                return false;
            }
        } else {
            let completed = self
                .store()
                .worktree_provision(&tree.path)
                .ok()
                .flatten()
                .is_some_and(|record| record.identity == tree.lock_reason);
            let admin = if let Ok(common) = repo::common_dir(repository).await {
                registration::admin_directory(&tree.path, &common)
            } else {
                None
            };
            if !completed
                || !admin.is_some_and(|admin| {
                    registration::has_provision(&admin, &tree.lock_reason)
                        && !registration::is_locked(&admin)
                })
            {
                return false;
            }
        }
        self.finish_worktree_claim(tree);
        true
    }

    pub(super) async fn rollback_worktree_claim(&self, repository: &Path, tree: &Worktree) {
        let oid = self.store().worktree_claims().ok().and_then(|claims| {
            claims
                .into_iter()
                .find(|claim| claim.tree == *tree)?
                .branch_oid
        });
        let cleaned = if let Some(oid) = oid {
            crate::worktree::cleanup::inspect_repositories(&tree.path)
                .await
                .is_none()
                && registration::rollback(repository, tree, &oid).await
        } else {
            false
        };
        if cleaned {
            self.finish_worktree_claim(tree);
        } else if let Err(error) = self.store().mark_worktree_claim_interrupted(tree, true) {
            tracing::warn!(%error, path = %tree.path.display(), "failed to mark the interrupted worktree");
        }
    }

    pub async fn recover_worktree_claims(&self) -> Result<(), RpcError> {
        self.recover_setups().await?;
        let threads = self.store().threads()?;
        let roots = self.managed_worktree_roots();
        for claim in self.store().worktree_claims()? {
            let tree = &claim.tree;
            let mut attached = threads.iter().filter(|thread| {
                (!thread.worktree_removed
                    || thread.worktree_recovery
                        == Some(s1_protocol::worktree::WorktreeRecovery::Restoring))
                    && thread
                        .worktree_path
                        .as_deref()
                        .is_some_and(|path| Path::new(path) == tree.path)
            });
            let associated = attached.clone().next().is_some();
            let arrived_detached = attached.any(|thread| {
                thread.branch.is_none()
                    && thread
                        .handoff
                        .as_ref()
                        .is_some_and(|state| state.phase == s1_protocol::handoff::Phase::Received)
            });
            if threads.iter().any(|t| {
                t.worktree_setup.is_some() && t.worktree_path.as_deref() == tree.path.to_str()
            }) {
                continue;
            }
            let ready = if !associated || !tree.path.join(".git").is_file() {
                false
            } else if arrived_detached {
                repo::current_branch(&tree.path).await.is_none()
                    && repo::head(&tree.path)
                        .await
                        .is_ok_and(|head| claim.branch_oid.as_ref() == Some(&head))
            } else {
                repo::current_branch(&tree.path).await.is_some()
            };
            if ready {
                if crate::worktree::cleanup::is_managed_checkout_in(&roots, &tree.path)
                    && !self.release_worktree_claim(&claim.repository, tree).await
                {
                    self.store()
                        .mark_worktree_claim_interrupted(tree, claim.rollback_failed)?;
                }
            } else {
                self.store()
                    .mark_worktree_claim_interrupted(tree, claim.rollback_failed)?;
                if associated {
                    let path = tree.path.to_string_lossy().into_owned();
                    for thread in self.store().set_worktree_recovery(
                        &path,
                        Some(s1_protocol::worktree::WorktreeRecovery::Failed),
                    )? {
                        self.hub().thread_upserted(&thread);
                    }
                }
            }
        }
        Ok(())
    }
}
