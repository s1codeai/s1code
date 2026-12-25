use s1_provider::{AgentRegistry, Env};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::agent::launcher::Launcher;
use crate::engine::{DaemonPaths, Engine};
use crate::git::repo::{git, head};
use crate::store::Store;
use crate::worktree::registration::tests::repository;

async fn commit(path: &Path, subject: &str) {
    git(
        path,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@s1.test",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "-qm",
            subject,
        ],
    )
    .await
    .unwrap();
}

struct Pair {
    _temp: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
    engine: Arc<Engine>,
}
async fn pair() -> Pair {
    let temp = tempfile::tempdir().unwrap();
    let source = repository(temp.path()).await;
    git(&source, &["config", "core.autocrlf", "false"])
        .await
        .unwrap();
    fs::write(source.join("delete"), "delete").unwrap();
    fs::write(source.join("file"), "base").unwrap();
    fs::write(source.join(".gitignore"), "ignored*\n").unwrap();
    git(&source, &["add", "."]).await.unwrap();
    commit(&source, "base").await;
    let target = temp.path().join("target");
    git(
        temp.path(),
        &["clone", "-q", "-c", "core.autocrlf=false", "repo", "target"],
    )
    .await
    .unwrap();
    git(&source, &["update-ref", "refs/remotes/origin/main", "HEAD"])
        .await
        .unwrap();
    git(&source, &["remote", "add", "origin", "../target"])
        .await
        .unwrap();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(
        store,
        Arc::new(Launcher::new(AgentRegistry::empty(), Env::new())),
        "target",
    );
    engine.set_paths(DaemonPaths {
        home: temp.path().join("daemon"),
        ..Default::default()
    });
    Pair {
        _temp: temp,
        source,
        target,
        engine,
    }
}

#[tokio::test]
async fn move_preserves_the_index_untracked_binary_and_unpushed_history_without_touching_the_source()
 {
    let pair = pair().await;
    let s = &pair.source;
    git(s, &["switch", "-qc", "local-fix"]).await.unwrap();
    commit(s, "not pushed").await;
    fs::write(s.join("file"), "staged").unwrap();
    fs::write(s.join("ignored-force"), "staged secret").unwrap();
    git(s, &["add", "-f", "file", "ignored-force"])
        .await
        .unwrap();
    fs::write(s.join("ignored-force"), "second").unwrap();
    fs::write(s.join("ignored-no"), "no").unwrap();
    fs::write(s.join("file"), "working").unwrap();
    fs::write(s.join("untracked"), [0, 1, 255]).unwrap();
    fs::remove_file(s.join("delete")).unwrap();
    fs::create_dir(s.join("sub")).unwrap();
    let before = fs::read(s.join(".git/index")).unwrap();
    let refs = git(s, &["show-ref"]).await.unwrap();
    let mut package = pack(&s.join("sub"), &[]).await.unwrap();
    package.manifest.fence();
    assert_eq!(before, fs::read(s.join(".git/index")).unwrap());
    assert_eq!(refs, git(s, &["show-ref"]).await.unwrap());
    let imported = apply(
        &pair.engine,
        &pair.target,
        &package.manifest,
        &package.bytes,
    )
    .await
    .unwrap();
    let root = &imported.tree.path;
    assert_eq!(head(root).await.unwrap(), head(s).await.unwrap());
    assert_eq!(
        git(root, &["branch", "--show-current"]).await.unwrap(),
        "local-fix"
    );
    assert_eq!(git(root, &["show", ":file"]).await.unwrap(), "staged");
    assert_eq!(
        git(root, &["show", ":ignored-force"]).await.unwrap(),
        "staged secret"
    );
    assert_eq!(fs::read(root.join("file")).unwrap(), b"working");
    assert_eq!(fs::read(root.join("ignored-force")).unwrap(), b"second");
    assert_eq!(fs::read(root.join("untracked")).unwrap(), [0, 1, 255]);
    assert!(!root.join("ignored-no").exists() && !root.join("delete").exists());
    assert_eq!(fs::read(pair.target.join("file")).unwrap(), b"base");
    assert_eq!(
        git(root, &["status", "--porcelain"]).await.unwrap(),
        git(s, &["status", "--porcelain"]).await.unwrap()
    );
    imported.finish(&pair.engine).await;
    assert!(pair.engine.store().worktree_claims().unwrap().is_empty());
}

#[tokio::test]
async fn an_occupied_branch_is_detached_and_undo_discards_only_this_move() {
    let pair = pair().await;
    let target = &pair.target;
    let base = head(target).await.unwrap();
    fs::write(target.join("file"), "preserve").unwrap();
    commit(&pair.source, "private").await;
    fs::write(pair.source.join("changed"), "content").unwrap();
    let mut package = pack(&pair.source, &[]).await.unwrap();
    package.manifest.fence();
    let imported = apply(&pair.engine, target, &package.manifest, &package.bytes)
        .await
        .unwrap();
    let path = imported.tree.path.clone();
    assert!(imported.branch.is_none());
    assert_eq!(git(&path, &["branch", "--show-current"]).await.unwrap(), "");
    assert_eq!(head(target).await.unwrap(), base);
    imported.undo(&pair.engine).await;
    assert_eq!(fs::read(target.join("file")).unwrap(), b"preserve");
    assert!(!path.exists());
    assert!(pair.engine.store().worktree_claims().unwrap().is_empty());
}

#[tokio::test]
async fn conflicts_and_diverged_or_unrelated_branches_are_not_overwritten() {
    let pair = pair().await;
    let s = &pair.source;
    let t = &pair.target;
    git(s, &["switch", "-qc", "fix"]).await.unwrap();
    commit(s, "on source").await;
    git(t, &["switch", "-qc", "fix"]).await.unwrap();
    commit(t, "on target").await;
    let expected = head(t).await.unwrap();
    git(t, &["switch", "-q", "main"]).await.unwrap();
    let mut package = pack(s, &[]).await.unwrap();
    assert!(matches!(
        apply(&pair.engine, t, &package.manifest, &package.bytes).await,
        Err(Problem::Diverged)
    ));
    assert_eq!(git(t, &["rev-parse", "fix"]).await.unwrap(), expected);
    package.manifest.branch = Some("elsewhere".into());
    package.manifest.tip = expected;
    assert!(
        apply(&pair.engine, t, &package.manifest, &package.bytes)
            .await
            .is_err()
    );
    assert!(!repo::has_commit(t, "refs/heads/elsewhere").await);
    fs::write(s.join(".git/MERGE_HEAD"), head(s).await.unwrap()).unwrap();
    assert!(matches!(pack(s, &[]).await, Err(Problem::Conflict)));
}

#[tokio::test]
async fn failed_import_rolls_back_a_fast_forward_but_keeps_later_changes() {
    let pair = pair().await;
    let t = &pair.target;
    let s = &pair.source;
    git(t, &["branch", "fix"]).await.unwrap();
    let old = head(t).await.unwrap();
    git(s, &["switch", "-qc", "fix"]).await.unwrap();
    commit(s, "next").await;
    let package = pack(s, &[]).await.unwrap();
    let imported = apply(&pair.engine, t, &package.manifest, &package.bytes)
        .await
        .unwrap();
    assert_eq!(
        git(t, &["rev-parse", "fix"]).await.unwrap(),
        head(s).await.unwrap()
    );
    imported.undo(&pair.engine).await;
    assert_eq!(git(t, &["rev-parse", "fix"]).await.unwrap(), old);
    let imported = apply(&pair.engine, t, &package.manifest, &package.bytes)
        .await
        .unwrap();
    let path = imported.tree.path.clone();
    fs::write(path.join("someone-else"), "keep").unwrap();
    imported.undo(&pair.engine).await;
    assert_eq!(fs::read(path.join("someone-else")).unwrap(), b"keep");
}

fn lfs_pointer(value: char) -> String {
    format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 98765\n",
        value.to_string().repeat(64)
    )
}

#[tokio::test]
async fn lfs_pointers_require_a_known_remote_object_and_the_same_index_and_working_paths() {
    let pair = pair().await;
    let root = &pair.source;
    fs::write(
        root.join("manual"),
        format!("{}{}", lfs_pointer('d'), "x".repeat(2000)),
    )
    .unwrap();
    assert!(pack(root, &[]).await.is_ok());
    fs::write(root.join("picture"), lfs_pointer('a')).unwrap();
    git(root, &["add", "picture"]).await.unwrap();
    commit(root, "private pointer").await;
    assert!(matches!(pack(root, &[]).await, Err(Problem::Lfs)));
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"])
        .await
        .unwrap();
    let package = pack(root, &[]).await.unwrap();
    let imported = apply(
        &pair.engine,
        &pair.target,
        &package.manifest,
        &package.bytes,
    )
    .await
    .unwrap();
    assert_eq!(
        fs::read_to_string(imported.tree.path.join("picture")).unwrap(),
        lfs_pointer('a')
    );
    imported.finish(&pair.engine).await;
    fs::rename(root.join("picture"), root.join("moved")).unwrap();
    assert!(matches!(pack(root, &[]).await, Err(Problem::Lfs)));
    git(root, &["add", "-A"]).await.unwrap();
    assert!(pack(root, &[]).await.is_ok());
    fs::write(root.join("moved"), lfs_pointer('b')).unwrap();
    assert!(matches!(pack(root, &[]).await, Err(Problem::Lfs)));
}

#[tokio::test]
#[ignore = "requires git-lfs"]
async fn a_real_lfs_payload_stays_off_the_wire_and_hydrates_from_the_trusted_remote() {
    let pair = pair().await;
    let home = pair._temp.path();
    let s = &pair.source;
    let t = &pair.target;
    git(
        home,
        &["init", "--bare", "-q", "-b", "main", "published.git"],
    )
    .await
    .unwrap();
    let url = url::Url::from_directory_path(home.join("published.git"))
        .unwrap()
        .to_string();
    for root in [s, t] {
        git(root, &["remote", "set-url", "origin", &url])
            .await
            .unwrap();
        for (name, value) in [
            ("clean", "git-lfs clean -- %f"),
            ("smudge", "git-lfs smudge -- %f"),
            ("process", "git-lfs filter-process"),
            ("required", "true"),
        ] {
            git(
                root,
                &["config", "--local", &format!("filter.lfs.{name}"), value],
            )
            .await
            .unwrap();
        }
    }
    fs::write(
        s.join(".gitattributes"),
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    )
    .unwrap();
    let payload = vec![7u8; 3 * 1024 * 1024];
    fs::write(s.join("asset.bin"), &payload).unwrap();
    git(s, &["add", "asset.bin", ".gitattributes"])
        .await
        .unwrap();
    commit(s, "LFS asset").await;
    assert!(
        git(s, &["show", "HEAD:asset.bin"])
            .await
            .unwrap()
            .starts_with("version https://git-lfs.github.com/")
    );
    assert!(matches!(pack(s, &[]).await, Err(Problem::Lfs)));
    git(s, &["lfs", "push", "origin", "main"]).await.unwrap();
    git(s, &["push", "-q", "origin", "main"]).await.unwrap();
    let package = pack(s, &[]).await.unwrap();
    assert!(package.manifest.lfs);
    assert!(package.bytes.len() < 100_000);
    let imported = apply(&pair.engine, t, &package.manifest, &package.bytes)
        .await
        .unwrap();
    let path = imported.tree.path.clone();
    assert!(
        fs::read_to_string(path.join("asset.bin"))
            .unwrap()
            .starts_with("version https://git-lfs.github.com/")
    );
    imported.finish(&pair.engine).await;
    git(&path, &["lfs", "pull", "origin"]).await.unwrap();
    assert_eq!(fs::read(path.join("asset.bin")).unwrap(), payload);
    assert_eq!(fs::read(s.join("asset.bin")).unwrap(), payload);
}
mod modules;

#[tokio::test]
async fn subagent_work_moves_as_a_separate_branch_without_claiming_a_checked_out_name() {
    let pair = pair().await;
    let dir = pair._temp.path().join("child");
    git(
        &pair.source,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "subagent",
            dir.to_str().unwrap(),
        ],
    )
    .await
    .unwrap();
    fs::write(dir.join("note"), "staged edit").unwrap();
    git(&dir, &["add", "note"]).await.unwrap();
    fs::write(dir.join("note"), "second edit").unwrap();
    let name = "s1code/moved/12345678/1-subagent";
    let bundle = pack(
        &pair.source,
        &[Carry {
            branch: name.into(),
            checkout: Some(dir.clone()),
        }],
    )
    .await
    .unwrap();
    let mut invalid = bundle.manifest.clone();
    invalid.extras[0].branch = "unrelated".into();
    assert!(matches!(
        apply(&pair.engine, &pair.target, &invalid, &bundle.bytes).await,
        Err(Problem::Invalid)
    ));
    assert!(!repo::has_commit(&pair.target, "refs/heads/unrelated").await);
    let imported = apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    assert_eq!(
        git(&pair.target, &["show", &format!("{name}:note")])
            .await
            .unwrap(),
        "second edit"
    );
    assert_eq!(
        git(&pair.target, &["show", &format!("{name}^:note")])
            .await
            .unwrap(),
        "staged edit"
    );
    assert!(!imported.tree.path.join("note").exists());
    imported.undo(&pair.engine).await;
    assert!(!repo::has_commit(&pair.target, &format!("refs/heads/{name}")).await);
    commit(&dir, "published side branch").await;
    git(&dir, &["add", "note"]).await.unwrap();
    commit(&dir, "published working copy").await;
    git(
        &dir,
        &["update-ref", "refs/remotes/origin/subagent", "HEAD"],
    )
    .await
    .unwrap();
    let published = pack(
        &pair.source,
        &[Carry {
            branch: name.into(),
            checkout: Some(dir),
        }],
    )
    .await
    .unwrap();
    let received = apply(
        &pair.engine,
        &pair.target,
        &published.manifest,
        &published.bytes,
    )
    .await
    .unwrap();
    let second_root = received.tree.path.clone();
    received.finish(&pair.engine).await;
    let onward = pack(
        &second_root,
        &[Carry {
            branch: name.into(),
            checkout: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(onward.manifest.branches(), vec![name.to_owned()]);
    let returned = apply(&pair.engine, &pair.source, &onward.manifest, &onward.bytes)
        .await
        .unwrap();
    assert_eq!(
        git(&pair.source, &["show", &format!("{name}:note")])
            .await
            .unwrap(),
        "second edit"
    );
    returned.finish(&pair.engine).await;
    assert_eq!(
        git(&pair.target, &["show", &format!("{name}:note")])
            .await
            .unwrap(),
        "second edit"
    );
}

#[tokio::test]
async fn deleting_every_file_in_a_sha256_repository_does_not_resurrect_the_index() {
    let pair = pair().await;
    let dir = pair._temp.path();
    git(
        dir,
        &[
            "init",
            "-q",
            "-b",
            "main",
            "--object-format=sha256",
            "sha256",
        ],
    )
    .await
    .unwrap();
    let source = dir.join("sha256");
    fs::write(source.join("only"), "file").unwrap();
    git(&source, &["add", "only"]).await.unwrap();
    commit(&source, "only").await;
    git(dir, &["clone", "--quiet", "sha256", "copy"])
        .await
        .unwrap();
    let target = dir.join("copy");
    fs::remove_file(source.join("only")).unwrap();
    let bundle = pack(&source, &[]).await.unwrap();
    let imported = apply(&pair.engine, &target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    assert!(!imported.tree.path.join("only").exists());
    assert_eq!(
        git(&imported.tree.path, &["show", ":only"]).await.unwrap(),
        "file"
    );
    imported.undo(&pair.engine).await;
    git(&source, &["add", "-A"]).await.unwrap();
    let bundle = pack(&source, &[]).await.unwrap();
    let imported = apply(&pair.engine, &target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    assert!(!imported.tree.path.join("only").exists());
    assert!(
        git(&imported.tree.path, &["ls-files"])
            .await
            .unwrap()
            .is_empty()
    );
    imported.finish(&pair.engine).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_move_does_not_run_checkout_or_reference_transaction_hooks() {
    let pair = pair().await;
    let log = pair._temp.path().join("triggered");
    git(&pair.source, &["switch", "-q", "-c", "feature"])
        .await
        .unwrap();
    for root in [&pair.source, &pair.target] {
        let script = format!("#!/bin/sh\necho invoked >>'{}'\n", log.display());
        for name in [
            "post-checkout",
            "reference-transaction",
            "post-index-change",
        ] {
            s1_provider::testing::install_script(&root.join(".git/hooks"), name, &script);
        }
    }
    let bundle = pack(&pair.source, &[]).await.unwrap();
    let imported = apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    imported.undo(&pair.engine).await;
    assert!(!log.exists());
}

#[tokio::test]
async fn recovery_finishes_a_detached_arrival_only_at_the_recorded_commit() {
    use s1_protocol::handoff::{Phase, State};
    for changed in [false, true] {
        let pair = pair().await;
        let store = pair.engine.store();
        let project = store
            .create_project(pair.target.to_str().unwrap(), "project", None, 0)
            .unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 0)
            .unwrap();
        let id = &thread.thread_id;
        fs::write(pair.source.join("file"), "carried").unwrap();
        let bundle = pack(&pair.source, &[]).await.unwrap();
        let imported = apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes)
            .await
            .unwrap();
        let path = imported.tree.path.clone();
        assert!(imported.branch.is_none());
        store
            .set_worktree(id, path.to_str().unwrap(), None)
            .unwrap();
        let arrival = State {
            id: "handoff".into(),
            phase: Phase::Received,
            label: "source".into(),
            environment_id: "machine".into(),
            project_id: None,
            item_id: None,
            other_thread: Some(s1_protocol::ids::ThreadId::new()),
            error: None,
            fenced: true,
            after_seq: 0,
        };
        store.change_handoff(id, None, Some(&arrival), 2).unwrap();
        if changed {
            commit(&path, "new local commit").await;
        }
        drop(imported);
        pair.engine.recover_worktree_claims().await.unwrap();
        assert_eq!(store.worktree_claims().unwrap().is_empty(), !changed);
        assert_eq!(store.worktree_provision(&path).unwrap().is_some(), !changed);
        assert_eq!(
            store.thread(id).unwrap().worktree_recovery.is_some(),
            changed
        );
        assert_eq!(fs::read(path.join("file")).unwrap(), b"carried");
    }
}
