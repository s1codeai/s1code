#![cfg(all(unix, feature = "fake-agent"))]

mod common;

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use s1_daemon::engine::Engine;
use s1_daemon::store::Store;
use s1_protocol::event::EnvEvent;
use s1_protocol::model::ProjectTrackedFolder;
use s1_protocol::ops::{
    ProjectCloneCancel, ProjectCloneRetry, ProjectCloneStart, ProjectRef, ProjectRemove,
};
use s1_protocol::project_clone::{
    ProjectCloneActionParams, ProjectClonePhase, ProjectCloneSnapshot, ProjectCloneStartParams,
};
use s1_protocol::rpc::{EventFrame, Request};
use s1_protocol::{ErrorCode, ProjectId};
use s1_provider::Env;
use serde_json::json;
use tokio::sync::broadcast;

fn git(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn start(source: &Path, destination: &Path) -> ProjectCloneStartParams {
    ProjectCloneStartParams {
        project_id: ProjectId::new(),
        title: "Sandbox clone".to_owned(),
        created_at: 42,
        remote_url: source.display().to_string(),
        destination_path: destination.display().to_string(),
        protocol: None,
        tracked_folders: Vec::new(),
    }
}

async fn phase(
    events: &mut broadcast::Receiver<EventFrame>,
    id: &ProjectId,
    matches: impl Fn(&ProjectCloneSnapshot) -> bool,
) -> ProjectCloneSnapshot {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let event = events.recv().await.unwrap();
            if let Some(EnvEvent::ProjectClonesChanged { clones }) = event.env_event()
                && let Some(snapshot) = clones
                    .into_iter()
                    .find(|snapshot| &snapshot.project_id == id && matches(snapshot))
            {
                return snapshot;
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn stalled_clone_is_visible_in_snapshots_and_can_be_cancelled_and_retried() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    git(&source, &["init", "--bare"]);
    std::fs::write(source.join(".s1-fake-sandbox"), b"s1-fake-sandbox-v1\n").unwrap();
    let destination = temp.path().join("clones/sandbox");
    let shared = temp.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let mut params = start(&source, &destination);
    params.tracked_folders = vec![ProjectTrackedFolder {
        path: shared.display().to_string(),
        name: "Shared".into(),
    }];
    let id = &params.project_id;
    let mut env = Env::new();
    env.insert("S1_FAKE_CLONE_STALL".into(), "1".into());
    let launcher = common::fake_launcher_with_env(Duration::ZERO, env);
    let engine = Engine::new(
        std::sync::Arc::new(Store::open_in_memory().unwrap()),
        launcher,
        "clone",
    );
    let mut events = engine.hub().subscribe_env();
    let cloned = engine
        .handle(&Request::new::<ProjectCloneStart>("start", &params).unwrap())
        .await
        .unwrap();
    assert_eq!(cloned["projectId"], json!(id));
    let running = phase(&mut events, id, |snapshot| {
        snapshot.phase == ProjectClonePhase::Running
    })
    .await;
    assert_eq!(running.stalled, Some(false));
    let another = start(&source, &destination);
    let overlapping = engine
        .handle(&Request::new::<ProjectCloneStart>("second", &another).unwrap())
        .await
        .unwrap_err();
    assert_eq!(overlapping.code, ErrorCode::CheckoutBusy);
    let stalled = phase(&mut events, id, |snapshot| snapshot.stalled == Some(true)).await;
    let env = engine.env_snapshot(engine.hub().env_seq()).await.unwrap();
    assert_eq!(env.project_clones, [stalled]);
    let registered = engine.store().project(id).unwrap();
    assert_eq!(registered.created_at, 42);
    assert_eq!(registered.tracked_folders, params.tracked_folders);

    let action = ProjectCloneActionParams {
        project_id: id.clone(),
    };
    let cancelled = engine
        .handle(&Request::new::<ProjectCloneCancel>("cancel", &action).unwrap())
        .await
        .unwrap();
    assert_eq!(cancelled["applied"], true);
    let cancelled = phase(&mut events, id, |snapshot| {
        snapshot.phase == ProjectClonePhase::Cancelled
    })
    .await;
    assert_eq!(cancelled.stalled, Some(false));
    assert!(destination.read_dir().unwrap().next().is_none());
    let retried = engine
        .handle(&Request::new::<ProjectCloneRetry>("retry", &action).unwrap())
        .await
        .unwrap();
    assert_eq!(retried["applied"], true);
    tokio::time::resume();
    let done = phase(&mut events, id, |snapshot| {
        snapshot.phase == ProjectClonePhase::Done
    })
    .await;
    assert_eq!(done.percent, Some(100));
    assert!(done.sequence > cancelled.sequence);
    assert!(destination.join(".git/config").is_file());
    assert_eq!(
        engine.store().project(id).unwrap().tracked_folders,
        params.tracked_folders
    );
}

#[tokio::test]
async fn a_new_clone_is_known_before_its_project_appears() {
    let temp = tempfile::tempdir().unwrap();
    let params = start(&temp.path().join("missing"), &temp.path().join("copy"));
    let engine = Engine::new(
        std::sync::Arc::new(Store::open_in_memory().unwrap()),
        common::fake_launcher(Duration::ZERO),
        "clone",
    );
    let mut events = engine.hub().subscribe_env();
    let request = Request::new::<ProjectCloneStart>("start", &params).unwrap();
    engine.handle(&request).await.unwrap();
    let mut cloning = false;
    loop {
        match events.recv().await.unwrap().env_event() {
            Some(EnvEvent::ProjectClonesChanged { clones }) => {
                cloning = clones
                    .iter()
                    .any(|clone| clone.project_id == params.project_id);
            }
            Some(EnvEvent::ProjectUpserted { project }) => {
                assert_eq!(project.project_id, params.project_id);
                break;
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert!(cloning);
}

#[tokio::test]
async fn clone_rejects_nonempty_folders_and_removes_failed_snapshots_with_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("target");
    std::fs::create_dir(&destination).unwrap();
    let marker = destination.join("personal.txt");
    std::fs::write(&marker, "Keep me").unwrap();
    let params = start(&temp.path().join("missing-repository"), &destination);
    let id = &params.project_id;
    let engine = Engine::new(
        std::sync::Arc::new(Store::open_in_memory().unwrap()),
        common::fake_launcher(Duration::ZERO),
        "clone",
    );
    let request = Request::new::<ProjectCloneStart>("start", &params).unwrap();
    let error = engine.handle(&request).await.unwrap_err();
    assert_eq!(error.params["reason"], "clone_destination_not_empty");
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "Keep me");
    assert!(engine.store().projects().unwrap().is_empty());

    std::fs::remove_file(marker).unwrap();
    let mut events = engine.hub().subscribe_env();
    engine.handle(&request).await.unwrap();
    let failed = phase(&mut events, id, |snapshot| {
        snapshot.phase == ProjectClonePhase::Failed
    })
    .await;
    assert_eq!(failed.error.unwrap().params["reason"], "clone_failed");
    assert!(destination.read_dir().unwrap().next().is_none());

    engine
        .handle(
            &Request::new::<ProjectRemove>(
                "remove",
                &ProjectRef {
                    project_id: id.clone(),
                },
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        engine
            .env_snapshot(engine.hub().env_seq())
            .await
            .unwrap()
            .project_clones
            .is_empty()
    );
}

#[tokio::test]
async fn clone_retries_each_transport_and_cleans_owned_partial_checkouts() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let real_git = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(real_git.status.success());
    let real_git = String::from_utf8(real_git.stdout).unwrap();
    let real_git = real_git.trim();
    s1_provider::testing::install_script(
        &bin,
        "git",
        &format!(
            r#"#!/bin/sh
if [ "$1" != clone ]; then
  exec "{real_git}" "$@"
fi
case "$5" in
ssh-target)
  if [ "$4" = 'git@github.com:org/repo.git' ]; then
    printf 'git@github.com: Permission denied (publickey).\n' >&2
    exit 1
  fi
  [ "$4" = 'https://github.com/org/repo.git' ] || exit 2 ;;
https-target)
  if [ "$4" = 'https://github.com/org/repo.git' ]; then
    printf 'fatal: could not read Username for GitHub\n' >&2
    exit 1
  fi
  [ "$4" = 'git@github.com:org/repo.git' ] || exit 2 ;;
partial)
  [ "$4" = 'https://github.com/org/repo.git' ] || exit 2 ;;
esac
"{real_git}" init -q "$5" || exit 2
"{real_git}" -C "$5" config --local remote.origin.url "$4" || exit 2
printf 'Receiving objects: 42%% (42/100), 1 MiB | 2 MiB/s\r' >&2
if [ "$5" = partial ]; then
  printf 'discard this checkout\n' > "$5/clone-file"
  printf "fatal: clone failed for 'https://dummy:private-fixture-value@github.com/org/repo.git?token=private-fixture-query'\n" >&2
  exit 1
fi
"#
        ),
    );
    let mut env = Env::new();
    let paths = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    env.insert("PATH".into(), paths.to_string_lossy().into_owned());
    let engine = Engine::new(
        std::sync::Arc::new(Store::open_in_memory().unwrap()),
        common::fake_launcher_with_env(Duration::ZERO, env),
        "clone",
    );
    let mut events = engine.hub().subscribe_env();
    for (folder, remote, fallback) in [
        (
            "ssh-target",
            "git@github.com:org/repo.git",
            "https://github.com/org/repo.git",
        ),
        (
            "https-target",
            "https://github.com/org/repo.git",
            "git@github.com:org/repo.git",
        ),
    ] {
        let destination = temp.path().join(folder);
        let params = ProjectCloneStartParams {
            remote_url: remote.into(),
            ..start(temp.path(), &destination)
        };
        engine
            .handle(&Request::new::<ProjectCloneStart>("start", &params).unwrap())
            .await
            .unwrap();
        let receiving = phase(&mut events, &params.project_id, |snapshot| {
            snapshot.percent == Some(42)
        })
        .await;
        assert_eq!(receiving.detail.as_deref(), Some("1 MiB | 2 MiB/s"));
        phase(&mut events, &params.project_id, |snapshot| {
            snapshot.phase == ProjectClonePhase::Done
        })
        .await;
        assert_eq!(
            git(
                &destination,
                &["config", "--local", "--get", "remote.origin.url"]
            )
            .trim(),
            fallback
        );
    }

    let destination = temp.path().join("partial");
    let params = ProjectCloneStartParams {
        remote_url: "https://dummy:fixture-secret@github.com/org/repo.git?token=fixture-query"
            .into(),
        ..start(temp.path(), &destination)
    };
    let result = engine
        .handle(&Request::new::<ProjectCloneStart>("start", &params).unwrap())
        .await
        .unwrap();
    assert_eq!(result["remoteUrl"], "https://github.com/org/repo.git");
    let snapshot = phase(&mut events, &params.project_id, |snapshot| {
        snapshot.phase == ProjectClonePhase::Failed
    })
    .await;
    let snapshot = serde_json::to_string(&snapshot).unwrap();
    for secret in [
        "fixture-secret",
        "fixture-query",
        "private-fixture-value",
        "private-fixture-query",
    ] {
        assert!(!snapshot.contains(secret));
    }
    assert!(destination.read_dir().unwrap().next().is_none());
}
