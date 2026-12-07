use std::path::Path;
use std::time::Duration;

use s1_protocol::ids::{ThreadId, TurnId};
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
    let expected = thread
        .branch
        .filter(|branch| branch_name::is_temporary(branch))?;
    let path = thread.worktree_path?;
    if shared.store.take_setup_naming_failure(thread_id).ok()? {
        return Some(expected);
    }
    let cwd = Path::new(&path);
    if !cwd.join(".git").is_file()
        || repo::current_branch(cwd).await.as_deref() != Some(expected.as_str())
    {
        return None;
    }
    TextGenerator::for_agent(&shared.launcher, &thread.agent_id)?;
    if !shared
        .store
        .claim_branch_naming(thread_id, &path, &expected)
        .ok()?
    {
        return None;
    }
    let names = attachments.iter().map(|item| item.attachment.name.as_str());
    let branch = suggest(shared, &thread.agent_id, cwd, text, names).await;
    let Some(branch) = branch else {
        return Some(expected);
    };
    let common = repo::common_dir(cwd).await.ok()?;
    let _guard = shared.checkout_lock(cwd).lock_owned().await;
    let _repo = shared.checkout_lock(&common).lock_owned().await;
    let current = shared.store.thread(thread_id).ok()?;
    if current.worktree_removed
        || current.worktree_path.as_deref() != Some(&path)
        || repo::current_branch(cwd).await.as_deref() != Some(expected.as_str())
    {
        return None;
    }
    let Some(replacement) = branch_name::available(cwd, &branch).await else {
        return Some(expected);
    };
    if let Err(error) = repo::git(cwd, &["branch", "-m", "--", &expected, &replacement]).await {
        tracing::warn!(%thread_id, "worktree branch rename failed: {error}");
        return Some(expected);
    }
    let threads = match shared.store.threads() {
        Ok(threads) => threads,
        Err(error) => {
            tracing::warn!(%thread_id, "unable to list linked threads after renaming: {error}");
            return None;
        }
    };
    for linked in threads.into_iter().filter(|linked| {
        linked.branch.as_ref() == Some(&expected)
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
            &expected,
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

pub(crate) async fn suggest<'a>(
    shared: &Shared,
    agent_id: &str,
    cwd: &Path,
    text: &str,
    attachment_names: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let generator = TextGenerator::for_agent(&shared.launcher, agent_id)?;
    let message = crate::titles::limit_message(text, 8_000);
    let names = attachment_names.collect::<Vec<_>>().join(", ");
    let prompt = format!(
        "Generate a short git branch name for the task in the user message. Return only a concise topic, without a prefix.\n\nUser message:\n{message}\nAttachments: {}",
        names
    );
    generator
        .field(cwd.to_owned(), prompt, "branch", TIMEOUT)
        .await
}

fn same_path(a: &Path, b: &Path) -> bool {
    std::fs::canonicalize(a)
        .ok()
        .zip(std::fs::canonicalize(b).ok())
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
