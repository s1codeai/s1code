use std::path::Path;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::permission::PermissionMode;
use s1_protocol::worktree::{ThreadMoveToWorktreeParams, ThreadMovedToWorktree, WorktreeBaseRef};
use s1_protocol::{ErrorCode, RpcError};

use super::prepare::{MoveOrigin, nonempty};
use crate::engine::Engine;
use crate::git::process::{REPOSITORY_HOOKS, RepositoryHooks};
use crate::git::repo;

impl Engine {
    fn repository_hooks_now(&self, id: &ThreadId, origin: MoveOrigin) -> RepositoryHooks {
        match origin {
            MoveOrigin::Agent => match self.store().thread(id) {
                Ok(thread) if thread.permission_mode == PermissionMode::FullAccess => {
                    RepositoryHooks::All
                }
                Ok(_) | Err(_) => RepositoryHooks::None,
            },
            MoveOrigin::Client => RepositoryHooks::All,
        }
    }

    fn local_handoff_thread(&self, id: &ThreadId) -> Result<ThreadSummary, RpcError> {
        let thread = self.store().thread(id)?;
        if self.store().cloud_host(id)?.is_some() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "cloud_workspace"));
        }
        if thread.handoff_frozen() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if thread.worktree_setup.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if let Some(path) = &thread.worktree_path {
            return Err(RpcError::new(ErrorCode::AlreadyExists)
                .with("reason", "already_in_worktree")
                .with("path", path.clone()));
        }
        if thread.archived {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "archived"));
        }
        Ok(thread)
    }

    pub(crate) async fn move_to_worktree(
        &self,
        params: ThreadMoveToWorktreeParams,
        origin: MoveOrigin,
    ) -> Result<ThreadMovedToWorktree, RpcError> {
        let id = &params.thread_id;
        let thread = self.local_handoff_thread(id)?;
        let project = self.store().project(&thread.project_id)?;
        let root = Path::new(&project.workspace_root);
        let exempt = (origin == MoveOrigin::Agent).then_some(id);
        self.assert_checkout_idle(root, exempt).await?;
        let base_ref = match params.base_ref {
            Some(base) => nonempty(&base, "baseRef")?.to_owned(),
            None => repo::current_branch(root).await.ok_or_else(|| {
                RpcError::new(ErrorCode::InvalidParams).with("reason", "detached_head")
            })?,
        };
        let branch = params
            .branch
            .as_deref()
            .map(|branch| nonempty(branch, "branch"))
            .transpose()?;
        let start_from_origin = params
            .start_from_origin
            .unwrap_or_else(|| self.worktree_start_from_origin());
        let base = REPOSITORY_HOOKS
            .scope(
                self.repository_hooks_now(id, origin),
                Self::resolve_worktree_base(
                    root,
                    &WorktreeBaseRef::from(base_ref.as_str()),
                    start_from_origin,
                ),
            )
            .await?;
        let (_, reservation) = self.reserve_thread(id).await?;
        self.local_handoff_thread(id)?;
        self.assert_checkout_idle(root, exempt).await?;
        let (tree, _) = REPOSITORY_HOOKS
            .scope(
                self.repository_hooks_now(id, origin),
                self.add_worktree(root, &base, &project.project_id, branch, None),
            )
            .await?;
        let path = tree.path.to_string_lossy().into_owned();
        let applied = async {
            self.assert_checkout_idle(root, exempt).await?;
            self.store()
                .attach_local_worktree(id, &path, &tree.branch)?
                .ok_or_else(|| {
                    RpcError::new(ErrorCode::InvalidParams).with("reason", "workspace_changed")
                })
        }
        .await;
        let updated = match applied {
            Ok(updated) => updated,
            Err(error) => {
                let _repo = self.checkout_lock(&base.common).lock_owned().await;
                REPOSITORY_HOOKS
                    .scope(
                        self.repository_hooks_now(id, origin),
                        self.rollback_worktree_claim(root, &tree),
                    )
                    .await;
                return Err(error);
            }
        };
        self.release_worktree_claim(root, &tree).await;
        drop(reservation);
        self.reload(id);
        self.hub().thread_upserted(&updated);
        let _ = crate::git::thread_status::refresh_thread(self.runtime_shared(), id).await;
        Ok(ThreadMovedToWorktree {
            worktree_path: path,
            branch: tree.branch,
            base_ref,
            started_from_origin: base.remote,
        })
    }
}
