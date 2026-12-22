use s1_protocol::PermissionMode;
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::rpc::Request;
use s1_protocol::worktree::{WorktreeProtection, WorktreeRemovalOutcome};

use super::watch_fixture::{drive, watched_engine};
use super::*;
use crate::engine::DaemonPaths;
use crate::git::repo;
use crate::worktree::registration::tests::repository;

fn link_merged(engine: &Engine, thread: &ThreadId, head: &str) {
    let link = serde_json::from_value(serde_json::json!({
        "host": "github.com", "repository": "example/repo", "number": 7,
        "url": "https://github.com/example/repo/pull/7",
        "source": "manual", "linked_at": "2026-12-22T00:00:00Z",
        "snapshot": { "state": "merged", "title": "Squashed", "head_branch": "topic",
            "head_sha": head, "base_branch": "main", "is_draft": false,
            "synced_at": "2026-12-22T00:00:00Z" },
    }))
    .unwrap();
    engine
        .store()
        .update_pull_requests(thread, |thread| thread.pull_requests = vec![link])
        .unwrap();
}

#[tokio::test]
async fn a_squash_merged_checkout_is_removed_after_closing_its_idle_session() {
    use WorktreeProtection::{SessionOpen, Unmerged};
    let temp = tempfile::tempdir().unwrap();
    let root = repository(temp.path()).await;
    let (_server, address, _) = fixture(temp.path()).await;
    let engine = watched_engine(temp.path(), address, &fake_path(temp.path())).await;
    engine.set_paths(DaemonPaths {
        home: temp.path().join("daemon"),
        ..Default::default()
    });
    let project = engine
        .store()
        .create_project(root.to_str().unwrap(), "Merged", None, 1)
        .unwrap();
    let request = Request {
        id: "create".into(),
        op: "thread.create".into(),
        params: serde_json::json!({
            "project_id": project.project_id, "agent_id": "fake",
            "permission_mode": PermissionMode::FullAccess,
            "workspace_strategy": WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some("topic".into()),
                start_from_origin: Some(false),
            },
        }),
    };
    let created = engine.handle(&request).await.unwrap();
    let thread = ThreadId::from_raw(created["thread_id"].as_str().unwrap());
    let path = created["worktree_path"].as_str().unwrap().to_owned();
    let path = Path::new(&path);
    repo::git(
        path,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "topic",
        ],
    )
    .await
    .unwrap();
    let head = repo::head(path).await.unwrap();
    drive(&engine, &thread, "hello").await;

    let kept = engine.remove_managed_worktree(path, false).await.unwrap();
    assert_eq!(kept.reason, Some(SessionOpen));
    let kept = engine.remove_managed_worktree(path, true).await.unwrap();
    assert_eq!(kept.reason, Some(Unmerged));
    assert!(engine.mcp().rosters.get(&thread).is_none());

    link_merged(&engine, &thread, &"0".repeat(40));
    let kept = engine.remove_managed_worktree(path, true).await.unwrap();
    assert_eq!(kept.reason, Some(Unmerged));

    link_merged(&engine, &thread, &head);
    let removed = engine.remove_managed_worktree(path, true).await.unwrap();
    assert_eq!(removed.outcome, WorktreeRemovalOutcome::Removed);
    assert!(!path.exists());
    assert!(engine.store().thread(&thread).unwrap().worktree_removed);
}
