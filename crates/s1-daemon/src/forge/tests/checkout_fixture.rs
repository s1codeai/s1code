use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadMode,
    GitPreparePullRequestThreadResult, GitPullRequestRefInput,
};

use super::*;
use crate::git::process::GitCommand;
use crate::store::NewThread;

const PR_URL: &str = "https://github.com/s1-test/demo/pull/1";

pub(super) async fn git(root: &Path, args: &[&str]) -> String {
    GitCommand::new(root)
        .args(args)
        .run()
        .await
        .unwrap()
        .stdout_text()
        .trim()
        .into()
}

async fn commit(root: &Path, text: &str) -> String {
    fs::write(root.join("parser.txt"), text).unwrap();
    git(root, &["add", "--", "parser.txt"]).await;
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            text,
        ],
    )
    .await;
    git(root, &["rev-parse", "HEAD"]).await
}

fn request(
    root: &Path,
    reference: &str,
    mode: GitPreparePullRequestThreadMode,
) -> GitPreparePullRequestThreadInput {
    GitPreparePullRequestThreadInput {
        target: GitPullRequestRefInput {
            cwd: root.to_str().unwrap().into(),
            reference: reference.into(),
        },
        mode,
        thread_id: None,
    }
}

async fn update_pr_ref(root: &Path) {
    git(root, &["push", "origin", "HEAD:refs/pull/1/head"]).await;
}

pub(super) fn new_thread(project: &s1_protocol::model::ProjectSummary, title: &str) -> NewThread {
    NewThread {
        project_id: project.project_id.clone(),
        parent_thread_id: None,
        title: title.into(),
        agent_id: "fake".into(),
        model_id: None,
        effort: None,
        service_tier: None,
        permission_mode: PermissionMode::ApprovalRequired,
        interaction_mode: Default::default(),
        creation_source: Default::default(),
        created_by: Default::default(),
    }
}

async fn draft_thread(
    engine: &Arc<Engine>,
    project: &s1_protocol::model::ProjectSummary,
    checkout: GitPreparePullRequestThreadResult,
) {
    let strategy = WorkspaceStrategy::PullRequest {
        branch: checkout.branch,
        worktree_path: checkout.worktree_path,
        pull_request: Box::new(checkout.pull_request),
    };
    let (thread, prepared) = engine
        .create_thread_in(project, &strategy, new_thread(project, "Review parser"))
        .await
        .map_err(s1_protocol::RpcError::from)
        .unwrap();
    prepared.release(engine).await;
    let saved = engine.store().thread(&thread.thread_id).unwrap();
    assert_eq!(saved.pull_requests[0].identity.url, PR_URL);
    assert_eq!(saved.branch.as_deref(), Some("fix/parser"));
    assert_eq!(saved.worktree_path, thread.worktree_path);
}

#[tokio::test]
async fn opens_pr_heads_with_the_checkout_guard_and_preserves_a_dirty_reused_worktree() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, _) = fixture(temp.path()).await;
    let root = s1_protocol::platform::canonicalize(
        crate::worktree::registration::tests::repository(temp.path()).await,
    )
    .unwrap();
    let remote = temp.path().join("origin.git");
    git(temp.path(), &["init", "--bare", remote.to_str().unwrap()]).await;
    let rewrite = format!("url.file://{}.insteadOf", remote.display());
    git(
        &root,
        &["config", &rewrite, "https://github.com/s1-test/demo.git"],
    )
    .await;
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/s1-test/demo.git",
        ],
    )
    .await;
    let main = commit(&root, "base").await;
    git(&root, &["switch", "--detach"]).await;
    let first = commit(&root, "PR first head").await;
    update_pr_ref(&root).await;
    git(&root, &["switch", "main"]).await;

    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(
        store.clone(),
        Arc::new(Launcher::new(
            AgentRegistry::empty(),
            fake_path(temp.path()),
        )),
        "checkout-fixture",
    );
    engine.set_paths(DaemonPaths {
        home: temp.path().join("daemon"),
        ..Default::default()
    });
    let project = store
        .create_project(root.to_str().unwrap(), "Checkout fixture", None, 1)
        .unwrap();
    let host = GitHubHost::parse("github.com").unwrap();
    assert!(
        engine
            .forge()
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    open_fixture_pull(engine.forge(), &host, false).await;

    let local = GitPreparePullRequestThreadMode::Local;
    let worktree = GitPreparePullRequestThreadMode::Worktree;
    let input = || request(&root, "#1", local);
    let resolved = engine.resolve_pull_request(input().target).await.unwrap();
    assert_eq!(resolved.pull_request.url, PR_URL);
    let shared = store
        .create_thread(new_thread(&project, "Active checkout"), 2)
        .unwrap();
    store
        .set_status(
            &shared.thread_id,
            s1_protocol::model::ThreadStatus::Running,
            3,
        )
        .unwrap();
    let busy = engine
        .prepare_pull_request_thread(input())
        .await
        .unwrap_err();
    assert_eq!(busy.code, s1_protocol::ErrorCode::ThreadBusy);
    store
        .set_status(&shared.thread_id, s1_protocol::model::ThreadStatus::Idle, 4)
        .unwrap();
    fs::write(root.join("parser.txt"), "keep my edit").unwrap();
    let blocked = engine
        .prepare_pull_request_thread(input())
        .await
        .unwrap_err();
    assert_eq!(blocked.code, s1_protocol::ErrorCode::CheckoutBusy);
    assert_eq!(blocked.params["reason"], "tracked_changes");
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).await, main);
    fs::write(root.join("parser.txt"), "base").unwrap();

    let checkout = engine
        .prepare_pull_request_thread(request(&root, &format!("gh pr checkout {PR_URL}"), local))
        .await
        .unwrap();
    assert!(checkout.worktree_path.is_none());
    assert!(checkout.is_on_pull_request_head);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).await, first);
    assert!(
        engine
            .prepare_pull_request_thread(request(&root, PR_URL, worktree))
            .await
            .is_err()
    );
    git(&root, &["switch", "main"]).await;

    let prepared = engine
        .prepare_pull_request_thread(request(&root, PR_URL, worktree))
        .await
        .unwrap();
    let path = PathBuf::from(prepared.worktree_path.as_deref().unwrap());
    assert!(prepared.is_on_pull_request_head);
    assert_eq!(serde_json::to_value(&prepared).unwrap()["head_sha"], first);
    let resolved = engine.resolve_pull_request(input().target).await.unwrap();
    let resolved = serde_json::to_value(resolved).unwrap();
    assert_eq!(
        resolved["checkout"]["worktree_path"],
        path.to_str().unwrap()
    );
    assert_eq!(resolved["checkout"]["head_sha"], first);
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).await, first);
    draft_thread(&engine, &project, prepared).await;

    git(&root, &["switch", "--detach", &first]).await;
    let second = commit(&root, "PR second head").await;
    update_pr_ref(&root).await;
    git(&root, &["switch", "main"]).await;
    let edited = path.join("parser.txt");
    fs::write(&edited, "keep the worktree edit").unwrap();
    let reused = engine
        .prepare_pull_request_thread(request(&root, "#1", worktree))
        .await
        .unwrap();
    assert_eq!(Path::new(reused.worktree_path.as_deref().unwrap()), path);
    assert!(!reused.is_on_pull_request_head);
    assert_eq!(
        fs::read_to_string(&edited).unwrap(),
        "keep the worktree edit"
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).await, first);
    fs::write(&edited, "PR first head").unwrap();
    let ready = engine
        .prepare_pull_request_thread(request(&root, "#1", worktree))
        .await
        .unwrap();
    assert!(ready.is_on_pull_request_head);
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).await, second);
}
