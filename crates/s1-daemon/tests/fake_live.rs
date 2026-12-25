mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::{NewMessage, NewThread, Store};
use s1_protocol::checkpoint::CheckpointStatus;
use s1_protocol::error::ErrorCode;
use s1_protocol::event::{EnvEvent, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{
    ActionCode, ContextResetReason, DelegationStatus, Item, ItemBody, ItemStatus,
};
use s1_protocol::model::{PendingRequestKind, now_ms};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::platform::canonicalize;
use s1_protocol::task::{CompletionDelivery, DelegationMode, InteractionMode};
use tokio::sync::broadcast;

struct Harness {
    engine: Arc<Engine>,
    thread: ThreadId,
    temp: tempfile::TempDir,
}

impl Harness {
    async fn new(temp: tempfile::TempDir, workspace: &Path) -> Self {
        Self::with_launcher(temp, workspace, common::fake_launcher(Duration::ZERO)).await
    }

    async fn with_launcher(
        temp: tempfile::TempDir,
        workspace: &Path,
        launcher: Arc<s1_daemon::agent::launcher::Launcher>,
    ) -> Self {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let engine = Engine::new(store.clone(), launcher, "fake-live");
        engine.set_paths(DaemonPaths {
            home: temp.path().join("daemon"),
            ..Default::default()
        });
        engine.refresh_agents().await;
        engine.start_mcp().await.unwrap();
        let project = store
            .create_project(workspace.to_str().unwrap(), "Fake sandbox", None, now_ms())
            .unwrap();
        let thread = store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "Parent".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::ApprovalRequired,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap()
            .thread_id;
        Self {
            engine,
            thread,
            temp,
        }
    }

    async fn select(&self, model: &str) {
        self.engine
            .update_thread(&s1_protocol::ops::ThreadUpdateParams {
                model_id: Some(model.to_owned()),
                ..s1_protocol::ops::ThreadUpdateParams::new(self.thread.clone())
            })
            .await
            .unwrap();
    }

    fn send(&self, prompt: &str) {
        self.engine
            .send_message(&self.thread, &ClientMsgId::new(), NewMessage::text(prompt))
            .unwrap();
    }

    async fn run(&self, model: &str) -> Vec<Item> {
        self.run_events(model).await.0
    }

    async fn run_events(&self, model: &str) -> (Vec<Item>, Usage, Vec<ThreadEvent>) {
        self.run_with(model, "Please run the selected scenario.")
            .await
    }

    async fn run_with(&self, model: &str, text: &str) -> (Vec<Item>, Usage, Vec<ThreadEvent>) {
        self.run_message(model, NewMessage::text(text)).await
    }

    async fn run_message(
        &self,
        model: &str,
        message: NewMessage,
    ) -> (Vec<Item>, Usage, Vec<ThreadEvent>) {
        let mut events = self.engine.hub().subscribe_thread(&self.thread);
        self.select(model).await;
        self.engine
            .send_message(&self.thread, &ClientMsgId::new(), message)
            .unwrap();
        let mut observed = Vec::new();
        let (turn, usage) = loop {
            if let Some((_, event)) = next(&mut events).await.thread_event() {
                if let ThreadEvent::TurnEnded { turn_id, usage, .. } = event {
                    break (turn_id, usage);
                }
                observed.push(event);
            }
        };
        let items = self
            .engine
            .store()
            .timeline(&self.thread)
            .unwrap()
            .into_iter()
            .filter(|item| item.turn_id == turn)
            .collect();
        (items, usage, observed)
    }

    async fn until<T>(&self, mut read: impl FnMut() -> Option<T>) -> T {
        let mut notifications = self.engine.notices().subscribe();
        loop {
            if let Some(result) = read() {
                return result;
            }
            tokio::time::timeout(Duration::from_secs(10), notifications.changed())
                .await
                .unwrap()
                .unwrap();
        }
    }
}

async fn next(
    events: &mut broadcast::Receiver<s1_protocol::rpc::EventFrame>,
) -> s1_protocol::rpc::EventFrame {
    tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap()
}

#[cfg(unix)]
fn sandbox() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new("../../scripts/sandbox-repo.sh")
        .arg(temp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = PathBuf::from(String::from_utf8(output.stdout).unwrap().trim());
    (temp, path)
}

#[cfg(windows)]
fn copy_tree(src: &Path, dst: &Path) {
    if src.is_dir() {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            copy_tree(&entry.path(), &dst.join(entry.file_name()));
        }
    } else if src.file_name().and_then(|name| name.to_str()) != Some("crlf.env")
        && let Ok(text) = std::fs::read_to_string(src)
    {
        std::fs::write(dst, text.replace("\r\n", "\n")).unwrap();
    } else {
        std::fs::copy(src, dst).unwrap();
    }
}

#[cfg(windows)]
fn sandbox() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("s1sandbox");
    let origin = root.join("origin.git");
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let sandbox_git = |args: &[&str]| {
        let output = Command::new("git")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .args([
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=NUL",
                "-c",
                "user.name=S1 Fake Agent",
                "-c",
                "user.email=fake@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let origin_str = origin.to_str().unwrap();
    let repo_str = repo.to_str().unwrap();
    sandbox_git(&[
        "init",
        "--quiet",
        "--bare",
        "--initial-branch=main",
        "--template=",
        origin_str,
    ]);
    sandbox_git(&[
        "init",
        "--quiet",
        "--initial-branch=main",
        "--template=",
        repo_str,
    ]);
    let fixtures = Path::new("../../scripts/sandbox-project");
    for entry in [
        ".gitignore",
        "Cargo.toml",
        "README.md",
        "app",
        "docs",
        "fixture",
        "src",
        "tests",
        "tools",
    ] {
        copy_tree(&fixtures.join(entry), &repo.join(entry));
    }
    std::fs::write(repo.join(".s1-fake-sandbox"), "s1-fake-sandbox-v1\n").unwrap();
    std::fs::write(repo.join("fixture/modify.txt"), "Original text\n").unwrap();
    std::fs::write(repo.join("fixture/delete.txt"), "Delete this\n").unwrap();
    std::fs::write(repo.join("fixture/before.txt"), "Rename this\n").unwrap();
    sandbox_git(&["-C", repo_str, "config", "core.autocrlf", "false"]);
    sandbox_git(&["-C", repo_str, "config", "core.hooksPath", "NUL"]);
    sandbox_git(&["-C", repo_str, "config", "core.fsmonitor", "false"]);
    sandbox_git(&["-C", repo_str, "add", "--", "."]);
    sandbox_git(&[
        "-C",
        repo_str,
        "commit",
        "--quiet",
        "-m",
        "Initialize fake sandbox",
    ]);
    sandbox_git(&["-C", repo_str, "branch", "alternate"]);
    sandbox_git(&["-C", repo_str, "remote", "add", "origin", origin_str]);
    sandbox_git(&[
        "-C",
        repo_str,
        "push",
        "--quiet",
        "origin",
        "main",
        "alternate",
    ]);
    (temp, repo)
}

async fn github_fixture(temp: &Path) -> (tokio::process::Child, PathBuf, String) {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, BufReader};

    let state = temp.join("github.json");
    std::fs::copy("../../scripts/fixtures/fake-github/state.json", &state).unwrap();
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut server = tokio::process::Command::new(python)
        .arg("../../scripts/fake-github.py")
        .arg(&state)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(server.stdout.take().unwrap()).lines();
    let origin = tokio::time::timeout(Duration::from_secs(30), stdout.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    (server, state, origin)
}

fn git(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn exit_code(items: &[Item]) -> Option<i32> {
    items.iter().find_map(|item| match item.body {
        ItemBody::ExecCommand { exit_code, .. } => exit_code,
        _ => None,
    })
}

#[tokio::test]
async fn project_summary_identifies_the_checkout_remote() {
    use s1_protocol::Request;
    use s1_protocol::ops::{ProjectCreate, ProjectCreateParams};

    let (temp, repo) = sandbox();
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "origin",
            "git@GitHub.com:Octo/Fork.git",
        ],
    );
    git(
        &repo,
        &[
            "remote",
            "add",
            "upstream",
            "https://github.com/Octo/Parent.git",
        ],
    );
    let nested = repo.join("nested");
    std::fs::create_dir(&nested).unwrap();
    let h = Harness::new(temp, &repo).await;
    let request = Request::new::<ProjectCreate>(
        "create",
        &ProjectCreateParams {
            workspace_root: nested.to_str().unwrap().to_owned(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        },
    )
    .unwrap();
    let project = h.engine.handle(&request).await.unwrap();
    assert_eq!(
        project["repository_identity"]["canonical_key"],
        "github.com/octo/parent"
    );
    assert_eq!(
        project["repository_identity"]["origin_key"],
        "github.com/octo/fork"
    );
    let workspace = project["workspace_root"].as_str().unwrap();
    assert_eq!(
        project["repository_identity"]["root_path"],
        Path::new(workspace).parent().unwrap().to_str().unwrap()
    );

    git(&repo, &["remote", "remove", "upstream"]);
    git(&repo, &["remote", "remove", "origin"]);
    let snapshot = h
        .engine
        .env_snapshot(h.engine.hub().env_seq())
        .await
        .unwrap();
    assert!(
        snapshot
            .projects
            .iter()
            .all(|project| project.repository_identity.is_none())
    );
}

#[cfg(unix)]
#[tokio::test]
async fn new_project_keeps_the_scaffold_when_git_rejects_the_initial_commit() {
    use s1_protocol::Request;
    use s1_protocol::ops::{
        ProjectCreateNew, ProjectCreateNewParams, ProjectCreateNewResult, SettingsUpdate,
    };
    use s1_protocol::settings::SettingsUpdateParams;

    let (temp, repo) = sandbox();
    s1_provider::testing::install_script(
        temp.path(),
        "git",
        "#!/bin/sh\nif [ \"$3\" = commit ]; then\n  printf 'error: gpg failed to sign the data\\n' >&2\n  exit 128\nfi\nPATH=\"${PATH#*:}\" exec git \"$@\"\n",
    );
    let path = format!(
        "{}:{}",
        temp.path().display(),
        std::env::var("PATH").unwrap()
    );
    let launcher = common::fake_launcher_with_env(Duration::ZERO, [("PATH".into(), path)].into());
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let base = h.temp.path().join("configured-projects");
    let update = Request::new::<SettingsUpdate>(
        "project-base",
        &SettingsUpdateParams {
            add_project_base_directory: Some(base.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    h.engine.handle(&update).await.unwrap();
    let request = Request::new::<ProjectCreateNew>(
        "create",
        &ProjectCreateNewParams {
            name: "Café & Crème".into(),
            path: None,
            tracked_folders: Vec::new(),
        },
    )
    .unwrap();
    let first: ProjectCreateNewResult =
        serde_json::from_value(h.engine.handle(&request).await.unwrap()).unwrap();
    let second: ProjectCreateNewResult =
        serde_json::from_value(h.engine.handle(&request).await.unwrap()).unwrap();
    let root = Path::new(&first.workspace_root);
    assert_eq!(root, canonicalize(&base).unwrap().join("cafe-creme"));
    assert!(second.workspace_root.ends_with("/cafe-creme-2"));
    assert!(root.join(".git").is_dir());
    assert!(root.join("assets/icon.svg").is_file());
    assert!(
        std::fs::read_to_string(root.join("README.md"))
            .unwrap()
            .contains("# Café & Crème")
    );
    assert_eq!(
        first.commit_error.unwrap().params["stderr"],
        "error: gpg failed to sign the data\n"
    );
    assert_eq!(
        h.engine
            .store()
            .project(&first.project_id)
            .unwrap()
            .workspace_root,
        first.workspace_root
    );
}

#[cfg(unix)]
#[tokio::test]
async fn new_project_gets_its_first_commit_on_a_machine_without_a_git_identity() {
    use s1_protocol::Request;
    use s1_protocol::ops::{ProjectCreateNew, ProjectCreateNewParams, ProjectCreateNewResult};

    let (temp, repo) = sandbox();
    s1_provider::testing::install_script(
        temp.path(),
        "git",
        "#!/bin/sh\ncase \"$GIT_AUTHOR_NAME $* \" in\n  s1code\\ *) ;;\n  *' commit '*) printf 'Author identity unknown\\n' >&2; exit 128 ;;\nesac\nPATH=\"${PATH#*:}\" exec git \"$@\"\n",
    );
    let path = format!(
        "{}:{}",
        temp.path().display(),
        std::env::var("PATH").unwrap()
    );
    let launcher = common::fake_launcher_with_env(Duration::ZERO, [("PATH".into(), path)].into());
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let request = Request::new::<ProjectCreateNew>(
        "create",
        &ProjectCreateNewParams {
            name: "First project".into(),
            path: Some(h.temp.path().join("first-project").display().to_string()),
            tracked_folders: Vec::new(),
        },
    )
    .unwrap();
    let created: ProjectCreateNewResult =
        serde_json::from_value(h.engine.handle(&request).await.unwrap()).unwrap();
    assert_eq!(created.commit_error, None);
    assert_eq!(
        git(
            Path::new(&created.workspace_root),
            &["log", "-1", "--format=%an <%ae>|%s"]
        )
        .trim(),
        "s1code <s1code@users.noreply.github.com>|Initial commit"
    );

    std::fs::write(Path::new(&created.workspace_root).join("page.html"), "hi\n").unwrap();
    let commit = Request {
        id: "commit".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "no-identity", "cwd": created.workspace_root, "action": "commit",
            "commitMessage": "Add the page", "confirmDefault": true
        }),
    };
    let error = h.engine.handle(&commit).await.unwrap_err();
    assert_eq!(error.params["reason"], "identity_missing");
}

#[tokio::test]
async fn new_project_claims_an_exact_path_only_once() {
    use s1_protocol::Request;
    use s1_protocol::ops::{ProjectCreateNew, ProjectCreateNewParams, ProjectCreateNewResult};

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let root = h.temp.path().join("An Exact Folder");
    std::fs::create_dir(&root).unwrap();
    let request = Request::new::<ProjectCreateNew>(
        "create-at",
        &ProjectCreateNewParams {
            name: "Different name".into(),
            path: Some(root.display().to_string()),
            tracked_folders: Vec::new(),
        },
    )
    .unwrap();
    let (first, second) = tokio::join!(h.engine.handle(&request), h.engine.handle(&request));
    let (created, failure) = match (first, second) {
        (Ok(created), Err(failure)) | (Err(failure), Ok(created)) => (created, failure),
        outcomes => panic!("expected one project and one error: {outcomes:?}"),
    };
    let created: ProjectCreateNewResult = serde_json::from_value(created).unwrap();
    assert_eq!(
        Path::new(&created.workspace_root),
        canonicalize(&root).unwrap()
    );
    assert_eq!(failure.params["reason"], "clone_destination_not_empty");
    assert!(root.join("README.md").is_file());
    assert!(root.join("assets/icon.svg").is_file());
    assert!(root.join(".git").is_dir());
}

#[cfg(feature = "fake-agent")]
#[tokio::test]
async fn publishing_an_unborn_branch_creates_a_private_repo_and_adds_its_remote() {
    use s1_protocol::Request;
    use s1_protocol::ops::{SourceControlLookupRepository, SourceControlPublishRepository};
    use s1_protocol::source_control::{
        SourceControlProviderKind, SourceControlPublishRepositoryInput,
        SourceControlPublishRepositoryResult, SourceControlPublishStatus,
        SourceControlRepositoryLookupInput, SourceControlRepositoryVisibility,
    };
    let (temp, repo) = sandbox();
    let (_server, state, origin) = github_fixture(temp.path()).await;
    let empty = temp.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    git(&empty, &["init", "--initial-branch=main"]);
    git(&empty, &["remote", "add", "origin", repo.to_str().unwrap()]);
    let launcher = common::fake_launcher_with_env(
        Duration::ZERO,
        [("S1_FAKE_GITHUB_URL".into(), origin)].into(),
    );
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let provider = SourceControlProviderKind::GitHub;
    let lookup = Request::new::<SourceControlLookupRepository>(
        "lookup",
        &SourceControlRepositoryLookupInput {
            provider,
            repository: "s1-test/demo".into(),
            cwd: None,
        },
    )
    .unwrap();
    let found = h.engine.handle(&lookup).await.unwrap();
    assert_eq!(found["sshUrl"], "git@github.com:s1-test/demo.git");
    let request = Request::new::<SourceControlPublishRepository>(
        "publish",
        &SourceControlPublishRepositoryInput {
            cwd: empty.to_str().unwrap().to_owned(),
            provider,
            repository: "team/parser".into(),
            visibility: SourceControlRepositoryVisibility::Private,
            remote_name: None,
            protocol: None,
        },
    )
    .unwrap();
    let published: SourceControlPublishRepositoryResult =
        serde_json::from_value(h.engine.handle(&request).await.unwrap()).unwrap();
    assert_eq!(published.status, SourceControlPublishStatus::RemoteAdded);
    assert_eq!(published.branch, "main");
    assert_ne!(published.remote_name, "origin");
    assert_eq!(
        git(
            &empty,
            &[
                "config",
                "--get",
                &format!("remote.{}.url", published.remote_name)
            ]
        )
        .trim(),
        "git@github.com:team/parser.git"
    );
    assert_eq!(
        git(&empty, &["remote", "get-url", "origin"]).trim(),
        repo.to_str().unwrap()
    );
    let fixture: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state).unwrap()).unwrap();
    assert_eq!(
        fixture["values"]["repositories"]["team/parser"]["private"],
        true
    );
}

#[cfg(feature = "fake-agent")]
#[cfg(unix)]
#[tokio::test]
async fn mcp_project_clone_resolves_github_and_leaves_registration_to_project_create() {
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::{ProjectId, TurnId};
    use s1_protocol::ops::ThreadUpdateParams;
    use serde_json::{Value, json};
    use std::os::unix::fs::symlink;

    let (temp, repo) = sandbox();
    let (_server, _, forge) = github_fixture(temp.path()).await;
    let remote = git(&repo, &["remote", "get-url", "origin"]);
    symlink(remote.trim(), temp.path().join("clone-origin.git")).unwrap();
    s1_provider::testing::install_script(
        temp.path(),
        "git",
        concat!(
            "#!/bin/sh\n",
            "wrapper=$(dirname \"$0\")\n",
            "PATH=\"${PATH#*:}\" exec git -c \"url.file://$wrapper/clone-origin.git.insteadOf=https://github.com/s1-test/demo\" \"$@\"\n",
        ),
    );
    let path = format!(
        "{}:{}",
        temp.path().display(),
        std::env::var("PATH").unwrap()
    );
    let destination = temp.path().join("checkout");
    let failed = temp.path().join("failed");
    let missing = temp.path().join("missing");
    let launcher = common::fake_launcher_with_env(
        Duration::ZERO,
        [("S1_FAKE_GITHUB_URL".into(), forge), ("PATH".into(), path)].into(),
    );
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let token = h
        .engine
        .mcp()
        .registry
        .issue(&h.thread, "fake", false, BTreeSet::new())
        .1;
    let endpoint = h.engine.mcp().endpoint().unwrap();
    let client = reqwest::Client::new();
    let rpc = |method: &'static str, params: Value| {
        let request = client
            .post(endpoint)
            .bearer_auth(&token)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        async move {
            request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let list = rpc("tools/list", json!({})).await;
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "s1_project_clone"));
    assert!(tools.iter().any(|tool| tool["name"] == "s1_project_create"));
    h.engine
        .store()
        .start_turn(&h.thread, &TurnId::new(), TurnTrigger::User, now_ms())
        .unwrap();
    let call =
        |name: &'static str, args: Value| rpc("tools/call", json!({"name":name,"arguments":args}));
    let denied = call(
        "s1_project_clone",
        json!({"remoteUrl":remote.trim(),"destinationPath":destination}),
    )
    .await;
    assert_eq!(denied["result"]["isError"], true, "{denied}");
    assert!(
        denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("capability_denied")
    );
    assert!(!destination.exists());
    let mut mode = ThreadUpdateParams::new(h.thread.clone());
    mode.permission_mode = Some(PermissionMode::FullAccess);
    h.engine.update_thread(&mode).await.unwrap();
    let clone = |args: Value| call("s1_project_clone", args);
    let rejected = clone(json!({"remoteUrl":missing,"destinationPath":failed})).await;
    assert_eq!(rejected["result"]["isError"], true, "{rejected}");
    assert_eq!(h.engine.env_snapshot(0).await.unwrap().projects.len(), 1);

    let mut events = h.engine.hub().subscribe_env();
    let cloned = clone(json!({
        "provider":"github", "repository":"s1-test/demo", "destinationPath":destination, "protocol":"https"
    })).await;
    let result = &cloned["result"]["structuredContent"];
    assert_eq!(
        result["repository"]["nameWithOwner"], "s1-test/demo",
        "{cloned}"
    );
    assert_eq!(result["remoteUrl"], "https://github.com/s1-test/demo");
    assert!(result.get("projectId").is_none());
    assert!(destination.join(".git").is_dir());
    assert_eq!(h.engine.env_snapshot(0).await.unwrap().projects.len(), 1);

    let created = call(
        "s1_project_create",
        json!({"title":"checkout","workspaceRoot":result["cwd"]}),
    )
    .await;
    let project = &created["result"]["structuredContent"];
    let project_id = ProjectId::from_raw(project["id"].as_str().unwrap());
    assert_eq!(project["workspaceRoot"], result["cwd"], "{created}");
    let snapshot = h.engine.env_snapshot(0).await.unwrap();
    let checkout = snapshot
        .projects
        .iter()
        .find(|project| project.project_id == project_id)
        .unwrap();
    assert_eq!(
        checkout.repository_identity.as_ref().unwrap().canonical_key,
        "github.com/s1-test/demo"
    );
    loop {
        if let Some(EnvEvent::ProjectUpserted { project }) = next(&mut events).await.env_event()
            && project.project_id == project_id
        {
            break;
        }
    }
    let reused = clone(json!({"remoteUrl":remote.trim(),"destinationPath":destination})).await;
    assert_eq!(reused["result"]["isError"], true, "{reused}");
    assert_eq!(h.engine.env_snapshot(0).await.unwrap().projects.len(), 2);
}

#[cfg(feature = "fake-agent")]
#[cfg(unix)]
#[tokio::test]
async fn mcp_pull_request_push_requires_approval_when_hooks_are_present() {
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::TurnId;
    use serde_json::{Value, json};

    let (temp, repo) = sandbox();
    let (_server, state, origin) = github_fixture(temp.path()).await;
    git(&repo, &["remote", "set-head", "origin", "main"]);
    let original = git(&repo, &["remote", "get-url", "origin"]);
    let github = "https://github.com/s1-test/demo.git";
    git(&repo, &["remote", "set-url", "origin", github]);
    git(
        &repo,
        &[
            "config",
            &format!("url.{}.pushInsteadOf", original.trim()),
            github,
        ],
    );
    git(&repo, &["switch", "-c", "pr-test"]);
    git(
        &repo,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Update the parser",
        ],
    );
    git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
    let hooks = repo.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    s1_provider::testing::install_script(
        &hooks,
        "pre-push",
        "#!/bin/sh\nprintf 'ran\\n' >> .git/push-hook-ran\n",
    );
    let ran = repo.join(".git/push-hook-ran");
    let launcher = common::fake_launcher_with_env(
        Duration::ZERO,
        [("S1_FAKE_GITHUB_URL".into(), origin)].into(),
    );
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    h.engine
        .store()
        .start_turn(&h.thread, &TurnId::new(), TurnTrigger::User, now_ms())
        .unwrap();
    let token = h
        .engine
        .mcp()
        .registry
        .issue(&h.thread, "fake", false, BTreeSet::new())
        .1;
    let endpoint = h.engine.mcp().endpoint().unwrap();
    let client = reqwest::Client::new();
    let modern = "2026-07-28";
    let rpc = |version: &'static str, method: &'static str, mut params: Value| {
        if version == modern {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": modern,
                "io.modelcontextprotocol/clientCapabilities": {"elicitation":{"form":{}}},
            });
        }
        let req = client
            .post(endpoint)
            .bearer_auth(&token)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", version)
            .header("Mcp-Method", method)
            .header("Mcp-Name", params["name"].as_str().unwrap())
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        async move {
            let response = req.send().await.unwrap();
            let status = response.status();
            let body = response.text().await.unwrap();
            assert!(status.is_success(), "{status} {body}");
            let value: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("{body}"));
            assert!(value.get("error").is_none(), "{value}");
            value["result"].clone()
        }
    };
    let create = json!({"name":"pull_request_create","arguments":{"title":"Update the parser","body":"Details"}});
    let blocked = rpc("2025-06-18", "tools/call", create.clone()).await;
    assert_eq!(blocked["isError"], true, "{blocked}");
    let failure: Value =
        serde_json::from_str(blocked["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(failure["code"], "push_hook_approval_unavailable");
    assert!(failure["message"].as_str().unwrap().contains("cannot ask"));
    assert!(git(&repo, &["ls-remote", original.trim(), "refs/heads/pr-test"]).is_empty());
    let forge: Value = serde_json::from_str(&std::fs::read_to_string(&state).unwrap()).unwrap();
    assert!(forge["values"]["pull"].is_null());
    assert!(!ran.exists());
    let question = rpc(modern, "tools/call", create.clone()).await;
    assert_eq!(question["resultType"], "input_required", "{question}");
    assert_eq!(
        question["inputRequests"]["push-hooks"]["method"],
        "elicitation/create"
    );
    assert!(!ran.exists());
    let answer = |question: &Value, action: &str| {
        let mut request = create.clone();
        request["requestState"] = question["requestState"].clone();
        request["inputResponses"] =
            json!({"push-hooks":{"action": action, "content": {"approved": true}}});
        request
    };
    let denied = rpc(modern, "tools/call", answer(&question, "decline")).await;
    assert_eq!(denied["isError"], true);
    assert!(!ran.exists());
    let question = rpc(modern, "tools/call", create.clone()).await;
    let created = rpc(modern, "tools/call", answer(&question, "accept")).await;
    assert_eq!(created["structuredContent"]["created"], true, "{created}");
    assert_eq!(std::fs::read_to_string(&ran).unwrap(), "ran\n");
    let updated = rpc(
        modern,
        "tools/call",
        json!({"name":"pull_request_update","arguments":{"number":1,"title":"Refine the parser"}}),
    )
    .await;
    assert_eq!(updated["structuredContent"]["number"], 1, "{updated}");
    let forge: Value = serde_json::from_str(&std::fs::read_to_string(state).unwrap()).unwrap();
    assert_eq!(forge["values"]["pull"]["title"], "Refine the parser");
    git(
        &repo,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Follow up",
        ],
    );
    let remote_head = git(&repo, &["ls-remote", original.trim(), "refs/heads/pr-test"]);
    let blocked = rpc("2025-06-18", "tools/call", create).await;
    assert_eq!(blocked["isError"], true, "{blocked}");
    assert_eq!(
        git(&repo, &["ls-remote", original.trim(), "refs/heads/pr-test"]),
        remote_head
    );
    assert_eq!(std::fs::read_to_string(ran).unwrap(), "ran\n");
}

#[cfg(feature = "fake-agent")]
#[tokio::test]
async fn issue_tools_drive_the_bound_github_repository_and_keep_links_in_the_thread() {
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::TurnId;
    use serde_json::{Value, json};

    let (temp, repo) = sandbox();
    let (_server, _state, origin) = github_fixture(temp.path()).await;
    let launcher = common::fake_launcher_with_env(
        Duration::ZERO,
        [("S1_FAKE_GITHUB_URL".into(), origin)].into(),
    );
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let token = h
        .engine
        .mcp()
        .registry
        .issue(&h.thread, "fake", false, BTreeSet::new())
        .1;
    let endpoint = h.engine.mcp().endpoint().unwrap();
    let client = reqwest::Client::new();
    let rpc = |method: &'static str, params: Value| {
        let mut request = client
            .post(endpoint)
            .bearer_auth(&token)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-11-25")
            .header("Mcp-Method", method);
        if let Some(name) = params["name"].as_str() {
            request = request.header("Mcp-Name", name);
        }
        async move {
            let response = request
                .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
                .send()
                .await
                .unwrap();
            assert!(response.status().is_success());
            let value: Value = response.json().await.unwrap();
            assert!(value.get("error").is_none(), "{value}");
            value["result"].clone()
        }
    };
    let names = |answer: Value| {
        answer["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>()
    };
    let plain = names(rpc("tools/list", json!({})).await);
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/s1-test/demo.git",
        ],
    );
    let github = names(rpc("tools/list", json!({})).await);
    for tool in [
        "list_issues",
        "read_issue",
        "create_issue",
        "comment_on_issue",
        "set_issue_state",
        "link_issue",
        "unlink_issue",
        "list_thread_issues",
    ] {
        assert!(!plain.contains(tool));
        assert!(github.contains(tool));
    }
    h.engine
        .store()
        .start_turn(&h.thread, &TurnId::new(), TurnTrigger::User, now_ms())
        .unwrap();

    let call = |name: &'static str, arguments| {
        rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    };
    let created = call(
        "create_issue",
        json!({
            "title":"Reject empty keys", "body":"Reproduced in the parser",
            "labels":["bug"], "assignees":["s1-test"],
        }),
    )
    .await;
    assert_eq!(
        created["structuredContent"]["displayKey"], "#3",
        "{created}"
    );
    let url = created["structuredContent"]["url"].as_str().unwrap();
    let linked = call("link_issue", json!({"key":"3"})).await;
    assert_eq!(
        linked["structuredContent"]["alreadyLinked"], false,
        "{linked}"
    );
    let duplicate = call("link_issue", json!({"url": url})).await;
    assert_eq!(
        duplicate["structuredContent"]["alreadyLinked"], true,
        "{duplicate}"
    );
    let listed = call("list_thread_issues", json!({})).await;
    assert_eq!(
        listed["structuredContent"]["issues"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(listed["structuredContent"]["issues"][0]["source"], "agent");

    let first = call("list_issues", json!({"limit":1})).await;
    assert_eq!(
        first["structuredContent"]["issues"][0]["url"], url,
        "{first}"
    );
    let second = call(
        "list_issues",
        json!({"limit":1,"cursors":first["structuredContent"]["nextCursors"]}),
    )
    .await;
    assert_eq!(
        second["structuredContent"]["issues"][0]["displayKey"], "#2",
        "{second}"
    );
    let comment = call(
        "comment_on_issue",
        json!({"key":"3", "body":"Added a failing test."}),
    )
    .await;
    assert_eq!(comment["structuredContent"]["key"], "3", "{comment}");
    assert!(comment["structuredContent"].get("url").is_none());
    let invalid = call(
        "comment_on_issue",
        json!({"key":"1", "body":"This is a pull request number."}),
    )
    .await;
    assert_eq!(
        invalid,
        json!({
            "isError": true,
            "content": [{"type": "text", "text": "GitHub resource was not found"}],
        })
    );
    let moved = call("set_issue_state", json!({"key":"3","state":"Not planned"})).await;
    assert_eq!(moved["structuredContent"]["key"], "3", "{moved}");
    let read = call("read_issue", json!({"url":url})).await;
    let detail = &read["structuredContent"];
    assert_eq!(
        detail["state"],
        json!({"category":"closed","name":"Not planned","closeReason":"not-planned"}),
        "{read}"
    );
    assert_eq!(detail["comments"][0]["body"], "Added a failing test.");
    assert_eq!(detail["labels"], json!(["bug"]));
    assert_eq!(detail["assignees"], json!(["s1-test"]));
    assert!(detail["comments"][0].get("created_at").is_none());
    assert!(detail["comments"][0]["createdAt"].is_string());
    let refused = call("set_issue_state", json!({"url":url,"state":"Completed"})).await;
    assert_eq!(
        refused,
        json!({
            "isError": true,
            "content": [{"type": "text", "text": "GitHub cannot change why a closed issue was closed. Reopen it, then close it again."}],
        })
    );

    let unlinked = call("unlink_issue", json!({"url":url})).await;
    assert_eq!(unlinked["structuredContent"]["wasLinked"], true);
    let unlinked = call("unlink_issue", json!({"key":"3"})).await;
    assert_eq!(unlinked["structuredContent"]["wasLinked"], false);
    assert!(
        h.engine
            .store()
            .thread(&h.thread)
            .unwrap()
            .issues
            .is_empty()
    );
    let read = call("read_issue", json!({"key":"3"})).await;
    assert_eq!(read["structuredContent"]["state"]["name"], "Not planned");
}

#[tokio::test]
async fn sandbox_github_commands_and_models_drive_the_same_fixture() {
    let (temp, repo) = sandbox();
    let (mut server, state, origin) = github_fixture(temp.path()).await;
    let launcher = common::fake_launcher_with_env(
        Duration::ZERO,
        [("S1_FAKE_GITHUB_URL".into(), origin)].into(),
    );
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let read = || {
        serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&state).unwrap())
            .unwrap()
    };

    assert_eq!(exit_code(&h.run("git-switch").await), Some(0));
    let mut env = h.engine.hub().subscribe_env();
    let (items, ..) = h.run_with("pr-open", "Open the sample pull request.").await;
    assert_eq!(exit_code(&items), Some(0));
    let status = loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut env).await.env_event()
            && thread.thread_id == h.thread
            && let Some(pr) = thread.git_status.and_then(|status| status.pr)
        {
            break pr;
        }
    };
    assert_eq!(status.head_ref, "alternate");
    assert_eq!(
        status.state,
        s1_protocol::pull_request::PullRequestState::Open
    );
    let opened = read();
    assert_eq!(
        opened["values"]["pull"]["head"]["sha"],
        git(&repo, &["rev-parse", "HEAD"]).trim()
    );
    assert_eq!(exit_code(&h.run_with("parser", "/pr").await.0), Some(0));
    assert_eq!(read(), opened);

    for (command, conclusion) in [("/ci fail", "failure"), ("/ci pass", "success")] {
        assert_eq!(exit_code(&h.run_with("parser", command).await.0), Some(0));
        assert_eq!(read()["values"]["conclusion"], conclusion);
    }
    assert_eq!(
        exit_code(&h.run_with("pr-failed", "把检查切换到失败。").await.0),
        Some(0)
    );
    assert_eq!(read()["values"]["conclusion"], "failure");
    assert_eq!(exit_code(&h.run_with("parser", "/review").await.0), Some(0));
    assert_eq!(read()["values"]["reviews"][0]["id"], "PRR_1");

    #[cfg(feature = "fake-agent")]
    {
        let before_issue = read();
        let previous_remote = git(&repo, &["remote", "get-url", "origin"]);
        git(
            &repo,
            &[
                "remote",
                "set-url",
                "origin",
                "https://github.com/s1-test/demo.git",
            ],
        );
        let (items, ..) = h.run_with("parser", "/issue").await;
        git(
            &repo,
            &["remote", "set-url", "origin", previous_remote.trim()],
        );
        assert_eq!(exit_code(&items), Some(0));
        assert!(
            serde_json::to_string(&items)
                .unwrap()
                .contains("https://github.com/s1-test/demo/issues/2")
        );
        assert_eq!(read(), before_issue);
        let thread = h.engine.store().thread(&h.thread).unwrap();
        assert_eq!(thread.issues.len(), 1);
        assert_eq!(
            thread.issues[0].url,
            "https://github.com/s1-test/demo/issues/2"
        );
    }
    assert_eq!(exit_code(&h.run_with("parser", "/merge").await.0), Some(0));
    assert_eq!(read()["values"]["pull"]["merged"], true);
    assert_eq!(
        exit_code(&h.run_with("pr-merged", "查看已合并的测试 PR。").await.0),
        Some(0)
    );
    assert_eq!(exit_code(&h.run("pr-open").await), Some(0));
    assert_eq!(read()["values"]["pull"]["state"], "open");

    let before_unmarked = read();
    std::fs::remove_file(repo.join(".s1-fake-sandbox")).unwrap();
    let (items, ..) = h.run_with("parser", "/review").await;
    assert_eq!(exit_code(&items), None);
    assert_eq!(read(), before_unmarked);
    assert!(
        !std::fs::read_to_string(&state)
            .unwrap()
            .contains("s1-test-github-token")
    );
    server.kill().await.unwrap();
}

fn assert_git_status(h: &Harness, dirty_files: u32) {
    let threads = h.engine.store().threads().unwrap();
    let status = threads
        .iter()
        .find(|thread| thread.thread_id == h.thread)
        .unwrap()
        .git_status
        .as_ref()
        .unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.dirty_files, dirty_files);
}

#[tokio::test]
async fn checkpoint_turns_change_tracked_untracked_deleted_and_ignored_files() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let fixture = repo.join("fixture");
    for turn in 1..=3 {
        assert_eq!(exit_code(&h.run("checkpoint").await), Some(0));
        assert_eq!(
            std::fs::read_to_string(fixture.join("modify.txt")).unwrap(),
            format!("Checkpoint turn {turn}\n")
        );
        assert_eq!(
            std::fs::read_to_string(fixture.join(format!("turn-{turn}.txt"))).unwrap(),
            format!("Written in turn {turn}\n")
        );
        assert!(!fixture.join(format!("turn-{}.txt", turn - 1)).exists());
        assert_eq!(
            std::fs::read_to_string(repo.join("target/checkpoint.log")).unwrap(),
            format!("Ignored output from turn {turn}\n")
        );
        assert_eq!(
            git(&repo, &["status", "--porcelain", "--untracked-files=all"]),
            format!(" D fixture/delete.txt\n M fixture/modify.txt\n?? fixture/turn-{turn}.txt\n")
        );
        assert_git_status(&h, 3);
    }
}

#[tokio::test]
async fn checkpoint_turns_record_per_turn_files_from_hidden_refs() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut changes = h.engine.checkpoints().subscribe();
    for _ in 0..2 {
        h.run("checkpoint").await;
    }
    let saved = loop {
        let saved = h.engine.store().checkpoints(&h.thread).unwrap();
        if saved.len() == 3 {
            break saved;
        }
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    };
    let files: Vec<(u32, Vec<&str>)> = saved
        .iter()
        .map(|checkpoint| {
            assert_eq!(checkpoint.status, CheckpointStatus::Ready);
            (
                checkpoint.ordinal,
                checkpoint
                    .files
                    .iter()
                    .map(|file| file.path.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            (0, vec![]),
            (
                1,
                vec![
                    "fixture/delete.txt",
                    "fixture/modify.txt",
                    "fixture/turn-1.txt"
                ]
            ),
            (
                2,
                vec![
                    "fixture/modify.txt",
                    "fixture/turn-1.txt",
                    "fixture/turn-2.txt"
                ]
            ),
        ]
    );
    let refs = git(
        &repo,
        &["for-each-ref", "--format=%(refname)", "refs/s1/checkpoints"],
    );
    assert_eq!(refs.lines().count(), 3);
    assert_eq!(
        git(&repo, &["status", "--porcelain", "--untracked-files=all"]),
        " D fixture/delete.txt\n M fixture/modify.txt\n?? fixture/turn-2.txt\n"
    );
    assert_eq!(git(&repo, &["stash", "list"]), "");

    let backup = format!("refs/s1/checkpoints/{}/backup/kept", h.thread.as_str());
    git(&repo, &["update-ref", &backup, "HEAD"]);
    let request = s1_protocol::rpc::Request::new::<s1_protocol::ops::ThreadDelete>(
        "delete",
        &s1_protocol::ops::ThreadRef {
            thread_id: h.thread.clone(),
        },
    )
    .unwrap();
    let mut changes = h.engine.checkpoints().subscribe();
    changes.mark_unchanged();
    h.engine.handle(&request).await.unwrap();
    while !h.engine.store().checkpoint_cleanups().unwrap().is_empty() {
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    }
    let refs = git(
        &repo,
        &["for-each-ref", "--format=%(refname)", "refs/s1/checkpoints"],
    );
    assert_eq!(refs, format!("{backup}\n"));
}

#[tokio::test]
async fn turn_and_thread_diffs_read_the_checkpoint_refs() {
    use s1_protocol::ops::GitDiffGet;
    use s1_protocol::rpc::Request;
    use s1_protocol::workbench::{DiffScope, GitDiff, GitDiffParams};
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut changes = h.engine.checkpoints().subscribe();
    for _ in 0..2 {
        h.run("checkpoint").await;
    }
    while h.engine.store().checkpoints(&h.thread).unwrap().len() < 3 {
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    }
    let turns: Vec<_> = h
        .engine
        .store()
        .checkpoints(&h.thread)
        .unwrap()
        .into_iter()
        .filter_map(|checkpoint| checkpoint.turn_id)
        .collect();
    let diff = |scope, turn_id| {
        let request = Request::new::<GitDiffGet>(
            "diff",
            &GitDiffParams {
                thread_id: h.thread.clone(),
                scope,
                base: None,
                commit: None,
                ignore_whitespace: false,
                stat_only: false,
                path: None,
                turn_id,
            },
        )
        .unwrap();
        let engine = h.engine.clone();
        async move {
            engine
                .handle(&request)
                .await
                .map(|value| serde_json::from_value::<GitDiff>(value).unwrap())
        }
    };
    let paths = |diff: &GitDiff| -> Vec<(String, u32, u32)> {
        diff.files
            .iter()
            .map(|file| (file.path.clone(), file.additions, file.deletions))
            .collect()
    };
    let first = diff(DiffScope::Turn, Some(turns[0].clone())).await.unwrap();
    assert_eq!(
        paths(&first),
        [
            ("fixture/delete.txt".to_owned(), 0, 1),
            ("fixture/modify.txt".to_owned(), 1, 1),
            ("fixture/turn-1.txt".to_owned(), 1, 0),
        ]
    );
    assert!(first.patch.contains("+Checkpoint turn 1"));
    let latest = diff(DiffScope::Turn, None).await.unwrap();
    assert!(latest.patch.contains("+Checkpoint turn 2"));
    assert!(latest.patch.contains("-Checkpoint turn 1"));
    let whole = diff(DiffScope::Thread, None).await.unwrap();
    assert_eq!(
        paths(&whole),
        [
            ("fixture/delete.txt".to_owned(), 0, 1),
            ("fixture/modify.txt".to_owned(), 1, 1),
            ("fixture/turn-2.txt".to_owned(), 1, 0),
        ]
    );
    assert!(!whole.patch.contains("checkpoint.log"));
    let missing = diff(
        DiffScope::Turn,
        Some(s1_protocol::ids::TurnId::from_raw("trn_missing")),
    )
    .await
    .unwrap_err();
    assert_eq!(missing.code, s1_protocol::ErrorCode::NotFound);
    let replayed: Vec<_> = h
        .engine
        .store()
        .events_after(&h.thread, 0, 1000)
        .unwrap()
        .into_iter()
        .filter_map(|(_, event)| match event {
            ThreadEvent::Checkpoint { checkpoint } => Some(checkpoint.ordinal),
            _ => None,
        })
        .collect();
    assert_eq!(replayed, [0, 1, 2]);
    git(
        &repo,
        &[
            "update-ref",
            "-d",
            &format!("refs/s1/checkpoints/{}/ordinal/1", h.thread.as_str()),
        ],
    );
    let gone = diff(DiffScope::Turn, None).await.unwrap_err();
    assert_eq!(gone.code, s1_protocol::ErrorCode::NotFound);
}

async fn roll_back(
    h: &Harness,
    turn_id: &s1_protocol::ids::TurnId,
    restore_files: bool,
) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, s1_protocol::RpcError> {
    let request = s1_protocol::rpc::Request::new::<s1_protocol::ops::CheckpointRollback>(
        "rollback",
        &s1_protocol::checkpoint::CheckpointRollbackParams {
            thread_id: h.thread.clone(),
            turn_id: turn_id.clone(),
            restore_files,
        },
    )
    .unwrap();
    h.engine
        .handle(&request)
        .await
        .map(|value| serde_json::from_value(value).unwrap())
}

async fn settled_checkpoints(h: &Harness, count: usize) {
    let mut changes = h.engine.checkpoints().subscribe();
    while h.engine.store().checkpoints(&h.thread).unwrap().len() < count {
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn rolling_back_rewinds_the_conversation_and_restores_an_isolated_worktree() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.engine
        .store()
        .set_worktree(&h.thread, repo.to_str().unwrap(), None)
        .unwrap();
    for _ in 0..3 {
        h.run("checkpoint").await;
    }
    settled_checkpoints(&h, 4).await;
    let turns = h.engine.store().live_turns(&h.thread).unwrap();
    let project = h.engine.store().thread(&h.thread).unwrap().project_id;
    let neighbour = h
        .engine
        .store()
        .create_thread(
            NewThread {
                project_id: project,
                parent_thread_id: None,
                title: "Neighbour".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::ApprovalRequired,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
        .thread_id;
    let shared = roll_back(&h, &turns[1].turn_id, true).await.unwrap_err();
    assert_eq!(shared.params["reason"], "shared-workspace");
    h.engine.store().delete_thread(&neighbour).unwrap();
    let cursors: Vec<_> = turns
        .iter()
        .map(|turn| turn.native_turn_id.clone().unwrap())
        .collect();
    assert_eq!(cursors, ["fake-turn-1", "fake-turn-2", "fake-turn-3"]);
    let result = roll_back(&h, &turns[1].turn_id, true).await.unwrap();
    assert_eq!(
        result.prompt.as_deref(),
        Some("Please run the selected scenario.")
    );
    let read = |path: &str| std::fs::read_to_string(repo.join(path)).ok();
    assert_eq!(
        read("fixture/modify.txt").as_deref(),
        Some("Checkpoint turn 1\n")
    );
    assert!(read("fixture/turn-1.txt").is_some());
    assert!(read("fixture/turn-2.txt").is_none());
    assert!(read("fixture/turn-3.txt").is_none());
    assert_eq!(h.engine.store().live_turns(&h.thread).unwrap().len(), 1);
    let left: BTreeSet<_> = h
        .engine
        .store()
        .timeline(&h.thread)
        .unwrap()
        .into_iter()
        .map(|item| item.turn_id)
        .collect();
    assert_eq!(left, BTreeSet::from([turns[0].turn_id.clone()]));
    assert_eq!(
        h.engine.store().resume_at(&h.thread).unwrap().as_deref(),
        Some("fake-turn-1")
    );
    let refs = git(
        &repo,
        &["for-each-ref", "--format=%(refname)", "refs/s1/checkpoints"],
    );
    assert_eq!(refs.lines().count(), 2, "{refs}");
    let ordinals: Vec<u32> = h
        .engine
        .store()
        .checkpoints(&h.thread)
        .unwrap()
        .iter()
        .map(|checkpoint| checkpoint.ordinal)
        .collect();
    assert_eq!(ordinals, [0, 1]);

    h.run("checkpoint").await;
    settled_checkpoints(&h, 3).await;
    assert_eq!(
        read("fixture/modify.txt").as_deref(),
        Some("Checkpoint turn 2\n")
    );
    assert_eq!(h.engine.store().resume_at(&h.thread).unwrap(), None);
    let again = h.engine.store().live_turns(&h.thread).unwrap();
    assert_eq!(again.len(), 2);
    assert_eq!(again[1].native_turn_id.as_deref(), Some("fake-turn-2"));
    assert_eq!(
        h.engine
            .store()
            .checkpoint(&h.thread, 2)
            .unwrap()
            .unwrap()
            .turn_id,
        Some(again[1].turn_id.clone())
    );
}

#[tokio::test]
async fn rolling_back_to_the_first_message_starts_a_fresh_session_and_keeps_shared_files() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    for _ in 0..2 {
        h.run("checkpoint").await;
    }
    settled_checkpoints(&h, 3).await;
    let turns = h.engine.store().live_turns(&h.thread).unwrap();
    let shared = roll_back(&h, &turns[0].turn_id, true).await.unwrap_err();
    assert_eq!(shared.code, s1_protocol::ErrorCode::RollbackFailed);
    assert_eq!(shared.params["reason"], "shared-workspace");
    assert_eq!(h.engine.store().live_turns(&h.thread).unwrap().len(), 2);
    let invalid = roll_back(&h, &s1_protocol::ids::TurnId::from_raw("trn_gone"), false)
        .await
        .unwrap_err();
    assert_eq!(invalid.params["reason"], "rollback-target-invalid");
    h.run("checkpoint").await;
    let live = h.engine.store().live_turns(&h.thread).unwrap();
    assert_eq!(live[2].native_turn_id.as_deref(), Some("fake-turn-3"));

    roll_back(&h, &turns[0].turn_id, false).await.unwrap();
    assert!(h.engine.store().live_turns(&h.thread).unwrap().is_empty());
    assert_eq!(h.engine.store().agent_session(&h.thread).unwrap(), None);
    assert_eq!(
        std::fs::read_to_string(repo.join("fixture/modify.txt")).unwrap(),
        "Checkpoint turn 3\n"
    );
    h.run("checkpoint").await;
    assert_eq!(
        std::fs::read_to_string(repo.join("fixture/modify.txt")).unwrap(),
        "Checkpoint turn 1\n"
    );
}

#[tokio::test]
async fn restart_skips_unheld_work_and_rechecks_eligibility_before_start() {
    for case in [
        "background-server",
        "archive",
        "disabled",
        "removed",
        "opt-out",
        "user",
        "stop",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().to_owned();
        let h = Harness::new(temp, &workspace).await;
        h.run(if case == "background-server" {
            case
        } else {
            "background"
        })
        .await;
        let store = h.engine.store();
        let id = &h.thread;
        assert!(!store.thread(id).unwrap().background.is_empty());
        h.engine.shutdown().await;
        let launcher = if case == "removed" {
            Arc::new(s1_daemon::agent::launcher::Launcher::new(
                s1_provider::AgentRegistry::empty(),
                Default::default(),
            ))
        } else {
            common::fake_launcher(Duration::ZERO)
        };
        let restarted = Engine::new(store.clone(), launcher, "restarted");
        restarted.recover_store().unwrap();
        assert!(store.thread(id).unwrap().background.is_empty());
        if case == "archive" {
            restarted
                .update_thread(&s1_protocol::ops::ThreadUpdateParams {
                    archived: Some(true),
                    ..s1_protocol::ops::ThreadUpdateParams::new(id.clone())
                })
                .await
                .unwrap();
        }
        if case == "disabled" || case == "opt-out" {
            let patch = if case == "disabled" {
                serde_json::json!({"agents":[{"agent_id":"fake","enabled":false}]})
            } else {
                serde_json::json!({"chat_defaults":{"continue_after_restart":false}})
            };
            restarted
                .launcher()
                .settings()
                .update(serde_json::from_value(patch).unwrap(), |_| true)
                .unwrap();
        }
        if case == "stop" {
            restarted.stop_run(id).unwrap();
        }
        if case == "user" {
            store
                .enqueue_message(id, &ClientMsgId::new(), "Already handled", now_ms())
                .unwrap();
        }
        let mut events = restarted.hub().subscribe_thread(id);
        restarted.resume_recovered_work().unwrap();
        if case == "user" {
            while !matches!(
                next(&mut events).await.thread_event(),
                Some((_, ThreadEvent::TurnEnded { .. }))
            ) {}
        }
        restarted.shutdown().await;
        assert_eq!(
            store.runs(id).unwrap().len(),
            if case == "user" { 2 } else { 1 },
            "{case}"
        );
        assert!(
            !store.timeline(id).unwrap().iter().any(|item| matches!(
                item.body,
                ItemBody::System {
                    code: s1_protocol::item::SystemCode::RestartContinuation,
                    ..
                }
            )),
            "{case}"
        );
    }
}

#[tokio::test]
async fn recovery_captures_the_checkpoint_of_a_turn_cut_short_by_a_crash() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut changes = h.engine.checkpoints().subscribe();
    h.run("checkpoint").await;
    while h.engine.store().checkpoint(&h.thread, 1).unwrap().is_none() {
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    }
    let cut = s1_protocol::ids::TurnId::new();
    h.engine
        .store()
        .start_turn(
            &h.thread,
            &cut,
            s1_protocol::event::TurnTrigger::User,
            now_ms(),
        )
        .unwrap();
    h.engine
        .store()
        .set_status(
            &h.thread,
            s1_protocol::model::ThreadStatus::Running,
            now_ms(),
        )
        .unwrap();
    std::fs::write(
        repo.join("fixture/modify.txt"),
        "Written before the crash\n",
    )
    .unwrap();
    h.engine.recover().unwrap();
    let recovered = loop {
        if let Some(checkpoint) = h.engine.store().checkpoint(&h.thread, 2).unwrap() {
            break checkpoint;
        }
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    };
    assert_eq!(recovered.turn_id, Some(cut));
    assert_eq!(recovered.status, CheckpointStatus::Ready);
    assert_eq!(
        recovered
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["fixture/modify.txt"]
    );
}

#[tokio::test]
async fn sandbox_edits_commit_and_push_are_real_and_unmarked_repositories_are_untouched() {
    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    let head = |path: &Path| git(path, &["rev-parse", "HEAD"]);
    let original = head(&origin);
    let mut env = h.engine.hub().subscribe_env();
    for expected in [b"Edited in turn 1\n", b"Edited in turn 2\n"] {
        assert_eq!(exit_code(&h.run("edit").await), Some(0));
        assert_git_status(&h, 7);
        let fixture = repo.join("fixture");
        assert_eq!(std::fs::read(fixture.join("modify.txt")).unwrap(), expected);
        assert_eq!(
            std::fs::read(fixture.join("added.txt")).unwrap(),
            b"New file\n"
        );
        assert_eq!(
            std::fs::read(fixture.join("after.txt")).unwrap(),
            b"Rename this\n"
        );
        assert_eq!(
            std::fs::read(fixture.join("binary.bin")).unwrap(),
            [0, 128, 255]
        );
        assert_eq!(
            std::fs::read(fixture.join("large.txt")).unwrap(),
            vec![b'x'; 256 * 1024]
        );
        assert!(!fixture.join("delete.txt").exists() && !fixture.join("before.txt").exists());
    }
    assert!(!git(&repo, &["status", "--porcelain"]).is_empty());
    assert_eq!(exit_code(&h.run("commit").await), Some(0));
    assert_git_status(&h, 0);
    let local = head(&repo);
    assert_ne!(local, original);
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
    assert_eq!(exit_code(&h.run("push-rejected").await), Some(1));
    assert_git_status(&h, 0);
    assert_eq!(head(&origin), original);
    assert_eq!(exit_code(&h.run("push").await), Some(0));
    assert_git_status(&h, 0);
    assert_eq!(head(&origin), local);
    assert_eq!(git(&origin, &["rev-parse", "alternate"]), original);
    let mut counts = Vec::new();
    while let Ok(event) = env.try_recv() {
        if let Some(EnvEvent::ThreadUpserted { thread }) = event.env_event()
            && thread.thread_id == h.thread
            && let Some(status) = thread.git_status
        {
            counts.push(status.dirty_files);
        }
    }
    counts.dedup();
    assert_eq!(counts, [7, 0]);

    let renamed = if cfg!(windows) {
        "fixture/! renamed.txt"
    } else {
        "fixture/? renamed.txt"
    };
    git(&repo, &["mv", "fixture/added.txt", renamed]);
    assert_eq!(exit_code(&h.run("push-rejected").await), Some(1));
    assert_git_status(&h, 1);
    git(&repo, &["mv", renamed, "fixture/added.txt"]);

    std::fs::remove_file(repo.join(".s1-fake-sandbox")).unwrap();
    let status = git(&repo, &["status", "--porcelain"]);
    for prompt in ["edit", "commit", "push"] {
        let items = h.run(prompt).await;
        assert!(items.iter().any(|item| matches!(&item.body,
            ItemBody::AgentMsg { text } if text.contains("scripts/sandbox-repo.sh")
        )));
        assert!(
            items
                .iter()
                .all(|item| !matches!(item.body, ItemBody::ExecCommand { .. }))
        );
        assert_eq!(head(&repo), local);
        assert_eq!(head(&origin), local);
        assert_eq!(git(&repo, &["status", "--porcelain"]), status);
    }
    assert_eq!(
        std::fs::read(repo.join("fixture/modify.txt")).unwrap(),
        b"Edited in turn 2\n"
    );
}

fn requests(
    store: &Store,
) -> Vec<(
    ThreadId,
    s1_protocol::ids::RequestId,
    BTreeMap<String, Vec<String>>,
)> {
    store
        .threads()
        .unwrap()
        .into_iter()
        .flat_map(|thread| {
            store
                .timeline(&thread.thread_id)
                .unwrap()
                .into_iter()
                .filter_map(move |item| match item.body {
                    ItemBody::Question {
                        request_id,
                        questions,
                        ..
                    } if item.status == ItemStatus::Pending => Some((
                        thread.thread_id.clone(),
                        request_id,
                        questions
                            .into_iter()
                            .map(|q| {
                                let answer = q
                                    .options
                                    .first()
                                    .map_or("Review".to_owned(), |o| o.label.clone());
                                (q.id, vec![answer])
                            })
                            .collect(),
                    )),
                    _ => None,
                })
        })
        .collect()
}

async fn complete_requests(h: &Harness, threads: usize) {
    let store = h.engine.store();
    h.until(|| (store.threads().unwrap().len() == threads).then_some(()))
        .await;
    h.until(|| {
        store
            .threads()
            .unwrap()
            .into_iter()
            .all(|thread| !store.runs(&thread.thread_id).unwrap().is_empty())
            .then_some(())
    })
    .await;
    let mut changed = h.engine.notices().subscribe();
    loop {
        for (thread, request_id, answers) in requests(store) {
            h.engine
                .answer_question(&thread, request_id, answers)
                .await
                .unwrap();
        }
        for permission in store.pending_permissions().unwrap() {
            h.engine
                .resolve_permission(permission.request_id, Decision::AllowOnce, None)
                .await
                .unwrap();
        }
        if store
            .threads()
            .unwrap()
            .into_iter()
            .all(|thread| !thread.status.is_busy())
        {
            break;
        }
        tokio::time::timeout(Duration::from_secs(10), changed.changed())
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn development_sessions_complete_with_real_diffs_and_review_traces() {
    for (model, children, expected_file, min_changed) in [
        ("import-stream", 1, "tests/stream.rs", 3),
        ("parser-guardrails", 1, "src/parser.rs", 4),
        ("report-polish", 1, "docs/report-preview.html", 3),
        ("diagnostic-refactor", 3, "tests/diagnostics.rs", 16),
        ("compatibility-spike", 1, "docs/compatibility.md", 3),
    ] {
        let (temp, repo) = sandbox();
        let h = Harness::new(temp, &repo).await;
        h.select(model).await;
        h.send("Work through the Grove development scenario.");
        complete_requests(&h, 1).await;
        let store = h.engine.store();
        let items = store.timeline(&h.thread).unwrap();
        let changed: BTreeSet<_> = items
            .iter()
            .filter_map(|item| match &item.body {
                ItemBody::EditDiff { path, .. } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            (120..=300).contains(&items.len()),
            "{model}: {}",
            items.len()
        );
        assert!(changed.len() >= min_changed, "{model}: {changed:?}");
        assert!(repo.join(expected_file).is_file(), "{model}");
        assert!(
            items.iter().any(|item| matches!(
                item.body,
                ItemBody::ExecCommand {
                    exit_code: Some(1..),
                    ..
                }
            )),
            "{model}"
        );
        assert!(
            items.iter().any(|item| matches!(
                item.body,
                ItemBody::ExecCommand {
                    exit_code: Some(0),
                    ..
                }
            )),
            "{model}"
        );
        let tasks = store.tasks_for_parent(&h.thread).unwrap();
        assert_eq!(tasks.len(), children, "{model}");
        for task in tasks {
            assert_eq!(task.status, DelegationStatus::Completed);
            let child = store
                .timeline(task.child_thread_id.as_ref().unwrap())
                .unwrap();
            assert!(
                child
                    .iter()
                    .any(|item| matches!(item.body, ItemBody::ReadSearch { .. }))
            );
        }
    }
}

#[tokio::test]
async fn sidebar_replay_finishes_a_real_review_child_and_shows_the_fix() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut changes = h.engine.checkpoints().subscribe();
    let items = h.run("sidebar-development").await;
    assert!(items.iter().any(|item| matches!(&item.body, ItemBody::EditDiff { path, .. } if path.ends_with("ThreadRow.tsx"))));
    let turn = loop {
        let saved = h.engine.store().checkpoints(&h.thread).unwrap();
        if let Some(turn) = saved.into_iter().find(|checkpoint| checkpoint.ordinal == 1) {
            break turn;
        }
        tokio::time::timeout(Duration::from_secs(10), changes.changed())
            .await
            .unwrap()
            .unwrap();
    };
    assert_eq!(turn.status, CheckpointStatus::Ready);
    let files: Vec<_> = turn
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.additions, file.deletions))
        .collect();
    assert_eq!(files, [("app/src/features/sidebar/ThreadRow.tsx", 1, 1)]);
    let tasks = h.engine.store().tasks_for_parent(&h.thread).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, DelegationStatus::Completed);
    let child = h
        .engine
        .store()
        .thread(tasks[0].child_thread_id.as_ref().unwrap())
        .unwrap();
    assert_eq!(child.model_id.as_deref(), Some("sidebar-review"));
}

#[tokio::test]
async fn fake_delegate_runs_two_children_and_delivers_one_completion_wake() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("delegate").await;
    h.send("Please run the selected scenario.");
    complete_requests(&h, 3).await;
    let store = h.engine.store();
    let tasks = h
        .until(|| {
            let tasks = store.tasks_for_parent(&h.thread).unwrap();
            (tasks.len() == 2
                && tasks.iter().all(|task| {
                    task.status == DelegationStatus::Completed
                        && (task.mode == DelegationMode::Wait
                            || task.completion_delivery == Some(CompletionDelivery::Delivered))
                }))
            .then_some(tasks)
        })
        .await;
    for task in tasks {
        let child = store.thread(&task.child_thread_id.unwrap()).unwrap();
        assert_eq!(child.parent_thread_id, Some(h.thread.clone()));
    }
    let parent_items = h
        .until(|| {
            let items = store.timeline(&h.thread).unwrap();
            items
                .iter()
                .any(|item| {
                    matches!(&item.body, ItemBody::UserMsg { text, .. }
            if text.starts_with("Delegated task ") && text.contains("[completed]"))
                })
                .then_some(items)
        })
        .await;
    assert_eq!(
        parent_items
            .iter()
            .filter(|item| matches!(&item.body, ItemBody::Delegation { .. }))
            .count(),
        2
    );
    assert_eq!(
        parent_items
            .iter()
            .filter(|item| matches!(&item.body, ItemBody::UserMsg { text, .. }
        if text.starts_with("Delegated task ") && text.contains("[completed]")))
            .count(),
        1
    );
}

fn select_on(h: &Harness, thread: &ThreadId, model: &str) -> impl std::future::Future<Output = ()> {
    let params = s1_protocol::ops::ThreadUpdateParams {
        model_id: Some(model.to_owned()),
        ..s1_protocol::ops::ThreadUpdateParams::new(thread.clone())
    };
    let engine = h.engine.clone();
    async move {
        engine.update_thread(&params).await.unwrap();
    }
}

fn settled(store: &Store, thread: &ThreadId) -> bool {
    !store.thread(thread).unwrap().status.is_busy()
        && store.queue_len(thread).unwrap() == 0
        && store
            .runs(thread)
            .unwrap()
            .last()
            .is_some_and(|run| run.ended_at.is_some())
}

fn user_resets(store: &Store, thread: &ThreadId) -> usize {
    store
        .timeline(thread)
        .unwrap()
        .iter()
        .filter(|item| {
            matches!(
                item.body,
                ItemBody::ContextReset {
                    reason: ContextResetReason::UserRequested,
                    ..
                }
            )
        })
        .count()
}

async fn send_fresh(h: &Harness, thread: &ThreadId) -> String {
    let store = h.engine.store();
    let before = store.agent_session(thread).unwrap();
    h.engine
        .send_message(
            thread,
            &ClientMsgId::new(),
            NewMessage {
                fresh_context: true,
                ..NewMessage::text("Start over.")
            },
        )
        .unwrap();
    h.until(|| {
        let session = store.agent_session(thread).unwrap()?;
        (settled(store, thread) && Some(&session) != before.as_ref()).then_some(session)
    })
    .await
}

#[tokio::test]
async fn a_fresh_context_starts_a_new_fake_session_in_parents_and_children_alone() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("delegate").await;
    h.send("Please run the selected scenario.");
    complete_requests(&h, 3).await;
    let store = h.engine.store();
    let children: Vec<ThreadId> = store
        .threads()
        .unwrap()
        .into_iter()
        .filter(|thread| thread.parent_thread_id.as_ref() == Some(&h.thread))
        .map(|thread| thread.thread_id)
        .collect();
    assert_eq!(children.len(), 2);
    h.until(|| {
        let woken = store.timeline(&h.thread).unwrap().iter().any(|item| {
            matches!(&item.body, ItemBody::UserMsg { text, .. } if text.starts_with("Delegated task "))
        });
        (woken && settled(store, &h.thread) && children.iter().all(|child| settled(store, child)))
            .then_some(())
    })
    .await;
    let sessions = || -> Vec<Option<String>> {
        children
            .iter()
            .map(|child| store.agent_session(child).unwrap())
            .collect()
    };
    let children_before = sessions();
    assert!(children_before.iter().all(Option::is_some));
    let parent_before = store.agent_session(&h.thread).unwrap().unwrap();
    assert_eq!(user_resets(store, &h.thread), 0);

    h.select("context").await;
    let parent_after = send_fresh(&h, &h.thread).await;
    assert_ne!(parent_after, parent_before);
    assert_eq!(user_resets(store, &h.thread), 1);
    assert_eq!(sessions(), children_before);

    let child = &children[0];
    select_on(&h, child, "context").await;
    let child_after = send_fresh(&h, child).await;
    assert_ne!(Some(child_after), children_before[0]);
    assert_eq!(user_resets(store, child), 1);
    assert_eq!(
        store.agent_session(&children[1]).unwrap(),
        children_before[1]
    );
    assert_eq!(
        store.agent_session(&h.thread).unwrap().as_deref(),
        Some(parent_after.as_str())
    );
}

fn archive_params(thread: &ThreadId) -> s1_protocol::ops::ThreadUpdateParams {
    s1_protocol::ops::ThreadUpdateParams {
        thread_id: thread.clone(),
        archived: Some(true),
        title: None,
        permission_mode: None,
        model_id: None,
        effort: None,
        service_tier: None,
        agent_id: None,
        interaction_mode: None,
        pinned: None,
        settled: None,
    }
}

#[tokio::test]
async fn archiving_a_parent_with_running_subagents_is_refused_with_a_typed_code() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("delegate").await;
    h.send("Please run the selected scenario.");
    let store = h.engine.store();
    h.until(|| {
        let tasks = store.tasks_for_parent(&h.thread).unwrap();
        (tasks.len() == 2 && tasks.iter().any(|task| !task.status.is_terminal())).then_some(())
    })
    .await;
    let refused = h
        .engine
        .update_thread(&archive_params(&h.thread))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::HasRunningChildren);
    assert_eq!(refused.params["thread_id"], h.thread.as_str());
    assert!(refused.params["count"].as_u64().unwrap() >= 1);
    assert!(!store.thread(&h.thread).unwrap().archived);
    complete_requests(&h, 3).await;
    h.until(|| {
        store
            .tasks_for_parent(&h.thread)
            .unwrap()
            .iter()
            .all(|task| task.status.is_terminal())
            .then_some(())
    })
    .await;
    let archived = h
        .engine
        .update_thread(&archive_params(&h.thread))
        .await
        .unwrap();
    assert!(archived.archived);
}

fn done_params(thread: &ThreadId, settled: bool) -> s1_protocol::ops::ThreadUpdateParams {
    s1_protocol::ops::ThreadUpdateParams {
        settled: Some(settled),
        ..s1_protocol::ops::ThreadUpdateParams::new(thread.clone())
    }
}

#[tokio::test]
async fn a_done_chat_is_settled_not_archived_and_goes_back_on_request_pin_or_new_message() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let store = h.engine.store();
    let pin = s1_protocol::ops::ThreadUpdateParams {
        pinned: Some(true),
        ..s1_protocol::ops::ThreadUpdateParams::new(h.thread.clone())
    };
    h.engine.update_thread(&pin).await.unwrap();
    let mut events = h.engine.hub().subscribe_env();
    let done = h
        .engine
        .update_thread(&done_params(&h.thread, true))
        .await
        .unwrap();
    assert!(done.organization.settled());
    assert!(done.organization.settled_at.is_some());
    assert_eq!(done.organization.pinned_at, None);
    assert!(!done.archived);
    let published = loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut events).await.env_event()
            && thread.thread_id == h.thread
        {
            break thread;
        }
    };
    assert!(published.organization.settled());

    let back = h
        .engine
        .update_thread(&done_params(&h.thread, false))
        .await
        .unwrap();
    assert!(!back.organization.settled());
    assert!(back.organization.unsettled_at.is_some());
    let unchanged = h
        .engine
        .update_thread(&done_params(&h.thread, false))
        .await
        .unwrap();
    assert_eq!(unchanged.organization, back.organization);

    h.engine
        .update_thread(&done_params(&h.thread, true))
        .await
        .unwrap();
    let pinned = h.engine.update_thread(&pin).await.unwrap();
    assert!(!pinned.organization.settled());
    assert!(pinned.organization.pinned_at.is_some());

    h.engine
        .update_thread(&done_params(&h.thread, true))
        .await
        .unwrap();
    h.run("render").await;
    let resumed = store.thread(&h.thread).unwrap().organization;
    assert_eq!(resumed.settled_override, None);
    assert_eq!(resumed.settled_at, None);
    assert!(resumed.unsettled_at.is_some());
}

#[tokio::test]
async fn a_chat_with_unfinished_work_refuses_done_with_a_typed_reason() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let store = h.engine.store();
    let refused = |thread: ThreadId, reason: &'static str| {
        let engine = h.engine.clone();
        async move {
            let error = engine
                .update_thread(&done_params(&thread, true))
                .await
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::SettleBlocked);
            assert_eq!(error.params["thread_id"], thread.as_str());
            assert_eq!(error.params["reason"], reason);
            assert!(
                !engine
                    .store()
                    .thread(&thread)
                    .unwrap()
                    .organization
                    .settled()
            );
        }
    };
    h.select("inbox").await;
    h.send("Please run the selected scenario.");
    let waiting = h
        .until(|| store.pending_permissions().unwrap().into_iter().next())
        .await
        .thread_id;
    refused(waiting, "pending_request").await;

    let idle = store
        .create_thread(
            NewThread {
                project_id: store.thread(&h.thread).unwrap().project_id,
                parent_thread_id: None,
                title: "Idle".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::ApprovalRequired,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
        .thread_id;
    store
        .enqueue_message(&idle, &ClientMsgId::new(), "later", now_ms())
        .unwrap();
    let done = h
        .engine
        .update_thread(&done_params(&idle, true))
        .await
        .unwrap();
    assert!(done.organization.settled());
    assert!(store.queued(&idle).unwrap().is_empty());
    h.engine
        .update_thread(&done_params(&idle, false))
        .await
        .unwrap();
    let archived = h
        .engine
        .update_thread(&archive_params(&idle))
        .await
        .unwrap();
    assert!(archived.archived);
    refused(idle, "archived").await;
}

#[tokio::test]
async fn stopping_a_parent_stops_every_running_subagent() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("delegate").await;
    h.send("Please run the selected scenario.");
    let store = h.engine.store();
    h.until(|| {
        let tasks = store.tasks_for_parent(&h.thread).unwrap();
        (tasks.len() == 2 && tasks.iter().all(|task| task.child_thread_id.is_some())).then_some(())
    })
    .await;
    h.engine.stop_run(&h.thread).unwrap();
    let tasks = h
        .until(|| {
            let tasks = store.tasks_for_parent(&h.thread).unwrap();
            tasks
                .iter()
                .all(|task| task.status.is_terminal())
                .then_some(tasks)
        })
        .await;
    assert!(
        tasks
            .iter()
            .any(|task| task.status == DelegationStatus::Interrupted)
    );
    assert!(tasks.iter().all(|task| task.completion_delivery
        == Some(CompletionDelivery::Disposed)
        || task.status == DelegationStatus::Completed));
}

#[tokio::test]
async fn nested_delegation_surfaces_grandchild_approvals_and_the_coordinator_answers_questions() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("delegate-nested").await;
    h.send("Please run the selected scenario.");
    let store = h.engine.store();
    let grandchild = h
        .until(|| {
            let threads = store.threads().unwrap();
            threads.iter().find_map(|thread| {
                let parent = thread.parent_thread_id.as_ref()?;
                let grandparent = store.thread(parent).ok()?.parent_thread_id?;
                (grandparent == h.thread
                    && thread.pending_request.as_ref().map(|request| request.kind)
                        == Some(PendingRequestKind::Approval))
                .then(|| thread.clone())
            })
        })
        .await;
    let request = grandchild.pending_request.clone().unwrap();
    let permissions = store.pending_permissions().unwrap();
    assert!(permissions.iter().any(|permission| {
        permission.request_id == request.request_id && permission.thread_id == grandchild.thread_id
    }));
    let question_child = h
        .until(|| {
            store.threads().unwrap().into_iter().find(|thread| {
                thread.parent_thread_id.as_ref() == Some(&h.thread)
                    && thread.title == "Sandbox question"
            })
        })
        .await;
    let mut changed = h.engine.notices().subscribe();
    loop {
        for permission in store.pending_permissions().unwrap() {
            if permission.thread_id == grandchild.thread_id {
                h.engine
                    .resolve_permission(permission.request_id, Decision::AllowOnce, None)
                    .await
                    .unwrap();
            }
        }
        let grandchild_done = store
            .task_for_child(&grandchild.thread_id)
            .unwrap()
            .is_some_and(|task| task.status.is_terminal());
        if grandchild_done {
            break;
        }
        tokio::time::timeout(Duration::from_secs(10), changed.changed())
            .await
            .unwrap()
            .unwrap();
    }
    let answers = h
        .until(|| {
            store
                .timeline(&question_child.thread_id)
                .unwrap()
                .into_iter()
                .find_map(|item| match item.body {
                    ItemBody::Question {
                        answers: Some(answers),
                        ..
                    } => Some(answers),
                    _ => None,
                })
        })
        .await;
    assert_eq!(answers.len(), 1);
    h.until(|| {
        store
            .timeline(&h.thread)
            .unwrap()
            .iter()
            .any(|item| {
                matches!(&item.body, ItemBody::AgentMsg { text } if text == "Answered the delegated task's question.")
            })
            .then_some(())
    })
    .await;
    assert!(
        store
            .thread(&question_child.thread_id)
            .unwrap()
            .pending_request
            .is_none()
    );
}

#[tokio::test]
async fn fake_worktree_writes_in_two_separate_managed_checkouts() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.select("worktree").await;
    h.send("Please run the selected scenario.");
    let store = h.engine.store();
    let tasks = h
        .until(|| {
            let tasks = store.tasks_for_parent(&h.thread).unwrap();
            (tasks.len() == 2
                && tasks
                    .iter()
                    .all(|task| task.status == DelegationStatus::Completed))
            .then_some(tasks)
        })
        .await;
    let root = canonicalize(h.temp.path().join("daemon/worktrees")).unwrap();
    let mut paths = BTreeSet::new();
    let mut contents = BTreeSet::new();
    for task in tasks {
        let child = store.thread(&task.child_thread_id.unwrap()).unwrap();
        let path = PathBuf::from(child.worktree_path.unwrap());
        let relative = path.strip_prefix(&root).unwrap();
        assert_eq!(
            path.as_os_str(),
            canonicalize(root.join(relative)).unwrap().as_os_str()
        );
        contents.insert(std::fs::read_to_string(path.join("fixture/modify.txt")).unwrap());
        paths.insert(path);
    }
    assert_eq!(paths.len(), 2);
    assert_eq!(
        contents,
        [
            "Edited in worktree A\n".into(),
            "Edited in worktree B\n".into()
        ]
        .into()
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn fake_inbox_holds_two_approvals_and_one_question_in_three_threads() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut env = h.engine.hub().subscribe_env();
    h.select("inbox").await;
    h.send("Please run the selected scenario.");
    let mut pending = BTreeSet::new();
    while pending.len() < 2 {
        if let Some(EnvEvent::PermissionPending { permission }) = next(&mut env).await.env_event() {
            pending.insert(permission.thread_id);
        }
    }
    let store = h.engine.store();
    let questions = h
        .until(|| {
            let questions = requests(store);
            (questions.len() == 1).then_some(questions)
        })
        .await;
    let question_thread = &questions[0].0;
    let snapshot = h
        .engine
        .env_snapshot(h.engine.hub().env_seq())
        .await
        .unwrap();
    assert_eq!(snapshot.permissions.len(), 2);
    assert_eq!(snapshot.threads.len(), 3);
    assert!(!pending.contains(question_thread));
    assert!(pending.contains(&h.thread));
    assert_eq!(
        pending
            .iter()
            .filter(
                |thread| store.thread(thread).unwrap().parent_thread_id.as_ref() == Some(&h.thread)
            )
            .count(),
        1
    );
    complete_requests(&h, 3).await;
}

#[tokio::test]
async fn fake_plan_then_implement_restores_default_mode_and_runs_the_turn() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let update = |mode| s1_protocol::ops::ThreadUpdateParams {
        interaction_mode: Some(mode),
        ..s1_protocol::ops::ThreadUpdateParams::new(h.thread.clone())
    };
    h.engine
        .update_thread(&update(InteractionMode::Plan))
        .await
        .unwrap();
    let planning = h.run("plan").await;
    assert_eq!(
        planning
            .iter()
            .filter(|item| matches!(item.body, ItemBody::ProposedPlan { .. }))
            .count(),
        1
    );
    assert_eq!(
        h.engine.store().thread(&h.thread).unwrap().interaction_mode,
        InteractionMode::Plan
    );

    let mut env = h.engine.hub().subscribe_env();
    h.engine
        .update_thread(&update(InteractionMode::Default))
        .await
        .unwrap();
    h.send("Implement the proposed plan.");
    loop {
        if let Some(EnvEvent::PermissionPending { permission }) = next(&mut env).await.env_event() {
            assert_eq!(permission.thread_id, h.thread);
            h.engine
                .resolve_permission(permission.request_id, Decision::AllowOnce, None)
                .await
                .unwrap();
            break;
        }
    }
    let store = h.engine.store();
    h.until(|| {
        (store.runs(&h.thread).unwrap().len() == 2
            && store.runs(&h.thread).unwrap()[1].ended_at.is_some())
        .then_some(())
    })
    .await;
    let timeline = store.timeline(&h.thread).unwrap();
    assert_eq!(
        timeline
            .iter()
            .filter(|item| matches!(item.body, ItemBody::ProposedPlan { .. }))
            .count(),
        1
    );
    assert!(
        timeline
            .iter()
            .any(|item| matches!(item.body, ItemBody::EditDiff { .. })
                && item.status == ItemStatus::Completed)
    );
    assert_eq!(
        store.thread(&h.thread).unwrap().interaction_mode,
        InteractionMode::Default
    );
}

#[tokio::test]
async fn compact_command_shrinks_context_and_leaves_a_compaction_row() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let (_, before, _) = h.run_events("context").await;
    let (items, after, events) = h.run_with("context", "/compact").await;
    let progress: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ThreadEvent::Item { item } if item.body.is_compaction() => Some(item.status),
            _ => None,
        })
        .collect();
    assert_eq!(progress, [ItemStatus::Running, ItemStatus::Completed]);
    assert!(after.context_tokens.unwrap() < before.context_tokens.unwrap());
    assert!(items.iter().any(|item| matches!(
        &item.body,
        ItemBody::Generic { tool, .. } if tool == "context_compaction"
    )));
}

#[tokio::test]
async fn speed_is_published_during_the_turn_and_settles_with_it() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let (items, usage, events) = h.run_events("context").await;
    let progress: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ThreadEvent::TurnProgress {
                stream_ms,
                stream_tokens,
                ..
            } => Some((*stream_ms, *stream_tokens)),
            _ => None,
        })
        .collect();
    assert!(!progress.is_empty(), "{events:?}");
    assert!(progress.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1));
    let last = progress.last().copied();
    assert_eq!(usage.stream_ms.zip(usage.stream_tokens), last);
    let turns = h.engine.store().turns_for(&h.thread, &items).unwrap();
    assert_eq!(turns[0].stream_ms.zip(turns[0].stream_tokens), last);
}

#[tokio::test]
async fn fake_context_usage_grows_compacts_and_resets_across_turns() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let (_, first, _) = h.run_events("context").await;
    let (_, second, _) = h.run_events("context").await;
    let (_, compact, _) = h.run_events("context-compact").await;
    let (_, reset, events) = h.run_events("context-reset").await;
    let (_, after_reset, _) = h.run_events("context").await;

    for usage in [&first, &second, &compact, &reset, &after_reset] {
        assert_eq!(usage.context_window, Some(200_000));
    }
    assert!(first.context_tokens.unwrap() < second.context_tokens.unwrap());
    assert!(compact.context_tokens.unwrap() < first.context_tokens.unwrap());
    assert_eq!(reset.context_tokens, Some(1_200));
    assert!(after_reset.context_tokens.unwrap() > reset.context_tokens.unwrap());
    assert!(after_reset.context_tokens.unwrap() < first.context_tokens.unwrap());
    assert!(events.iter().any(|event| matches!(
        event,
        ThreadEvent::ContextReset {
            item: Item {
                body: ItemBody::ContextReset {
                    reason: ContextResetReason::UserRequested,
                    ..
                },
                ..
            }
        }
    )));
}

#[tokio::test]
async fn fake_tools_rich_emits_structured_results_and_truncated_ansi_failure() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let items = h.run("tools-rich").await;
    let action_items: std::collections::HashSet<_> =
        items.iter().filter_map(|item| item.body.action()).collect();
    for action in [
        ActionCode::Read,
        ActionCode::Search,
        ActionCode::List,
        ActionCode::Create,
        ActionCode::Edit,
        ActionCode::Move,
        ActionCode::Delete,
        ActionCode::Execute,
        ActionCode::Fetch,
        ActionCode::Call,
        ActionCode::Delegate,
    ] {
        assert!(action_items.contains(&action), "{action:?}");
    }
    assert!(
        items
            .iter()
            .any(|item| matches!(item.body, ItemBody::Plan { ref entries } if entries.len() == 2))
    );
    let payload = |tool_name: &str| {
        items
            .iter()
            .rev()
            .find_map(|item| match &item.body {
                ItemBody::Generic {
                    tool,
                    result: Some(result),
                    ..
                } if tool == tool_name => Some(result),
                _ => None,
            })
            .unwrap()
    };
    assert!(
        items
            .iter()
            .any(|item| item.body.viewed_image_path() == Some("parser-flow.svg"))
    );
    assert_eq!(
        payload("web_search")["web_results"][0]["url"],
        "https://example.com/parser"
    );
    assert_eq!(payload("web_fetch")["status"], 200);
    assert_eq!(
        payload("mcp__images__preview")["content"][0]["mimeType"],
        "image/png"
    );
    assert_eq!(
        payload("mcp__docs__lookup")["structuredContent"]["results"][0]["line"],
        4
    );
    let failed = items
        .iter()
        .find_map(|item| match &item.body {
            ItemBody::ExecCommand {
                exit_code: Some(1),
                output,
                ..
            } if item.status == ItemStatus::Failed => Some(output),
            _ => None,
        })
        .unwrap();
    assert!(failed.head.starts_with("\x1b[32mPASS\x1b[0m"));
    assert!(failed.is_truncated());
    assert!(failed.tail.ends_with("Last assertion failed"));
}

#[tokio::test]
async fn fake_render_preserves_fences_including_large_and_untrusted_markdown() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let items = h.run("render").await;
    assert!(items.iter().any(|item| matches!(
        &item.body,
        ItemBody::HtmlRender { title, height: 240, .. } if title == "Parser report"
    )));
    let text = items
        .iter()
        .find_map(|item| match &item.body {
            ItemBody::AgentMsg { text } => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(text.contains("parser-flow.svg>)\n\n![Missing preview](missing-preview.png)"));
    assert!(text.contains("```mermaid\nflowchart LR\n  Input --> Parser --> Output\n```"));
    assert!(text.contains("click A href \"https://example.invalid/diagram-click\""));
    assert!(text.contains("```html\n<article><h1>Parser report</h1></article>\n```"));
    assert!(
        text.contains("<script>void 0</script><img src=\"https://example.invalid/preview.png\">")
    );
    assert_eq!(
        text.split_once("```text\n")
            .unwrap()
            .1
            .lines()
            .filter(|line| *line == "large block")
            .count(),
        768
    );
}

#[tokio::test]
async fn fake_attach_demo_uploads_a_file_then_echoes_the_saved_attachment_and_mention() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let mut frames = h.engine.hub().subscribe_thread(&h.thread);
    h.select("attach-demo").await;
    h.send("Please run the selected scenario.");

    let mut initial_turn = None;
    let mut attached = None;
    let mut echo = None;
    let mut ended = 0;
    while ended < 2 {
        let event = next(&mut frames).await.thread_event().unwrap().1;
        match event {
            ThreadEvent::TurnStarted { turn_id, .. } if initial_turn.is_none() => {
                initial_turn = Some(turn_id);
            }
            ThreadEvent::UserMsg {
                item:
                    Item {
                        turn_id,
                        body:
                            ItemBody::UserMsg {
                                text, attachments, ..
                            },
                        ..
                    },
            } if text == "Review @src/parser.rs" => {
                assert_ne!(
                    Some(turn_id),
                    initial_turn,
                    "self-sent demo attachment must start its own turn"
                );
                assert!(attached.is_none());
                assert_eq!(attachments.len(), 1);
                attached = attachments.into_iter().next();
            }
            ThreadEvent::AgentMsg {
                item:
                    Item {
                        body: ItemBody::AgentMsg { text },
                        ..
                    },
            } if text.contains("notes.md") => echo = Some(text),
            ThreadEvent::TurnEnded { .. } => ended += 1,
            _ => {}
        }
    }
    let attachment = attached.unwrap();
    assert_eq!(attachment.name, "notes.md");
    assert_eq!(attachment.mime_type, "text/markdown");
    let bytes = std::fs::read(
        h.temp
            .path()
            .join(format!("daemon/attachments/{}.md", attachment.id)),
    )
    .unwrap();
    assert_eq!(bytes, b"# Sandbox notes\nReview the parser.\n");
    let echo = echo.unwrap();
    assert!(echo.contains(&format!("notes.md (text/markdown, {} bytes)", bytes.len())));
    assert!(echo.contains("@src/parser.rs"));
    let items = h.run("attach").await;
    assert!(
        items
            .iter()
            .any(|item| matches!(&item.body, ItemBody::AgentMsg { text }
        if text.contains("No attachments or file mentions.")))
    );
    assert_eq!(h.engine.store().runs(&h.thread).unwrap().len(), 3);
}

#[tokio::test]
async fn fake_attach_echoes_a_file_picked_from_the_mention_popup_and_a_selected_file() {
    use s1_protocol::context::{ContextRecord, MessageContext};

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let message = NewMessage {
        context: Some(MessageContext::new(vec![ContextRecord::Mention {
            version: 1,
            context_id: "mention_parser".into(),
            label: "parser.rs".into(),
            path: "src/parser.rs".into(),
        }])),
        ..NewMessage::text(
            "Read [README.md](./README.md) and [parser.rs](s1-context://v1/mention/mention_parser)",
        )
    };
    let (items, _, _) = h.run_message("attach", message).await;
    let reply = items
        .iter()
        .find_map(|item| match &item.body {
            ItemBody::AgentMsg { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap();
    assert!(
        !reply.contains("No attachments or file mentions."),
        "{reply}"
    );
    assert!(reply.contains("- @README.md"), "{reply}");
    assert!(reply.contains("- @src/parser.rs"), "{reply}");
}

#[tokio::test]
async fn first_message_names_the_temporary_branch_in_all_linked_threads() {
    check_shared_branch_naming(None).await;
    check_shared_branch_naming(Some("Team/")).await;
}

async fn check_shared_branch_naming(prefix: Option<&str>) {
    use s1_protocol::ops::{ThreadCreate, ThreadCreateParams, WorkspaceStrategy};
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let project = h.engine.store().thread(&h.thread).unwrap().project_id;
    if let Some(prefix) = prefix {
        h.engine.handle(&Request {
            id: "branch-naming".into(), op: "settings.update".into(),
            params: serde_json::json!({"branch_naming": {"project_id": project, "prefix": prefix}}),
        }).await.unwrap();
    }
    let prefix = prefix.unwrap_or("s1code").trim_end_matches('/');
    let final_branch = format!("{prefix}/fix-parser");
    let create = |workspace_strategy| {
        let params = ThreadCreateParams {
            workspace_strategy: Some(workspace_strategy),
            project_id: project.clone(),
            agent_id: "fake".into(),
            title: Some("Name branch".into()),
            permission_mode: None,
            model_id: Some("edit".into()),
            effort: None,
            service_tier: None,
            interaction_mode: None,
        };
        let engine = h.engine.clone();
        async move {
            let request = Request::new::<ThreadCreate>("create", &params).unwrap();
            let value = engine.handle(&request).await.unwrap();
            serde_json::from_value::<s1_protocol::ThreadSummary>(value).unwrap()
        }
    };
    let tree = create(WorkspaceStrategy::Worktree {
        base_ref: "main".into(),
        branch: None,
        start_from_origin: Some(false),
    })
    .await;
    assert!(
        tree.branch
            .as_deref()
            .unwrap()
            .starts_with(&format!("{prefix}/"))
    );
    let path = tree.worktree_path.unwrap();
    let shared = create(WorkspaceStrategy::ExistingWorktree {
        worktree_path: path.clone(),
        branch: None,
    })
    .await;
    let temporary = tree.branch.as_deref().unwrap();
    for (id, expected) in [
        (&shared.thread_id, temporary),
        (&tree.thread_id, final_branch.as_str()),
    ] {
        let mut events = h.engine.hub().subscribe_thread(id);
        h.engine
            .send_message(id, &ClientMsgId::new(), NewMessage::text("Fix the parser"))
            .unwrap();
        loop {
            if let Some((_, ThreadEvent::TurnEnded { .. })) = next(&mut events).await.thread_event()
            {
                break;
            }
        }
        let actual = git(Path::new(&path), &["branch", "--show-current"]);
        assert_eq!(actual.trim(), expected);
    }
    for id in [tree.thread_id, shared.thread_id] {
        assert_eq!(
            h.engine.store().thread(&id).unwrap().branch.as_deref(),
            Some(final_branch.as_str())
        );
    }
}

#[tokio::test]
async fn git_status_after_a_turn_tracks_the_checkout_divergence() {
    use s1_protocol::ops::{GitStatusRefresh, ThreadRef};
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["branch", "--set-upstream-to=origin/main", "main"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-m",
            "Ahead",
        ],
    );
    let mut events = h.engine.hub().subscribe_env();
    let _ = h.run("edit").await;
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let Some(EnvEvent::ThreadUpserted { thread }) =
                events.recv().await.unwrap().env_event()
            else {
                continue;
            };
            if thread.thread_id == h.thread {
                let status = serde_json::to_value(&thread.git_status).unwrap();
                if status["has_upstream"] == true {
                    assert_eq!(status["ahead"], 1);
                    assert_eq!(status["behind"], 0);
                    assert_eq!(status["branch"], "main");
                    assert_eq!(status["dirty_files"], 7);
                    assert!(status["working_tree"]["insertions"].as_u64().unwrap() > 0);
                    assert_eq!(
                        status["branch_changes"]["base_ref"],
                        "refs/remotes/origin/main"
                    );
                    break;
                }
            }
        }
    })
    .await
    .expect("turn completion refreshes Git divergence");
    let snapshot = h.engine.store().thread(&h.thread).unwrap();
    let status = serde_json::to_value(snapshot.git_status).unwrap();
    assert_eq!(status["ahead"], 1);
    git(
        &repo,
        &["restore", "--worktree", "--", "fixture/modify.txt"],
    );
    let request = Request::new::<GitStatusRefresh>(
        "refresh",
        &ThreadRef {
            thread_id: h.thread.clone(),
        },
    )
    .unwrap();
    let refreshed = h.engine.handle(&request).await.unwrap();
    assert_eq!(refreshed["ahead"], 1);
    assert_eq!(refreshed["dirty_files"], 6);
    let stored = h.engine.store().thread(&h.thread).unwrap();
    assert_eq!(serde_json::to_value(stored.git_status).unwrap(), refreshed);
}

#[tokio::test]
async fn sandbox_git_scenarios_drive_the_live_status_contract() {
    use s1_protocol::ops::{GitStatusRefresh, ThreadRef};
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    let refresh = || async {
        let request = Request::new::<GitStatusRefresh>(
            "refresh",
            &ThreadRef {
                thread_id: h.thread.clone(),
            },
        )
        .unwrap();
        h.engine.handle(&request).await.unwrap()
    };

    let status = refresh().await;
    assert_eq!(status["branch"], "main");
    assert_eq!(status["has_primary_remote"], true);
    assert_eq!(status["is_default_ref"], true);
    assert_eq!(status["ahead_of_default"], 0);

    assert_eq!(exit_code(&h.run("git-switch").await), Some(0));
    assert_eq!(
        git(&repo, &["branch", "--show-current"]).trim(),
        "alternate"
    );
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-m",
            "Work on alternate",
        ],
    );
    let status = refresh().await;
    assert_eq!(status["branch"], "alternate");
    assert_eq!(status["is_default_ref"], false);
    assert_eq!(status["has_upstream"], false);
    assert_eq!(status["ahead"], 1);
    assert_eq!(status["ahead_of_default"], 1);

    assert_eq!(exit_code(&h.run("git-switch").await), Some(0));
    assert_eq!(git(&repo, &["branch", "--show-current"]).trim(), "main");
    let local = git(&repo, &["rev-parse", "main"]);
    assert_eq!(exit_code(&h.run("git-remote-advance").await), Some(0));
    assert_ne!(git(&origin, &["rev-parse", "main"]), local);
    assert_eq!(git(&repo, &["rev-parse", "main"]), local);
    assert_eq!(git(&repo, &["status", "--porcelain"]), "");
    let leftovers = std::fs::read_dir(repo.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".remote-advance")
        })
        .count();
    assert_eq!(leftovers, 0);
    git(&repo, &["fetch", "--quiet", "origin"]);
    git(
        &repo,
        &["branch", "--quiet", "--set-upstream-to", "origin/main"],
    );
    let status = refresh().await;
    assert_eq!(status["has_upstream"], true);
    assert_eq!(status["behind"], 1);

    assert_eq!(exit_code(&h.run("git-fetch-auth-failure").await), Some(0));
    let fetch = || {
        s1_daemon::git::process::GitCommand::new(&repo)
            .args(["fetch", "--quiet", "--", "origin"])
            .without_credential_prompts()
            .allow_non_zero_exit()
            .run()
    };
    let failed = fetch().await.unwrap();
    assert!(!failed.success());
    assert!(
        failed
            .stderr_text()
            .contains("fatal: Authentication failed for sandbox")
    );
    assert_eq!(exit_code(&h.run("git-fetch-auth-failure").await), Some(0));
    assert!(fetch().await.unwrap().success());

    assert_eq!(exit_code(&h.run("git-init-plain").await), Some(0));
    let plain = repo.with_file_name("plain");
    assert!(plain.join("notes.txt").is_file());
    assert!(!plain.join(".git").exists());
}

#[tokio::test]
async fn git_init_refreshes_threads_in_the_plain_sandbox() {
    use s1_protocol::git_action::VcsInitParams;
    use s1_protocol::ops::VcsInit;
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let plain = repo.with_file_name("plain");
    let h = Harness::new(temp, &repo).await;
    assert_eq!(exit_code(&h.run("git-init-plain").await), Some(0));
    let project = h
        .engine
        .store()
        .create_project(plain.to_str().unwrap(), "Plain sandbox", None, now_ms())
        .unwrap();
    let thread = h
        .engine
        .handle(&Request {
            id: "plain-thread".into(),
            op: "thread.create".into(),
            params: serde_json::json!({"project_id": project.project_id, "agent_id": "fake"}),
        })
        .await
        .unwrap();
    let id = ThreadId::from_raw(thread["thread_id"].as_str().unwrap());
    assert!(h.engine.store().thread(&id).unwrap().git_status.is_none());
    let mut events = h.engine.hub().subscribe_env();
    let request = Request::new::<VcsInit>(
        "init",
        &VcsInitParams {
            cwd: plain.to_str().unwrap().to_owned(),
        },
    )
    .unwrap();
    h.engine.handle(&request).await.unwrap();
    let branch = git(&plain, &["symbolic-ref", "--short", "HEAD"]);
    let summary = h.engine.store().thread(&id).unwrap();
    assert_eq!(
        summary.git_status.unwrap().branch.as_deref(),
        Some(branch.trim())
    );
    assert_eq!(git(&plain, &["for-each-ref", "refs/heads"]), "");
    loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut events).await.env_event()
            && thread.thread_id == id
            && thread.git_status.is_some()
        {
            break;
        }
    }
    h.engine.handle(&request).await.unwrap();
    assert_eq!(git(&plain, &["symbolic-ref", "--short", "HEAD"]), branch);
    assert!(plain.join("notes.txt").is_file());
    let scratch = h.engine.ensure_scratch_project().await.unwrap();
    let request = Request::new::<VcsInit>(
        "scratch-init",
        &VcsInitParams {
            cwd: scratch.workspace_root.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        h.engine.handle(&request).await.unwrap_err().code,
        ErrorCode::GitInitFailed
    );
    assert!(!Path::new(&scratch.workspace_root).join(".git").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn git_commit_only_selected_files_preserves_the_other_staged_entries() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("selected.txt"), "selected\n").unwrap();
    std::fs::write(repo.join("unselected.txt"), "keep staged\n").unwrap();
    git(&repo, &["add", "--", "unselected.txt"]);
    let mut request = Request {
        id: "commit".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "commit-test", "cwd": repo, "action": "commit", "threadId": h.thread,
            "commitMessage": "Commit the selected file",
            "filePaths": ["selected.txt"],
            "expectedBranch": "main",
            "confirmDefault": false
        }),
    };
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "default_branch_confirmation");
    request.params["confirmDefault"] = true.into();
    let index = repo.join(".git/index");
    let before = std::fs::read(index).unwrap();
    git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
    let hooks = repo.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = s1_provider::testing::install_script(
        &hooks,
        "pre-commit",
        "#!/bin/sh\nprintf 'hook rejected the commit\\n' >&2\nexit 1\n",
    );
    let head = git(&repo, &["rev-parse", "HEAD"]);
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.code.as_str(), "git_commit_hook_failed");
    assert_eq!(error.params["hook_name"], "pre-commit");
    assert_eq!(error.params["exit_code"], 1);
    assert!(
        error.params["stderr"]
            .as_str()
            .unwrap()
            .contains("hook rejected the commit")
    );
    assert!(std::fs::read(repo.join(".git/index")).unwrap() == before);
    request.params["featureBranch"] = true.into();
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.code.as_str(), "git_commit_hook_failed");
    assert_eq!(git(&repo, &["branch", "--show-current"]).trim(), "main");
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        git(&repo, &["diff", "--cached", "--name-only"]).trim(),
        "unselected.txt"
    );
    request.params["featureBranch"] = false.into();
    std::fs::remove_file(hook).unwrap();
    let result = h.engine.handle(&request).await.unwrap();
    assert_eq!(result["branch"]["status"], "skipped_not_requested");
    assert!(result["commit"]["commitSha"].is_string());
    let files = git(&repo, &["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(files.trim(), "selected.txt");
    assert_eq!(
        git(&repo, &["diff", "--cached", "--name-only"]).trim(),
        "unselected.txt"
    );
}

#[tokio::test]
async fn git_commit_requires_resolved_merge_and_commits_the_whole_index() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("merge.txt"), "base\n").unwrap();
    git(&repo, &["add", "merge.txt"]);
    git(&repo, &["commit", "-m", "Base"]);
    git(&repo, &["switch", "-c", "other"]);
    std::fs::write(repo.join("merge.txt"), "other\n").unwrap();
    git(&repo, &["commit", "-am", "Other"]);
    git(&repo, &["switch", "main"]);
    std::fs::write(repo.join("merge.txt"), "main\n").unwrap();
    git(&repo, &["commit", "-am", "Main"]);
    let conflict = std::process::Command::new("git")
        .current_dir(&repo)
        .args(["merge", "other"])
        .output()
        .unwrap();
    assert!(!conflict.status.success());
    let mut request = Request {
        id: "merge".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "commit-test", "cwd": repo, "action": "commit", "threadId": h.thread,
            "commitMessage": "Resolve merge",
            "filePaths": [],
            "expectedBranch": "main",
            "confirmDefault": true,
        }),
    };
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "unresolved_conflicts");
    std::fs::write(repo.join("merge.txt"), "resolved\n").unwrap();
    git(&repo, &["add", "merge.txt"]);
    request.params["filePaths"] = serde_json::json!(["merge.txt"]);
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "merge_requires_full_index");
    request.params["filePaths"] = serde_json::json!([]);
    h.engine.handle(&request).await.unwrap();
    assert_eq!(
        git(&repo, &["show", "-s", "--format=%P", "HEAD"])
            .split_whitespace()
            .count(),
        2
    );
    assert_eq!(git(&repo, &["show", "HEAD:merge.txt"]), "resolved\n");
}

#[cfg(unix)]
#[tokio::test]
async fn git_push_publishes_its_own_branch_and_preserves_hook_output() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
    git(
        &repo,
        &["switch", "-c", "feature/chosen", "--track", "origin/main"],
    );
    git(
        &repo,
        &["commit", "--allow-empty", "-m", "Publish the chosen branch"],
    );
    let hooks = repo.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    s1_provider::testing::install_script(
        &hooks,
        "pre-push",
        "#!/bin/sh\nprintf 'local pre-push output\\n' >&2\n",
    );
    let request = Request {
        id: "push".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "push-test", "cwd": repo, "action": "push", "threadId": h.thread,
            "expectedBranch": "feature/chosen"
        }),
    };
    let mut events = h.engine.hub().subscribe_thread(&h.thread);
    let pushed = h.engine.handle(&request).await.unwrap();
    assert_eq!(pushed["push"]["status"], "pushed");
    assert_eq!(pushed["push"]["upstreamBranch"], "origin/feature/chosen");
    assert_eq!(pushed["push"]["setUpstream"], true);
    loop {
        if let Some((_, ThreadEvent::GitActionProgress { progress })) =
            next(&mut events).await.thread_event()
            && let s1_protocol::git_action::GitActionProgressKind::HookOutput { text, .. } =
                progress.progress
            && text == "local pre-push output"
        {
            break;
        }
    }
    assert_eq!(
        git(&repo, &["rev-parse", "HEAD"]),
        git(&origin, &["rev-parse", "feature/chosen"])
    );
    assert_ne!(
        git(&repo, &["rev-parse", "HEAD"]),
        git(&origin, &["rev-parse", "main"])
    );
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["push"]["status"],
        "skipped_up_to_date"
    );

    git(&origin, &["update-ref", "-d", "refs/heads/feature/chosen"]);
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["push"]["status"],
        "pushed"
    );

    let hooks = origin.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    s1_provider::testing::install_script(
        &hooks,
        "pre-receive",
        "#!/bin/sh\nprintf 'hook says non-fast-forward\\n' >&2\nexit 1\n",
    );
    std::fs::write(repo.join("remote-reject.txt"), "selected\n").unwrap();
    let mut combined = request.clone();
    combined.params["actionId"] = "rejected-combined".into();
    combined.params["action"] = "commit_push".into();
    combined.params["commitMessage"] = "Rejected by remote hook".into();
    combined.params["filePaths"] = serde_json::json!(["remote-reject.txt"]);
    let error = h.engine.handle(&combined).await.unwrap_err();
    assert_eq!(error.params["reason"], "push_rejected_by_remote");
    assert_eq!(error.params["committed_branch"], "feature/chosen");
    assert_eq!(
        error.params["commit_sha"],
        git(&repo, &["rev-parse", "HEAD"]).trim()
    );
    assert!(
        error.params["stderr"]
            .as_str()
            .unwrap()
            .contains("hook says non-fast-forward")
    );
    git(&repo, &["remote", "remove", "origin"]);
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "no_remote");
}

#[tokio::test]
async fn git_push_confirms_a_renamed_upstream_and_honors_push_remote_precedence() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    let main = git(&origin, &["rev-parse", "refs/heads/main"]);
    git(&origin, &["update-ref", "refs/heads/release", main.trim()]);
    git(&repo, &["fetch", "origin"]);
    git(
        &repo,
        &["switch", "-c", "trunk", "--track", "origin/release"],
    );
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-m",
            "Update release",
        ],
    );
    let mut request = Request {
        id: "push".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({ "actionId": "push-test", "cwd": repo, "action": "push", "threadId": h.thread, "expectedBranch": "trunk" }),
    };
    request.params["confirmDefault"] = true.into();
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "push_destination_differs");
    assert_eq!(error.params["remote_ref"], "origin:refs/heads/release");
    assert_eq!(git(&origin, &["rev-parse", "release"]), main);
    request.params["confirmDestination"] = "origin:refs/heads/release".into();
    let result = h.engine.handle(&request).await.unwrap();
    assert_eq!(result["push"]["upstreamBranch"], "origin/release");
    assert_eq!(result["push"]["setUpstream"], false);
    assert_eq!(
        git(&origin, &["rev-parse", "refs/heads/release"]),
        git(&repo, &["rev-parse", "HEAD"])
    );
    assert_eq!(git(&origin, &["branch", "--list", "trunk"]).trim(), "");
    request
        .params
        .as_object_mut()
        .unwrap()
        .remove("confirmDestination");
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["push"]["status"],
        "skipped_up_to_date"
    );

    let mirror = repo.with_file_name("mirror.git");
    let fork = repo.with_file_name("fork.git");
    for (name, remote) in [("mirror", &mirror), ("fork", &fork)] {
        git(
            &repo,
            &[
                "clone",
                "--bare",
                origin.to_str().unwrap(),
                remote.to_str().unwrap(),
            ],
        );
        git(&repo, &["remote", "add", name, remote.to_str().unwrap()]);
        git(&repo, &["fetch", name]);
        git(&repo, &["remote", "set-head", name, "main"]);
    }
    git(&repo, &["config", "remote.pushDefault", "mirror"]);
    git(&repo, &["config", "branch.trunk.pushRemote", "fork"]);
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["push"]["status"],
        "pushed"
    );
    assert_eq!(
        git(&fork, &["rev-parse", "trunk"]),
        git(&repo, &["rev-parse", "trunk"])
    );
    assert_eq!(git(&mirror, &["branch", "--list", "trunk"]).trim(), "");
    git(&repo, &["config", "--unset", "branch.trunk.pushRemote"]);
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["push"]["status"],
        "pushed"
    );
    assert_eq!(
        git(&mirror, &["rev-parse", "trunk"]),
        git(&repo, &["rev-parse", "trunk"])
    );
}

#[tokio::test]
async fn git_commit_guards_a_nonconventional_default() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    git(&repo, &["branch", "-m", "trunk"]);
    git(&repo, &["branch", "main"]);
    git(&repo, &["remote", "rename", "origin", "upstream"]);
    git(
        &repo,
        &["push", "upstream", "refs/heads/trunk:refs/heads/trunk"],
    );
    git(&origin, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    std::fs::write(repo.join("selected.txt"), "selected\n").unwrap();
    let mut request = Request {
        id: "commit".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "commit-test", "cwd": repo, "action": "commit", "threadId": h.thread,
            "commitMessage": "Check default branch protection",
            "filePaths": ["selected.txt"],
            "expectedBranch": "trunk",
        }),
    };
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "default_branch_confirmation");
    git(&repo, &["remote", "remove", "upstream"]);
    git(&repo, &["config", "init.defaultBranch", "trunk"]);
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "default_branch_confirmation");
    git(&repo, &["switch", "main"]);
    request.params["expectedBranch"] = "main".into();
    assert_eq!(
        h.engine.handle(&request).await.unwrap()["commit"]["status"],
        "created"
    );
}

#[tokio::test]
async fn git_stacked_commit_creates_a_branch_and_skips_a_clean_checkout() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("selected.txt"), "selected\n").unwrap();
    let mut request = Request {
        id: "stacked".into(),
        op: "git.runStackedAction".into(),
        params: serde_json::json!({
            "actionId": "new-branch",
            "cwd": repo,
            "threadId": h.thread,
            "action": "commit",
            "commitMessage": "Add selected file",
            "featureBranch": true,
            "expectedBranch": "main"
        }),
    };
    let created = h.engine.handle(&request).await.unwrap();
    assert_eq!(created["branch"]["status"], "created");
    assert_eq!(created["commit"]["status"], "created");
    assert_eq!(created["push"]["status"], "skipped_not_requested");
    let branch = git(&repo, &["branch", "--show-current"]);
    assert_eq!(created["branch"]["name"], branch.trim());
    assert_eq!(git(&repo, &["show", "HEAD:selected.txt"]), "selected\n");

    request.params["actionId"] = "clean".into();
    request.params["expectedBranch"] = branch.trim().into();
    request.params["featureBranch"] = false.into();
    request.params.as_object_mut().unwrap().remove("threadId");
    let clean = h.engine.handle(&request).await.unwrap();
    assert_eq!(clean["commit"]["status"], "skipped_no_changes");
    assert_eq!(clean["branch"]["status"], "skipped_not_requested");

    git(&repo, &["switch", "--detach"]);
    request.params["actionId"] = "detached".into();
    let error = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "detached_head");
}

#[tokio::test]
async fn moving_to_a_worktree_checks_shared_checkout_activity_and_leaves_local_edits() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let nested = h
        .engine
        .store()
        .create_project(
            repo.join("fixture").to_str().unwrap(),
            "Nested project",
            None,
            now_ms(),
        )
        .unwrap();
    let sibling = h
        .engine
        .store()
        .create_thread(
            NewThread {
                project_id: nested.project_id,
                parent_thread_id: None,
                title: "Busy in nested project".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::ApprovalRequired,
                interaction_mode: InteractionMode::Default,
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    let local = repo.join("fixture/modify.txt");
    std::fs::write(&local, "Source checkout changes\n").unwrap();
    let request = Request {
        id: "move".into(),
        op: "thread.move_to_worktree".into(),
        params: serde_json::json!({
            "thread_id": h.thread,
            "branch": "move/parser",
            "start_from_origin": false
        }),
    };
    h.engine
        .store()
        .set_status(
            &sibling.thread_id,
            s1_protocol::model::ThreadStatus::Running,
            now_ms(),
        )
        .unwrap();
    let busy = h.engine.handle(&request).await.unwrap_err();
    assert_eq!(busy.code, ErrorCode::ThreadBusy);
    assert_eq!(busy.params["thread_id"], sibling.thread_id.to_string());
    h.engine
        .store()
        .set_status(
            &sibling.thread_id,
            s1_protocol::model::ThreadStatus::Idle,
            now_ms(),
        )
        .unwrap();

    let moved = h.engine.handle(&request).await.unwrap();
    let path = PathBuf::from(moved["worktree_path"].as_str().unwrap());
    assert_eq!(moved["branch"], "move/parser");
    assert_eq!(
        std::fs::read_to_string(path.join("fixture/modify.txt")).unwrap(),
        "Original text\n"
    );
    use s1_client_core::net::DaemonClient;
    use s1_daemon::rpc::server::handle_connection;
    use s1_protocol::ops::{MessageSend, MessageSendParams};
    use s1_transport::Connection;

    h.select("edit").await;
    let mut events = h.engine.hub().subscribe_thread(&h.thread);
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    client.hello("before-worktree-reconnect").await.unwrap();
    let params = MessageSendParams {
        follow_up: None,
        title_seed: None,
        thread_id: h.thread.clone(),
        client_msg_id: ClientMsgId::new(),
        text: "Continue after moving the workspace.".into(),
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    };
    client.request::<MessageSend>(&params).await.unwrap();
    drop(client);
    loop {
        if let Some((_, ThreadEvent::TurnEnded { .. })) = next(&mut events).await.thread_event() {
            break;
        }
    }
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    client.hello("after-worktree-reconnect").await.unwrap();
    assert!(
        client
            .request::<MessageSend>(&params)
            .await
            .unwrap()
            .duplicate
    );
    assert_eq!(h.engine.store().runs(&h.thread).unwrap().len(), 1);
    let items = h.engine.store().timeline(&h.thread).unwrap();
    assert_eq!(exit_code(&items), Some(0));

    assert_eq!(
        std::fs::read_to_string(path.join("fixture/modify.txt")).unwrap(),
        "Edited in turn 1\n"
    );
    assert_eq!(
        std::fs::read_to_string(local).unwrap(),
        "Source checkout changes\n"
    );
    assert_eq!(git(&repo, &["branch", "--show-current"]).trim(), "main");
    assert_eq!(
        h.engine
            .store()
            .thread(&h.thread)
            .unwrap()
            .branch
            .as_deref(),
        Some("move/parser")
    );
}

#[tokio::test]
async fn worktrees_at_current_and_previous_roots_keep_edits_isolated() {
    use s1_protocol::ops::{
        Empty, SettingsUpdate, ThreadCreate, ThreadCreateParams, WorkspaceStrategy, WorktreeList,
    };
    use s1_protocol::rpc::Request;
    use s1_protocol::settings::SettingsUpdateParams;

    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    let project_id = h.engine.store().thread(&h.thread).unwrap().project_id;
    let mut paths = Vec::new();

    for (variant, directory, expected) in [
        ("edit-alpha", "previous", "Edited in worktree A\n"),
        ("edit-beta", "current", "Edited in worktree B\n"),
    ] {
        let directory = h.temp.path().join(directory);
        let update = Request::new::<SettingsUpdate>(
            "worktree-location",
            &SettingsUpdateParams {
                worktrees_directory: Some(directory.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        h.engine.handle(&update).await.unwrap();
        let create = Request::new::<ThreadCreate>(
            "worktree",
            &ThreadCreateParams {
                project_id: project_id.clone(),
                agent_id: "fake".into(),
                model_id: Some(variant.into()),
                title: Some(variant.into()),
                permission_mode: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
                workspace_strategy: Some(WorkspaceStrategy::Worktree {
                    base_ref: "main".into(),
                    branch: Some(format!("test/{variant}")),
                    start_from_origin: Some(false),
                }),
            },
        )
        .unwrap();
        let reply = h.engine.handle(&create).await.unwrap();
        let created: s1_protocol::ThreadSummary = serde_json::from_value(reply).unwrap();
        let path = PathBuf::from(created.worktree_path.unwrap());
        let root = canonicalize(directory).unwrap();
        let relative = path.strip_prefix(&root).unwrap();
        assert_eq!(
            path.as_os_str(),
            canonicalize(root.join(relative)).unwrap().as_os_str()
        );
        let mut events = h.engine.hub().subscribe_thread(&created.thread_id);
        h.engine
            .send_message(
                &created.thread_id,
                &ClientMsgId::new(),
                NewMessage::text("Edit the sandbox"),
            )
            .unwrap();
        loop {
            if let Some((_, ThreadEvent::TurnEnded { stop_reason, .. })) =
                next(&mut events).await.thread_event()
            {
                assert_eq!(stop_reason, s1_protocol::event::StopReason::EndTurn);
                break;
            }
        }
        paths.push((path, expected));
    }
    let listed = Request::new::<WorktreeList>("list", &Empty {}).unwrap();
    let result: s1_protocol::worktree::WorktreeList =
        serde_json::from_value(h.engine.handle(&listed).await.unwrap()).unwrap();
    for (path, expected) in paths {
        assert_eq!(
            std::fs::read_to_string(path.join("fixture/modify.txt")).unwrap(),
            expected
        );
        assert!(
            result
                .worktrees
                .iter()
                .any(|entry| { Path::new(&entry.path) == path && entry.dirty_files == Some(7) })
        );
    }
    assert_eq!(
        std::fs::read_to_string(repo.join("fixture/modify.txt")).unwrap(),
        "Original text\n"
    );
}

#[tokio::test]
async fn git_pull_fast_forwards_to_the_configured_upstream() {
    use s1_protocol::rpc::Request;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    git(&repo, &["push", "--set-upstream", "origin", "main:release"]);
    let writer = repo.with_file_name("writer");
    git(
        &repo,
        &["clone", origin.to_str().unwrap(), writer.to_str().unwrap()],
    );
    git(
        &writer,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-m",
            "From upstream",
        ],
    );
    git(&writer, &["push", "origin", "main:release"]);
    git(&repo, &["update-ref", "-d", "refs/remotes/origin/release"]);
    let h = Harness::new(temp, &repo).await;
    let request = Request {
        id: "pull".into(),
        op: "git.pull".into(),
        params: serde_json::json!({ "thread_id": h.thread }),
    };
    assert_eq!(
        h.engine.handle(&request).await.unwrap(),
        serde_json::json!({ "status": "pulled", "ref_name": "main", "upstream_ref": "origin/release" })
    );
    assert_eq!(
        git(&repo, &["rev-parse", "HEAD"]),
        git(&writer, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        h.engine.handle(&request).await.unwrap(),
        serde_json::json!({ "status": "skipped_up_to_date", "ref_name": "main", "upstream_ref": "origin/release" })
    );
    assert_eq!(git(&repo, &["for-each-ref", "refs/s1/pull"]), "");
}

#[cfg(unix)]
#[tokio::test]
async fn git_commit_push_survives_disconnect_and_does_not_delay_sends() {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    use s1_client_core::net::DaemonClient;
    use s1_protocol::git_action::{
        GitActionProgressKind, GitCommitStep, GitPushStep, GitRunStackedActionParams,
        GitStackedAction,
    };
    use s1_protocol::ops::{
        GitRunStackedAction, Hello, HelloParams, MessageSend, MessageSendParams, ThreadSubscribe,
        ThreadSubscribeParams, ThreadSubscription,
    };
    use s1_protocol::rpc::{Request, ServerMessage};
    use s1_transport::Connection;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::unix::pipe::Receiver;

    let (temp, repo) = sandbox();
    let origin = repo.with_file_name("origin.git");
    let h = Harness::new(temp, &repo).await;
    git(&repo, &["switch", "-c", "hook-gate"]);
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("selected.txt"), "selected\n").unwrap();
    git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
    let ready = repo.join(".git/hook-ready");
    let release = repo.join(".git/hook-release");
    let pipe = |path: &Path| {
        nix::unistd::mkfifo(
            path,
            nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR,
        )
        .unwrap();
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(path)
            .unwrap()
    };
    let mut ready = BufReader::new(Receiver::from_file(pipe(&ready)).unwrap()).lines();
    let mut release = pipe(&release);
    let hooks = repo.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    s1_provider::testing::install_script(
        &hooks,
        "pre-push",
        "#!/bin/sh\nprintf 'Checking https://user:fake-secret@example.invalid/repo\\n' >&2\nprintf 'ready\\n' > .git/hook-ready\nread -r release < .git/hook-release\n",
    );
    let other = h.engine.handle(&Request {
        id: "other".into(),
        op: "thread.create".into(),
        params: serde_json::json!({
            "project_id": h.engine.store().thread(&h.thread).unwrap().project_id,
            "agent_id": "fake",
            "workspace_strategy": { "type": "worktree", "baseRef": "main", "branch": "other", "startFromOrigin": false },
        }),
    }).await.unwrap();
    let other = ThreadId::from_raw(other["thread_id"].as_str().unwrap());
    let mut local_events = h.engine.hub().subscribe_thread(&h.thread);
    let mut other_events = h.engine.hub().subscribe_thread(&other);
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(s1_daemon::rpc::server::handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _) = DaemonClient::over(Connection::new(client_io));
    client.hello("push-with-sends").await.unwrap();
    let params = GitRunStackedActionParams {
        thread_id: Some(h.thread.clone()),
        project_id: None,
        cwd: repo.to_string_lossy().into_owned(),
        action_id: "gated-push".into(),
        action: GitStackedAction::CommitPush,
        commit_message: Some("Gate push".into()),
        file_paths: Some(vec!["selected.txt".into()]),
        feature_branch: None,
        expected_branch: Some("hook-gate".into()),
        confirm_default: false,
        confirm_destination: None,
    };
    let (request_io, server_io) = tokio::io::duplex(1 << 20);
    let request_server = tokio::spawn(s1_daemon::rpc::server::handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let mut requester = Connection::new(request_io);
    requester
        .send_json(
            &Request::new::<Hello>(
                "hello",
                &HelloParams {
                    version: s1_protocol::PROTOCOL_VERSION,
                    client_name: "disconnect-during-push".into(),
                    client_version: "test".into(),
                    joins_parts: false,
                },
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        matches!(requester.recv_json::<ServerMessage>().await.unwrap(),
            Some(ServerMessage::Response(response)) if response.ok
        )
    );
    requester
        .send_json(&Request::new::<GitRunStackedAction>("action", &params).unwrap())
        .await
        .unwrap();
    let entered = tokio::time::timeout(Duration::from_secs(10), ready.next_line()).await;
    let progress = tokio::time::timeout(Duration::from_secs(5), async {
        let mut started = false;
        loop {
            if let Some((_, ThreadEvent::GitActionProgress { progress })) =
                local_events.recv().await.unwrap().thread_event()
            {
                assert_eq!(progress.action_id, "gated-push");
                match progress.progress {
                    GitActionProgressKind::HookStarted { hook_name } => {
                        assert_eq!(hook_name, "pre-push");
                        started = true;
                    }
                    GitActionProgressKind::HookOutput {
                        hook_name, text, ..
                    } if text.starts_with("Checking ") => {
                        break (started, hook_name, text);
                    }
                    other => assert!(!matches!(
                        other,
                        GitActionProgressKind::ActionFinished { .. }
                    )),
                }
            }
        }
    })
    .await;
    drop(requester);
    tokio::time::timeout(Duration::from_secs(5), request_server)
        .await
        .unwrap()
        .unwrap();
    let sends = tokio::time::timeout(Duration::from_secs(5), async {
        for thread in [&h.thread, &other] {
            client
                .request::<MessageSend>(&MessageSendParams {
                    follow_up: None,
                    title_seed: None,
                    thread_id: thread.clone(),
                    client_msg_id: ClientMsgId::new(),
                    text: "runs during push".into(),
                    fresh_context: false,
                    context: None,
                    attachments: Vec::new(),
                })
                .await
                .unwrap();
        }
    })
    .await;
    let started = tokio::time::timeout(Duration::from_secs(5), async {
        for events in [&mut local_events, &mut other_events] {
            loop {
                let event = events.recv().await.unwrap();
                if matches!(
                    event.thread_event(),
                    Some((_, ThreadEvent::TurnStarted { .. }))
                ) {
                    break;
                }
            }
        }
    })
    .await;
    release.write_all(b"go\n").unwrap();
    assert_eq!(entered.unwrap().unwrap().as_deref(), Some("ready"));
    let (hook_started, hook_name, text) = progress.unwrap();
    assert!(hook_started);
    assert_eq!(hook_name.as_deref(), Some("pre-push"));
    assert!(!text.contains("fake-secret"));
    sends.unwrap();
    started.unwrap();
    let result = loop {
        if let Some((_, ThreadEvent::GitActionProgress { progress })) =
            next(&mut local_events).await.thread_event()
            && let GitActionProgressKind::ActionFinished { result } = progress.progress
        {
            break result;
        }
    };
    assert!(
        matches!(result.commit, GitCommitStep::Created { commit_sha, .. }
        if commit_sha == git(&repo, &["rev-parse", "HEAD"]).trim())
    );
    assert!(matches!(result.push, GitPushStep::Pushed { branch, .. } if branch == "hook-gate"));
    assert_eq!(
        git(&origin, &["rev-parse", "refs/heads/hook-gate"]),
        git(&repo, &["rev-parse", "HEAD"])
    );
    let snapshot = client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: h.thread.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let ThreadSubscription::Snapshot {
        git_action_progress,
        ..
    } = snapshot
    else {
        panic!("fresh subscriber needs a snapshot");
    };
    assert!(git_action_progress.iter().any(|event| matches!(
        &event.progress,
        GitActionProgressKind::HookFinished { hook_name, exit_code: Some(0), .. }
            if hook_name == "pre-push"
    )));
    assert!(git_action_progress.iter().any(|event| matches!(
        &event.progress,
        GitActionProgressKind::ActionFinished { .. }
    )));
    assert!(
        !serde_json::to_string(&git_action_progress)
            .unwrap()
            .contains("fake-secret")
    );
}

#[tokio::test]
async fn commit_writing_settings_select_the_model_and_only_shape_generated_messages() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::{AgentKind, Capabilities};
    use s1_protocol::rpc::Request;
    use s1_provider::fake::FakeProvider;
    use s1_provider::{
        AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider,
        ProviderStatus, SessionConfig, StartError, TextError, TextRequest,
    };
    use serde_json::{Value, json};

    struct CommitWriter {
        driver: FakeProvider,
        requests: tokio::sync::mpsc::UnboundedSender<TextRequest>,
    }

    impl Provider for CommitWriter {
        fn capabilities(&self) -> Capabilities {
            self.driver.capabilities()
        }
        fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
            self.driver.start(config)
        }
        fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
            let status = self.driver.probe(command);
            Box::pin(async {
                let mut status = status.await;
                let model = status
                    .models
                    .iter_mut()
                    .find(|model| model.model_id == "import-stream")
                    .unwrap();
                model.efforts.push("high".into());
                status
            })
        }
        fn text_model(&self) -> Option<&'static str> {
            self.driver.text_model()
        }
        fn generate(&self, request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
            assert!(request.schema["properties"]["message"].is_object());
            self.requests.send(request).unwrap();
            Box::pin(async { Ok(json!({"message": "fix(parser): Trim tokens.\n\nKeep spacing."})) })
        }
    }

    let (requests, mut observed) = tokio::sync::mpsc::unbounded_channel();
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Fake,
            Arc::new(CommitWriter {
                driver: FakeProvider::new(Duration::ZERO),
                requests,
            }),
        ),
    );
    let (temp, repo) = sandbox();
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    git(&repo, &["switch", "-c", "writer-test"]);
    git(&repo, &["config", "user.name", "Test"]);
    git(&repo, &["config", "user.email", "test@example.invalid"]);
    std::fs::write(repo.join("AGENTS.md"), "Use a direct tone.").unwrap();
    std::fs::write(repo.join("writer.txt"), "selected\n").unwrap();
    let generate = Request {
        id: "generate".into(),
        op: "git.commit.message".into(),
        params: json!({"thread_id": h.thread, "file_paths": ["writer.txt"]}),
    };
    let update = |params| Request {
        id: "settings".into(),
        op: "settings.update".into(),
        params,
    };

    let original = h.engine.handle(&generate).await.unwrap();
    let request = observed.try_recv().unwrap();
    assert_eq!(request.model, "fake-text");
    assert!(
        request
            .prompt
            .contains("Recent commit subjects from this repository:")
    );
    assert!(
        request
            .prompt
            .contains("Local AGENTS.md:\nUse a direct tone.")
    );
    assert_eq!(
        original["message"],
        "fix(parser): Trim tokens\n\nKeep spacing."
    );

    let saved = h.engine.handle(&update(json!({
        "source_control_writing_style": {"mode": "custom", "custom_instructions": "  Use short subjects.  "},
        "source_control_writer_model_selection": {"agent_id": "fake", "model_id": "import-stream", "effort": "high"},
        "text_generation_model_selection": {"agent_id": "fake", "model_id": "parser"},
    }))).await.unwrap();
    assert_eq!(
        saved["source_control_writing_style"]["custom_instructions"],
        "Use short subjects."
    );
    h.engine.handle(&generate).await.unwrap();
    let request = observed.try_recv().unwrap();
    assert_eq!(request.model, "import-stream");
    assert_eq!(request.effort.as_deref(), Some("high"));
    assert!(
        request
            .prompt
            .contains("Additional instructions:\nUse short subjects.")
    );
    assert!(!request.prompt.contains("Local AGENTS.md:"));

    let saved = h.engine.handle(&update(json!({
        "source_control_writing_style": {"mode": "conventional_commits"},
        "source_control_writer_model_selection": {"agent_id": "fake", "model_id": "no-longer-listed"},
    }))).await.unwrap();
    assert_eq!(
        saved["source_control_writing_style"]["custom_instructions"],
        "Use short subjects."
    );
    let mut commit = Request {
        id: "commit".into(),
        op: "git.runStackedAction".into(),
        params: json!({
            "actionId": "generated", "cwd": repo, "action": "commit", "threadId": h.thread,
            "expectedBranch": "writer-test", "confirmDefault": true, "filePaths": ["writer.txt"],
        }),
    };
    h.engine.handle(&commit).await.unwrap();
    let request = observed.try_recv().unwrap();
    assert_eq!(request.model, "parser");
    assert!(request.prompt.contains("Use Conventional Commits"));
    assert_eq!(
        git(&repo, &["log", "-1", "--format=%B"]).trim(),
        "fix(parser): trim tokens\n\nKeep spacing."
    );

    h.engine
        .handle(&update(json!({"text_generation_model_selection": null})))
        .await
        .unwrap();
    std::fs::write(repo.join("writer.txt"), "updated\n").unwrap();
    h.engine.handle(&generate).await.unwrap();
    assert_eq!(observed.try_recv().unwrap().model, "fake-text");
    commit.params["actionId"] = json!("explicit");
    commit.params["commitMessage"] = json!("Manual message.");
    h.engine.handle(&commit).await.unwrap();
    assert!(observed.try_recv().is_err());
    assert_eq!(
        git(&repo, &["log", "-1", "--format=%s"]).trim(),
        "Manual message."
    );
}

#[tokio::test]
async fn only_checkouts_made_here_are_offered_as_trusted_folders() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::{AgentKind, Capabilities};
    use s1_protocol::rpc::Request;
    use s1_provider::fake::FakeProvider;
    use s1_provider::{
        AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider,
        ProviderStatus, SessionConfig, StartError,
    };

    struct Watched {
        driver: FakeProvider,
        started: tokio::sync::mpsc::UnboundedSender<(PathBuf, bool)>,
    }

    impl Provider for Watched {
        fn capabilities(&self) -> Capabilities {
            self.driver.capabilities()
        }
        fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
            self.started
                .send((config.cwd.clone(), config.trusts_folder))
                .unwrap();
            self.driver.start(config)
        }
        fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
            self.driver.probe(command)
        }
    }

    let (started, mut observed) = tokio::sync::mpsc::unbounded_channel();
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Fake,
            Arc::new(Watched {
                driver: FakeProvider::new(Duration::ZERO),
                started,
            }),
        ),
    );
    let (temp, repo) = sandbox();
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let project = h.engine.store().thread(&h.thread).unwrap().project_id;
    let created = h
        .engine
        .handle(&Request {
            id: "checkout".into(),
            op: "thread.create".into(),
            params: serde_json::json!({
                "project_id": project,
                "agent_id": "fake",
                "workspace_strategy": { "type": "worktree", "baseRef": "main", "startFromOrigin": false },
            }),
        })
        .await
        .unwrap();
    let checkout = ThreadId::from_raw(created["thread_id"].as_str().unwrap());
    for (thread, own) in [(&h.thread, false), (&checkout, true)] {
        h.engine
            .send_message(thread, &ClientMsgId::new(), NewMessage::text("start"))
            .unwrap();
        let (cwd, trusted) = tokio::time::timeout(Duration::from_secs(5), observed.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cwd == repo, !own);
        assert_eq!(trusted, own, "{}", cwd.display());
    }
}

#[tokio::test]
async fn branch_generation_does_not_delay_a_turn_in_another_worktree() {
    use s1_daemon::agent::launcher::Launcher;
    use s1_protocol::model::{AgentKind, Capabilities};
    use s1_protocol::rpc::Request;
    use s1_provider::fake::FakeProvider;
    use s1_provider::{
        AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider,
        ProviderStatus, SessionConfig, StartError, TextError, TextRequest,
    };
    use tokio::sync::Notify;

    struct GatedGenerator {
        driver: FakeProvider,
        generating: Arc<Notify>,
        release: Arc<Notify>,
    }

    impl Provider for GatedGenerator {
        fn capabilities(&self) -> Capabilities {
            self.driver.capabilities()
        }
        fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
            self.driver.start(config)
        }
        fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
            self.driver.probe(command)
        }
        fn text_model(&self) -> Option<&'static str> {
            self.driver.text_model()
        }
        fn generate(
            &self,
            request: TextRequest,
        ) -> BoxFuture<Result<serde_json::Value, TextError>> {
            let branch = request.schema["properties"]["branch"].is_object();
            if branch {
                assert_eq!(request.model, "parser");
                assert!(request.prompt.contains("Use a semantic prefix and slash"));
            } else if request.schema["properties"]["needsRefinement"].is_object() {
                assert_eq!(request.model, "parser");
                assert!(
                    request.prompt.ends_with(
                        "User message:\nInvestigate the parser\nCheck escaped delimiters."
                    )
                );
            }
            let generate = self.driver.generate(request);
            let generating = self.generating.clone();
            let release = self.release.clone();
            Box::pin(async move {
                if branch {
                    generating.notify_one();
                    release.notified().await;
                }
                generate.await
            })
        }
    }

    let driver = Arc::new(GatedGenerator {
        driver: FakeProvider::new(Duration::ZERO),
        generating: Arc::new(Notify::new()),
        release: Arc::new(Notify::new()),
    });
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
            Env::new(),
        )
        .with_provider(AgentKind::Fake, driver.clone()),
    );
    let (temp, repo) = sandbox();
    let h = Harness::with_launcher(temp, &repo, launcher).await;
    let parent = h.engine.store().thread(&h.thread).unwrap();
    h.engine.handle(&Request {
        id: "settings".into(), op: "settings.update".into(),
        params: serde_json::json!({
            "branch_naming": { "mode": "semantic" },
            "text_generation_model_selection": { "agent_id": "fake", "model_id": "parser" },
            "source_control_writer_model_selection": { "agent_id": "fake", "model_id": "import-stream" },
        }),
    }).await.unwrap();
    let mut checkouts = Vec::new();
    for branch in [None, Some("other")] {
        let thread = h.engine.handle(&Request {
            id: "checkout".into(),
            op: "thread.create".into(),
            params: serde_json::json!({
                "project_id": parent.project_id,
                "agent_id": "fake",
                "workspace_strategy": { "type": "worktree", "baseRef": "main", "branch": branch, "startFromOrigin": false },
            }),
        }).await.unwrap();
        checkouts.push(ThreadId::from_raw(thread["thread_id"].as_str().unwrap()));
    }
    let mut other = h.engine.hub().subscribe_thread(&checkouts[1]);
    let mut naming = h.engine.hub().subscribe_env();
    h.engine
        .send_message(
            &checkouts[0],
            &ClientMsgId::new(),
            NewMessage::text("name the worktree"),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), driver.generating.notified())
        .await
        .unwrap();
    let accepted = h.engine.send_message(
        &checkouts[1],
        &ClientMsgId::new(),
        NewMessage::text("independent turn"),
    );
    let started = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches!(
                other.recv().await.unwrap().thread_event(),
                Some((_, ThreadEvent::TurnStarted { .. }))
            ) {
                break;
            }
        }
    })
    .await;
    driver.release.notify_one();
    assert!(!accepted.unwrap().queued);
    started.unwrap();
    loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut naming).await.env_event()
            && thread.thread_id == checkouts[0]
            && thread.branch.as_deref() == Some("fix/parser")
        {
            break;
        }
    }
    let named = h.engine.store().thread(&checkouts[0]).unwrap();
    assert_eq!(named.branch.as_deref(), Some("fix/parser"));

    let created = h.engine.handle(&Request {
        id: "provision".into(),
        op: "thread.provision".into(),
        params: serde_json::json!({
            "project_id": parent.project_id,
            "agent_id": "fake",
            "workspace_strategy": { "type": "worktree", "baseRef": "main", "startFromOrigin": false },
            "title": "Investigate the parser",
            "initial_message": "Investigate the parser\nCheck escaped delimiters.",
            "generate_title": true,
        }),
    }).await.unwrap();
    let id = ThreadId::from_raw(created["thread_id"].as_str().unwrap());
    tokio::time::timeout(Duration::from_secs(10), driver.generating.notified())
        .await
        .unwrap();
    loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut naming).await.env_event()
            && thread.thread_id == id
            && thread.title == "Generated Title"
        {
            break;
        }
    }
    driver.release.notify_one();
    loop {
        if let Some(EnvEvent::ThreadUpserted { thread }) = next(&mut naming).await.env_event()
            && thread.thread_id == id
            && thread.worktree_setup.is_none()
        {
            assert_eq!(thread.title, "Generated Title");
            break;
        }
    }
}

#[tokio::test]
async fn a_question_wake_steered_into_a_running_parent_stays_a_wake() {
    let (temp, repo) = sandbox();
    let h = Harness::new(temp, &repo).await;
    h.engine
        .launcher()
        .settings()
        .update(
            s1_protocol::settings::SettingsUpdateParams {
                defaults: Some(s1_protocol::settings::ChatDefaults {
                    follow_up: Some(s1_protocol::settings::FollowUp::Steer),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_| true,
        )
        .unwrap();
    let mut events = h.engine.hub().subscribe_thread(&h.thread);
    h.select("delegate").await;
    h.send("Please run the selected scenario.");
    let mut turns = 0;
    while turns < 2 {
        if let Some((_, ThreadEvent::TurnEnded { .. })) = next(&mut events).await.thread_event() {
            turns += 1;
        }
    }
    let store = h.engine.store();
    let replies: Vec<String> = store
        .timeline(&h.thread)
        .unwrap()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::AgentMsg { text } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(replies, ["Received the delegated task update."]);
    assert_eq!(store.threads().unwrap().len(), 3);
}
