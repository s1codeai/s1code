use s1_protocol::platform::canonicalize;

use std::fs as std_fs;
use std::process::Stdio;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

use super::*;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    folder: File,
    now: SystemTime,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::Builder::new()
            .prefix("s1 存储 ")
            .tempdir()
            .unwrap();
        let root = canonicalize(temp.path()).unwrap().join("runtime");
        for directory in [VERSIONS_DIR, BACKUPS_DIR] {
            std_fs::create_dir_all(root.join(directory)).unwrap();
        }
        let folder = fs::open_root(&root).unwrap();
        let now = SystemTime::now();
        let fixture = Self {
            _temp: temp,
            root,
            folder,
            now,
        };
        fixture.save("3.0.0", Some("2.0.0"), Value::Null, Value::Null);
        fixture
    }

    fn save(&self, active: &str, previous: Option<&str>, pending: Value, outcome: Value) {
        std_fs::write(
            self.root.join(STATE_FILE),
            serde_json::to_vec(&json!({
                "protocol": 1,
                "active_version": active,
                "previous_version": previous,
                "pending": pending,
                "outcome": outcome,
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn pending(&self) -> Value {
        json!({
            "id": Uuid::new_v4(),
            "from_version": "3.0.0",
            "target_version": "4.0.0",
            "database": crate::store::Store::path(self.root.parent().unwrap()),
        })
    }

    fn stage(&self, name: &str, age: Duration) -> PathBuf {
        let dir = self.root.join(VERSIONS_DIR).join(name);
        std_fs::create_dir(&dir).unwrap();
        std_fs::write(dir.join(SENTINEL), []).unwrap();
        self.set_age(&dir.join(SENTINEL), age);
        self.set_age(&dir, age);
        dir
    }

    fn set_age(&self, path: &Path, age: Duration) {
        File::open(path)
            .unwrap()
            .set_times(std_fs::FileTimes::new().set_modified(self.now - age))
            .unwrap();
    }

    fn prune(&self) -> Prune<'_> {
        Prune::new(&self.folder, self.now, fs::remove_tree).unwrap()
    }
}

const OLD: Duration = Duration::from_secs(7200);
const RECENT: Duration = Duration::from_secs(1800);

#[tokio::test]
async fn preserves_the_previous_commit_after_rolling_back_an_update_from_legacy_state() {
    let fixture = Fixture::new();
    let previous = fixture.stage("2.0.0", OLD);
    let outcome = json!({
        "id": Uuid::new_v4(),
        "from_version": "2.0.0",
        "target_version": "3.0.0",
        "status": "committed",
    });
    fixture.save("3.0.0", None, fixture.pending(), outcome);
    let mut state = State::load(&fixture.root).unwrap().unwrap();
    let pending = state.pending.as_ref().unwrap();
    state.rollback(pending.outcome(
        s1_protocol::update::UpdateOutcomeStatus::RolledBack,
        Some(s1_protocol::update::RollbackReason::RollbackInterrupted),
    ));
    state.save(&fixture.root).unwrap();

    let stored = State::load(&fixture.root).unwrap().unwrap();
    assert_eq!(stored.previous_committed(), Some("2.0.0"));
    fixture
        .prune()
        .run(&fixture.root, async { Ok(Vec::new()) })
        .await
        .unwrap();
    assert!(previous.is_dir());
}

#[tokio::test]
async fn prunes_old_runtimes_staging_and_settled_backups_and_reports_disk_usage() {
    let fixture = Fixture::new();
    let attempted = "5.0.0";
    fixture.save(
        "3.0.0",
        Some("2.0.0"),
        Value::Null,
        json!({
            "id": Uuid::new_v4(),
            "from_version": "3.0.0",
            "target_version": attempted,
            "status": "rolled_back",
        }),
    );
    let old = fixture.stage("1.0.0", OLD);
    std_fs::write(old.join("s1-daemon"), vec![42; 128 * 1024]).unwrap();
    let abandoned = fixture.stage(".staging-abandoned", OLD);
    let legacy = fixture.stage(".tmpAb1Def", OLD);
    let recent_backup_stage = fixture.root.join(BACKUPS_DIR).join(".staging-recent");
    std_fs::create_dir(&recent_backup_stage).unwrap();
    fixture.set_age(&recent_backup_stage, RECENT);
    let backup = fixture
        .root
        .join(BACKUPS_DIR)
        .join(Uuid::new_v4().to_string());
    std_fs::create_dir(&backup).unwrap();
    std_fs::write(backup.join("database"), b"settled backup").unwrap();

    let kept = [
        fixture.stage("2.0.0", OLD),
        fixture.stage("3.0.0", OLD),
        fixture.stage("4.0.0", RECENT),
        fixture.stage(attempted, OLD),
        fixture.stage("6.0.0", OLD),
        fixture.stage(".staging-recent", RECENT),
    ];
    let home = fixture.root.parent().unwrap();
    let before = runtime_status(home).unwrap();
    let protected_executable = kept[4].join("s1-daemon");
    fixture
        .prune()
        .run(&fixture.root, async { Ok(vec![protected_executable]) })
        .await
        .unwrap();
    let after = runtime_status(home).unwrap();

    for path in kept.into_iter().chain([recent_backup_stage]) {
        assert!(path.is_dir(), "{path:?}");
    }
    for path in [old, abandoned, legacy, backup] {
        assert!(!path.exists(), "{path:?}");
    }
    assert_eq!(
        after.retained_versions,
        ["2.0.0", "3.0.0", "4.0.0", attempted, "6.0.0"]
    );
    assert!(before.disk_bytes - after.disk_bytes >= 128 * 1024);
}

#[test]
fn counts_allocated_blocks_once_for_hard_linked_files() {
    let fixture = Fixture::new();
    let old = fixture.stage("1.0.0", OLD);
    let program = old.join("s1-daemon");
    std_fs::write(&program, vec![42; 128 * 1024]).unwrap();
    let home = fixture.root.parent().unwrap();
    let other = fixture.stage("1.1.0", OLD);
    let before = runtime_status(home).unwrap().disk_bytes;
    let dir_blocks = other.metadata().unwrap().blocks();
    std_fs::hard_link(program, other.join("s1-daemon")).unwrap();
    assert_eq!(
        runtime_status(home).unwrap().disk_bytes + dir_blocks * 512,
        before + other.metadata().unwrap().blocks() * 512,
    );
}

#[tokio::test]
async fn resumes_a_prune_interrupted_after_the_rename() {
    let fixture = Fixture::new();
    let old = fixture.stage("1.0.0", OLD);
    let interrupted = Prune::new(&fixture.folder, fixture.now, |_, _| {
        Err(io::ErrorKind::PermissionDenied.into())
    })
    .unwrap();
    interrupted
        .run(&fixture.root, async { Ok(Vec::new()) })
        .await
        .unwrap();
    let tombstone = old.with_file_name(".pruned-1.0.0");
    assert!(!old.exists());
    assert!(tombstone.is_dir());
    fixture
        .prune()
        .run(&fixture.root, async { Ok(Vec::new()) })
        .await
        .unwrap();
    assert!(!tombstone.exists());
}

#[tokio::test]
async fn pending_state_blocks_prune_and_is_rechecked_after_discovery() {
    let fixture = Fixture::new();
    let old = fixture.stage("1.0.0", OLD);
    let target = fixture.stage("4.0.0", OLD);
    let pending = fixture.pending();
    fixture
        .prune()
        .run(&fixture.root, async {
            fixture.save("3.0.0", Some("2.0.0"), pending.clone(), Value::Null);
            Ok(Vec::new())
        })
        .await
        .unwrap();

    let backup = fixture
        .root
        .join(BACKUPS_DIR)
        .join(pending["id"].as_str().unwrap());
    std_fs::create_dir(&backup).unwrap();
    fixture
        .prune()
        .run(&fixture.root, async {
            panic!("pending update started process discovery")
        })
        .await
        .unwrap();
    assert!(old.is_dir());
    assert!(target.is_dir());
    assert!(backup.is_dir());
}

#[tokio::test]
async fn refuses_symlinked_runtime_root_entries_and_completion_markers() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    let external_marker = outside.path().join(SENTINEL);
    std_fs::write(&external_marker, b"outside").unwrap();
    fixture.set_age(&external_marker, OLD);
    let version_dir = fixture.root.join(VERSIONS_DIR);
    let escape = version_dir.join("1.0.0");
    symlink(outside.path(), &escape).unwrap();
    let sentinel_link = fixture.stage("1.0.1", OLD);
    std_fs::remove_file(sentinel_link.join(SENTINEL)).unwrap();
    symlink(&external_marker, sentinel_link.join(SENTINEL)).unwrap();
    let nested_link = fixture.stage("1.0.2", OLD);
    symlink(outside.path(), nested_link.join("web")).unwrap();

    fixture
        .prune()
        .run(&fixture.root, async { Ok(Vec::new()) })
        .await
        .unwrap();
    assert!(escape.is_symlink());
    assert!(sentinel_link.is_dir());
    assert!(!nested_link.exists());

    let moved = version_dir.with_file_name("moved-versions");
    std_fs::rename(&version_dir, &moved).unwrap();
    symlink(outside.path(), &version_dir).unwrap();
    assert!(
        fixture
            .prune()
            .run(&fixture.root, async { Ok(Vec::new()) })
            .await
            .is_err()
    );
    let home = fixture.root.parent().unwrap();
    assert!(runtime_status(home).is_err());
    assert_eq!(std_fs::read(external_marker).unwrap(), b"outside");
}

#[tokio::test]
async fn retains_an_old_runtime_while_its_executable_is_running() {
    const CHILD: &str = "S1_TEST_PRUNE_EXECUTABLE";
    if std::env::var_os(CHILD).is_some() {
        use std::io::{Read, Write};

        let mut output = io::stdout().lock();
        writeln!(output, "ready").unwrap();
        output.flush().unwrap();
        assert_eq!(io::stdin().read(&mut [0]).unwrap(), 0);
        return;
    }
    let fixture = Fixture::new();
    let old = fixture.stage("1.0.0", OLD);
    let program = old.join("s1-daemon");
    std_fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let mut child = tokio::process::Command::new(&program)
        .args([
            "--exact",
            "service::update::prune::tests::retains_an_old_runtime_while_its_executable_is_running",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let line = output
                .next_line()
                .await
                .unwrap()
                .expect("runtime test child exited");
            if line == "ready" {
                break;
            }
        }
    })
    .await
    .unwrap();

    fixture
        .prune()
        .run(&fixture.root, runtime_references(&fixture.root))
        .await
        .unwrap();
    assert!(old.is_dir());
    fixture
        .prune()
        .run(&fixture.root, async { Ok(Vec::new()) })
        .await
        .unwrap();
    assert!(
        old.is_dir(),
        "a daemon started after process discovery must retain its runtime"
    );

    drop(input);
    assert!(
        tokio::time::timeout(Duration::from_secs(10), child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    fixture
        .prune()
        .run(&fixture.root, runtime_references(&fixture.root))
        .await
        .unwrap();
    assert!(!old.exists());
}
