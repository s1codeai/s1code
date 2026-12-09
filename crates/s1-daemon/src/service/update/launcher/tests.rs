use super::*;
use s1_provider::testing::install_script;

const FROM: &str = "2.0.0";
const TARGET: &str = "3.0.0";

fn free_space(_: &Path) -> io::Result<u64> {
    Ok(u64::MAX)
}

fn no_space(_: &Path) -> io::Result<u64> {
    Ok(0)
}

fn setup(script: &str) -> (tempfile::TempDir, Service) {
    let temp = tempfile::Builder::new()
        .prefix("s1u")
        .tempdir_in("/tmp")
        .unwrap();
    let home = temp.path().canonicalize().unwrap();
    let root = home.join("runtime");
    let backups = root.join("database-backups");
    let target = versions(&root).join(TARGET);
    fs::create_dir_all(&backups).unwrap();
    fs::create_dir_all(&target).unwrap();
    install_script(&target, "s1-daemon", script);
    fs::write(target.join(".complete"), b"").unwrap();
    fs::write(Store::path(&home), b"main").unwrap();
    fs::write(home.join("s1code.db-wal"), b"wal before trial").unwrap();
    fs::write(home.join("s1code.db-shm"), b"shm before trial").unwrap();
    let state = State::read(&root, FROM).unwrap();
    let service = Service {
        _lock: lock(&root.join(LAUNCHER_LOCK)).unwrap(),
        socket: home.join("daemon.sock"),
        home,
        root,
        backups,
        bind: ([127, 0, 0, 1], 0).into(),
        state,
        free: free_space,
        prepared_timeout: Duration::from_secs(10),
    };
    (temp, service)
}

fn pending(service: &mut Service) -> Pending {
    let update = service.admit(TARGET.into()).unwrap();
    service.state.pending = Some(update.clone());
    service.state.save(&service.root).unwrap();
    update
}

#[tokio::test]
async fn trial_timeout_restores_the_snapshot_and_records_rollback() {
    let (_temp, mut service) = setup("#!/bin/sh\nexec dd bs=1 count=1 <&0 >/dev/null 2>&1\n");
    let update = pending(&mut service);
    service.prepared_timeout = Duration::ZERO;
    let mut terminate = signal(SignalKind::terminate()).unwrap();
    let mut interrupt = signal(SignalKind::interrupt()).unwrap();
    let Trial::Failed(reason) = service
        .trial(update.clone(), &mut terminate, &mut interrupt)
        .await
        .unwrap()
    else {
        panic!("unprepared daemon did not fail its trial");
    };
    assert_eq!(reason, RollbackReason::PreparedTimeout);
    fs::write(&update.database, b"migrated").unwrap();
    fs::write(service.home.join("s1code.db-wal"), b"changed wal").unwrap();
    fs::remove_file(service.home.join("s1code.db-shm")).unwrap();
    service.rollback(reason).unwrap();
    let recorded = State::read(&service.root, FROM).unwrap();
    assert!(recorded.pending.is_none());
    assert_eq!(recorded.active_version, FROM);
    assert_eq!(
        recorded.outcome,
        Some(update.outcome(
            UpdateOutcomeStatus::RolledBack,
            Some(RollbackReason::PreparedTimeout)
        ))
    );
    assert_eq!(fs::read(&update.database).unwrap(), b"main");
    assert_eq!(
        fs::read(service.home.join("s1code.db-wal")).unwrap(),
        b"wal before trial"
    );
    assert_eq!(
        fs::read(service.home.join("s1code.db-shm")).unwrap(),
        b"shm before trial"
    );
}

#[tokio::test]
async fn trial_crash_is_reported_and_rolls_back() {
    let (_temp, mut service) = setup("#!/bin/sh\nexit 7\n");
    let update = pending(&mut service);
    let mut terminate = signal(SignalKind::terminate()).unwrap();
    let mut interrupt = signal(SignalKind::interrupt()).unwrap();
    let Trial::Failed(reason) = service
        .trial(update.clone(), &mut terminate, &mut interrupt)
        .await
        .unwrap()
    else {
        panic!("crashed daemon did not fail its trial");
    };
    assert_eq!(
        reason,
        RollbackReason::CandidateExited { exit_code: Some(7) }
    );
    fs::remove_file(&update.database).unwrap();
    service.rollback(reason.clone()).unwrap();
    assert_eq!(fs::read(&update.database).unwrap(), b"main");
    assert_eq!(
        service.state.outcome,
        Some(update.outcome(UpdateOutcomeStatus::RolledBack, Some(reason)))
    );
}

#[test]
fn launcher_restart_reloads_pending_and_never_overwrites_the_snapshot() {
    let (_temp, mut service) = setup("#!/bin/sh\nexit 0\n");
    let update = pending(&mut service);
    snapshot(&service.backups, &update, service.free).unwrap();
    fs::write(&update.database, b"migrated").unwrap();
    assert!(serve_lock(&service.home, false).is_err());
    service.state = State::read(&service.root, FROM).unwrap();
    let pending = service.state.pending.as_ref().unwrap();
    assert_eq!(pending.id, update.id);
    snapshot(&service.backups, pending, service.free).unwrap();
    service
        .rollback(RollbackReason::RollbackInterrupted)
        .unwrap();
    assert_eq!(fs::read(&update.database).unwrap(), b"main");
    let recorded = State::read(&service.root, FROM).unwrap();
    assert_eq!(
        recorded.outcome,
        Some(update.outcome(
            UpdateOutcomeStatus::RolledBack,
            Some(RollbackReason::RollbackInterrupted)
        ))
    );
}

#[test]
fn refused_targets_do_not_record_pending_state() {
    let (_temp, mut service) = setup("#!/bin/sh\nexit 0\n");
    service.free = no_space;
    assert_eq!(service.admit(FROM.into()).unwrap_err(), Failure::NotNewer);
    assert_eq!(
        service.admit(TARGET.into()).unwrap_err(),
        Failure::InsufficientDisk
    );
    service.free = |path| {
        Ok(if path.ends_with("database-backups") {
            u64::MAX
        } else {
            0
        })
    };
    assert_eq!(
        service.admit(TARGET.into()).unwrap_err(),
        Failure::InsufficientDisk
    );
    assert!(State::read(&service.root, FROM).unwrap().pending.is_none());
}

#[test]
fn installing_from_a_macos_bundle_preserves_the_served_web_client() {
    let temp = tempfile::tempdir().unwrap();
    let contents = temp.path().join("s1code.app/Contents");
    let macos = contents.join("MacOS");
    let web = contents.join("Resources/web");
    fs::create_dir_all(&macos).unwrap();
    fs::create_dir_all(&web).unwrap();
    let source = install_script(&macos, "s1-daemon", "#!/bin/sh\nexit 0\n");
    fs::write(web.join("index.html"), b"bundled client").unwrap();
    let home = temp.path().join("home");
    install_launcher(&home, &source).unwrap();
    let program = executable(&home.join("runtime"), VERSION).unwrap();
    assert_eq!(
        fs::read(program.with_file_name("web").join("index.html")).unwrap(),
        b"bundled client"
    );
}

#[test]
fn recovery_revalidates_the_database_after_the_data_home_moves() {
    let (temp, mut service) = setup("#!/bin/sh\nexit 0\n");
    let update = pending(&mut service);
    snapshot(&service.backups, &update, service.free).unwrap();
    fs::write(&update.database, b"original home").unwrap();
    service.home = temp.path().join("moved-home");
    fs::create_dir(&service.home).unwrap();
    let moved_runtime = service.home.join("runtime");
    fs::rename(&service.root, &moved_runtime).unwrap();
    service.root = moved_runtime;
    service.backups = service.root.join("database-backups");
    fs::write(Store::path(&service.home), b"moved home").unwrap();
    assert!(
        service
            .rollback(RollbackReason::RollbackInterrupted)
            .is_err()
    );
    assert_eq!(fs::read(&update.database).unwrap(), b"original home");
    assert!(State::read(&service.root, FROM).unwrap().pending.is_some());
}
