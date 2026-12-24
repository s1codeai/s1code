use std::path::Path;
use std::time::Duration;

use s1_protocol::git_action::VcsInitParams;
use s1_protocol::{ErrorCode, RpcError};

use super::actions::{command_failure, lacks_identity};
use super::process::{GitOutput, GitProcessError};
use super::{Git, thread_status};
use crate::engine::Engine;
use crate::worktree::directory::real_location;

impl Engine {
    pub(crate) async fn vcs_init(&self, params: VcsInitParams) -> Result<(), RpcError> {
        let cwd = Path::new(&params.cwd);
        let failed = || RpcError::new(ErrorCode::GitInitFailed);
        if !cwd.is_absolute() {
            return Err(failed());
        }
        let root = real_location(cwd).ok_or_else(failed)?;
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
        if !git.is_repo().await.map_err(|_| failed())? {
            git.initialize(None).await?;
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

impl Git {
    pub(crate) async fn initialize(&self, initial_branch: Option<&str>) -> Result<(), RpcError> {
        let mut args = vec!["init"];
        if let Some(branch) = initial_branch {
            args.extend(["--initial-branch", branch]);
        }
        let cmd = self
            .command(&args)
            .timeout(Duration::from_secs(10))
            .max_output_bytes(64 * 1024);
        self.run(&args, cmd)
            .await
            .map(|_| ())
            .map_err(|_| ErrorCode::GitInitFailed.into())
    }

    pub(crate) async fn initialize_project(&self) -> Result<(), RpcError> {
        let branch = self.config("init.defaultBranch").await;
        self.initialize(Some(branch.as_deref().unwrap_or("main")))
            .await
    }

    pub(crate) async fn commit_project_scaffold(&self) -> Result<Option<RpcError>, RpcError> {
        let add = [
            "-c",
            "core.safecrlf=false",
            "add",
            "--force",
            "--",
            "README.md",
            "assets/icon.svg",
        ];
        self.run(&add, self.command(&add)).await?;
        let mut attempt = self.commit_scaffold(false).await;
        if attempt.as_ref().is_ok_and(lacks_identity) {
            attempt = self.commit_scaffold(true).await;
        }
        let error = match attempt {
            Ok(output) if output.success() => None,
            Ok(output) => Some(command_failure(output)),
            Err(error) => {
                tracing::warn!(%error, "initial commit could not run");
                Some(
                    RpcError::new(ErrorCode::InvalidParams).with("reason", "initial_commit_failed"),
                )
            }
        };
        Ok(error)
    }

    async fn commit_scaffold(&self, signed_by_app: bool) -> Result<GitOutput, GitProcessError> {
        let command = self
            .hook_command(&["commit", "--message", "Initial commit"])
            .timeout(Duration::from_secs(30))
            .allow_non_zero_exit();
        let command = if signed_by_app {
            command.signed_by_app()
        } else {
            command
        };
        command.run_with_progress(Some(&|_| {})).await
    }
}
