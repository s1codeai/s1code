use std::num::NonZeroU32;

use s1_protocol::pull_request::panel::{
    PullRequestPanelStackKind, PullRequestPanelTarget, PullRequestStackRebaseRequest,
};
use s1_protocol::pull_request::{PullRequestStackHead, ThreadPullRequestLinkSource};

use super::checkout_fixture::{git, new_thread};
use super::*;

struct Checkout {
    root: PathBuf,
    bare: PathBuf,
    base: String,
    lower: String,
    upper: String,
}

async fn commit(root: &Path, file: &str, contents: &str) -> String {
    fs::write(root.join(file), contents).unwrap();
    git(root, &["add", "--", file]).await;
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-q",
            "-m",
            contents,
        ],
    )
    .await;
    git(root, &["rev-parse", "HEAD"]).await
}

async fn checkout(temp: &Path, conflict: bool) -> Checkout {
    let root = crate::worktree::registration::tests::repository(temp).await;
    let bare = temp.join("stack-origin.git");
    git(temp, &["init", "--bare", bare.to_str().unwrap()]).await;
    let remote = "https://github.com/s1-test/demo.git";
    git(&root, &["remote", "add", "origin", remote]).await;
    git(
        &root,
        &[
            "config",
            &format!("url.file://{}.insteadOf", bare.display()),
            remote,
        ],
    )
    .await;
    git(&root, &["switch", "-c", "fix/parser-base"]).await;
    let lower = commit(&root, "base.txt", "Parser base").await;
    git(&root, &["switch", "-c", "fix/parser"]).await;
    let upper = commit(&root, "upper.txt", "Parser follow-up").await;
    git(&root, &["switch", "main"]).await;
    let file = if conflict { "upper.txt" } else { "main.txt" };
    let base = commit(&root, file, "Remote advance").await;
    git(
        &root,
        &["push", "origin", "main", "fix/parser-base", "fix/parser"],
    )
    .await;
    Checkout {
        root,
        bare,
        base,
        lower,
        upper,
    }
}

async fn seeded_stack(
    conflict: bool,
    temp: &Path,
) -> (Child, Arc<Engine>, Checkout, PullRequestStackRebaseRequest) {
    let (server, address, state) = fixture(temp).await;
    let checkout = checkout(temp, conflict).await;
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(
        store.clone(),
        Arc::new(Launcher::new(AgentRegistry::empty(), fake_path(temp))),
        "stack-fixture",
    );
    engine
        .forge()
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    open_fixture_pull(engine.forge(), &repo.host, false).await;
    let mut data: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    let values = &mut data["values"];
    values["pull"]["head"]["sha"] = json!(checkout.upper);
    values["stacks"] = json!([{
        "id": 4, "number": 4, "url": "https://api.github.com/repos/s1-test/demo/stacks/4",
        "base": {"ref": "main"},
        "pull_requests": [
            {"number": 2, "title": "Parser base", "state": "open", "draft": false,
             "head": {"ref": "fix/parser-base", "sha": checkout.lower}},
            values["pull"],
        ],
    }]);
    fs::write(&state, serde_json::to_vec(&data).unwrap()).unwrap();
    let project = store
        .create_project(checkout.root.to_str().unwrap(), "Stack", None, 1)
        .unwrap();
    let global = crate::rpc::dispatch::handle(&engine, &Request {
        id: "global-stack".into(), op: "pull_request.panel_stack".into(),
        params: json!({"project_id":project.project_id,"host":"github.com","repository":"s1-test/demo",
            "number":1,"base_branch":"fix/parser-base","head_branch":"fix/parser"}),
    }).await.unwrap();
    assert_eq!(global["layers"][0]["number"], 2);
    assert_eq!(global["layers"][1]["number"], 1);
    let thread = store
        .create_thread(new_thread(&project, "Stack"), 2)
        .unwrap();
    let lower = repo.identity(NonZeroU32::new(2).unwrap());
    engine
        .link_pull_requests(
            &thread.thread_id,
            &[lower],
            ThreadPullRequestLinkSource::Manual,
        )
        .unwrap();
    let target = PullRequestPanelTarget {
        thread_id: thread.thread_id,
        key: repo.identity(NonZeroU32::MIN).key,
    };
    let stack = engine
        .pull_request_panel_stack(target.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stack.kind, PullRequestPanelStackKind::Native);
    assert!(stack.fresh);
    assert_eq!(stack.layers.len(), 2);
    let request = PullRequestStackRebaseRequest {
        stack_number: stack.number.unwrap(),
        expected_stack_base: Some(stack.base),
        expected_stack_heads: stack
            .layers
            .into_iter()
            .map(|entry| PullRequestStackHead {
                number: entry.layer.number,
                head_sha: entry.layer.head_sha.unwrap(),
            })
            .collect(),
        target,
    };
    (server, engine, checkout, request)
}

#[tokio::test]
async fn native_stack_pins_remote_heads_and_rebases_lower_then_upper() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, engine, checkout, request) = seeded_stack(false, temp.path()).await;
    let mut retargeted = request.clone();
    retargeted.expected_stack_base = Some("other".into());
    let rejected = engine
        .rebase_pull_request_stack(retargeted)
        .await
        .unwrap_err();
    assert_eq!(rejected.params["reason"], "stack_changed");
    let mut reordered = request.clone();
    reordered.expected_stack_heads.reverse();
    let rejected = engine
        .rebase_pull_request_stack(reordered)
        .await
        .unwrap_err();
    assert_eq!(rejected.params["reason"], "stack_changed");
    let mut outdated = request.clone();
    outdated.expected_stack_heads[0].head_sha = "a".repeat(40);
    let rejected = engine
        .rebase_pull_request_stack(outdated)
        .await
        .unwrap_err();
    assert_eq!(rejected.params["reason"], "stack_changed");
    assert_eq!(
        git(
            &checkout.bare,
            &["--git-dir=.", "rev-parse", "fix/parser-base"]
        )
        .await,
        checkout.lower
    );

    fs::write(checkout.root.join("main.txt"), "unsaved local change").unwrap();
    assert_eq!(
        engine
            .rebase_pull_request_stack(request.clone())
            .await
            .unwrap(),
        2
    );
    let lower = git(
        &checkout.bare,
        &["--git-dir=.", "rev-parse", "fix/parser-base"],
    )
    .await;
    let upper = git(&checkout.bare, &["--git-dir=.", "rev-parse", "fix/parser"]).await;
    assert_ne!(lower, checkout.lower);
    assert_ne!(upper, checkout.upper);
    assert_eq!(
        git(&checkout.bare, &["--git-dir=.", "rev-parse", "fix/parser^"]).await,
        lower
    );
    assert_eq!(
        git(
            &checkout.bare,
            &["--git-dir=.", "rev-parse", "fix/parser-base^"]
        )
        .await,
        checkout.base
    );
    assert_eq!(
        git(&checkout.root, &["rev-parse", "HEAD"]).await,
        checkout.base
    );
    assert_eq!(
        fs::read_to_string(checkout.root.join("main.txt")).unwrap(),
        "unsaved local change"
    );
    let rejected = engine.rebase_pull_request_stack(request).await.unwrap_err();
    assert_eq!(rejected.params["reason"], "stack_changed");
}

#[tokio::test]
async fn native_stack_conflict_reports_the_pushed_lower_layer() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, engine, checkout, request) = seeded_stack(true, temp.path()).await;
    let error = engine.rebase_pull_request_stack(request).await.unwrap_err();
    assert_eq!(error.params["reason"], "stack_conflict");
    assert_eq!(error.params["completed"], 1);
    assert_eq!(error.params["number"], 1);
    assert_ne!(
        git(
            &checkout.bare,
            &["--git-dir=.", "rev-parse", "fix/parser-base"]
        )
        .await,
        checkout.lower
    );
    assert_eq!(
        git(&checkout.bare, &["--git-dir=.", "rev-parse", "fix/parser"]).await,
        checkout.upper
    );
}
