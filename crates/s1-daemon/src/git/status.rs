use std::path::PathBuf;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::GitStatus;

use crate::runtime::Shared;

use super::{Git, branch_name};

pub(crate) async fn refresh_thread(
    shared: &Shared,
    id: &ThreadId,
) -> Result<Option<GitStatus>, RpcError> {
    let thread = shared.store.thread(id)?;
    if thread.worktree_removed {
        return Ok(None);
    }
    let project = shared.store.project(&thread.project_id)?;
    let path = thread
        .worktree_path
        .as_ref()
        .unwrap_or(&project.workspace_root);
    let root = PathBuf::from(path);
    let env_path = shared.launcher.env().get("PATH").map(String::as_str);
    let status = Git::new(&root, env_path).live_status().await?;
    if status.is_none()
        && thread.worktree_path.is_none()
        && shared
            .launcher
            .registry()
            .get(&thread.agent_id)
            .is_some_and(|spec| spec.kind == s1_protocol::model::AgentKind::Fake)
    {
        return Ok(thread.git_status);
    }
    let live_branch = status.as_ref().and_then(|status| status.branch.as_deref());
    let branch = resolved_branch(thread.branch.as_deref(), live_branch);
    if let Some(updated) = shared.store.record_git_status(
        id,
        thread.worktree_path.as_deref(),
        thread.branch.as_deref(),
        branch,
        status.as_ref(),
    )? {
        shared.hub.publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(updated),
        });
    }
    Ok(status)
}

fn resolved_branch<'a>(stored: Option<&'a str>, live: Option<&'a str>) -> Option<&'a str> {
    match (stored, live) {
        (Some(stored), Some(live))
            if !branch_name::is_temporary(stored) && branch_name::is_temporary(live) =>
        {
            Some(stored)
        }
        (_, Some(live)) => Some(live),
        (stored, None) => stored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_semantic_names_when_live_status_is_detached_or_temporary() {
        assert_eq!(
            resolved_branch(Some("s1code/fix-parser"), None),
            Some("s1code/fix-parser")
        );
        assert_eq!(
            resolved_branch(Some("s1code/fix-parser"), Some("s1code/deadbeef")),
            Some("s1code/fix-parser")
        );
        assert_eq!(
            resolved_branch(Some("s1code/deadbeef"), Some("s1code/fix-parser")),
            Some("s1code/fix-parser")
        );
        assert_eq!(resolved_branch(None, Some("main")), Some("main"));
    }
}
