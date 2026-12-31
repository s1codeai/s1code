use s1_protocol::PermissionMode;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::rpc::Request;
use s1_protocol::worktree::{WorktreeCleanupCause, WorktreeProtection, WorktreeRemovalOutcome};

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

async fn commit(checkout: &Path, message: &str) {
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let commit = ["commit", "-q", "--allow-empty", "-m", message];
    repo::git(checkout, &[&identity[..], &commit[..]].concat())
        .await
        .unwrap();
}

fn checkout_engine(engine: &Engine, home: &Path, root: &Path) -> ProjectId {
    engine.set_paths(DaemonPaths {
        home: home.join("daemon"),
        ..Default::default()
    });
    engine
        .store()
        .create_project(root.to_str().unwrap(), "Merged", None, 1)
        .unwrap()
        .project_id
}

async fn checkout(engine: &Arc<Engine>, project: &ProjectId, branch: &str) -> (ThreadId, PathBuf) {
    let request = Request {
        id: branch.into(),
        op: "thread.create".into(),
        params: serde_json::json!({
            "project_id": project, "agent_id": "fake",
            "permission_mode": PermissionMode::FullAccess,
            "workspace_strategy": WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: Some(branch.into()),
                start_from_origin: Some(false),
            },
        }),
    };
    let created = engine.handle(&request).await.unwrap();
    (
        ThreadId::from_raw(created["thread_id"].as_str().unwrap()),
        PathBuf::from(created["worktree_path"].as_str().unwrap()),
    )
}

#[tokio::test]
async fn a_squash_merged_checkout_is_removed_after_closing_its_idle_session() {
    use WorktreeProtection::{SessionOpen, Unmerged};
    let temp = tempfile::tempdir().unwrap();
    let root = repository(temp.path()).await;
    let (_server, address, _) = fixture(temp.path()).await;
    let engine = watched_engine(temp.path(), address, &fake_path(temp.path())).await;
    let project = checkout_engine(&engine, temp.path(), &root);
    let (thread, path) = checkout(&engine, &project, "topic").await;
    let path = path.as_path();
    commit(path, "topic").await;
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

#[tokio::test]
async fn a_merged_branch_offers_no_second_pull_request_until_it_has_new_commits() {
    let temp = tempfile::tempdir().unwrap();
    let root = repository(temp.path()).await;
    let (_server, address, state) = fixture(temp.path()).await;
    let engine = watched_engine(temp.path(), address, &fake_path(temp.path())).await;
    let project = checkout_engine(&engine, temp.path(), &root);
    let (thread, path) = checkout(&engine, &project, "topic").await;
    let origin = "https://github.com/s1-test/demo.git";
    repo::git(&root, &["remote", "add", "origin", origin])
        .await
        .unwrap();
    commit(&path, "topic").await;
    let topic = repo::head(&path).await.unwrap();
    commit(&path, "more work").await;
    let ahead = repo::head(&path).await.unwrap();
    let offers = async |status: &str, head: &str| {
        let answer = serde_json::json!({"routes": {"POST /graphql PullRequestsByHead": {
            "body": {"data": {"repository": {"pullRequests": {"nodes": [{
                "number": 7, "title": "Topic", "url": "https://github.com/s1-test/demo/pull/7",
                "state": status, "isDraft": false, "isCrossRepository": false,
                "headRefName": "topic", "headRefOid": head, "baseRefName": "main",
            }]}}}}
        }}});
        std::fs::write(&state, serde_json::to_vec(&answer).unwrap()).unwrap();
        let repo = engine.git_at(&path).github_repository().await.unwrap();
        engine.invalidate_branch_pull_request(&repo, "topic");
        let info = engine.git_action_info(&thread).await.unwrap();
        (info.branch_pr_absent, info.pr_merged)
    };
    let unknown = "0".repeat(40);

    assert_eq!(offers("OPEN", &ahead).await, (false, false));
    assert_eq!(offers("CLOSED", &ahead).await, (true, false));
    assert_eq!(offers("MERGED", &ahead).await, (true, true));
    assert_eq!(offers("MERGED", &topic).await, (true, false));
    assert_eq!(offers("MERGED", &unknown).await, (true, false));

    for args in [
        ["update-ref", "refs/remotes/origin/topic", &ahead].as_slice(),
        &["config", "branch.topic.remote", "origin"],
        &["config", "branch.topic.merge", "refs/heads/topic"],
    ] {
        repo::git(&path, args).await.unwrap();
    }
    assert_eq!(offers("MERGED", &unknown).await, (true, true));
    repo::git(&path, &["reset", "-q", "--hard", &topic])
        .await
        .unwrap();
    assert_eq!(offers("MERGED", &ahead).await, (true, true));
}

#[tokio::test]
async fn the_sweep_keeps_a_branch_without_its_own_commits_and_removes_merged_ones() {
    let temp = tempfile::tempdir().unwrap();
    let root = repository(temp.path()).await;
    for index in 0..700 {
        std::fs::write(root.join(format!("{index:0>120}")), "").unwrap();
    }
    repo::git(&root, &["add", "."]).await.unwrap();
    commit(&root, "more files than one inspection may read").await;
    let (_server, address, _) = fixture(temp.path()).await;
    let engine = watched_engine(temp.path(), address, &fake_path(temp.path())).await;
    let project = checkout_engine(&engine, temp.path(), &root);
    let (thread, squashed) = checkout(&engine, &project, "squashed").await;
    let (_, merged) = checkout(&engine, &project, "merged").await;
    let sweep = async || {
        let report = engine.run_manual_worktree_cleanup().await.unwrap();
        [&squashed, &merged].map(|path| {
            let entry = report
                .entries
                .iter()
                .find(|entry| Path::new(&entry.path) == path);
            entry.map(|entry| (entry.outcome, entry.reason, entry.cause))
        })
    };
    let kept = Some((
        WorktreeRemovalOutcome::Kept,
        Some(WorktreeProtection::NoRule),
        None,
    ));
    let removed = Some((
        WorktreeRemovalOutcome::Removed,
        None,
        Some(WorktreeCleanupCause::Merged),
    ));

    commit(&root, "main moves on").await;
    assert_eq!(sweep().await, [kept, kept]);
    repo::git(&squashed, &["merge", "-q", "--ff-only", "main"])
        .await
        .unwrap();
    commit(&root, "main moves on again").await;
    assert_eq!(sweep().await, [kept, kept]);

    commit(&squashed, "topic").await;
    let head = repo::head(&squashed).await.unwrap();
    link_merged(&engine, &thread, &head);
    commit(&merged, "topic").await;
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let merge = ["merge", "-q", "--no-ff", "-m", "merge", "merged"];
    repo::git(&root, &[&identity[..], &merge[..]].concat())
        .await
        .unwrap();
    assert_eq!(sweep().await, [removed, removed]);
}
