mod fs;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::future::Future;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use nix::sys::stat::SFlag;
use serde::Serialize;
use uuid::Uuid;

use super::STAGING_PREFIX;
use super::launcher::launcher_path;
use super::release::{SENTINEL, VERSIONS_DIR, channel, is_newer};
use super::state::{BACKUPS_DIR, STATE_FILE, State};

const PRUNED_PREFIX: &str = ".pruned-";
const GRACE: Duration = Duration::from_secs(3600);

#[derive(Default, Serialize)]
pub struct RuntimeStatus {
    pub disk_bytes: u64,
    pub retained_versions: Vec<String>,
}

pub(in crate::service) fn runtime_status(home: &Path) -> Result<RuntimeStatus> {
    let path = home.join("runtime");
    let Some(root) =
        fs::present(fs::open_root(&path)).with_context(|| path.display().to_string())?
    else {
        return Ok(RuntimeStatus::default());
    };
    let mut retained_versions = Vec::new();
    if let Some(versions) = fs::present(fs::open_dir(&root, OsStr::new(VERSIONS_DIR)))? {
        for name in fs::entries(&versions)? {
            if let Some(version) = name.to_str().filter(|version| channel(version).is_some())
                && completed_at(&versions, &name)?.is_some()
            {
                retained_versions.push(version.to_owned());
            }
        }
    }
    let mut disk_bytes = root.metadata()?.blocks().saturating_mul(512);
    disk_bytes = disk_bytes.saturating_add(contents_bytes(&root, &mut HashSet::new())?);
    Ok(RuntimeStatus {
        disk_bytes,
        retained_versions,
    })
}

fn contents_bytes(
    dir: &File,
    seen: &mut HashSet<(nix::libc::dev_t, nix::libc::ino_t)>,
) -> io::Result<u64> {
    let mut bytes = 0_u64;
    for entry in fs::entries(dir)? {
        let Some(info) = fs::stat(dir, &entry)? else {
            continue;
        };
        if info.st_nlink > 1 && !seen.insert((info.st_dev, info.st_ino)) {
            continue;
        }
        bytes = bytes.saturating_add(
            u64::try_from(info.st_blocks)
                .unwrap_or_default()
                .saturating_mul(512),
        );
        if fs::kind(&info) == SFlag::S_IFDIR
            && let Some(child) = fs::present(fs::open_dir(dir, &entry))?
        {
            bytes = bytes.saturating_add(contents_bytes(&child, seen)?);
        }
    }
    Ok(bytes)
}

pub(super) async fn prune(root_path: &Path) -> Result<()> {
    let root = fs::open_root(root_path)?;
    Prune::new(&root, SystemTime::now(), fs::remove_tree)?
        .run(root_path, runtime_references(root_path))
        .await
}

struct Prune<'a> {
    root: &'a File,
    cutoff: i64,
    remove: fn(&File, &OsStr) -> io::Result<()>,
}

impl<'a> Prune<'a> {
    fn new(
        root: &'a File,
        now: SystemTime,
        remove: fn(&File, &OsStr) -> io::Result<()>,
    ) -> Result<Self> {
        let cutoff = now
            .duration_since(UNIX_EPOCH)?
            .saturating_sub(GRACE)
            .as_secs();
        Ok(Self {
            root,
            cutoff: i64::try_from(cutoff)?,
            remove,
        })
    }

    fn settled_state(&self) -> Result<Option<State>> {
        let file = fs::open_file(self.root, STATE_FILE).context("open durable service state")?;
        let state = State::decode(file).context("read durable service state")?;
        Ok(state.pending.is_none().then_some(state))
    }

    async fn run(
        &self,
        root_path: &Path,
        probe: impl Future<Output = Result<Vec<PathBuf>>>,
    ) -> Result<()> {
        if self.settled_state()?.is_none() {
            return Ok(());
        }
        if let Err(error) = self
            .collection(root_path, Collection::Backups, async { Ok(Vec::new()) })
            .await
        {
            tracing::warn!(%error, runtime = %root_path.display(), "could not prune daemon database backups");
        }
        self.collection(root_path, Collection::Versions, probe)
            .await
    }

    async fn collection(
        &self,
        root_path: &Path,
        collection: Collection,
        probe: impl Future<Output = Result<Vec<PathBuf>>>,
    ) -> Result<()> {
        let directory = collection.directory();
        let Some(dir) = fs::present(fs::open_dir(self.root, OsStr::new(directory)))? else {
            return Ok(());
        };
        let mut probe = Some(probe);
        let mut references = Vec::new();
        for entry in fs::entries(&dir)? {
            let Some(name) = entry.to_str() else {
                continue;
            };
            let Some(state) = self.settled_state()? else {
                break;
            };
            match self.eligible(&dir, collection, name, &state) {
                Ok(true) => (),
                Ok(false) => continue,
                Err(error) => {
                    tracing::warn!(%error, %directory, %name, "could not inspect daemon runtime entry");
                    continue;
                }
            }
            if let Some(probe) = probe.take() {
                references = probe.await?;
            }
            let path = root_path.join(directory).join(name);
            if references.iter().any(|program| program.starts_with(&path)) {
                continue;
            }
            if let Err(error) = self
                .remove_candidate(&dir, collection, name, root_path)
                .await
            {
                tracing::warn!(%error, path = %path.display(), "could not prune daemon runtime entry");
            }
        }
        Ok(())
    }

    async fn remove_candidate(
        &self,
        dir: &File,
        collection: Collection,
        name: &str,
        root_path: &Path,
    ) -> Result<()> {
        let Some(state) = self.settled_state()? else {
            return Ok(());
        };
        if !self.eligible(dir, collection, name, &state)? {
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        let _executable = match collection {
            Collection::Versions => fs::guard_executable(dir, OsStr::new(name))?,
            Collection::Backups => None,
        };
        let target = if name.starts_with(PRUNED_PREFIX) {
            name.to_owned()
        } else {
            let target = format!("{PRUNED_PREFIX}{name}");
            fs::move_aside(dir, OsStr::new(name), OsStr::new(&target))?;
            target
        };
        let removable = self.can_unlink(root_path, collection, &target).await;
        if !matches!(removable, Ok(true)) {
            if name != target {
                fs::move_aside(dir, OsStr::new(&target), OsStr::new(name))?;
            }
            return removable.map(|_| ());
        }
        (self.remove)(dir, OsStr::new(&target))?;
        dir.sync_all()?;
        Ok(())
    }

    async fn can_unlink(&self, root: &Path, collection: Collection, target: &str) -> Result<bool> {
        let original = target
            .strip_prefix(PRUNED_PREFIX)
            .context("invalid prune target")?;
        #[cfg(target_os = "macos")]
        if matches!(collection, Collection::Versions) {
            let versions = root.join(VERSIONS_DIR);
            let paths = [versions.join(original), versions.join(target)];
            if runtime_references(root)
                .await?
                .iter()
                .any(|program| paths.iter().any(|path| program.starts_with(path)))
            {
                return Ok(false);
            }
        }
        let state = self
            .settled_state()
            .with_context(|| root.display().to_string())?;
        Ok(state.is_some_and(|state| match collection {
            Collection::Versions => !keep_version(&state, original),
            Collection::Backups => true,
        }))
    }

    fn eligible(
        &self,
        dir: &File,
        collection: Collection,
        name: &str,
        state: &State,
    ) -> Result<bool> {
        let Some(info) = fs::stat(dir, OsStr::new(name))? else {
            return Ok(false);
        };
        ensure!(
            fs::kind(&info) != SFlag::S_IFLNK,
            "refusing to prune a symlink"
        );
        if fs::kind(&info) != SFlag::S_IFDIR {
            return Ok(false);
        }
        if name.starts_with(PRUNED_PREFIX) {
            return Ok(true);
        }
        if staging(name) {
            return Ok(info.st_mtime < self.cutoff);
        }
        match collection {
            Collection::Backups => Ok(Uuid::parse_str(name).is_ok()),
            Collection::Versions => {
                if channel(name).is_none() || keep_version(state, name) {
                    return Ok(false);
                }
                Ok(completed_at(dir, OsStr::new(name))?.is_some_and(|at| at < self.cutoff))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Collection {
    Versions,
    Backups,
}

impl Collection {
    fn directory(self) -> &'static str {
        match self {
            Self::Versions => VERSIONS_DIR,
            Self::Backups => BACKUPS_DIR,
        }
    }
}

fn staging(name: &str) -> bool {
    name.starts_with(STAGING_PREFIX)
        || name.strip_prefix(".tmp").is_some_and(|suffix| {
            suffix.len() == 6 && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

fn completed_at(dir: &File, name: &OsStr) -> io::Result<Option<i64>> {
    let Some(info) = fs::stat(dir, name)? else {
        return Ok(None);
    };
    if fs::kind(&info) != SFlag::S_IFDIR {
        return Ok(None);
    }
    let Some(version) = fs::present(fs::open_dir(dir, name))? else {
        return Ok(None);
    };
    Ok(fs::stat(&version, OsStr::new(SENTINEL))?
        .filter(|info| fs::kind(info) == SFlag::S_IFREG)
        .map(|info| info.st_mtime))
}

fn keep_version(state: &State, version: &str) -> bool {
    if version == state.active_version || state.previous_committed() == Some(version) {
        return true;
    }
    state.outcome.as_ref().is_some_and(|outcome| {
        version == outcome.from_version
            || version == outcome.target_version
            || (state.previous_committed().is_none() && is_newer(&state.active_version, version))
    })
}

async fn runtime_references(root: &Path) -> Result<Vec<PathBuf>> {
    let mut references = running_executables(root)
        .await
        .context("list running executables")?;
    let launcher = launcher_path(crate::atomic_file::parent_directory(root));
    references.extend(fs::present(launcher.canonicalize()).context("resolve daemon launcher")?);
    Ok(references)
}

#[cfg(target_os = "linux")]
async fn running_executables(_root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        if !entry
            .file_name()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        match std::fs::read_link(entry.path().join("exe")) {
            Ok(path) => paths.push(path),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                ()
            }
            Err(error) => return Err(error).with_context(|| entry.path().display().to_string()),
        }
    }
    ensure!(!paths.is_empty(), "no process executables were visible");
    Ok(paths)
}

#[cfg(target_os = "macos")]
async fn running_executables(root: &Path) -> Result<Vec<PathBuf>> {
    let output = crate::process::run_bounded(
        Path::new("/usr/sbin/lsof"),
        &["-nP", "-w", "-d", "txt", "-F0n"],
        Duration::from_secs(10),
        16 * 1024 * 1024,
    )
    .await?
    .check()?;
    let prefix = format!("n{}/", lsof_path(root)?);
    let mut fields = output
        .split('\0')
        .filter(|field| field.starts_with("n/"))
        .peekable();
    ensure!(
        fields.peek().is_some(),
        "no process executables were visible"
    );
    Ok(fields
        .filter_map(|field| field.strip_prefix(&prefix))
        .map(|relative| root.join(relative))
        .collect())
}

#[cfg(target_os = "macos")]
fn lsof_path(path: &Path) -> Result<String> {
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;

    let mut text = String::new();
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'\\' => text.push_str(r"\\"),
            b'\x08' => text.push_str(r"\b"),
            b'\t' => text.push_str(r"\t"),
            b'\n' => text.push_str(r"\n"),
            b'\x0c' => text.push_str(r"\f"),
            b'\r' => text.push_str(r"\r"),
            0..=31 => {
                text.push('^');
                text.push(char::from(byte + 64));
            }
            32..=126 => text.push(char::from(byte)),
            127..=255 => write!(text, "\\x{byte:02x}")?,
        }
    }
    Ok(text)
}
