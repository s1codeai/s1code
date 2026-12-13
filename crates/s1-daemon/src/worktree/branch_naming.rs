use std::path::Path;
use std::time::Duration;

use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::ThreadSummary;
use s1_protocol::platform::canonicalize;
use s1_protocol::settings::BranchNamingMode;
use s1_provider::SavedAttachment;

use crate::git::text_generation::TextGenerator;
use crate::git::{branch_name, repo};
use crate::runtime::Shared;

const TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) async fn rename_first_branch(
    shared: &Shared,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    text: &str,
    attachments: &[SavedAttachment],
) -> Option<String> {
    let (_, ordinal) = shared.store.turn_ordinal(turn_id).ok()?;
    if ordinal != 1 || (text.trim().is_empty() && attachments.is_empty()) {
        return None;
    }
    let thread = shared.store.thread(thread_id).ok()?;
    let expected = thread.branch.as_ref()?;
    let path = thread.worktree_path.as_ref()?;
    if shared.store.take_setup_naming_failure(thread_id).ok()? {
        return Some(expected.clone());
    }
    let cwd = Path::new(path);
    if !cwd.join(".git").is_file() {
        return None;
    }
    let namer = BranchNamer::for_thread(shared, &thread)?;
    if !shared
        .store
        .claim_branch_naming(thread_id, path, expected)
        .ok()?
    {
        return None;
    }
    if repo::current_branch(cwd).await.as_deref() != Some(expected.as_str()) {
        return None;
    }
    let names = attachments.iter().map(|item| item.attachment.name.as_str());
    let branch = namer.suggest(cwd, text, names).await;
    let Some(branch) = branch else {
        return Some(expected.clone());
    };
    let common = repo::common_dir(cwd).await.ok()?;
    let _guard = shared.checkout_lock(cwd).lock_owned().await;
    let _repo = shared.checkout_lock(&common).lock_owned().await;
    let current = shared.store.thread(thread_id).ok()?;
    if current.worktree_removed
        || current.worktree_path.as_deref() != Some(path)
        || repo::current_branch(cwd).await.as_deref() != Some(expected.as_str())
    {
        return None;
    }
    let Some(replacement) = branch.available(cwd).await else {
        return Some(expected.clone());
    };
    if let Err(error) = repo::git(cwd, &["branch", "-m", "--", expected, &replacement]).await {
        tracing::warn!(%thread_id, "worktree branch rename failed: {error}");
        return Some(expected.clone());
    }
    let threads = match shared.store.threads() {
        Ok(threads) => threads,
        Err(error) => {
            tracing::warn!(%thread_id, "unable to list linked threads after renaming: {error}");
            return None;
        }
    };
    for linked in threads.into_iter().filter(|linked| {
        linked.branch.as_ref() == Some(expected)
            && linked
                .worktree_path
                .as_deref()
                .is_some_and(|other| other == path || same_path(Path::new(other), cwd))
    }) {
        let Some(linked_path) = linked.worktree_path.as_deref() else {
            continue;
        };
        match shared.store.rename_workspace_branch(
            &linked.thread_id,
            linked_path,
            expected,
            &replacement,
        ) {
            Ok(Some(thread)) => {
                shared.hub.thread_upserted(&thread);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(thread = %linked.thread_id, "unable to persist renamed branch: {error}")
            }
        }
    }
    None
}

pub(super) struct BranchNamer {
    generator: TextGenerator,
    mode: BranchNamingMode,
    prefix: String,
    instructions: String,
}

impl BranchNamer {
    pub(super) fn for_thread(shared: &Shared, thread: &ThreadSummary) -> Option<Self> {
        let settings = shared.launcher.settings().get();
        let naming = settings.git.branch_naming(&thread.project_id);
        let generator = match naming.mode {
            BranchNamingMode::Static => {
                TextGenerator::for_agent(&shared.launcher, &thread.agent_id)
            }
            BranchNamingMode::Semantic | BranchNamingMode::Custom => TextGenerator::resolve(
                &shared.launcher,
                settings.text_generation_model_selection.as_ref(),
                Some(&thread.agent_id),
            ),
        }?;
        Some(Self {
            generator,
            mode: naming.mode,
            prefix: naming.prefix.to_owned(),
            instructions: naming.instructions.to_owned(),
        })
    }

    pub(super) async fn suggest<'a>(
        self,
        cwd: &Path,
        text: &str,
        attachment_names: impl Iterator<Item = &'a str>,
    ) -> Option<SuggestedBranch> {
        let message = crate::titles::limit_message(text, 8_000);
        let names = attachment_names.collect::<Vec<_>>().join(", ");
        let naming = match self.mode {
            BranchNamingMode::Static => {
                "Return a concise topic without a prefix. The application adds the configured prefix."
            }
            BranchNamingMode::Semantic => {
                "Use a semantic prefix and slash, for example feat/add-search, fix/login-error, refactor/auth, docs/setup, or chore/update-deps. Choose the prefix that best describes the work."
            }
            BranchNamingMode::Custom => {
                "Return the complete Git branch name following the branch naming instructions. The application uses this name exactly."
            }
        };
        let mut prompt = format!(
            "Generate a valid, concise Git branch name from the message and attachments. {naming}\n\nUser message:\n{message}\nAttachments: {names}"
        );
        if self.mode == BranchNamingMode::Custom && !self.instructions.is_empty() {
            prompt.push_str("\n\nBranch naming instructions:\n");
            prompt.push_str(&self.instructions);
        }
        let raw = self
            .generator
            .field(cwd.to_owned(), prompt, "branch", TIMEOUT)
            .await?;
        Some(SuggestedBranch {
            name: branch_name::desired(&raw, self.mode, &self.prefix),
            mode: self.mode,
        })
    }
}

pub(super) struct SuggestedBranch {
    name: String,
    mode: BranchNamingMode,
}

impl SuggestedBranch {
    pub(super) async fn available(&self, cwd: &Path) -> Option<String> {
        branch_name::available(cwd, &self.name, self.mode).await
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    canonicalize(a)
        .ok()
        .zip(canonicalize(b).ok())
        .is_some_and(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn times_out_after_twenty_seconds() {
        let start = tokio::time::Instant::now();
        let pending = std::future::pending();
        assert_eq!(
            crate::git::text_generation::field_within(pending, "branch", TIMEOUT).await,
            None
        );
        assert_eq!(start.elapsed(), Duration::from_secs(20));
    }
}
