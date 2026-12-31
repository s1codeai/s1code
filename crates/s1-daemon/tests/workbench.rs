use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::event::EnvEvent;
use s1_protocol::git_action::{GitCommitStep, GitRunStackedActionParams, GitStackedAction};
use s1_protocol::model::ThreadSummary;
use s1_protocol::ops::{
    AgentWorkspaceCatalog, EditorList, EditorOpen, Empty, EnvSubscribe, GitCommitsList, GitDiffGet,
    GitRefsList, GitRunStackedAction, GitSummaryGet, MessageSend, MessageSendParams, ProjectCreate,
    ProjectCreateParams, SettingsUpdate, ThreadCreate, ThreadCreateParams, ThreadMoveToWorktree,
    ThreadRef, ThreadSelectBranch, ThreadSubscribe, ThreadSubscribeParams, ThreadUnsubscribe,
    VcsCreateRef, VcsListRefs, VcsSwitchRef, WorkspaceEntriesList, WorkspaceSearchQuery,
};
use s1_protocol::platform::canonicalize;
use s1_protocol::rpc::EventFrame;
use s1_protocol::settings::{GitFetchInterval, ProjectAutoPullUpdate, SettingsUpdateParams};
use s1_protocol::workbench::{
    DiffScope, EditorKind, EditorOpenParams, EntryKind, GitCommitsParams, GitDiff, GitDiffParams,
    GitFileStatus, ThreadSelectBranchParams, VcsCreateRefParams, VcsListRefsParams,
    VcsListRefsResult, VcsRefFailure, VcsRefKind, VcsSwitchRefParams, WorkspaceEntries,
    WorkspaceEntriesParams, WorkspaceSearchKind, WorkspaceSearchParams, WorkspaceSearchRoot,
};
use s1_protocol::worktree::ThreadMoveToWorktreeParams;
use s1_protocol::{ProjectSummary, SkillScope, ThreadId, WorkspaceCatalogParams};
use s1_transport::Connection;

mod common;

struct Harness {
    store: Arc<Store>,
    client: DaemonClient,
    events: tokio::sync::mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    thread: ThreadId,
    dir: tempfile::TempDir,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let null_path = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let hooks_path = format!("core.hooksPath={null_path}");
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            &hooks_path,
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", null_path)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8(output.stdout).unwrap()
}

fn write(dir: &Path, path: &str, text: &str) {
    let full = dir.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    write(dir, ".gitignore", "target/\n*.log\n");
    write(dir, "src/a.txt", "one\ntwo\n");
    write(dir, "src/b.txt", "keep\n");
    write(dir, "README.md", "# demo\n");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "init"]);
    git(dir, &["checkout", "-q", "-b", "feat"]);
    write(dir, "src/a.txt", "one\ntwo\nthree\n");
    git(dir, &["commit", "-q", "-am", "feat change"]);
    write(dir, "src/b.txt", "keep\nmore\n");
    write(dir, "notes/c.txt", "c1\nc2\n");
    write(dir, "target/out.o", "obj");
    write(dir, "debug.log", "noise");
}

async fn setup(init: impl FnOnce(&Path)) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), common::fake_launcher(Duration::ZERO), "test");
    engine.start_project_auto_pull();
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("workbench").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    init(dir.path());
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let thread = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("workbench".into()),
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    Harness {
        store,
        client,
        events,
        project,
        thread: thread.thread_id,
        dir,
    }
}

impl Harness {
    fn project_checkout(&self) -> WorkspaceSearchRoot {
        WorkspaceSearchRoot::ProjectId(self.project.project_id.clone())
    }

    fn thread_checkout(&self) -> WorkspaceSearchRoot {
        WorkspaceSearchRoot::ThreadId(self.thread.clone())
    }

    async fn list_refs(&self, edit: impl FnOnce(&mut VcsListRefsParams)) -> VcsListRefsResult {
        let mut params = VcsListRefsParams {
            checkout: self.project_checkout(),
            query: None,
            cursor: None,
            include_matching_remote_refs: None,
            ref_kind: None,
            refresh: None,
            limit: None,
        };
        edit(&mut params);
        self.client.request::<VcsListRefs>(&params).await.unwrap()
    }

    async fn subscribe(&self) {
        self.client
            .request::<EnvSubscribe>(&Empty {})
            .await
            .unwrap();
        self.client
            .request::<ThreadSubscribe>(&ThreadSubscribeParams {
                thread_id: self.thread.clone(),
                after_seq: None,
            })
            .await
            .unwrap();
    }

    async fn branch_update(&mut self, branch: Option<&str>) -> ThreadSummary {
        self.thread_update(|thread| {
            thread
                .git_status
                .as_ref()
                .map(|status| status.branch.as_deref())
                == Some(branch)
        })
        .await
    }

    async fn thread_update(&mut self, ready: impl Fn(&ThreadSummary) -> bool) -> ThreadSummary {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = self.events.recv().await.unwrap();
                if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event()
                    && thread.thread_id == self.thread
                    && ready(&thread)
                {
                    return *thread;
                }
            }
        })
        .await
        .expect("Git branch update")
    }

    fn thread_ref(&self) -> ThreadRef {
        ThreadRef {
            thread_id: self.thread.clone(),
        }
    }

    async fn diff(&self, scope: DiffScope, edit: impl FnOnce(&mut GitDiffParams)) -> GitDiff {
        let mut params = GitDiffParams {
            thread_id: self.thread.clone(),
            scope,
            base: None,
            commit: None,
            ignore_whitespace: false,
            stat_only: false,
            path: None,
            turn_id: None,
        };
        edit(&mut params);
        self.client.request::<GitDiffGet>(&params).await.unwrap()
    }

    async fn entries(&self, dir: &str) -> WorkspaceEntries {
        self.client
            .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
                thread_id: self.thread.clone(),
                dir: dir.into(),
            })
            .await
            .unwrap()
    }

    async fn search(&self, query: &str) -> Vec<String> {
        self.client
            .request::<WorkspaceSearchQuery>(&WorkspaceSearchParams {
                root: WorkspaceSearchRoot::ThreadId(self.thread.clone()),
                kind: WorkspaceSearchKind::Paths,
                query: query.into(),
                limit: 20,
            })
            .await
            .unwrap()
            .entries
            .into_iter()
            .map(|hit| hit.path)
            .collect()
    }
}

#[tokio::test]
async fn vcs_ref_pages_search_filter_refresh_and_describe_worktrees() {
    let h = setup(repo).await;
    let root = h.dir.path();
    git(
        root,
        &["remote", "add", "origin", "https://example.invalid/repo"],
    );
    git(root, &["update-ref", "refs/remotes/origin/main", "main"]);
    git(
        root,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git(root, &["branch", "--set-upstream-to=origin/main", "main"]);
    let worktree = tempfile::tempdir().unwrap();
    let linked = worktree.path().join("checkout");
    git(
        root,
        &[
            "worktree",
            "add",
            "-b",
            "Topic",
            linked.to_str().unwrap(),
            "main",
        ],
    );

    let first = h.list_refs(|params| params.limit = Some(1)).await;
    assert_eq!(first.is_at_repository_root, Some(true));
    assert!(first.has_primary_remote && first.is_repo);
    assert_eq!(first.total_count, 3);
    assert_eq!(first.refs[0].name, "feat");
    assert!(first.refs[0].current);
    assert_eq!(
        first.refs[0]
            .worktree_path
            .as_deref()
            .map(std::ffi::OsStr::new),
        Some(canonicalize(root).unwrap().as_os_str())
    );
    let second = h
        .list_refs(|params| {
            params.checkout = h.thread_checkout();
            params.cursor = first.next_cursor;
            params.limit = Some(1);
        })
        .await;
    assert_eq!(second.refs[0].name, "main");
    assert!(second.refs[0].is_default);
    assert_eq!(
        second.refs[0].upstream_ref.as_deref(),
        Some("refs/remotes/origin/main")
    );
    let search = h
        .list_refs(|params| params.query = Some("TOPI".into()))
        .await;
    assert_eq!(search.total_count, 1);
    assert_eq!(
        search.refs[0]
            .worktree_path
            .as_deref()
            .map(std::ffi::OsStr::new),
        Some(canonicalize(linked).unwrap().as_os_str())
    );
    assert!(!search.refs[0].current);

    let remote = h
        .list_refs(|params| {
            params.ref_kind = Some(VcsRefKind::Remote);
            params.include_matching_remote_refs = Some(true);
        })
        .await;
    assert_eq!(remote.total_count, 1);
    assert_eq!(remote.refs[0].name, "origin/main");
    assert_eq!(remote.refs[0].remote_name.as_deref(), Some("origin"));
    assert!(remote.refs[0].is_default);
    let exhausted = h.list_refs(|params| params.cursor = Some(u32::MAX)).await;
    assert!(exhausted.refs.is_empty());
    assert_eq!(exhausted.next_cursor, None);

    let blocked = h
        .client
        .request::<VcsSwitchRef>(&VcsSwitchRefParams {
            checkout: h.project_checkout(),
            ref_name: "Topic".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(
        blocked.params["reason"],
        VcsRefFailure::BranchCheckedOutInWorktree.as_str()
    );

    h.list_refs(|_| {}).await;
    git(root, &["branch", "external"]);
    assert_eq!(
        h.list_refs(|params| params.query = Some("external".into()))
            .await
            .total_count,
        0
    );
    let fresh = h
        .list_refs(|params| {
            params.query = Some("external".into());
            params.refresh = Some(true);
        })
        .await;
    assert_eq!(fresh.total_count, 1);
    assert_eq!(fresh.refs[0].name, "external");
    git(root, &["switch", "-c", "from-terminal"]);
    let current = h.list_refs(|_| {}).await;
    assert_eq!(current.refs[0].name, "from-terminal");
    assert!(current.refs[0].current);

    let nested = h
        .client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: root.join("src").display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let listed = h
        .list_refs(|params| {
            params.checkout = WorkspaceSearchRoot::ProjectId(nested.project_id);
        })
        .await;
    assert_eq!(listed.is_at_repository_root, Some(false));
    assert_eq!(listed.refs[0].name, "from-terminal");
    assert_eq!(listed.refs[0].worktree_path, current.refs[0].worktree_path);
}

#[tokio::test]
async fn vcs_ref_switch_tracks_remotes_and_creates_with_or_without_checkout() {
    let h = setup(repo).await;
    let root = h.dir.path();
    git(
        root,
        &[
            "remote",
            "add",
            "team/upstream",
            "https://example.invalid/upstream",
        ],
    );
    git(
        root,
        &[
            "update-ref",
            "refs/remotes/team/upstream/feature/new",
            "main",
        ],
    );
    git(
        root,
        &["update-ref", "refs/remotes/team/upstream/reuse", "main"],
    );
    git(
        root,
        &["update-ref", "refs/remotes/team/upstream/collision", "main"],
    );
    git(root, &["branch", "--no-track", "collision"]);
    git(
        root,
        &["update-ref", "refs/remotes/orphan/incomplete", "main"],
    );
    git(
        root,
        &["branch", "--track", "own-name", "team/upstream/reuse"],
    );
    let all = h
        .list_refs(|params| params.include_matching_remote_refs = Some(true))
        .await;
    let remote = all
        .refs
        .iter()
        .find(|entry| entry.name == "team/upstream/feature/new")
        .unwrap();
    assert_eq!(remote.remote_name.as_deref(), Some("team/upstream"));

    let switch = |checkout, ref_name: &str| VcsSwitchRefParams {
        checkout,
        ref_name: ref_name.into(),
    };
    let collision = h
        .client
        .request::<VcsSwitchRef>(&switch(h.project_checkout(), "team/upstream/collision"))
        .await
        .unwrap_err();
    assert_eq!(
        collision.params["reason"],
        VcsRefFailure::BranchAlreadyExists.as_str()
    );
    assert_eq!(h.list_refs(|_| {}).await.refs[0].name, "feat");
    assert!(
        h.client
            .request::<VcsSwitchRef>(&switch(h.project_checkout(), "orphan/incomplete"))
            .await
            .is_err()
    );
    let incomplete = h
        .list_refs(|params| {
            params.query = Some("incomplete".into());
            params.ref_kind = Some(VcsRefKind::Local);
            params.refresh = Some(true);
        })
        .await;
    assert_eq!(incomplete.total_count, 0);
    let switched = h
        .client
        .request::<VcsSwitchRef>(&switch(h.project_checkout(), "team/upstream/feature/new"))
        .await
        .unwrap();
    assert_eq!(switched.ref_name.as_deref(), Some("feature/new"));
    let tracked = h
        .list_refs(|params| params.ref_kind = Some(VcsRefKind::Local))
        .await;
    assert_eq!(tracked.refs[0].name, "feature/new");
    assert_eq!(
        tracked.refs[0].upstream_ref.as_deref(),
        Some("refs/remotes/team/upstream/feature/new")
    );
    let env = h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    assert_eq!(
        env.threads
            .iter()
            .find(|thread| thread.thread_id == h.thread)
            .unwrap()
            .branch
            .as_deref(),
        Some("feature/new")
    );

    let reused = h
        .client
        .request::<VcsSwitchRef>(&switch(h.thread_checkout(), "team/upstream/reuse"))
        .await
        .unwrap();
    assert_eq!(reused.ref_name.as_deref(), Some("own-name"));
    let untouched = h
        .client
        .request::<VcsCreateRef>(&VcsCreateRefParams {
            checkout: h.project_checkout(),
            ref_name: "Keep/Case".into(),
            switch_ref: None,
        })
        .await
        .unwrap();
    assert_eq!(untouched.ref_name, "Keep/Case");
    let listed = h.list_refs(|_| {}).await;
    assert_eq!(listed.refs[0].name, "own-name");
    assert!(listed.refs.iter().any(|entry| entry.name == "Keep/Case"));
    h.client
        .request::<VcsCreateRef>(&VcsCreateRefParams {
            checkout: h.thread_checkout(),
            ref_name: "Picked/Case".into(),
            switch_ref: Some(true),
        })
        .await
        .unwrap();
    assert_eq!(h.list_refs(|_| {}).await.refs[0].name, "Picked/Case");
}

#[tokio::test]
async fn vcs_ref_switch_preserves_dirty_and_option_like_paths() {
    let h = setup(repo).await;
    let root = h.dir.path();
    write(root, "src/a.txt", "unsaved work\n");
    write(root, "obsolete-ref", "tracked\n");
    git(root, &["add", "obsolete-ref"]);
    git(
        root,
        &["commit", "-q", "-m", "track path", "--", "obsolete-ref"],
    );
    write(root, "obsolete-ref", "dirty path\n");
    for (name, reason) in [
        ("main", VcsRefFailure::CheckoutWouldOverwriteChanges),
        ("obsolete-ref", VcsRefFailure::RefNotFound),
        ("-f", VcsRefFailure::InvalidRefName),
    ] {
        let error = h
            .client
            .request::<VcsSwitchRef>(&VcsSwitchRefParams {
                checkout: h.thread_checkout(),
                ref_name: name.into(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.params["reason"], reason.as_str());
        assert!(error.params.get("stderr").is_none());
    }
    let error = h
        .client
        .request::<VcsCreateRef>(&VcsCreateRefParams {
            checkout: h.project_checkout(),
            ref_name: "--list".into(),
            switch_ref: None,
        })
        .await
        .unwrap_err();
    assert_eq!(
        error.params["reason"],
        VcsRefFailure::InvalidRefName.as_str()
    );
    assert_eq!(
        std::fs::read_to_string(root.join("obsolete-ref")).unwrap(),
        "dirty path\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("src/a.txt")).unwrap(),
        "unsaved work\n"
    );
    assert_eq!(h.list_refs(|_| {}).await.refs[0].name, "feat");
}

#[tokio::test]
async fn only_a_chat_running_here_blocks_ref_changes_on_its_checkout_and_none_blocks_commits() {
    let mut h = setup(repo).await;
    h.subscribe().await;
    h.client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: h.thread.clone(),
            client_msg_id: s1_protocol::ClientMsgId::new(),
            text: "fix the parser".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(EnvEvent::PermissionPending { permission }) =
                h.events.recv().await.unwrap().env_event()
                && permission.thread_id == h.thread
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    let switch = h
        .client
        .request::<VcsSwitchRef>(&VcsSwitchRefParams {
            checkout: h.project_checkout(),
            ref_name: "main".into(),
        })
        .await
        .unwrap_err();
    let create = h
        .client
        .request::<VcsCreateRef>(&VcsCreateRefParams {
            checkout: h.project_checkout(),
            ref_name: "new".into(),
            switch_ref: None,
        })
        .await
        .unwrap_err();
    for error in [switch, create] {
        assert_eq!(error.code, ErrorCode::ThreadBusy);
        assert_eq!(error.params["thread_id"], h.thread.as_str());
    }
    git(h.dir.path(), &["config", "user.name", "Tester"]);
    git(h.dir.path(), &["config", "user.email", "t@example.com"]);
    let committed = h
        .client
        .request::<GitRunStackedAction>(&GitRunStackedActionParams {
            action_id: "commit-during-turn".into(),
            cwd: h.dir.path().display().to_string(),
            action: GitStackedAction::Commit,
            commit_message: Some("Save work in progress".into()),
            feature_branch: None,
            expected_branch: Some("feat".into()),
            confirm_default: true,
            confirm_destination: None,
            file_paths: None,
            thread_id: Some(h.thread.clone()),
            project_id: None,
        })
        .await
        .unwrap();
    assert!(matches!(committed.commit, GitCommitStep::Created { .. }));

    let page = Some("https://example.com/agents/1".to_owned());
    for (url, blocked) in [(None, true), (page, false)] {
        let run = s1_protocol::model::CloudRun { url };
        h.store.set_cloud(&h.thread, &run).unwrap();
        let switched = h
            .client
            .request::<VcsSwitchRef>(&VcsSwitchRefParams {
                checkout: h.project_checkout(),
                ref_name: "main".into(),
            })
            .await;
        assert_eq!(switched.is_err(), blocked, "{switched:?}");
    }
}

#[tokio::test]
async fn commit_includes_deletions_that_are_already_staged() {
    let h = setup(repo).await;
    let root = h.dir.path();
    let commit = |id: &str, file_paths: Option<Vec<String>>| GitRunStackedActionParams {
        action_id: id.into(),
        cwd: root.display().to_string(),
        action: GitStackedAction::Commit,
        commit_message: Some(format!("Commit {id}")),
        feature_branch: None,
        expected_branch: Some("feat".into()),
        confirm_default: true,
        confirm_destination: None,
        file_paths,
        thread_id: Some(h.thread.clone()),
        project_id: None,
    };
    git(root, &["config", "user.name", "Tester"]);
    git(root, &["config", "user.email", "t@example.com"]);
    git(root, &["rm", "-q", "README.md"]);
    let selected = h
        .client
        .request::<GitRunStackedAction>(&commit("selected", Some(vec!["README.md".into()])))
        .await
        .unwrap();
    assert!(matches!(selected.commit, GitCommitStep::Created { .. }));
    assert_eq!(
        git(root, &["show", "--name-status", "--format=", "HEAD"]),
        "D\tREADME.md\n"
    );
    assert_eq!(
        git(root, &["status", "--porcelain"]),
        " M src/b.txt\n?? notes/\n"
    );
    git(root, &["rm", "-q", "src/a.txt"]);
    let all = h
        .client
        .request::<GitRunStackedAction>(&commit("all", None))
        .await
        .unwrap();
    assert!(matches!(all.commit, GitCommitStep::Created { .. }));
    assert_eq!(
        git(root, &["show", "--name-status", "--format=", "HEAD"]),
        "A\tnotes/c.txt\nD\tsrc/a.txt\nM\tsrc/b.txt\n"
    );
    assert_eq!(git(root, &["status", "--porcelain"]), "");
    git(root, &["mv", "notes/c.txt", "notes/d.txt"]);
    let renamed = h
        .client
        .request::<GitRunStackedAction>(&commit("renamed", Some(vec!["notes/d.txt".into()])))
        .await
        .unwrap();
    assert!(matches!(renamed.commit, GitCommitStep::Created { .. }));
    assert_eq!(
        git(root, &["show", "--name-status", "--format=", "-M", "HEAD"]),
        "R100\tnotes/c.txt\tnotes/d.txt\n"
    );
    assert_eq!(git(root, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn vcs_ref_list_returns_an_empty_page_for_a_non_repository() {
    let h = setup(|_| {}).await;
    assert_eq!(h.list_refs(|_| {}).await, VcsListRefsResult::default());
    let error = h
        .client
        .request::<VcsSwitchRef>(&VcsSwitchRefParams {
            checkout: h.thread_checkout(),
            ref_name: "main".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotARepository);
}

#[tokio::test]
async fn picker_reuses_a_verified_worktree_and_remembers_intentional_local_branches() {
    let mut h = setup(repo).await;
    git(
        h.dir.path(),
        &["remote", "add", "origin", "https://example.invalid/repo"],
    );
    git(
        h.dir.path(),
        &["update-ref", "refs/remotes/origin/main", "main"],
    );
    git(
        h.dir.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let worktrees = tempfile::tempdir().unwrap();
    let linked = worktrees.path().join("linked");
    git(
        h.dir.path(),
        &[
            "worktree",
            "add",
            "-b",
            "topic",
            linked.to_str().unwrap(),
            "main",
        ],
    );
    h.subscribe().await;
    h.branch_update(Some("feat")).await;
    let pick = |ref_name: &str| ThreadSelectBranchParams {
        thread_id: h.thread.clone(),
        ref_name: ref_name.into(),
    };
    let topic = pick("topic");
    let main = pick("main");
    h.client
        .request::<ThreadSelectBranch>(&topic)
        .await
        .unwrap();
    let selected = h.branch_update(Some("topic")).await;
    assert_eq!(
        selected.worktree_path.as_deref().map(std::ffi::OsStr::new),
        Some(canonicalize(linked).unwrap().as_os_str())
    );
    h.client.request::<ThreadSelectBranch>(&main).await.unwrap();
    let selected = h.branch_update(Some("main")).await;
    assert_eq!(selected.worktree_path, None);
    assert_eq!(selected.local_checkout_branch.as_deref(), Some("main"));

    git(h.dir.path(), &["switch", "-c", "external"]);
    let drift = h.branch_update(Some("external")).await;
    assert_eq!(drift.local_checkout_branch.as_deref(), Some("main"));
    h.client.request::<ThreadSelectBranch>(&main).await.unwrap();
    let restored = h
        .thread_update(|thread| thread.branch.as_deref() == Some("main"))
        .await;
    assert_eq!(restored.local_checkout_branch.as_deref(), Some("main"));
    assert!(
        restored
            .git_status
            .as_ref()
            .is_none_or(|status| status.branch.as_deref() == Some("main"))
    );

    h.client
        .request::<ThreadSelectBranch>(&topic)
        .await
        .unwrap();
    h.branch_update(Some("topic")).await;
    git(h.dir.path(), &["switch", "-c", "project-base"]);
    git(h.dir.path(), &["branch", "-d", "main"]);
    h.client
        .request::<ThreadSelectBranch>(&ThreadSelectBranchParams {
            thread_id: main.thread_id,
            ref_name: "origin/main".into(),
        })
        .await
        .unwrap();
    assert!(h.branch_update(Some("main")).await.worktree_path.is_none());
}

#[tokio::test]
async fn subscribed_checkout_publishes_external_branch_switches() {
    let mut h = setup(repo).await;
    h.subscribe().await;
    h.branch_update(Some("feat")).await;
    git(h.dir.path(), &["switch", "main"]);
    let branch = h.branch_update(Some("main")).await;
    assert_eq!(branch.branch.as_deref(), Some("main"));
    assert!(!branch.git_status.unwrap().is_default_ref);
    h.thread_update(|thread| {
        thread
            .git_status
            .as_ref()
            .is_some_and(|status| status.branch.as_deref() == Some("main") && status.is_default_ref)
    })
    .await;
    git(h.dir.path(), &["switch", "feat"]);
    assert_eq!(
        h.branch_update(Some("feat")).await.branch.as_deref(),
        Some("feat")
    );
    git(h.dir.path(), &["switch", "--detach"]);
    assert_eq!(h.branch_update(None).await.branch.as_deref(), Some("feat"));
}

#[tokio::test]
async fn background_fetch_starts_on_a_visible_checkout_when_enabled() {
    let origin = tempfile::tempdir().unwrap();
    git(origin.path(), &["init", "--bare", "-q", "-b", "main"]);
    let mut h = setup(|root| {
        repo(root);
        git(
            root,
            &["remote", "add", "origin", origin.path().to_str().unwrap()],
        );
        git(root, &["push", "-q", "-u", "origin", "main"]);
        git(root, &["push", "-q", "origin", "feat:staging"]);
        git(root, &["switch", "main"]);
    })
    .await;
    h.client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            automatic_git_fetch_interval: Some(GitFetchInterval(0)),
            ..Default::default()
        })
        .await
        .unwrap();
    git(
        origin.path(),
        &["update-ref", "refs/heads/main", "refs/heads/staging"],
    );
    h.subscribe().await;
    let initial = h
        .thread_update(|thread| {
            thread
                .git_status
                .as_ref()
                .is_some_and(|status| status.has_upstream)
        })
        .await;
    let status = initial.git_status.unwrap();
    assert_eq!(status.behind, 0);
    assert_eq!(status.refs_revision, None);
    h.client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            automatic_git_fetch_interval: Some(GitFetchInterval::default()),
            ..Default::default()
        })
        .await
        .unwrap();
    let updated = h
        .thread_update(|thread| {
            thread
                .git_status
                .as_ref()
                .is_some_and(|status| status.behind == 1 && status.refs_revision.is_some())
        })
        .await;
    assert_eq!(updated.branch.as_deref(), Some("main"));
    let revision = updated.git_status.unwrap().refs_revision;
    let settings = h
        .client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            automatic_git_fetch_interval: Some(GitFetchInterval(0)),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        settings.git.automatic_git_fetch_interval,
        GitFetchInterval(0)
    );
    let status = h
        .client
        .request::<s1_protocol::ops::GitStatusRefresh>(&h.thread_ref())
        .await
        .unwrap()
        .unwrap();
    assert!(status.refs_revision >= revision);
    assert_eq!(status.behind, 1);
}

#[tokio::test]
async fn auto_pull_checks_unviewed_projects_and_preserves_dirty_checkouts() {
    let origin = tempfile::tempdir().unwrap();
    git(origin.path(), &["init", "--bare", "-q", "-b", "main"]);
    let mut h = setup(|root| {
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "core.autocrlf", "false"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "Initial"]);
        git(
            root,
            &["remote", "add", "origin", origin.path().to_str().unwrap()],
        );
        git(root, &["push", "-q", "-u", "origin", "main"]);
        git(root, &["remote", "set-head", "origin", "main"]);
        git(root, &["switch", "-qc", "next"]);
        write(root, "incoming.txt", "Remote change\n");
        git(root, &["add", "incoming.txt"]);
        git(root, &["commit", "-qm", "Remote change"]);
        git(root, &["push", "-q", "origin", "next:staging"]);
        git(root, &["switch", "-q", "main"]);
    })
    .await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let project_id = h.project.project_id.clone();
    let override_update = |enabled| ProjectAutoPullUpdate {
        project_id: project_id.clone(),
        enabled,
    };
    let settings = h
        .client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            default_auto_pull: Some(true),
            project_auto_pull: Some(override_update(Some(false))),
            automatic_git_fetch_interval: Some(GitFetchInterval(0)),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!settings.git.auto_pull(&project_id));
    git(
        origin.path(),
        &["update-ref", "refs/heads/main", "refs/heads/staging"],
    );
    write(h.dir.path(), "local.txt", "Local work\n");
    h.client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            project_auto_pull: Some(override_update(Some(true))),
            automatic_git_fetch_interval: Some(GitFetchInterval::default()),
            ..Default::default()
        })
        .await
        .unwrap();
    h.thread_update(|thread| {
        thread
            .git_status
            .as_ref()
            .is_some_and(|status| status.dirty_files == 1 && status.behind == 1)
    })
    .await;
    assert!(!h.dir.path().join("incoming.txt").exists());
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("local.txt")).unwrap(),
        "Local work\n"
    );
    std::fs::remove_file(h.dir.path().join("local.txt")).unwrap();

    let settings = h
        .client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            project_auto_pull: Some(override_update(None)),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(settings.git.auto_pull(&project_id));
    assert!(
        !settings
            .git
            .project_settings_overrides
            .contains_key(&project_id)
    );
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let frame = h.events.recv().await.unwrap();
            if let Some(EnvEvent::GitAutoPulled {
                project_id: pulled,
                result,
            }) = frame.env_event()
                && pulled == project_id
            {
                return result;
            }
        }
    })
    .await
    .expect("automatic pull result without a thread subscription");
    assert_eq!(result.status, s1_protocol::workbench::GitPullStatus::Pulled);
    assert_eq!(result.ref_name, "main");
    assert_eq!(result.upstream_ref.as_deref(), Some("origin/main"));
    assert_eq!(
        std::fs::read_to_string(h.dir.path().join("incoming.txt")).unwrap(),
        "Remote change\n"
    );
}

#[tokio::test]
async fn resubscribing_refreshes_a_checkout_after_an_external_switch() {
    let mut h = setup(repo).await;
    h.subscribe().await;
    h.branch_update(Some("feat")).await;
    h.client
        .request::<ThreadUnsubscribe>(&h.thread_ref())
        .await
        .unwrap();
    git(h.dir.path(), &["switch", "main"]);
    h.subscribe().await;
    assert_eq!(
        h.branch_update(Some("main")).await.branch.as_deref(),
        Some("main")
    );
}

#[tokio::test]
async fn subscribed_checkout_follows_thread_into_a_linked_worktree() {
    let mut h = setup(repo).await;
    let worktrees = tempfile::tempdir().unwrap();
    h.client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            worktrees_directory: Some(worktrees.path().display().to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    h.subscribe().await;
    h.branch_update(Some("feat")).await;
    let moved = h
        .client
        .request::<ThreadMoveToWorktree>(&ThreadMoveToWorktreeParams {
            thread_id: h.thread.clone(),
            branch: Some("topic".into()),
            base_ref: Some("main".into()),
            start_from_origin: Some(false),
        })
        .await
        .unwrap();
    let checkout = Path::new(&moved.worktree_path);
    h.branch_update(Some("topic")).await;
    git(checkout, &["switch", "--create", "external"]);
    let updated = h.branch_update(Some("external")).await;
    assert_eq!(updated.branch.as_deref(), Some("external"));
    assert_eq!(
        updated.worktree_path.as_deref(),
        Some(moved.worktree_path.as_str())
    );
    git(checkout, &["switch", "topic"]);
    assert_eq!(
        h.branch_update(Some("topic")).await.branch.as_deref(),
        Some("topic")
    );
}

fn paths(diff: &GitDiff) -> Vec<&str> {
    diff.files.iter().map(|f| f.path.as_str()).collect()
}

#[tokio::test]
async fn summary_reports_branch_base_and_both_stats() {
    let h = setup(repo).await;
    let summary = h
        .client
        .request::<GitSummaryGet>(&h.thread_ref())
        .await
        .unwrap();
    assert!(summary.repo);
    assert_eq!(summary.branch.as_deref(), Some("feat"));
    assert_eq!(summary.base_ref.as_deref(), Some("main"));
    assert_eq!(summary.upstream, None);
    assert_eq!(summary.uncommitted.files, 2);
    assert_eq!(summary.uncommitted.additions, 3);
    assert_eq!(summary.against_base.files, 3);
    assert_eq!(summary.against_base.additions, 4);
    assert_eq!(summary.against_base.deletions, 0);
}

#[tokio::test]
async fn diff_scopes_cover_base_uncommitted_and_commit() {
    let h = setup(repo).await;
    let base = h.diff(DiffScope::Base, |_| {}).await;
    assert_eq!(base.base_ref.as_deref(), Some("main"));
    assert_eq!(paths(&base), vec!["src/a.txt", "src/b.txt", "notes/c.txt"]);
    let summary = h.diff(DiffScope::Base, |p| p.stat_only = true).await;
    assert_eq!(summary.files, base.files);
    assert!(summary.patch.is_empty());
    let untracked = base.files.iter().find(|f| f.path == "notes/c.txt").unwrap();
    assert_eq!(untracked.status, GitFileStatus::Untracked);
    assert_eq!(untracked.additions, 2);
    assert!(
        base.patch
            .contains("+++ b/notes/c.txt\n@@ -0,0 +1,2 @@\n+c1\n+c2\n")
    );
    assert!(base.patch.contains("+three"));
    assert!(!base.patch.contains("debug.log"));

    let uncommitted = h.diff(DiffScope::Uncommitted, |_| {}).await;
    assert_eq!(paths(&uncommitted), vec!["src/b.txt", "notes/c.txt"]);
    assert!(!uncommitted.patch.contains("+three"));

    let commit = h
        .diff(DiffScope::Commit, |p| p.commit = Some("HEAD".into()))
        .await;
    assert_eq!(paths(&commit), vec!["src/a.txt"]);
    assert_eq!(commit.files[0].status, GitFileStatus::Modified);
    assert_eq!(commit.files[0].additions, 1);

    let root = h
        .diff(DiffScope::Commit, |p| p.commit = Some("main".into()))
        .await;
    assert!(paths(&root).contains(&"README.md"));
    assert!(root.files.iter().all(|f| f.status == GitFileStatus::Added));

    let explicit = h
        .diff(DiffScope::Base, |p| p.base = Some("feat".into()))
        .await;
    assert_eq!(paths(&explicit), vec!["src/b.txt", "notes/c.txt"]);
}

#[tokio::test]
async fn a_clean_checkout_diffs_like_one_git_has_to_read() {
    let h = setup(|dir| {
        repo(dir);
        git(dir, &["mv", "README.md", "docs.md"]);
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "rename"]);
    })
    .await;
    let clean = h.diff(DiffScope::Base, |_| {}).await;
    assert!(clean.patch.contains("rename to docs.md"));
    assert!(clean.files.iter().any(|file| file.additions > 0));

    let later = SystemTime::now() + Duration::from_secs(60);
    for name in ["src/a.txt", "src/b.txt"] {
        let file = std::fs::File::options()
            .write(true)
            .open(h.dir.path().join(name))
            .unwrap();
        file.set_modified(later).unwrap();
    }
    assert_eq!(h.diff(DiffScope::Base, |_| {}).await, clean);

    write(h.dir.path(), "src/b.txt", "keep\nmore\nstaged\n");
    git(h.dir.path(), &["add", "."]);
    let staged = h.diff(DiffScope::Base, |_| {}).await;
    assert!(staged.patch.contains("+staged"));

    write(h.dir.path(), "src/a.txt", "one\ntwo\nthree\nunstaged\n");
    let edited = h.diff(DiffScope::Base, |_| {}).await;
    assert!(edited.patch.contains("+unstaged"));
}

#[tokio::test]
async fn diff_handles_whitespace_renames_and_deletes() {
    let h = setup(|dir| {
        repo(dir);
        write(dir, "README.md", "#   demo\n");
        git(dir, &["mv", "src/a.txt", "src/renamed.txt"]);
        std::fs::remove_file(dir.join("src/b.txt")).unwrap();
    })
    .await;
    let diff = h.diff(DiffScope::Uncommitted, |_| {}).await;
    let renamed = diff
        .files
        .iter()
        .find(|f| f.path == "src/renamed.txt")
        .unwrap();
    assert_eq!(renamed.status, GitFileStatus::Renamed);
    assert_eq!(renamed.old_path.as_deref(), Some("src/a.txt"));
    let deleted = diff.files.iter().find(|f| f.path == "src/b.txt").unwrap();
    assert_eq!(deleted.status, GitFileStatus::Deleted);
    assert!(diff.patch.contains("+#   demo"));

    let quiet = h
        .diff(DiffScope::Uncommitted, |p| p.ignore_whitespace = true)
        .await;
    assert!(!quiet.patch.contains("+#   demo"));
}

#[tokio::test]
async fn too_large_files_are_left_out_unless_asked_for_by_path() {
    let h = setup(|dir| {
        repo(dir);
        let big: String = (0..1_500).map(|n| format!("line {n}\n")).collect();
        write(dir, "big.txt", &big);
        git(dir, &["add", "big.txt"]);
        write(dir, "huge_untracked.txt", &big);
    })
    .await;
    let diff = h.diff(DiffScope::Uncommitted, |_| {}).await;
    for path in ["big.txt", "huge_untracked.txt"] {
        let file = diff.files.iter().find(|f| f.path == path).unwrap();
        assert!(file.too_large, "{path}");
        assert_eq!(file.additions, 1_500);
        assert!(!diff.patch.contains(&format!("b/{path}")), "{path}");
    }
    assert!(diff.patch.contains("+more"));

    let only = h
        .diff(DiffScope::Uncommitted, |p| p.path = Some("big.txt".into()))
        .await;
    assert_eq!(paths(&only), vec!["big.txt"]);
    assert!(only.files[0].too_large);
    assert!(only.patch.contains("+line 1499"));
    assert!(!only.patch.contains("+more"));
}

#[tokio::test]
async fn a_patch_past_the_output_cap_is_reported_as_truncated() {
    let h = setup(|dir| {
        repo(dir);
        write(dir, "src/b.txt", &"x".repeat(10_100_000));
    })
    .await;
    let only = h
        .diff(DiffScope::Uncommitted, |p| {
            p.path = Some("src/b.txt".into())
        })
        .await;
    assert_eq!(paths(&only), vec!["src/b.txt"]);
    assert!(only.truncated);
    assert!(only.files[0].too_large);
    assert!(only.patch.is_empty());
}

#[tokio::test]
async fn a_path_request_reads_its_file_past_a_huge_neighbour() {
    let h = setup(|dir| {
        repo(dir);
        write(dir, "src/a.txt", &"x".repeat(10_100_000));
    })
    .await;
    let only = h
        .diff(DiffScope::Uncommitted, |p| {
            p.path = Some("src/b.txt".into())
        })
        .await;
    assert_eq!(paths(&only), vec!["src/b.txt"]);
    assert!(!only.truncated);
    assert!(!only.files[0].too_large);
    assert!(only.patch.contains("+more"));
}

#[tokio::test]
async fn refs_and_commits_follow_the_base() {
    let h = setup(repo).await;
    let refs = h
        .client
        .request::<GitRefsList>(&h.thread_ref())
        .await
        .unwrap();
    assert_eq!(refs.default_base.as_deref(), Some("main"));
    let names: Vec<&str> = refs.branches.iter().map(|r| r.name.as_str()).collect();
    assert!(names.contains(&"main") && names.contains(&"feat"));
    assert!(refs.branches.iter().all(|r| !r.remote));

    let commits = h
        .client
        .request::<GitCommitsList>(&GitCommitsParams {
            thread_id: h.thread.clone(),
            base: None,
        })
        .await
        .unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].subject, "feat change");
    assert_eq!(commits[0].author, "Tester");
    assert!(commits[0].sha.starts_with(&commits[0].short));
    assert!(commits[0].time_ms > 1_000_000_000_000);
}

#[tokio::test]
async fn non_repository_workspaces_degrade_to_typed_results() {
    let h = setup(|dir| {
        write(dir, "src/lib.rs", "pub fn ok() {}\n");
        write(dir, "node_modules/pkg/index.js", "x");
    })
    .await;
    let summary = h
        .client
        .request::<GitSummaryGet>(&h.thread_ref())
        .await
        .unwrap();
    assert!(!summary.repo);
    let err = h
        .client
        .request::<GitDiffGet>(&GitDiffParams {
            thread_id: h.thread.clone(),
            scope: DiffScope::Uncommitted,
            base: None,
            commit: None,
            ignore_whitespace: false,
            stat_only: false,
            path: None,
            turn_id: None,
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotARepository);

    let entries = h.entries("").await;
    let names: Vec<&str> = entries.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["node_modules", "src"]);
    assert!(
        entries
            .entries
            .iter()
            .all(|e| e.git.is_none() && !e.ignored && !e.changed_inside)
    );
    assert_eq!(h.search("lib").await, vec!["src/lib.rs"]);
    assert!(h.search("index").await.is_empty());
}

#[tokio::test]
async fn entries_list_one_directory_with_git_and_ignore_marks() {
    let h = setup(|dir| {
        repo(dir);
        write(dir, "Zeta.md", "z");
        write(dir, "alpha.md", "a");
    })
    .await;
    let root = h.entries("").await;
    assert_eq!(root.root, h.project.workspace_root);
    assert_eq!(root.dir, "");
    let names: Vec<&str> = root.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "notes",
            "src",
            "target",
            ".gitignore",
            "alpha.md",
            "debug.log",
            "README.md",
            "Zeta.md"
        ]
    );
    let by = |name: &str| root.entries.iter().find(|e| e.name == name).unwrap();
    assert!(by("target").ignored);
    assert!(by("debug.log").ignored);
    assert!(!by("src").ignored);
    assert!(by("src").changed_inside);
    assert_eq!(by("src").kind, EntryKind::Dir);
    assert_eq!(by("notes").git, Some(GitFileStatus::Untracked));
    assert!(by("notes").changed_inside);
    assert_eq!(by("alpha.md").git, Some(GitFileStatus::Untracked));
    assert_eq!(by("README.md").git, None);
    assert_eq!(by("README.md").size_bytes, Some(7));

    let src = h.entries("src").await;
    let b = src.entries.iter().find(|e| e.name == "b.txt").unwrap();
    assert_eq!(b.path, "src/b.txt");
    assert_eq!(b.git, Some(GitFileStatus::Modified));
    let notes = h.entries("notes/").await;
    assert_eq!(notes.dir, "notes");
    assert_eq!(notes.entries[0].git, Some(GitFileStatus::Untracked));
    let target = h.entries("target").await;
    assert!(target.entries.iter().all(|e| e.ignored));

    for bad in ["../", "/etc", "src/../../x"] {
        let err = h
            .client
            .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
                thread_id: h.thread.clone(),
                dir: bad.into(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams, "dir={bad}");
    }
}

#[tokio::test]
async fn search_ranks_basename_hits_and_skips_ignored_files() {
    let h = setup(|dir| {
        repo(dir);
        write(dir, "src/main.rs", "");
        write(dir, "crates/app/src/main.rs", "");
        write(dir, "src/my_app_in.rs", "");
        write(dir, "target/main.rs", "");
    })
    .await;
    let hits = h.search("main").await;
    assert_eq!(hits[0], "src/main.rs");
    assert_eq!(hits[1], "crates/app/src/main.rs");
    assert!(hits.contains(&"src/my_app_in.rs".to_owned()));
    assert!(!hits.iter().any(|p| p.starts_with("target")));
    assert_eq!(
        h.search("notes").await.first().map(String::as_str),
        Some("notes")
    );
    assert!(h.search("   ").await.is_empty());
}

#[tokio::test]
async fn editors_always_offer_system_targets_and_refuse_escapes() {
    let h = setup(repo).await;
    let editors = h.client.request::<EditorList>(&Empty {}).await.unwrap();
    if cfg!(target_os = "macos") {
        let kinds: Vec<EditorKind> = editors.iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&EditorKind::Finder));
        assert!(kinds.contains(&EditorKind::Terminal));
        assert!(editors.iter().all(|e| e.id == e.kind.as_str()));
    }
    for bad in ["../outside.txt", "//nas.test/share/a.md"] {
        let err = h
            .client
            .request::<EditorOpen>(&EditorOpenParams {
                thread_id: h.thread.clone(),
                editor: EditorKind::Finder,
                path: Some(bad.into()),
                line: None,
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams, "path={bad}");
    }
    let err = h
        .diff_err(|p| {
            p.scope = DiffScope::Commit;
            p.commit = Some("--output=/tmp/x".into());
        })
        .await;
    assert_eq!(err.code, ErrorCode::InvalidParams);
}

impl Harness {
    async fn diff_err(&self, edit: impl FnOnce(&mut GitDiffParams)) -> s1_protocol::RpcError {
        let mut params = GitDiffParams {
            thread_id: self.thread.clone(),
            scope: DiffScope::Uncommitted,
            base: None,
            commit: None,
            ignore_whitespace: false,
            stat_only: false,
            path: None,
            turn_id: None,
        };
        edit(&mut params);
        self.client
            .request::<GitDiffGet>(&params)
            .await
            .unwrap_err()
    }
}

#[tokio::test]
async fn project_skills_are_available_without_a_thread_search_root() {
    let h = setup(repo).await;
    let root = h.dir.path();
    std::fs::create_dir_all(root.join(".agents/skills/review")).unwrap();
    std::fs::write(root.join(".agents/skills/review/SKILL.md"), "Review").unwrap();
    std::fs::create_dir_all(root.join(".agents/skills/empty")).unwrap();
    let result = h
        .client
        .request::<WorkspaceSearchQuery>(&WorkspaceSearchParams {
            root: WorkspaceSearchRoot::ProjectId(h.project.project_id.clone()),
            kind: WorkspaceSearchKind::Skills,
            query: String::new(),
            limit: 8,
        })
        .await
        .unwrap();
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].path, ".agents/skills/review/SKILL.md");
}

#[tokio::test]
async fn the_workspace_catalog_lists_agent_commands_and_skills_for_a_project_or_thread() {
    let h = setup(repo).await;
    let project = h
        .client
        .request::<AgentWorkspaceCatalog>(&WorkspaceCatalogParams {
            agent_id: "fake".into(),
            root: WorkspaceSearchRoot::ProjectId(h.project.project_id.clone()),
        })
        .await
        .unwrap();
    assert_eq!(project.agent_id, "fake");
    assert!(!project.can_delegate);
    assert_eq!(
        std::ffi::OsStr::new(&project.cwd),
        canonicalize(h.dir.path()).unwrap().as_os_str()
    );
    assert_eq!(project.catalog.slash_commands[0].name, "compact");
    assert_eq!(project.catalog.skills[0].invoke, "/review");
    assert_eq!(project.catalog.skills[0].scope, Some(SkillScope::Project));
    let thread = h
        .client
        .request::<AgentWorkspaceCatalog>(&WorkspaceCatalogParams {
            agent_id: "fake".into(),
            root: WorkspaceSearchRoot::ThreadId(h.thread.clone()),
        })
        .await
        .unwrap();
    assert_eq!(thread.catalog, project.catalog);
    let unknown = h
        .client
        .request::<AgentWorkspaceCatalog>(&WorkspaceCatalogParams {
            agent_id: "missing".into(),
            root: WorkspaceSearchRoot::ProjectId(h.project.project_id.clone()),
        })
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::InvalidParams);
}

#[tokio::test]
async fn git_history_scopes_the_graph_and_preserves_refs_and_merge_parents() {
    use s1_protocol::git_history::{GitHistoryParams, GitHistoryRefKind, GitHistorySync};
    use s1_protocol::ops::GitHistoryGet;

    let h = setup(|dir| {
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Root"]);
        git(dir, &["switch", "-qc", "unrelated"]);
        git(
            dir,
            &["commit", "-q", "--allow-empty", "-m", "Unrelated tip"],
        );
        git(dir, &["switch", "-qc", "topic", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Topic"]);
        git(dir, &["switch", "-qc", "feat", "main"]);
        write(dir, "feature.txt", "Commit contents");
        git(dir, &["add", "feature.txt"]);
        git(
            dir,
            &["commit", "-qm", "Feature", "-m", "Full\n\ncommit message"],
        );
        git(dir, &["merge", "-q", "--no-ff", "topic", "-m", "Merge"]);
        git(dir, &["tag", "-am", "A decorated tip", "preview,1"]);
        git(dir, &["switch", "-qc", "incoming"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Incoming"]);
        git(dir, &["remote", "add", "origin", "."]);
        git(dir, &["update-ref", "refs/remotes/origin/feat", "HEAD"]);
        git(dir, &["switch", "-q", "main"]);
        git(
            dir,
            &["commit", "-q", "--allow-empty", "-m", "Default branch"],
        );
        git(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(
            dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        git(dir, &["switch", "-q", "feat"]);
        git(dir, &["branch", "--set-upstream-to=origin/feat"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Outgoing"]);
        write(dir, "dirty.txt", "Untracked");
    })
    .await;
    let page = h
        .client
        .request::<GitHistoryGet>(&GitHistoryParams {
            thread_id: h.thread.clone(),
            cursor: None,
        })
        .await
        .unwrap();
    assert!(page.repo);
    assert_eq!(page.branch.as_deref(), Some("feat"));
    assert_eq!(page.upstream.as_deref(), Some("origin/feat"));
    assert_eq!((page.ahead, page.behind, page.dirty_files), (1, 1, 1));
    let row = |subject: &str| {
        page.commits
            .iter()
            .find(|row| row.commit.subject == subject)
            .unwrap()
    };
    assert!(
        page.commits
            .iter()
            .all(|row| row.commit.subject != "Unrelated tip")
    );
    assert_eq!(row("Incoming").sync, Some(GitHistorySync::Incoming));
    assert_eq!(row("Outgoing").sync, Some(GitHistorySync::Outgoing));
    assert_eq!(
        page.head.as_deref(),
        Some(row("Outgoing").commit.sha.as_str())
    );
    assert!(
        row("Outgoing")
            .refs
            .iter()
            .any(|rf| rf.name == "feat" && rf.current)
    );
    assert!(
        row("Incoming")
            .refs
            .iter()
            .any(|rf| rf.name == "origin/feat" && rf.kind == GitHistoryRefKind::Remote)
    );
    assert!(
        row("Merge")
            .refs
            .iter()
            .any(|rf| rf.name == "preview,1" && rf.kind == GitHistoryRefKind::Tag)
    );
    assert_eq!(
        row("Merge").parents,
        [
            row("Feature").commit.sha.clone(),
            row("Topic").commit.sha.clone()
        ]
    );
    assert_eq!(
        row("Feature").message,
        "Feature\n\nFull\n\ncommit message\n"
    );
    assert!(row("Root").parents.is_empty());
    assert!(
        row("Default branch")
            .refs
            .iter()
            .any(|rf| rf.name == "origin/main")
    );
    let feature = h
        .diff(DiffScope::Commit, |params| {
            params.commit = Some(row("Feature").commit.sha.clone())
        })
        .await;
    assert_eq!(feature.files[0].path, "feature.txt");
}

#[tokio::test]
async fn git_history_pages_without_duplicates_and_resets_a_stale_cursor() {
    use s1_protocol::git_history::GitHistoryParams;
    use s1_protocol::ops::GitHistoryGet;

    let h = setup(|dir| {
        git(dir, &["init", "-q", "-b", "main"]);
        for number in 1..=45 {
            git(
                dir,
                &[
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    &format!("Change {number}"),
                ],
            );
        }
    })
    .await;
    let mut params = GitHistoryParams {
        thread_id: h.thread.clone(),
        cursor: None,
    };
    let first = h.client.request::<GitHistoryGet>(&params).await.unwrap();
    assert_eq!(first.commits.len(), 40);
    params.cursor.clone_from(&first.next);
    let second = h.client.request::<GitHistoryGet>(&params).await.unwrap();
    assert!(!second.reset);
    assert!(second.next.is_none());
    assert_eq!(second.commits.len(), 5);
    assert_eq!(
        first.commits.last().unwrap().parents[0],
        second.commits[0].commit.sha
    );
    assert_eq!(second.commits.last().unwrap().commit.subject, "Change 1");

    git(
        h.dir.path(),
        &["commit", "-q", "--allow-empty", "-m", "New tip"],
    );
    let restarted = h.client.request::<GitHistoryGet>(&params).await.unwrap();
    assert!(restarted.reset);
    assert_eq!(restarted.commits[0].commit.subject, "New tip");
    params.cursor = Some("10000:0123456789abcdef".into());
    let invalid = h
        .client
        .request::<GitHistoryGet>(&params)
        .await
        .unwrap_err();
    assert_eq!(invalid.code, ErrorCode::InvalidParams);
}

#[tokio::test]
async fn git_history_distinguishes_unborn_and_non_git_checkouts() {
    use s1_protocol::git_history::GitHistoryParams;
    use s1_protocol::ops::GitHistoryGet;

    let h = setup(|_| {}).await;
    let params = GitHistoryParams {
        thread_id: h.thread.clone(),
        cursor: None,
    };
    let plain = h.client.request::<GitHistoryGet>(&params).await.unwrap();
    assert!(!plain.repo);
    git(h.dir.path(), &["init", "-q", "-b", "main"]);
    write(h.dir.path(), "first.txt", "Before the first commit");
    let unborn = h.client.request::<GitHistoryGet>(&params).await.unwrap();
    assert!(unborn.repo);
    assert_eq!(unborn.branch.as_deref(), Some("main"));
    assert_eq!(unborn.dirty_files, 1);
    assert!(unborn.head.is_none() && unborn.commits.is_empty());
}

#[tokio::test]
async fn git_history_invalidates_a_tip_moved_without_touching_the_index() {
    use s1_protocol::git_history::GitHistoryParams;
    use s1_protocol::ops::GitHistoryGet;

    let mut h = setup(|dir| {
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Root"]);
        git(dir, &["switch", "-qc", "feature"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "Tip"]);
    })
    .await;
    h.subscribe().await;
    let initial = h
        .thread_update(|thread| {
            thread.git_status.as_ref().is_some_and(|status| {
                status.head_sha.is_some() && status.branch.as_deref() == Some("feature")
            })
        })
        .await
        .git_status
        .unwrap();
    let old_tip = initial.head_sha.unwrap();
    git(
        h.dir.path(),
        &["update-ref", "HEAD", "refs/heads/main", &old_tip],
    );
    let updated = h
        .thread_update(|thread| {
            thread
                .git_status
                .as_ref()
                .is_some_and(|status| status.head_sha.as_deref().is_some_and(|oid| oid != old_tip))
        })
        .await
        .git_status
        .unwrap();
    assert_eq!(updated.branch.as_deref(), Some("feature"));
    assert_eq!(updated.dirty_files, 0);
    let page = h
        .client
        .request::<GitHistoryGet>(&GitHistoryParams {
            thread_id: h.thread.clone(),
            cursor: None,
        })
        .await
        .unwrap();
    assert_eq!(page.head, updated.head_sha);
    assert_eq!(page.commits[0].commit.subject, "Root");
}
