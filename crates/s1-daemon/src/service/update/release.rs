use std::fs::{self, File};
use std::future::Future;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use flate2::read::GzDecoder;
use nix::fcntl::FlockArg;
use regex::Regex;
use s1_protocol::update::{
    DaemonRelease, DaemonUpdateFailure as Failure, DaemonUpdatePhase as Phase, ReleaseChannel,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::STAGING_PREFIX;
use super::state::{artifact_lock, sync_directory};
use crate::{http, process};

const REPOSITORY: &str = "s1codeai/s1code";
const ARCHIVE_LIMIT: u64 = 512 * 1024 * 1024;
const EXPANDED_LIMIT: u64 = 1024 * 1024 * 1024;
const CHECKSUM_LIMIT: u64 = 64 * 1024;
const RELEASE_LIMIT: u64 = 20 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(60);
const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(180);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const SENTINEL: &str = ".complete";
pub(super) const VERSIONS_DIR: &str = "versions";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    core: [u64; 3],
    stable: bool,
    nightly: Option<(u32, u64)>,
}

fn parse_version(text: &str) -> Option<Version> {
    static VERSION_FORMAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\A(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-nightly\.([0-9]{8})\.(0|[1-9][0-9]*))?\z").expect("release version format")
    });
    let parts = VERSION_FORMAT.captures(text)?;
    let nightly = match (parts.get(4), parts.get(5)) {
        (Some(date), Some(run)) => Some((date.as_str().parse().ok()?, run.as_str().parse().ok()?)),
        (None, None) => None,
        (Some(_), None) | (None, Some(_)) => return None,
    };
    Some(Version {
        core: [
            parts[1].parse().ok()?,
            parts[2].parse().ok()?,
            parts[3].parse().ok()?,
        ],
        stable: nightly.is_none(),
        nightly,
    })
}

pub(crate) fn channel(text: &str) -> Option<ReleaseChannel> {
    Some(if parse_version(text)?.stable {
        ReleaseChannel::Stable
    } else {
        ReleaseChannel::Nightly
    })
}

pub(super) fn is_newer(target: &str, current: &str) -> bool {
    parse_version(target)
        .zip(parse_version(current))
        .is_some_and(|(target, current)| target > current)
}

pub(crate) fn target_version(
    target: &str,
    current: &str,
    track: Option<ReleaseChannel>,
) -> Result<(), Failure> {
    if channel(target).is_none_or(|found| {
        Some(found) != channel(current) || track.is_some_and(|expected| found != expected)
    }) {
        return Err(Failure::ReleaseNotFound);
    }
    if !is_newer(target, current) {
        return Err(Failure::NotNewer);
    }
    Ok(())
}

fn asset() -> Option<String> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn asset_for(os: &str, arch: &str) -> Option<String> {
    let os = match os {
        os @ ("linux" | "macos") => os,
        _unsupported => return None,
    };
    let arch = match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _unsupported => return None,
    };
    Some(format!("s1-daemon-{os}-{arch}.tar.gz"))
}

pub(crate) fn signing_key() -> Option<[u8; 32]> {
    decode_digest(option_env!("S1_RELEASE_PUBLIC_KEY")?)
}

fn decode_digest(hex: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if hex.len() != bytes.len() * 2 || !hex.is_ascii() {
        return None;
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

trait ReleaseSource {
    async fn latest(&self, channel: ReleaseChannel) -> Result<Option<String>, Failure>;
    async fn download(
        &self,
        version: &str,
        name: &str,
        limit: u64,
        output: &mut File,
        progress: impl Fn(u8),
    ) -> Result<[u8; 32], Failure>;
}

struct Meter<R> {
    total: Option<u64>,
    received: u64,
    reported: Option<u8>,
    report: R,
}

impl<R: Fn(u8)> Meter<R> {
    fn new(total: Option<u64>, report: R) -> Self {
        Self {
            total: total.filter(|size| *size > 0),
            received: 0,
            reported: None,
            report,
        }
    }

    fn add(&mut self, bytes: usize) {
        let Some(total) = self.total else {
            return;
        };
        self.received = self.received.saturating_add(bytes as u64);
        let tenth = self.received.min(total) * 10 / total;
        let percent = u8::try_from(tenth * 10).unwrap_or(100);
        if self.reported != Some(percent) {
            self.reported = Some(percent);
            (self.report)(percent);
        }
    }
}

#[derive(Default)]
pub(crate) struct GitHub {
    client: std::sync::OnceLock<reqwest::Client>,
}

impl GitHub {
    fn client(&self) -> Result<&reqwest::Client, Failure> {
        if let Some(client) = self.client.get() {
            return Ok(client);
        }
        let client = http::https()
            .user_agent(concat!("s1-daemon/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(IDLE_TIMEOUT)
            .build()
            .map_err(|_| Failure::DownloadFailed)?;
        Ok(self.client.get_or_init(|| client))
    }

    async fn response(&self, url: &str) -> Result<reqwest::Response, Failure> {
        http::send(self.client()?.get(url)).await.map_err(|error| {
            tracing::warn!(%error, "daemon release request failed");
            Failure::DownloadFailed
        })
    }
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn release_status(response: reqwest::Response) -> Result<Option<reqwest::Response>, Failure> {
    match response.status() {
        reqwest::StatusCode::NOT_FOUND => Ok(None),
        status if status.is_success() => Ok(Some(response)),
        status => {
            tracing::warn!(%status, "daemon release request rejected");
            Err(Failure::DownloadFailed)
        }
    }
}

async fn bounded(
    mut response: reqwest::Response,
    limit: u64,
    mut write: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<(), Failure> {
    if response.content_length().is_some_and(|size| size > limit) {
        return Err(Failure::DownloadFailed);
    }
    let mut remaining = limit;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Failure::DownloadFailed)?
    {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .ok_or(Failure::DownloadFailed)?;
        write(&chunk).map_err(|error| {
            tracing::warn!(%error, "could not write daemon release");
            Failure::DownloadFailed
        })?;
    }
    Ok(())
}

impl ReleaseSource for GitHub {
    async fn latest(&self, track: ReleaseChannel) -> Result<Option<String>, Failure> {
        #[cfg(feature = "fake-agent")]
        if let Ok(version) = std::env::var("S1_TEST_RELEASE_VERSION") {
            if version.is_empty() {
                return Ok(None);
            }
            let found = channel(&version).ok_or(Failure::ReleaseNotFound)?;
            return Ok((found == track).then_some(version));
        }
        match track {
            ReleaseChannel::Stable => {
                let url = format!("https://github.com/{REPOSITORY}/releases/latest");
                let Some(response) = release_status(self.response(&url).await?)? else {
                    return Ok(None);
                };
                let version = response
                    .url()
                    .path()
                    .strip_prefix(&format!("/{REPOSITORY}/releases/tag/v"));
                Ok(version
                    .filter(|text| channel(text) == Some(track))
                    .map(str::to_owned))
            }
            ReleaseChannel::Nightly => {
                let mut page = 1;
                loop {
                    let url = format!(
                        "https://api.github.com/repos/{REPOSITORY}/releases?per_page=100&page={page}"
                    );
                    let Some(response) = release_status(self.response(&url).await?)? else {
                        return Ok(None);
                    };
                    let next = response
                        .headers()
                        .get(reqwest::header::LINK)
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|links| links.contains("rel=\"next\""));
                    let mut data = Vec::new();
                    bounded(response, RELEASE_LIMIT, |chunk| data.write_all(chunk)).await?;
                    let releases: Vec<GithubRelease> =
                        serde_json::from_slice(&data).map_err(|_| Failure::DownloadFailed)?;
                    let newest = releases
                        .into_iter()
                        .filter(|release| !release.draft && release.prerelease)
                        .find_map(|release| {
                            let version = release.tag_name.strip_prefix('v')?;
                            (channel(version) == Some(track)).then(|| version.to_owned())
                        });
                    if newest.is_some() || !next {
                        return Ok(newest);
                    }
                    page += 1;
                }
            }
        }
    }

    async fn download(
        &self,
        version: &str,
        name: &str,
        limit: u64,
        output: &mut File,
        progress: impl Fn(u8),
    ) -> Result<[u8; 32], Failure> {
        let url = format!("https://github.com/{REPOSITORY}/releases/download/v{version}/{name}");
        let response =
            release_status(self.response(&url).await?)?.ok_or(Failure::ReleaseNotFound)?;
        let mut meter = Meter::new(response.content_length(), progress);
        let mut digest = Sha256::new();
        bounded(response, limit, |chunk| {
            meter.add(chunk.len());
            digest.update(chunk);
            output.write_all(chunk)
        })
        .await?;
        Ok(digest.finalize().into())
    }
}

type CachedRelease = Option<(Instant, Option<String>)>;

#[derive(Default)]
pub(crate) struct ReleaseIndex {
    stable: Mutex<CachedRelease>,
    nightly: Mutex<CachedRelease>,
}

impl ReleaseIndex {
    pub(crate) async fn get(
        &self,
        source: &GitHub,
        track: ReleaseChannel,
    ) -> Result<Option<DaemonRelease>, Failure> {
        self.lookup(source, track, Instant::now).await
    }

    async fn lookup(
        &self,
        source: &impl ReleaseSource,
        track: ReleaseChannel,
        now: impl Fn() -> Instant,
    ) -> Result<Option<DaemonRelease>, Failure> {
        let mut cached = match track {
            ReleaseChannel::Stable => self.stable.lock().await,
            ReleaseChannel::Nightly => self.nightly.lock().await,
        };
        if !cached
            .as_ref()
            .is_some_and(|(saved, _)| now().saturating_duration_since(*saved) < CACHE_TTL)
        {
            let latest = source.latest(track).await?;
            *cached = Some((now(), latest));
        }
        Ok(cached
            .as_ref()
            .and_then(|(_, version)| version.clone())
            .map(|version| DaemonRelease {
                version,
                channel: track,
            }))
    }
}

pub(super) fn versions(root: &Path) -> PathBuf {
    root.join(VERSIONS_DIR)
}

pub(super) fn executable(root: &Path, version: &str) -> io::Result<PathBuf> {
    if channel(version).is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = versions(root).join(version);
    if !path.join(SENTINEL).is_file() || !path.join("s1-daemon").is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(path.join("s1-daemon"))
}

pub(super) fn publish(staging: &Path, root: &Path, version: &str) -> io::Result<()> {
    let sentinel = File::create_new(staging.join(SENTINEL))?;
    sentinel.sync_all()?;
    sync_tree(staging)?;
    fs::rename(staging, versions(root).join(version))?;
    sync_directory(&versions(root))
}

fn sync_tree(path: &Path) -> io::Result<()> {
    for entry in path.read_dir()? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        }
    }
    sync_directory(path)
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Preflight {
    pub version: String,
    pub launcher_protocol: u32,
    pub failure: Option<Failure>,
}

async fn run_preflight(
    program: &Path,
    database: &Path,
    target: &str,
    protocol: u32,
) -> Result<(), Failure> {
    let db = database.to_str().ok_or(Failure::PreflightFailed)?;
    let version = protocol.to_string();
    let output = process::run(
        program,
        &[
            "service-preflight",
            "--database-path",
            db,
            "--launcher-protocol",
            &version,
        ],
        PREFLIGHT_TIMEOUT,
    )
    .await
    .and_then(process::CommandOutput::check)
    .map_err(|error| {
        tracing::warn!(%error, "daemon update preflight failed");
        Failure::PreflightFailed
    })?;
    let result: Preflight = serde_json::from_str(&output).map_err(|_| Failure::PreflightFailed)?;
    if result.version != target || result.launcher_protocol != protocol {
        return Err(Failure::PreflightFailed);
    }
    result.failure.map_or(Ok(()), Err)
}

pub(crate) async fn stage(
    source: &GitHub,
    home: &Path,
    database: &Path,
    target: &str,
    protocol: u32,
    report: impl Fn(Phase, Option<u8>),
) -> Result<(), Failure> {
    let key = signing_key().ok_or(Failure::SignatureInvalid)?;
    let archive = asset().ok_or(Failure::ReleaseNotFound)?;
    let root = home.join("runtime");
    let lock_root = root.clone();
    let _artifacts =
        tokio::task::spawn_blocking(move || artifact_lock(&lock_root, FlockArg::LockShared))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "daemon runtime lock task failed");
                Failure::LauncherRejected
            })?
            .map_err(stage_io)?;
    stage_with(
        source,
        &root,
        target,
        &archive,
        &key,
        report,
        |program| async move { run_preflight(&program, database, target, protocol).await },
    )
    .await
}

async fn stage_with<F, Fut>(
    source: &impl ReleaseSource,
    root: &Path,
    version: &str,
    archive: &str,
    key: &[u8],
    report: impl Fn(Phase, Option<u8>),
    preflight: F,
) -> Result<(), Failure>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = Result<(), Failure>>,
{
    if let Ok(program) = executable(root, version) {
        report(Phase::Preflight, None);
        return preflight(program).await;
    }
    fs::create_dir_all(versions(root)).map_err(stage_io)?;
    let mut checksums = tempfile::tempfile_in(root).map_err(stage_io)?;
    let mut signature = tempfile::tempfile_in(root).map_err(stage_io)?;
    source
        .download(
            version,
            "SHA256SUMS",
            CHECKSUM_LIMIT,
            &mut checksums,
            |_| (),
        )
        .await?;
    source
        .download(version, "SHA256SUMS.sig", 64, &mut signature, |_| ())
        .await?;
    let mut file = tempfile::tempfile_in(root).map_err(stage_io)?;
    let digest = source
        .download(version, archive, ARCHIVE_LIMIT, &mut file, |percent| {
            report(Phase::Downloading, Some(percent));
        })
        .await?;
    report(Phase::Verifying, None);
    let checksums = contents(checksums).map_err(stage_io)?;
    let signature = contents(signature).map_err(stage_io)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&checksums, &signature)
        .map_err(|_| Failure::SignatureInvalid)?;
    let expected = checksum(&checksums, archive).ok_or(Failure::ChecksumMismatch)?;
    if digest != expected {
        return Err(Failure::ChecksumMismatch);
    }

    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(versions(root))
        .map_err(stage_io)?;
    let staging = tokio::task::spawn_blocking(move || {
        use std::io::Seek;
        file.rewind()?;
        unpack(file, staging.path())?;
        Ok::<_, io::Error>(staging)
    })
    .await
    .map_err(|_| Failure::PreflightFailed)?
    .map_err(|error| {
        tracing::warn!(%error, "daemon release archive rejected");
        Failure::PreflightFailed
    })?;
    report(Phase::Preflight, None);
    preflight(staging.path().join("s1-daemon")).await?;
    match publish(staging.path(), root, version) {
        Ok(()) => Ok(()),
        Err(error) => {
            tracing::warn!(%error, "could not publish daemon release");
            Err(Failure::PreflightFailed)
        }
    }
}

fn stage_io(error: io::Error) -> Failure {
    tracing::warn!(%error, "could not stage daemon release");
    Failure::DownloadFailed
}

fn checksum(contents: &[u8], archive: &str) -> Option<[u8; 32]> {
    let rows = std::str::from_utf8(contents).ok()?;
    let mut matches = rows.lines().filter_map(|line| {
        let (digest, name) = line.split_once(' ')?;
        (name.trim_start_matches([' ', '*']) == archive).then_some(digest)
    });
    let digest = decode_digest(matches.next()?)?;
    matches.next().is_none().then_some(digest)
}

fn contents(mut file: File) -> io::Result<Vec<u8>> {
    use std::io::Seek;
    file.rewind()?;
    let mut out = Vec::new();
    file.read_to_end(&mut out)?;
    Ok(out)
}

fn unpack(file: File, root: &Path) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidData;
    let mut tar = tar::Archive::new(GzDecoder::new(file).take(EXPANDED_LIMIT));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()? != Path::new("s1-daemon") || !entry.header().entry_type().is_file() {
            return Err(invalid.into());
        }
        let mut output = File::create_new(root.join("s1-daemon"))?;
        output.set_permissions(fs::Permissions::from_mode(0o755))?;
        if io::copy(&mut entry, &mut output)? != entry.size() {
            return Err(invalid.into());
        }
        output.sync_all()?;
    }
    if !root.join("s1-daemon").is_file() {
        return Err(invalid.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
