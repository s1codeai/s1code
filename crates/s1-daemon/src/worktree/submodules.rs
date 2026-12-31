use std::path::Path;

use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::item::{Item, ItemBody, ItemStatus, SystemCode};
use s1_protocol::model::now_ms;
use s1_protocol::settings::WorktreeSubmodules;
use s1_protocol::worktree::WorktreeSetup;

use crate::engine::Engine;
use crate::git::process::{GitCommand, GitProcessError};
use crate::git::repo::GitError;
use crate::store::{StoreError, worktree::SetupCheckout};
use crate::sync::LockExt;

use super::WorkspaceError;

fn update_command(path: &Path, mode: WorktreeSubmodules) -> Option<GitCommand> {
    let command = GitCommand::new(path)
        .args(["submodule", "update", "--init", "--checkout"])
        .without_credential_prompts()
        .env("SSH_ASKPASS_REQUIRE", "never")
        .unbounded();
    match mode {
        WorktreeSubmodules::Recursive => Some(command.arg("--recursive")),
        WorktreeSubmodules::TopLevel => Some(command),
        WorktreeSubmodules::None => None,
    }
}

async fn has_gitmodules(path: &Path) -> Result<bool, GitProcessError> {
    let listing = GitCommand::new(path)
        .args(["ls-tree", "-z", "HEAD", "--", ".gitmodules"])
        .run()
        .await?;
    Ok(!listing.stdout.is_empty())
}

impl Engine {
    pub(super) async fn prepare_submodules(
        &self,
        path: &Path,
        common: &Path,
        setup: Option<&ThreadId>,
    ) -> Result<(), WorkspaceError> {
        let Some(update) = update_command(path, self.settings().worktree_submodules) else {
            return Ok(());
        };
        match has_gitmodules(path).await {
            Ok(false) => return Ok(()),
            Ok(true) => {}
            Err(error) => return self.finish_submodules(path, setup, error),
        }
        if let Some(id) = setup {
            let active = self.worktree_setups.locked();
            if active.get(id).is_some_and(|cancel| *cancel.borrow()) {
                return Err(WorkspaceError::Create(GitError::Process(
                    GitProcessError::Cancelled,
                )));
            }
            self.store()
                .set_setup(id, Some(WorktreeSetup::Submodules), SetupCheckout::Kept)?;
            self.publish_setup(id)?;
        }
        let initialized = {
            let _repo = self.checkout_lock(common).lock_owned().await;
            GitCommand::new(path)
                .args(["submodule", "init"])
                .run()
                .await
        };
        let result = match initialized {
            Ok(_) => update.run().await,
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.finish_submodules(path, setup, error)?;
        }
        Ok(())
    }

    fn finish_submodules(
        &self,
        path: &Path,
        setup: Option<&ThreadId>,
        error: GitProcessError,
    ) -> Result<(), WorkspaceError> {
        if matches!(error, GitProcessError::Cancelled) {
            return Err(WorkspaceError::Create(GitError::Process(error)));
        }
        let detail = if let GitProcessError::Exit { code, .. } = error {
            format!("git exited with code {code}")
        } else {
            error.to_string()
        };
        tracing::warn!(path = %path.display(), error = %detail, "worktree submodule checkout incomplete");
        if let Some(id) = setup
            && let Err(error) = self.publish_submodule_warning(id)
        {
            tracing::warn!(thread = %id, %error, "could not record the worktree submodule warning");
        }
        Ok(())
    }

    fn publish_submodule_warning(&self, id: &ThreadId) -> Result<(), StoreError> {
        let at = now_ms();
        let turn = self
            .store()
            .next_queued(id)?
            .map(|message| message.turn_id)
            .unwrap_or_default();
        let item = Item::new(
            turn,
            ItemStatus::Completed,
            ItemBody::system(SystemCode::WorktreeSubmodulesFailed),
            at,
        );
        let mut event = ThreadEvent::System { item };
        let seq = self.store().append_live(id, &mut event, at)?;
        self.hub().publish_thread(id, seq, &event);
        Ok(())
    }
}
