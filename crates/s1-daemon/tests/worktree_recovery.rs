#![cfg(all(unix, feature = "fake-agent"))]

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_protocol::ops::{
    Empty, ProjectCreate, ProjectCreateParams, ThreadCreateParams, ThreadProvision,
    ThreadProvisionParams, ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription,
    WorkspaceStrategy, WorktreeList,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::unix::pipe::Receiver;
use tokio::process::{Child, Command};

async fn daemon(home: &Path, socket: &Path, signal: &Path, release: &Path) -> Child {
    let mut command = daemon_command(home, socket);
    command
        .env("S1_TEST_CHECKOUT_SIGNAL", signal)
        .env("S1_TEST_CHECKOUT_RELEASE", release);
    start_daemon(command).await
}

fn daemon_command(home: &Path, socket: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_s1-daemon"));
    command
        .arg("--home")
        .arg(home)
        .arg("--socket")
        .arg(socket)
        .arg("serve")
        .env("S1_FAKE_AGENT", "1")
        .env("RUST_LOG", "s1_daemon=info")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn start_daemon(mut command: Command) -> Child {
    let mut child = command.spawn().unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(line) = lines.next_line().await.unwrap() {
            if line.contains("listening") {
                return;
            }
        }
        panic!("daemon exited before listening");
    })
    .await
    .unwrap();
    tokio::spawn(async move { while lines.next_line().await.ok().flatten().is_some() {} });
    child
}

async fn fixture_git(path: &Path, args: &[&str]) -> String {
    use s1_daemon::git::process::GitCommand;
    GitCommand::new(path)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tester@example.invalid",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .run()
        .await
        .unwrap()
        .stdout_text()
        .trim_end()
        .to_owned()
}

async fn fixture_repository(path: &Path, file: &str) {
    std::fs::create_dir(path).unwrap();
    fixture_git(path, &["init", "-q", "-b", "main", "--template="]).await;
    std::fs::write(path.join(file), "fixture\n").unwrap();
    fixture_git(path, &["add", "--", file]).await;
    fixture_git(path, &["commit", "-qm", "Add fixture"]).await;
}

#[tokio::test]
async fn submodule_modes_populate_worktrees_and_protect_initialized_checkouts() {
    use s1_protocol::event::EnvEvent;
    use s1_protocol::ops::{EnvSubscribe, SettingsGet, SettingsUpdate, WorktreeRemove};
    use s1_protocol::settings::{SettingsUpdateParams, WorktreeSubmodules};
    use s1_protocol::worktree::{
        WorktreeProtection, WorktreeRemovalOutcome, WorktreeRemoveParams, WorktreeSetup,
    };

    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path();
    let superproject = root.join("project");
    let module = root.join("module");
    let nested = root.join("nested");
    fixture_repository(&superproject, "project.txt").await;
    fixture_repository(&module, "module.txt").await;
    fixture_repository(&nested, "nested.txt").await;
    fixture_git(
        &module,
        &["submodule", "add", "--", nested.to_str().unwrap(), "nested"],
    )
    .await;
    fixture_git(&module, &["commit", "-qm", "Add nested submodule"]).await;
    fixture_git(
        &superproject,
        &[
            "submodule",
            "add",
            "--",
            module.to_str().unwrap(),
            "deps/lib[1]",
        ],
    )
    .await;
    fixture_git(&superproject, &["commit", "-qm", "Add submodule"]).await;

    let socket = root.join("daemon.sock");
    let mut command = daemon_command(&root.join("home"), &socket);
    command
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "protocol.file.allow")
        .env("GIT_CONFIG_VALUE_0", "always")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    let _child = start_daemon(command).await;
    let (client, mut events) = DaemonClient::connect(&socket).await.unwrap();
    client.hello("submodule-checkout").await.unwrap();
    client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: superproject.display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    assert_eq!(
        client
            .request::<SettingsGet>(&Empty {})
            .await
            .unwrap()
            .worktree_submodules,
        WorktreeSubmodules::Recursive
    );

    for (mode, branch, top, deep, warning) in [
        (
            WorktreeSubmodules::Recursive,
            "test/recursive",
            true,
            true,
            false,
        ),
        (
            WorktreeSubmodules::TopLevel,
            "test/top-level",
            true,
            false,
            false,
        ),
        (WorktreeSubmodules::None, "test/skip", false, false, false),
        (
            WorktreeSubmodules::Recursive,
            "test/missing",
            false,
            false,
            true,
        ),
    ] {
        if warning {
            fixture_git(
                &superproject,
                &[
                    "config",
                    "submodule.deps/lib[1].url",
                    root.join("unavailable").to_str().unwrap(),
                ],
            )
            .await;
        }
        client
            .request::<SettingsUpdate>(&SettingsUpdateParams {
                worktree_submodules: Some(mode),
                ..Default::default()
            })
            .await
            .unwrap();
        let requested = client
            .request::<ThreadProvision>(&ThreadProvisionParams {
                generate_title: false,
                initial_message: None,
                create: ThreadCreateParams {
                    project_id: project.project_id.clone(),
                    agent_id: "fake".into(),
                    title: Some(branch.to_owned()),
                    permission_mode: None,
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    interaction_mode: None,
                    workspace_strategy: Some(WorkspaceStrategy::Worktree {
                        base_ref: "main".into(),
                        branch: Some(branch.to_owned()),
                        start_from_origin: Some(false),
                    }),
                },
            })
            .await
            .unwrap();
        let checkout = tokio::time::timeout(Duration::from_secs(15), async {
            let mut initializing = false;
            while let Some(frame) = events.recv().await {
                if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event()
                    && thread.thread_id == requested.thread_id
                {
                    initializing |= thread.worktree_setup == Some(WorktreeSetup::Submodules);
                    if thread.worktree_setup.is_none() {
                        assert_eq!(initializing, mode != WorktreeSubmodules::None);
                        return thread.worktree_path.unwrap();
                    }
                }
            }
            panic!("disconnected before the worktree was ready");
        })
        .await
        .unwrap();
        let folder = Path::new(&checkout);
        assert_eq!(folder.join("deps/lib[1]/module.txt").is_file(), top);
        assert_eq!(folder.join("deps/lib[1]/nested/nested.txt").is_file(), deep);
        if warning {
            use s1_protocol::item::{ItemBody, SystemCode};
            let snapshot = client
                .request::<ThreadSubscribe>(&ThreadSubscribeParams {
                    thread_id: requested.thread_id,
                    after_seq: None,
                })
                .await
                .unwrap();
            let ThreadSubscription::Snapshot { items, .. } = snapshot else {
                panic!("expected snapshot")
            };
            assert!(items.iter().any(|item| matches!(
                item.body,
                ItemBody::System {
                    code: SystemCode::WorktreeSubmodulesFailed,
                    ..
                }
            )));
            continue;
        }
        if mode == WorktreeSubmodules::None {
            let local = folder.join("deps/lib[1]/local.txt");
            std::fs::create_dir_all(local.parent().unwrap()).unwrap();
            std::fs::write(&local, "local work\n").unwrap();
            let kept = client
                .request::<WorktreeRemove>(&WorktreeRemoveParams {
                    path: checkout.clone(),
                    close_sessions: false,
                })
                .await
                .unwrap();
            assert_eq!(kept.reason, Some(WorktreeProtection::Dirty));
            assert_eq!(std::fs::read_to_string(&local).unwrap(), "local work\n");
            std::fs::remove_file(&local).unwrap();
        }
        let removed = client
            .request::<WorktreeRemove>(&WorktreeRemoveParams {
                path: checkout.clone(),
                close_sessions: false,
            })
            .await
            .unwrap();
        if top {
            assert_eq!(removed.reason, Some(WorktreeProtection::Submodules));
            assert!(folder.join("deps/lib[1]/module.txt").is_file());
        } else {
            assert_eq!(
                removed.outcome,
                WorktreeRemovalOutcome::Removed,
                "{removed:?}"
            );
            assert!(!folder.exists());
        }
    }
}

fn fifo(path: &Path) -> File {
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(nix::libc::O_NONBLOCK)
        .open(path)
        .unwrap()
}

async fn pending_message(
    client: &DaemonClient,
    id: &s1_protocol::ids::ThreadId,
) -> s1_protocol::item::Item {
    let snapshot = client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let ThreadSubscription::Snapshot { items, turns, .. } = snapshot else {
        panic!("expected snapshot")
    };
    assert!(turns.is_empty());
    assert_eq!(
        items.len(),
        1,
        "the queued first prompt belongs in the timeline"
    );
    let item = items.into_iter().next().unwrap();
    assert_eq!(item.status, s1_protocol::item::ItemStatus::Pending);
    assert!(
        matches!(&item.body, s1_protocol::item::ItemBody::UserMsg {text,..} if text=="First prompt survives setup")
    );
    item
}

#[tokio::test]
async fn sparse_worktree_uses_the_target_ref_and_reviews_outside_its_patterns() {
    use s1_protocol::ErrorCode;
    use s1_protocol::ops::{
        EnvSubscribe, GitDiffGet, ProjectUpdate, ProjectUpdateParams, ThreadCreate,
    };
    use s1_protocol::workbench::{DiffScope, GitDiffParams, GitFileStatus};
    use s1_protocol::worktree::WorktreeSetup;

    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path();
    let repo = root.join("sparse-repo");
    fixture_repository(&repo, "README.md").await;
    fixture_git(&repo, &["branch", "without-patterns"]).await;
    for (path, text) in [
        ("src/app.txt", "original\n"),
        ("assets/omitted.txt", "hidden\n"),
        (".s1/sparse", "/*\n!/assets/\n"),
    ] {
        let file = repo.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    fixture_git(&repo, &["add", "--", "src", "assets", ".s1/sparse"]).await;
    fixture_git(&repo, &["commit", "-qm", "Add sparse checkout patterns"]).await;
    fixture_git(&repo, &["branch", "sparse-base"]).await;
    std::fs::write(repo.join(".s1/sparse"), "/*\n").unwrap();

    let socket = root.join("daemon.sock");
    let _child = start_daemon(daemon_command(&root.join("home"), &socket)).await;
    let (client, _events) = DaemonClient::connect(&socket).await.unwrap();
    client.hello("sparse-worktree").await.unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: repo.display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let update = |path: &str| ProjectUpdateParams {
        project_id: project.project_id.clone(),
        name: None,
        default_agent_id: None,
        worktree_sparse_patterns_path: Some(Some(path.to_owned())),
        tracked_folders: None,
    };
    let error = client
        .request::<ProjectUpdate>(&update("../sparse"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParams);
    let saved = client
        .request::<ProjectUpdate>(&update("./.s1/sparse"))
        .await
        .unwrap();
    assert_eq!(
        saved.worktree_sparse_patterns_path.as_deref(),
        Some(".s1/sparse")
    );

    let create = |base: &str, branch: &str| ThreadCreateParams {
        project_id: project.project_id.clone(),
        agent_id: "fake".into(),
        title: Some(branch.to_owned()),
        permission_mode: None,
        model_id: None,
        effort: None,
        service_tier: None,
        interaction_mode: None,
        workspace_strategy: Some(WorkspaceStrategy::Worktree {
            base_ref: base.into(),
            branch: Some(branch.to_owned()),
            start_from_origin: Some(false),
        }),
    };
    let error = client
        .request::<ThreadCreate>(&create("without-patterns", "test/missing-sparse"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::WorktreeSparsePatternsUnavailable);
    assert_eq!(
        error.params.get("path").and_then(serde_json::Value::as_str),
        Some(".s1/sparse")
    );
    let snapshot = client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let failed = snapshot
        .threads
        .iter()
        .find(|thread| thread.title == "test/missing-sparse")
        .unwrap();
    assert_eq!(
        failed.worktree_setup,
        Some(WorktreeSetup::SparsePatternsUnavailable)
    );
    assert!(failed.worktree_path.is_none());
    let worktrees = fixture_git(&repo, &["worktree", "list", "--porcelain"]).await;
    assert!(!worktrees.contains("test/missing-sparse"));
    assert!(
        fixture_git(&repo, &["branch", "--list", "test/missing-sparse"])
            .await
            .is_empty()
    );

    let thread = client
        .request::<ThreadCreate>(&create("sparse-base", "test/sparse"))
        .await
        .unwrap();
    let checkout = Path::new(thread.worktree_path.as_deref().unwrap());
    assert!(checkout.join("src/app.txt").is_file());
    assert!(!checkout.join("assets/omitted.txt").exists());
    std::fs::write(checkout.join("src/app.txt"), "tracked edit\n").unwrap();
    std::fs::create_dir_all(checkout.join("assets")).unwrap();
    std::fs::write(checkout.join("assets/new.txt"), "outside the patterns\n").unwrap();
    let index = fixture_git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )
    .await;
    let before = std::fs::read(&index).unwrap();

    for path in [None, Some("assets/new.txt".to_owned())] {
        let focused = path.is_some();
        let diff = client
            .request::<GitDiffGet>(&GitDiffParams {
                thread_id: thread.thread_id.clone(),
                scope: DiffScope::Uncommitted,
                base: None,
                commit: None,
                turn_id: None,
                path,
                ignore_whitespace: false,
                stat_only: false,
            })
            .await
            .unwrap();
        assert!(
            diff.files.iter().any(
                |file| file.path == "assets/new.txt" && file.status == GitFileStatus::Untracked
            )
        );
        assert!(diff.patch.contains("+outside the patterns"));
        assert_eq!(diff.patch.contains("+tracked edit"), !focused);
        assert!(
            !diff
                .files
                .iter()
                .any(|file| file.path == "assets/omitted.txt")
        );
    }
    assert_eq!(std::fs::read(&index).unwrap(), before);
}

#[tokio::test]
async fn interrupted_checkout_is_reported_after_the_daemon_restarts() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path();
    let home = root.join("home");
    let socket = root.join("daemon.sock");
    let signal = root.join("claimed");
    let release = root.join("release");
    let mut signal_reader = BufReader::new(Receiver::from_file(fifo(&signal)).unwrap()).lines();
    let mut release_writer = fifo(&release);
    let seeded = std::process::Command::new("../../scripts/sandbox-repo.sh")
        .arg(root)
        .output()
        .unwrap();
    assert!(seeded.status.success());
    let repo = String::from_utf8(seeded.stdout).unwrap().trim().to_owned();
    let hooks = Path::new(&repo).join(".git/hooks");
    assert!(
        std::process::Command::new("git")
            .current_dir(&repo)
            .args(["config", "core.hooksPath"])
            .arg(&hooks)
            .status()
            .unwrap()
            .success()
    );
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = s1_provider::testing::install_script(
        &hooks,
        "post-checkout",
        "#!/bin/sh\nprintf 'claimed\\n' > \"$S1_TEST_CHECKOUT_SIGNAL\"\nread -r resume < \"$S1_TEST_CHECKOUT_RELEASE\"\n",
    );

    let mut child = daemon(&home, &socket, &signal, &release).await;
    let (client, _events) = DaemonClient::connect(&socket).await.unwrap();
    client.hello("worktree-crash").await.unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: repo.clone(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let created = client
        .request::<ThreadProvision>(&ThreadProvisionParams {
            generate_title: false,
            initial_message: Some("First prompt survives setup".into()),
            create: ThreadCreateParams {
                project_id: project.project_id,
                agent_id: "fake".into(),
                title: Some("Interrupted checkout".into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
                workspace_strategy: Some(WorkspaceStrategy::Worktree {
                    base_ref: "main".into(),
                    branch: Some("test/interrupted".into()),
                    start_from_origin: Some(false),
                }),
            },
        })
        .await
        .unwrap();
    drop(client);
    let claimed = tokio::time::timeout(Duration::from_secs(15), signal_reader.next_line())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.as_deref(), Some("claimed"));
    let (observer, _events) = DaemonClient::connect(&socket).await.unwrap();
    observer.hello("observe-create").await.unwrap();
    let snapshot = observer
        .request::<s1_protocol::ops::EnvSubscribe>(&Empty {})
        .await
        .unwrap();
    let pending = snapshot
        .threads
        .iter()
        .find(|thread| thread.title == "Interrupted checkout")
        .expect("provisioning must be visible before Git finishes");
    assert_eq!(
        serde_json::to_value(pending).unwrap()["worktree_setup"],
        "creating"
    );
    let pending_id = pending.thread_id.clone();
    assert_eq!(pending_id, created.thread_id);
    let first = pending_message(&observer, &pending_id).await;
    child.kill().await.unwrap();
    release_writer.write_all(b"continue\n").unwrap();

    let mut restarted = daemon(&home, &socket, &root.join("claimed"), &release).await;
    let (client, mut events) = DaemonClient::connect(&socket).await.unwrap();
    client.hello("worktree-restarted").await.unwrap();
    let snapshot = client
        .request::<s1_protocol::ops::EnvSubscribe>(&Empty {})
        .await
        .unwrap();
    let recovered = snapshot
        .threads
        .iter()
        .find(|thread| thread.thread_id == pending_id)
        .unwrap();
    assert_eq!(
        serde_json::to_value(recovered).unwrap()["worktree_setup"],
        "failed"
    );
    assert_eq!(pending_message(&client, &pending_id).await, first);
    let listed = client.request::<WorktreeList>(&Empty {}).await.unwrap();
    assert!(
        listed
            .worktrees
            .iter()
            .all(|entry| !entry.threads.is_empty())
    );
    use s1_protocol::event::EnvEvent;
    use s1_protocol::ops::{ThreadRef, WorktreeSetupCancel, WorktreeSetupRetry};
    use s1_protocol::worktree::WorktreeSetup;
    let reference = ThreadRef {
        thread_id: pending_id,
    };
    client
        .request::<WorktreeSetupRetry>(&reference)
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(15), signal_reader.next_line())
            .await
            .unwrap()
            .unwrap()
            .as_deref(),
        Some("claimed")
    );
    client
        .request::<WorktreeSetupCancel>(&reference)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(event) = events.recv().await {
            if let Some(EnvEvent::ThreadUpserted { thread }) = event.env_event()
                && thread.thread_id == reference.thread_id
                && thread.worktree_setup == Some(WorktreeSetup::Cancelled)
            {
                assert!(thread.worktree_path.is_none());
                return;
            }
        }
        panic!("disconnected before cancellation");
    })
    .await
    .unwrap();
    assert!(!Path::new(pending.worktree_path.as_deref().unwrap()).exists());
    let branches = std::process::Command::new("git")
        .current_dir(&repo)
        .args(["branch", "--list", "test/interrupted"])
        .output()
        .unwrap();
    assert!(branches.status.success() && branches.stdout.is_empty());
    assert_eq!(pending_message(&client, &reference.thread_id).await, first);
    std::fs::remove_file(hook).unwrap();
    client
        .request::<WorktreeSetupRetry>(&reference)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(event) = events.recv().await {
            if let Some(EnvEvent::ThreadUpserted { thread }) = event.env_event()
                && thread.thread_id == reference.thread_id
                && thread.worktree_setup.is_none()
            {
                assert!(
                    Path::new(thread.worktree_path.as_deref().unwrap())
                        .join(".git")
                        .is_file()
                );
                return;
            }
        }
        panic!("disconnected before retry finished");
    })
    .await
    .unwrap();
    let subscribe = ThreadSubscribeParams {
        thread_id: reference.thread_id.clone(),
        after_seq: None,
    };
    let ThreadSubscription::Snapshot { items, .. } =
        client.request::<ThreadSubscribe>(&subscribe).await.unwrap()
    else {
        panic!("expected snapshot")
    };
    if !items.iter().any(|item| {
        item.item_id == first.item_id && item.status == s1_protocol::item::ItemStatus::Completed
    }) {
        tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(frame) = events.recv().await {
                if let Some((_, s1_protocol::event::ThreadEvent::UserMsg { item })) =
                    frame.thread_event()
                    && item.item_id == first.item_id
                    && item.status == s1_protocol::item::ItemStatus::Completed
                {
                    return;
                }
            }
            panic!("disconnected before delivery");
        })
        .await
        .unwrap();
    }
    let ThreadSubscription::Snapshot { items, .. } =
        client.request::<ThreadSubscribe>(&subscribe).await.unwrap()
    else {
        panic!("expected snapshot")
    };
    let users: Vec<_> = items
        .iter()
        .filter(|item| matches!(item.body, s1_protocol::item::ItemBody::UserMsg { .. }))
        .collect();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].item_id, first.item_id);
    assert_eq!(users[0].turn_id, first.turn_id);
    assert_eq!(users[0].status, s1_protocol::item::ItemStatus::Completed);
    restarted.kill().await.unwrap();
}
