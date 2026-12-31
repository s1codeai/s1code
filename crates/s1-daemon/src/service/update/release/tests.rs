use super::*;
use flate2::{Compression, write::GzEncoder};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;

const TARGET: &str = "9.0.0-nightly.20261208.2";
const ARCHIVE: &str = "s1-daemon-test.tar.gz";

#[derive(Default)]
struct FakeRelease {
    files: HashMap<&'static str, Vec<u8>>,
    lookups: Cell<u32>,
}

impl ReleaseSource for FakeRelease {
    async fn latest(&self, _channel: ReleaseChannel) -> Result<Option<String>, Failure> {
        self.lookups.set(self.lookups.get() + 1);
        Ok(Some(TARGET.to_owned()))
    }

    async fn download(
        &self,
        version: &str,
        name: &str,
        limit: u64,
        output: &mut File,
        progress: impl Fn(u8),
    ) -> Result<[u8; 32], Failure> {
        assert_eq!(version, TARGET);
        let file = self.files.get(name).ok_or(Failure::ReleaseNotFound)?;
        assert!(file.len() as u64 <= limit);
        let mut meter = Meter::new(Some(file.len() as u64), progress);
        for chunk in file.chunks(file.len().div_ceil(4).max(1)) {
            meter.add(chunk.len());
        }
        output.write_all(file).unwrap();
        Ok(Sha256::digest(file).into())
    }
}

fn fixture() -> (FakeRelease, Ed25519KeyPair) {
    fixture_with(&[("s1-daemon", "executable")])
}

fn fixture_with(entries: &[(&str, &str)]) -> (FakeRelease, Ed25519KeyPair) {
    let encoder = GzEncoder::new(Vec::new(), Compression::fast());
    let mut archive = tar::Builder::new(encoder);
    for &(path, content) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, path, content.as_bytes())
            .unwrap();
    }
    let archive = archive.into_inner().unwrap().finish().unwrap();
    let digest = Sha256::digest(&archive)
        .iter()
        .fold(String::new(), |mut encoded, byte| {
            write!(encoded, "{byte:02x}").unwrap();
            encoded
        });
    let sums = format!("{digest}  {ARCHIVE}\n").into_bytes();
    let seed = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(seed.as_ref()).unwrap();
    let sig = key.sign(&sums).as_ref().to_vec();
    let files = HashMap::from([
        (ARCHIVE, archive),
        ("SHA256SUMS", sums),
        ("SHA256SUMS.sig", sig),
    ]);
    (
        FakeRelease {
            files,
            lookups: Cell::new(0),
        },
        key,
    )
}

#[tokio::test]
async fn staging_preflights_and_publishes_without_changing_service_selection() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let active = dir.join("service-state.json");
    fs::write(&active, b"old child remains selected").unwrap();
    let (source, key) = fixture();
    let phases = RefCell::new(Vec::new());
    stage_with(
        &source,
        dir,
        TARGET,
        ARCHIVE,
        key.public_key().as_ref(),
        |phase, percent| phases.borrow_mut().push((phase, percent)),
        |candidate| async move {
            assert_eq!(fs::read_to_string(candidate).unwrap(), "executable");
            assert!(executable(dir, TARGET).is_err());
            Ok(())
        },
    )
    .await
    .unwrap();
    let phases = phases.into_inner();
    let downloads: Vec<_> = phases
        .iter()
        .filter(|(phase, _)| *phase == Phase::Downloading)
        .filter_map(|(_, percent)| *percent)
        .collect();
    assert!(downloads.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(downloads.last(), Some(&100));
    assert_eq!(
        phases[downloads.len()..],
        [(Phase::Verifying, None), (Phase::Preflight, None)]
    );
    assert_eq!(fs::read(&active).unwrap(), b"old child remains selected");
    let candidate = executable(dir, TARGET).unwrap();
    assert_eq!(fs::read_to_string(&candidate).unwrap(), "executable");
    assert_eq!(
        candidate.metadata().unwrap().permissions().mode() & 0o777,
        0o755
    );

    stage_with(
        &FakeRelease::default(),
        dir,
        TARGET,
        ARCHIVE,
        key.public_key().as_ref(),
        |phase, percent| assert_eq!((phase, percent), (Phase::Preflight, None)),
        |existing| async move {
            assert_eq!(existing, candidate);
            Ok(())
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn staging_rejects_tampering_and_does_not_publish_before_preflight() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cases = [
        (ARCHIVE, Failure::ChecksumMismatch),
        ("SHA256SUMS", Failure::SignatureInvalid),
        ("SHA256SUMS.sig", Failure::SignatureInvalid),
    ];
    for (name, failure) in cases {
        let (mut source, key) = fixture();
        source.files.get_mut(name).unwrap()[0] ^= 1;
        assert_eq!(
            stage_with(
                &source,
                dir,
                TARGET,
                ARCHIVE,
                key.public_key().as_ref(),
                |_, _| (),
                |_| async { panic!("tampered release reached preflight") },
            )
            .await,
            Err(failure)
        );
        assert!(executable(dir, TARGET).is_err());
    }
    let (source, key) = fixture();
    assert_eq!(
        stage_with(
            &source,
            dir,
            TARGET,
            ARCHIVE,
            key.public_key().as_ref(),
            |_, _| (),
            |_| async { Err(Failure::DatabaseAhead) },
        )
        .await,
        Err(Failure::DatabaseAhead)
    );
    assert!(executable(dir, TARGET).is_err());
    assert!(versions(dir).read_dir().unwrap().next().is_none());
}

#[tokio::test]
async fn staging_rejects_signed_archives_that_carry_more_than_the_daemon() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for entries in [
        &[("s1-daemon", "executable"), ("web/index.html", "web build")][..],
        &[("bin/s1-daemon", "executable")][..],
        &[][..],
    ] {
        let (source, key) = fixture_with(entries);
        assert_eq!(
            stage_with(
                &source,
                dir,
                TARGET,
                ARCHIVE,
                key.public_key().as_ref(),
                |_, _| (),
                |_| async { panic!("invalid archive reached preflight") },
            )
            .await,
            Err(Failure::PreflightFailed)
        );
        assert!(executable(dir, TARGET).is_err());
    }
}

#[tokio::test]
async fn release_lookup_caches_each_track_until_its_deadline() {
    let source = FakeRelease::default();
    let index = ReleaseIndex::default();
    let start = Instant::now();
    for seconds in [0, 59, 60] {
        let release = index
            .lookup(&source, ReleaseChannel::Nightly, || {
                start + Duration::from_secs(seconds)
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(release.version, TARGET);
    }
    assert_eq!(source.lookups.get(), 2);
}

#[test]
fn versions_require_an_exact_newer_pin_on_the_requested_track() {
    assert!(is_newer("9.0.0-nightly.20261208.10", TARGET));
    assert!(is_newer("9.0.0", TARGET));
    assert!(!is_newer(TARGET, "9.0.0"));
    assert_eq!(target_version(TARGET, TARGET, None), Err(Failure::NotNewer));
    assert_eq!(
        target_version(TARGET, "0.0.1", Some(ReleaseChannel::Stable)),
        Err(Failure::ReleaseNotFound)
    );
    for requested in [None, Some(ReleaseChannel::Nightly)] {
        assert_eq!(
            target_version(TARGET, "0.0.1", requested),
            Err(Failure::ReleaseNotFound)
        );
    }
    for invalid in [
        "../9.0.0",
        "v9.0.0",
        "9.0.0-nightly",
        "9.0.0-nightly.20261208.02",
        "9.0.0+other",
    ] {
        assert!(channel(invalid).is_none(), "{invalid}");
    }
}

#[test]
fn release_archives_use_readable_platform_names() {
    assert_eq!(
        asset_for("linux", "x86_64").as_deref(),
        Some("s1-daemon-linux-x64.tar.gz")
    );
    assert_eq!(
        asset_for("linux", "aarch64").as_deref(),
        Some("s1-daemon-linux-arm64.tar.gz")
    );
    assert_eq!(
        asset_for("macos", "aarch64").as_deref(),
        Some("s1-daemon-macos-arm64.tar.gz")
    );
    assert_eq!(
        asset_for("macos", "x86_64").as_deref(),
        Some("s1-daemon-macos-x64.tar.gz")
    );
    assert_eq!(asset_for("windows", "x86_64"), None);
    assert_eq!(asset_for("linux", "riscv64"), None);
}

#[test]
fn download_meter_reports_each_tenth_once() {
    let reported = RefCell::new(Vec::new());
    let report = |percent| reported.borrow_mut().push(percent);
    let mut meter = Meter::new(Some(1000), report);
    for bytes in [50, 60, 0, 300, 589, 1, 500] {
        meter.add(bytes);
    }
    assert_eq!(reported.into_inner(), vec![0, 10, 40, 90, 100]);
    let silent = |_| panic!("unknown sizes report no percent");
    let mut unknown = Meter::new(None, silent);
    unknown.add(10);
    let mut empty = Meter::new(Some(0), &silent);
    empty.add(10);
}
