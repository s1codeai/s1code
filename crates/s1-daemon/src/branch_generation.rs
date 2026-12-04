use std::future::Future;
use std::path::Path;
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ThreadId, TurnId};
use s1_provider::{SavedAttachment, TextError, TextRequest};
use serde_json::{Value, json};

use crate::git::{branch_name, worktree};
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
        || worktree::current_branch(cwd).await.as_deref() != Some(expected.as_str())
    {
        return None;
    }
    shared
        .launcher
        .text_generator(&thread.agent_id)?
        .0
        .text_model()?;
    if !shared
        .store
        .claim_branch_naming(thread_id, &path, &expected)
        .ok()?
    {
        return None;
    }
    let names = attachments
        .iter()
        .map(|item| item.attachment.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let branch = suggest(shared, &thread.agent_id, cwd, text, &names).await;
    let Some(branch) = branch else {
        return Some(expected);
    };
    let common = worktree::common_dir(cwd).await.ok()?;
    let _guard = shared.checkout_lock(cwd).lock_owned().await;
    let _repo = shared.checkout_lock(&common).lock_owned().await;
    let current = shared.store.thread(thread_id).ok()?;
    if current.worktree_removed
        || current.worktree_path.as_deref() != Some(&path)
        || worktree::current_branch(cwd).await.as_deref() != Some(expected.as_str())
    {
        return None;
    }
    let existing = worktree::local_branches(cwd).await;
    let Some(replacement) =
        branch_name::resolve_available(&branch_name::desired(&branch), &existing)
    else {
        return Some(expected);
    };
    if let Err(error) = worktree::git(cwd, &["branch", "-m", "--", &expected, &replacement]).await {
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
                shared.hub.publish_env(&EnvEvent::ThreadUpserted {
                    thread: Box::new(thread),
                });
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(thread = %linked.thread_id, "unable to persist renamed branch: {error}")
            }
        }
    }
    None
}

pub(crate) async fn suggest(
    shared: &Shared,
    agent_id: &str,
    cwd: &Path,
    text: &str,
    names: &str,
) -> Option<String> {
    let (provider, effective) = shared.launcher.text_generator(agent_id)?;
    let model = provider.text_model()?;
    let message = crate::titles::limit_message(text, 8_000);
    let request = TextRequest {
        program: effective.program,
        env: effective.env,
        cwd: cwd.to_owned(),
        prompt: format!(
            "Generate a short git branch name for the task in the user message. Return only a concise topic, without a prefix.\n\nUser message:\n{message}\nAttachments: {}",
            names
        ),
        schema: json!({
            "type": "object",
            "properties": { "branch": { "type": "string" } },
            "required": ["branch"],
            "additionalProperties": false
        }),
        model: model.to_owned(),
        effort: None,
    };
    generated_branch(provider.generate(request)).await
}

fn same_path(a: &Path, b: &Path) -> bool {
    std::fs::canonicalize(a)
        .ok()
        .zip(std::fs::canonicalize(b).ok())
        .is_some_and(|(a, b)| a == b)
}

async fn generated_branch(
    request: impl Future<Output = Result<Value, TextError>>,
) -> Option<String> {
    let value = tokio::time::timeout(TIMEOUT, request).await.ok()?.ok()?;
    value
        .get("branch")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn times_out_after_twenty_seconds() {
        let start = tokio::time::Instant::now();
        assert_eq!(generated_branch(std::future::pending()).await, None);
        assert_eq!(start.elapsed(), Duration::from_secs(20));
    }
}
