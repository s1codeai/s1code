use s1_protocol::ids::ThreadId;
use s1_protocol::workstream::WorkstreamRefusal;

use super::*;
use crate::engine::Engine;
use crate::workstream::folder::refused;

pub(crate) enum LocalMerge {
    Merged,
    Conflicts { branch: String, files: Vec<String> },
}

impl Git {
    pub(crate) async fn uncommitted(&self, untracked: bool) -> Result<Vec<String>, RpcError> {
        let untracked = if untracked { "normal" } else { "no" };
        let listed = format!("--untracked-files={untracked}");
        let out = self
            .stdout(&["status", "--porcelain", "--no-renames", &listed])
            .await?;
        Ok(lossy(&out)
            .lines()
            .filter_map(|line| line.get(3..))
            .map(str::to_owned)
            .collect())
    }

    async fn merge_commit(&self, commit: &str, title: &str) -> Result<Vec<String>, RpcError> {
        let message = format!("Merge: {title}");
        let merge = self.hook_command(&["merge", "--ff", "--no-edit", "-m", &message, commit]);
        let Err(error) = self.index_mutation(merge, None, None).await else {
            return Ok(Vec::new());
        };
        let out = self
            .stdout(&["diff", "--name-only", "--diff-filter=U"])
            .await?;
        let files: Vec<String> = lossy(&out).lines().map(str::to_owned).collect();
        if self.merge_in_progress().await {
            self.mutation(&["merge", "--abort"]).await?;
        }
        if files.is_empty() {
            return Err(error);
        }
        Ok(files)
    }
}

impl Engine {
    pub(crate) async fn merge_into_checkout(
        &self,
        into: &ThreadId,
        commit: &str,
        title: &str,
    ) -> Result<LocalMerge, RpcError> {
        let (root, guard) = self.reserve_thread(into).await?;
        let git = self.git_at(&root);
        if repo::is_ancestor(&root, commit, "HEAD").await == Some(true) {
            return Ok(LocalMerge::Merged);
        }
        let branch = repo::current_branch(&root)
            .await
            .ok_or_else(|| refused(WorkstreamRefusal::FolderBranch))?;
        if git.merge_in_progress().await || !git.uncommitted(false).await?.is_empty() {
            return Err(refused(WorkstreamRefusal::FolderChanges));
        }
        let files = git.merge_commit(commit, title).await?;
        drop(guard);
        if let Err(error) = thread_status::refresh_thread(self.runtime_shared(), into).await {
            tracing::debug!(thread = %into, %error, "Git status refresh after a merge failed");
        }
        Ok(if files.is_empty() {
            LocalMerge::Merged
        } else {
            LocalMerge::Conflicts { branch, files }
        })
    }
}
