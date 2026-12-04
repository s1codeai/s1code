#![cfg(feature = "fake-agent")]

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_protocol::ops::{
    Empty, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams, WorkspaceStrategy,
    WorktreeList,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::unix::pipe::Receiver;
use tokio::process::{Child, Command};

async fn daemon(home: &Path, socket: &Path, signal: &Path, release: &Path) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
        .arg("--home")
        .arg(home)
        .arg("--socket")
        .arg(socket)
        .arg("serve")
        .env("S1_FAKE_AGENT", "1")
        .env("S1_TEST_CHECKOUT_SIGNAL", signal)
        .env("S1_TEST_CHECKOUT_RELEASE", release)
        .env("RUST_LOG", "s1_daemon=info")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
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
    let hook = hooks.join("post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nprintf 'claimed\\n' > \"$S1_TEST_CHECKOUT_SIGNAL\"\nread -r resume < \"$S1_TEST_CHECKOUT_RELEASE\"\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut child = daemon(&home, &socket, &signal, &release).await;
    let (client, _events) = DaemonClient::connect(&socket).await.unwrap();
    client.hello("worktree-crash").await.unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: repo.clone(),
            name: None,
            default_agent_id: None,
        })
        .await
        .unwrap();
    let launch = tokio::spawn(async move {
        client
            .request::<ThreadCreate>(&ThreadCreateParams {
                project_id: project.project_id,
                agent_id: "fake".into(),
                title: Some("Interrupted checkout".into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                interaction_mode: None,
                workspace_strategy: Some(WorkspaceStrategy::Worktree {
                    base_ref: "main".into(),
                    branch: Some("test/interrupted".into()),
                    start_from_origin: Some(false),
                }),
            })
            .await
    });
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
    child.kill().await.unwrap();
    release_writer.write_all(b"continue\n").unwrap();
    assert!(launch.await.unwrap().is_err());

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
    restarted.kill().await.unwrap();
}
