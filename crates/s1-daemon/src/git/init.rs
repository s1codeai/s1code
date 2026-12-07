use std::path::Path;
use std::time::Duration;

use s1_protocol::git_action::VcsInitParams;
use s1_protocol::{ErrorCode, RpcError};

use super::thread_status;
use crate::engine::Engine;
use crate::worktree::directory::real_location;

impl Engine {
    pub(crate) async fn vcs_init(&self, params: VcsInitParams) -> Result<(), RpcError> {
        let cwd = Path::new(&params.cwd);
        let failed = || RpcError::new(ErrorCode::GitInitFailed);
        if !cwd.is_absolute() {
            return Err(failed());
        }
        let root = tokio::fs::canonicalize(cwd).await.map_err(|_| failed())?;
        if !root.is_dir() {
            return Err(failed());
        }
        let reservation = self.checkout_lock(&root).lock_owned().await;
        if self.store().projects()?.iter().any(|project| {
            project.is_scratch()
                && real_location(Path::new(&project.workspace_root))
                    .is_some_and(|scratch| scratch.starts_with(&root) || root.starts_with(scratch))
        }) {
            return Err(failed());
        }
        let git = self.git_at(&root);
        if !git.is_repo().await {
            let args = ["init"];
            let command = git
                .command(&args)
                .timeout(Duration::from_secs(10))
                .max_output_bytes(64 * 1024);
            git.run(&args, command).await.map_err(|_| failed())?;
        }
        let shared = self.runtime_shared();
        let head = thread_status::publish_checkout_branch(shared, &root, &git).await;
        drop(reservation);
        let refreshed = match head {
            Ok(head) => thread_status::refresh_checkout(shared, &root, &git, &head, None).await,
            Err(error) => Err(error),
        };
        if let Err(error) = refreshed {
            tracing::warn!(%error, "could not refresh Git status after initialization");
        }
        Ok(())
    }
}
