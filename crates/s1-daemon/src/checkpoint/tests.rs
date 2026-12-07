use super::snapshot::tests::{git, repository};
use super::*;
use crate::store::NewThread;
use s1_protocol::event::{StopReason, TurnTrigger, Usage};
use s1_protocol::permission::PermissionMode;

fn thread(store: &Store, root: &Path) -> ThreadId {
    let project = store
        .create_project(root.to_str().unwrap(), "Repo", None, now_ms())
        .unwrap();
    store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Thread".into(),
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
        .thread_id
}

fn turn(store: &Store, thread: &ThreadId) -> TurnId {
    let turn = TurnId::new();
    store
        .start_turn(thread, &turn, TurnTrigger::User, now_ms())
        .unwrap();
    store
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), now_ms())
        .unwrap();
    turn
}

#[test]
fn refs_follow_the_thread_ordinal_layout() {
    assert_eq!(
        checkpoint_ref(&ThreadId::from_raw("th_1"), 3),
        "refs/s1/checkpoints/th_1/ordinal/3"
    );
}

#[tokio::test]
async fn turns_capture_a_baseline_once_and_summarize_each_turn() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();

    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let first = turn(&store, &thread);
    std::fs::write(cwd.join("kept.txt"), "kept\nmore\n").unwrap();
    std::fs::write(cwd.join("ignored.log"), "noise\n").unwrap();
    checkpoints.capture(&store, &first, cwd).await;
    checkpoints.capture(&store, &first, cwd).await;

    checkpoints.baseline(&store, &thread, cwd, 1).await;
    let second = turn(&store, &thread);
    std::fs::write(cwd.join("added.txt"), "added\n").unwrap();
    checkpoints.capture(&store, &second, cwd).await;

    let saved = store.checkpoints(&thread).unwrap();
    let summary: Vec<_> = saved
        .iter()
        .map(|checkpoint| {
            (
                checkpoint.ordinal,
                checkpoint.turn_id.clone(),
                checkpoint.status,
                checkpoint
                    .files
                    .iter()
                    .map(|file| file.path.as_str())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (0, None, CheckpointStatus::Ready, vec![]),
            (1, Some(first), CheckpointStatus::Ready, vec!["kept.txt"]),
            (2, Some(second), CheckpointStatus::Ready, vec!["added.txt"]),
        ]
    );
    let refs = git(cwd, &["for-each-ref", "--format=%(refname)", REF_PREFIX]).await;
    assert_eq!(refs.lines().count(), 3);
    assert_eq!(*checkpoints.subscribe().borrow(), 3);
}

#[tokio::test]
async fn folders_outside_git_record_missing_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, dir.path());
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, dir.path(), 0).await;
    let first = turn(&store, &thread);
    checkpoints.capture(&store, &first, dir.path()).await;
    let statuses: Vec<_> = store
        .checkpoints(&thread)
        .unwrap()
        .iter()
        .map(|checkpoint| checkpoint.status)
        .collect();
    assert_eq!(
        statuses,
        [CheckpointStatus::Missing, CheckpointStatus::Missing]
    );
}

#[tokio::test]
async fn the_latest_turn_without_a_checkpoint_is_found_after_a_restart() {
    let repo = repository(true).await;
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, repo.path());
    let untracked = turn(&store, &thread);
    assert!(store.turns_missing_checkpoints().unwrap().is_empty());
    Checkpoints::default()
        .capture(&store, &untracked, repo.path())
        .await;
    let lost = turn(&store, &thread);
    assert_eq!(store.turns_missing_checkpoints().unwrap(), [lost]);
}

async fn tree_file(cwd: &Path, reference: &str, path: &str) -> String {
    git(cwd, &["show", &format!("{reference}:{path}")]).await
}

#[tokio::test]
async fn the_next_baseline_waits_for_the_previous_turn_capture() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let thread = thread(&store, cwd);
    let checkpoints = Arc::new(Checkpoints::default());
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let first = turn(&store, &thread);
    std::fs::write(cwd.join("kept.txt"), "turn 1\n").unwrap();
    let guard = checkpoints.lock(cwd).await;
    checkpoints.spawn_capture(store.clone(), first.clone(), cwd.to_path_buf());
    let next = {
        let checkpoints = checkpoints.clone();
        let store = store.clone();
        let thread = thread.clone();
        let cwd = cwd.to_path_buf();
        tokio::spawn(async move { checkpoints.baseline(&store, &thread, &cwd, 1).await })
    };
    tokio::task::yield_now().await;
    drop(guard);
    next.await.unwrap();
    std::fs::write(cwd.join("kept.txt"), "turn 2\n").unwrap();
    assert_eq!(
        tree_file(cwd, &checkpoint_ref(&thread, 1), "kept.txt").await,
        "turn 1\n"
    );
    assert_eq!(
        store.checkpoint(&thread, 1).unwrap().unwrap().turn_id,
        Some(first)
    );
}

#[tokio::test]
async fn recovery_keeps_a_ref_written_before_a_crash() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let first = turn(&store, &thread);
    let reference = checkpoint_ref(&thread, 1);
    std::fs::write(cwd.join("kept.txt"), "at turn end\n").unwrap();
    git::capture(
        cwd,
        &reference,
        Some(&checkpoint_ref(&thread, 0)),
        Some(first.as_str()),
    )
    .await
    .unwrap();
    std::fs::write(cwd.join("kept.txt"), "after crash\n").unwrap();
    assert_eq!(
        store.turns_missing_checkpoints().unwrap(),
        std::slice::from_ref(&first)
    );
    checkpoints.capture(&store, &first, cwd).await;
    assert_eq!(
        tree_file(cwd, &reference, "kept.txt").await,
        "at turn end\n"
    );
    let saved = store.checkpoint(&thread, 1).unwrap().unwrap();
    assert_eq!(saved.turn_id, Some(first));
    assert_eq!(saved.status, CheckpointStatus::Ready);
    assert_eq!(
        saved
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["kept.txt"]
    );
}

#[tokio::test]
async fn a_baseline_outside_git_keeps_the_turn_of_an_existing_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, dir.path());
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, dir.path(), 0).await;
    let first = turn(&store, &thread);
    checkpoints.capture(&store, &first, dir.path()).await;
    checkpoints.baseline(&store, &thread, dir.path(), 1).await;
    assert_eq!(
        store.checkpoint(&thread, 1).unwrap().unwrap().turn_id,
        Some(first)
    );
    store
        .record_checkpoint(&Checkpoint {
            thread_id: thread.clone(),
            ordinal: 1,
            turn_id: None,
            status: CheckpointStatus::Missing,
            files: Vec::new(),
            captured_at: now_ms(),
        })
        .unwrap();
    assert!(
        store
            .checkpoint(&thread, 1)
            .unwrap()
            .unwrap()
            .turn_id
            .is_some()
    );
}

#[tokio::test(start_paused = true)]
async fn the_baseline_budget_covers_waiting_for_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, dir.path());
    let checkpoints = Checkpoints::default();
    let _held = checkpoints.lock(dir.path()).await;
    let started = tokio::time::Instant::now();
    checkpoints.baseline(&store, &thread, dir.path(), 0).await;
    assert_eq!(started.elapsed(), BASELINE_BUDGET);
    assert!(store.checkpoint(&thread, 0).unwrap().is_none());
    checkpoints.baseline(&store, &thread, dir.path(), 0).await;
    assert!(checkpoints.baseline_blocked(dir.path()));
}

#[tokio::test]
async fn a_subfolder_workspace_lists_files_relative_to_itself() {
    let repo = repository(true).await;
    let cwd = repo.path().join("sub");
    std::fs::create_dir(&cwd).unwrap();
    std::fs::write(repo.path().join("outside.txt"), "outside\n").unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, &cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, &cwd, 0).await;
    let first = turn(&store, &thread);
    std::fs::write(cwd.join("inside.txt"), "inside\n").unwrap();
    checkpoints.capture(&store, &first, &cwd).await;
    let saved = store.checkpoint(&thread, 1).unwrap().unwrap();
    assert_eq!(
        saved
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["inside.txt"]
    );
}

#[tokio::test]
async fn a_checkpoint_and_its_event_are_saved_together() {
    let repo = repository(true).await;
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, repo.path());
    Checkpoints::default()
        .baseline(&store, &thread, repo.path(), 0)
        .await;
    let events = store.events_after(&thread, 0, 100).unwrap();
    assert!(matches!(
        events.as_slice(),
        [(_, s1_protocol::event::ThreadEvent::Checkpoint { checkpoint })] if checkpoint.ordinal == 0
    ));
    assert_eq!(store.checkpoints(&thread).unwrap().len(), 1);
}

#[tokio::test]
async fn a_capture_still_running_when_the_next_turn_starts_is_abandoned() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let thread = thread(&store, cwd);
    let checkpoints = Arc::new(Checkpoints::default());
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let first = turn(&store, &thread);
    let held = checkpoints.lock(cwd).await;
    checkpoints.spawn_capture(store.clone(), first.clone(), cwd.to_path_buf());
    tokio::time::pause();
    checkpoints.baseline(&store, &thread, cwd, 1).await;
    tokio::time::resume();
    drop(held);
    let saved = store.checkpoint(&thread, 1).unwrap().unwrap();
    assert_eq!(saved.status, CheckpointStatus::Error);
    assert_eq!(saved.turn_id, Some(first));
    assert!(
        !git::has_ref(cwd, &checkpoint_ref(&thread, 1))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_ref_from_another_turn_is_recaptured_instead_of_adopted() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    let first = turn(&store, &thread);
    let reference = checkpoint_ref(&thread, 1);
    std::fs::write(cwd.join("kept.txt"), "stale\n").unwrap();
    git::capture(cwd, &reference, None, Some("trn_other"))
        .await
        .unwrap();
    std::fs::write(cwd.join("kept.txt"), "current\n").unwrap();
    checkpoints.capture(&store, &first, cwd).await;
    assert_eq!(tree_file(cwd, &reference, "kept.txt").await, "current\n");
}

#[test]
fn checkpoint_events_carry_the_saved_turn() {
    let store = Store::open_in_memory().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let thread = thread(&store, dir.path());
    let first = turn(&store, &thread);
    let checkpoint = |turn_id, status| Checkpoint {
        thread_id: thread.clone(),
        ordinal: 1,
        turn_id,
        status,
        files: Vec::new(),
        captured_at: now_ms(),
    };
    store
        .record_checkpoint_event(
            &checkpoint(Some(first.clone()), CheckpointStatus::Missing),
            now_ms(),
        )
        .unwrap();
    let (_, event) = store
        .record_checkpoint_event(&checkpoint(None, CheckpointStatus::Ready), now_ms())
        .unwrap()
        .unwrap();
    assert!(matches!(
        event,
        s1_protocol::event::ThreadEvent::Checkpoint { checkpoint }
            if checkpoint.turn_id == Some(first) && checkpoint.status == CheckpointStatus::Ready
    ));
}

#[tokio::test]
async fn a_baseline_ref_without_a_row_is_recorded_on_retry() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    git::capture(cwd, &checkpoint_ref(&thread, 0), None, None)
        .await
        .unwrap();
    Checkpoints::default()
        .baseline(&store, &thread, cwd, 0)
        .await;
    let saved = store.checkpoint(&thread, 0).unwrap().unwrap();
    assert_eq!(saved.status, CheckpointStatus::Ready);
    assert_eq!(store.events_after(&thread, 0, 10).unwrap().len(), 1);
}

#[tokio::test]
async fn abandoning_a_chain_cancels_every_queued_capture_but_keeps_ready_ones() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let thread = thread(&store, cwd);
    let checkpoints = Arc::new(Checkpoints::default());
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let first = turn(&store, &thread);
    checkpoints.capture(&store, &first, cwd).await;
    let second = turn(&store, &thread);
    let third = turn(&store, &thread);
    let held = checkpoints.lock(cwd).await;
    checkpoints.spawn_capture(store.clone(), first.clone(), cwd.to_path_buf());
    checkpoints.spawn_capture(store.clone(), second.clone(), cwd.to_path_buf());
    checkpoints.spawn_capture(store.clone(), third.clone(), cwd.to_path_buf());
    tokio::time::pause();
    checkpoints.baseline(&store, &thread, cwd, 3).await;
    tokio::time::resume();
    drop(held);
    tokio::task::yield_now().await;
    let statuses: Vec<_> = store
        .checkpoints(&thread)
        .unwrap()
        .iter()
        .map(|checkpoint| (checkpoint.ordinal, checkpoint.status))
        .collect();
    assert_eq!(
        statuses,
        [
            (0, CheckpointStatus::Ready),
            (1, CheckpointStatus::Ready),
            (2, CheckpointStatus::Error),
            (3, CheckpointStatus::Error),
        ]
    );
    assert!(
        !git::has_ref(cwd, &checkpoint_ref(&thread, 2))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_baseline_snapshots_again_over_a_ref_left_by_a_forgotten_turn() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let reference = checkpoint_ref(&thread, 1);
    std::fs::write(cwd.join("kept.txt"), "old turn\n").unwrap();
    git::capture(
        cwd,
        &reference,
        Some(&checkpoint_ref(&thread, 0)),
        Some("tu_old"),
    )
    .await
    .unwrap();
    let current = turn(&store, &thread);

    std::fs::write(cwd.join("kept.txt"), "new layout\n").unwrap();
    checkpoints.baseline(&store, &thread, cwd, 1).await;
    assert_eq!(
        git::ref_turn(cwd, &reference).await.unwrap().as_deref(),
        Some(current.as_str())
    );
    assert_eq!(
        store.checkpoint(&thread, 1).unwrap().unwrap().status,
        CheckpointStatus::Ready
    );

    git::capture(
        cwd,
        &reference,
        Some(&checkpoint_ref(&thread, 0)),
        Some("tu_old"),
    )
    .await
    .unwrap();
    std::fs::write(cwd.join("kept.txt"), "newer layout\n").unwrap();
    checkpoints.baseline(&store, &thread, cwd, 1).await;
    assert_eq!(
        git::ref_turn(cwd, &reference).await.unwrap().as_deref(),
        Some(current.as_str())
    );

    git::capture(cwd, &reference, Some(&checkpoint_ref(&thread, 0)), None)
        .await
        .unwrap();
    store
        .abandon_checkpoint(
            &Checkpoint {
                thread_id: thread.clone(),
                ordinal: 1,
                turn_id: None,
                status: CheckpointStatus::Error,
                files: Vec::new(),
                captured_at: now_ms(),
            },
            now_ms(),
        )
        .unwrap();
    checkpoints.baseline(&store, &thread, cwd, 1).await;
    assert_eq!(
        git::ref_turn(cwd, &reference).await.unwrap().as_deref(),
        Some(current.as_str())
    );

    git::capture(
        cwd,
        &reference,
        Some(&checkpoint_ref(&thread, 0)),
        Some(current.as_str()),
    )
    .await
    .unwrap();
    checkpoints.baseline(&store, &thread, cwd, 1).await;
    assert_eq!(
        git::ref_turn(cwd, &reference).await.unwrap().as_deref(),
        Some(current.as_str())
    );
}

#[test]
fn abandoning_never_replaces_a_ready_checkpoint_of_the_same_turn() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, dir.path());
    let first = turn(&store, &thread);
    let checkpoint = |status| Checkpoint {
        thread_id: thread.clone(),
        ordinal: 1,
        turn_id: Some(first.clone()),
        status,
        files: Vec::new(),
        captured_at: now_ms(),
    };
    store
        .record_checkpoint_event(&checkpoint(CheckpointStatus::Ready), now_ms())
        .unwrap();
    let events = store.events_after(&thread, 0, 100).unwrap().len();
    assert!(
        store
            .abandon_checkpoint(&checkpoint(CheckpointStatus::Error), now_ms())
            .unwrap()
            .is_none()
    );
    assert_eq!(store.events_after(&thread, 0, 100).unwrap().len(), events);
    assert_eq!(
        store.checkpoint(&thread, 1).unwrap().unwrap().status,
        CheckpointStatus::Ready
    );
}

#[tokio::test]
async fn every_rewind_attempt_keeps_its_own_backup() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    std::fs::write(cwd.join("kept.txt"), "first\n").unwrap();
    let first = checkpoints.restore(&store, &thread, cwd, 0).await.unwrap();
    std::fs::write(cwd.join("kept.txt"), "second\n").unwrap();
    let second = checkpoints.restore(&store, &thread, cwd, 0).await.unwrap();
    assert_ne!(first.backup, second.backup);
    let show = |backup: &str| format!("{backup}:kept.txt");
    assert_eq!(git(cwd, &["show", &show(&first.backup)]).await, "first\n");
    assert_eq!(git(cwd, &["show", &show(&second.backup)]).await, "second\n");
    checkpoints.finish(cwd, &thread, second).await;
    assert_eq!(git(cwd, &["show", &show(&first.backup)]).await, "first\n");
    checkpoints.finish(cwd, &thread, first).await;
    let prefix = format!("{REF_PREFIX}/{}/backup/", thread.as_str());
    assert!(git::refs_under(cwd, &prefix).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_deleted_thread_keeps_its_cleanup_until_the_refs_are_gone() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let sub = cwd.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let neighbour = super::tests::thread(&store, &sub);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    checkpoints.baseline(&store, &neighbour, &sub, 0).await;
    store
        .set_worktree(&thread, &cwd.join("removed").to_string_lossy(), None)
        .unwrap();
    let reference = checkpoint_ref(&thread, 0);
    let lock = cwd.join(".git").join(format!("{reference}.lock"));
    std::fs::write(&lock, "").unwrap();

    store.delete_thread(&thread).unwrap();
    checkpoints.clean_up(&store).await;
    assert_eq!(store.checkpoint_cleanups().unwrap().len(), 1);
    assert!(git::has_ref(cwd, &reference).await.unwrap());

    std::fs::remove_file(&lock).unwrap();
    checkpoints.clean_up(&store).await;
    assert!(store.checkpoint_cleanups().unwrap().is_empty());
    assert!(!git::has_ref(cwd, &reference).await.unwrap());
    assert!(
        git::has_ref(cwd, &checkpoint_ref(&neighbour, 0))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn undoing_a_rewind_puts_back_a_force_added_ignored_file() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    std::fs::write(cwd.join("ignored.log"), "staged\n").unwrap();
    git(cwd, &["add", "-f", "ignored.log"]).await;
    std::fs::write(cwd.join("ignored.log"), "dirty\n").unwrap();

    let restored = checkpoints.restore(&store, &thread, cwd, 0).await.unwrap();
    assert!(!cwd.join("ignored.log").exists());
    assert_eq!(
        checkpoints.undo(cwd, &thread, restored).await,
        RestoreFailure::PutBack
    );
    assert_eq!(
        std::fs::read_to_string(cwd.join("ignored.log")).unwrap(),
        "dirty\n"
    );
    assert_eq!(git(cwd, &["show", ":ignored.log"]).await, "staged\n");
}

#[tokio::test]
async fn a_sparse_checkout_is_refused_before_anything_changes() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    git(cwd, &["config", "core.sparseCheckout", "true"]).await;
    std::fs::write(cwd.join("kept.txt"), "mine\n").unwrap();
    assert_eq!(
        checkpoints.restore(&store, &thread, cwd, 0).await.err(),
        Some(RestoreFailure::Unavailable)
    );
    assert_eq!(
        std::fs::read_to_string(cwd.join("kept.txt")).unwrap(),
        "mine\n"
    );
}

#[tokio::test]
async fn a_capture_waiting_for_the_folder_cannot_outlive_its_deleted_thread() {
    let repo = repository(true).await;
    let cwd = repo.path().to_path_buf();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let thread = thread(&store, &cwd);
    let first = turn(&store, &thread);
    let checkpoints = Arc::new(Checkpoints::default());
    let held = checkpoints.lock(&cwd).await;
    checkpoints.spawn_capture(Arc::clone(&store), first, cwd.clone());
    tokio::task::yield_now().await;
    store.delete_thread(&thread).unwrap();
    let cleaning = {
        let checkpoints = Arc::clone(&checkpoints);
        let store = Arc::clone(&store);
        tokio::spawn(async move { checkpoints.clean_up(&store).await })
    };
    drop(held);
    cleaning.await.unwrap();
    checkpoints.settle(&thread).await;
    let prefix = format!("{REF_PREFIX}/{}/", thread.as_str());
    assert!(git::refs_under(&cwd, &prefix).await.unwrap().is_empty());
    assert!(store.checkpoint_cleanups().unwrap().is_empty());
}

#[tokio::test]
async fn a_deleted_thread_outside_git_closes_its_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, dir.path());
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, dir.path(), 0).await;
    store.delete_thread(&thread).unwrap();
    checkpoints.clean_up(&store).await;
    assert!(store.checkpoint_cleanups().unwrap().is_empty());
}

#[tokio::test]
async fn undoing_a_rewind_keeps_local_edits_hidden_by_index_flags() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        let repo = repository(true).await;
        let cwd = repo.path();
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store, cwd);
        let checkpoints = Checkpoints::default();
        checkpoints.baseline(&store, &thread, cwd, 0).await;
        git(cwd, &["update-index", flag, "kept.txt"]).await;
        std::fs::write(cwd.join("kept.txt"), "local\n").unwrap();

        let restored = checkpoints.restore(&store, &thread, cwd, 0).await.unwrap();
        assert_eq!(
            checkpoints.undo(cwd, &thread, restored).await,
            RestoreFailure::PutBack
        );
        assert_eq!(
            std::fs::read_to_string(cwd.join("kept.txt")).unwrap(),
            "local\n",
            "{flag}"
        );
    }
}

#[tokio::test]
async fn turn_checkpoints_read_edits_hidden_by_index_flags() {
    let repo = repository(true).await;
    let cwd = repo.path();
    let reference = "refs/s1/checkpoints/t/ordinal/1";
    git(cwd, &["update-index", "--assume-unchanged", "kept.txt"]).await;
    std::fs::write(cwd.join("kept.txt"), "local\n").unwrap();
    git::capture(cwd, reference, None, None).await.unwrap();
    assert_eq!(
        git(cwd, &["show", &format!("{reference}:kept.txt")]).await,
        "local\n"
    );
}

#[tokio::test]
async fn undoing_a_rewind_leaves_no_index_where_there_was_none() {
    let repo = repository(false).await;
    let cwd = repo.path();
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, cwd);
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, cwd, 0).await;
    let index = cwd.join(".git/index");
    let _ = std::fs::remove_file(&index);
    std::fs::write(cwd.join("kept.txt"), "local\n").unwrap();

    let restored = checkpoints.restore(&store, &thread, cwd, 0).await.unwrap();
    assert_eq!(
        checkpoints.undo(cwd, &thread, restored).await,
        RestoreFailure::PutBack
    );
    assert!(!index.exists());
    assert_eq!(
        std::fs::read_to_string(cwd.join("kept.txt")).unwrap(),
        "local\n"
    );
}

#[tokio::test]
async fn flagged_edits_of_the_same_size_and_time_are_still_read() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        let repo = repository(true).await;
        let root = repo.path();
        let cwd = root.join("sub");
        std::fs::create_dir(&cwd).unwrap();
        let path = cwd.join("note.txt");
        std::fs::write(&path, "base\n").unwrap();
        let past = std::time::SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(past)
            .unwrap();
        git(root, &["add", "-A"]).await;
        git(root, &["commit", "-q", "-m", "sub"]).await;
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store, &cwd);
        let checkpoints = Checkpoints::default();
        checkpoints.baseline(&store, &thread, &cwd, 0).await;
        git(root, &["config", "core.checkStat", "minimal"]).await;
        git(root, &["config", "core.trustctime", "false"]).await;
        git(&cwd, &["update-index", flag, "note.txt"]).await;
        std::fs::write(&path, "edit\n").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let reference = "refs/s1/checkpoints/t/ordinal/1";
        git::capture(&cwd, reference, None, None).await.unwrap();
        assert_eq!(
            git(root, &["show", &format!("{reference}:sub/note.txt")]).await,
            "edit\n",
            "{flag}"
        );
        let restored = checkpoints.restore(&store, &thread, &cwd, 0).await.unwrap();
        assert_eq!(
            checkpoints.undo(&cwd, &thread, restored).await,
            RestoreFailure::PutBack
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edit\n", "{flag}");
        let tag = git(&cwd, &["ls-files", "-v", "note.txt"]).await;
        assert!(!tag.starts_with('H'), "{flag}: {tag}");
    }
}

#[tokio::test]
async fn a_folder_reused_at_a_removed_worktree_path_still_cleans_the_repository() {
    let repo = repository(true).await;
    let root = repo.path();
    let outside = tempfile::tempdir().unwrap();
    let worktree = outside.path().join("wt");
    let worktree_text = worktree.to_string_lossy().into_owned();
    git(root, &["worktree", "add", "-q", "-b", "wt", &worktree_text]).await;
    let store = Store::open_in_memory().unwrap();
    let thread = thread(&store, root);
    store
        .set_worktree(&thread, &worktree_text, Some("wt"))
        .unwrap();
    let checkpoints = Checkpoints::default();
    checkpoints.baseline(&store, &thread, &worktree, 0).await;
    let reference = checkpoint_ref(&thread, 0);
    assert!(git::has_ref(root, &reference).await.unwrap());
    git(root, &["worktree", "remove", "--force", &worktree_text]).await;
    std::fs::create_dir(&worktree).unwrap();

    store.delete_thread(&thread).unwrap();
    checkpoints.clean_up(&store).await;

    assert!(store.checkpoint_cleanups().unwrap().is_empty());
    assert!(!git::has_ref(root, &reference).await.unwrap());
}
