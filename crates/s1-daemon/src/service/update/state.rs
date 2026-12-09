use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nix::fcntl::{Flock, FlockArg};
use s1_protocol::update::{RollbackReason, UpdateOutcome, UpdateOutcomeStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ipc::{PROTOCOL, supports};
use super::release::is_newer;
use crate::atomic_file::{parent_directory, write_atomic};

const DATABASE_FILES: [&str; 3] = ["", "-wal", "-shm"];
pub(super) const BACKUPS_DIR: &str = "database-backups";
pub(super) const STATE_FILE: &str = "service-state.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Pending {
    pub id: Uuid,
    pub from_version: String,
    pub target_version: String,
    pub database: PathBuf,
}

impl Pending {
    pub(super) fn outcome(
        &self,
        status: UpdateOutcomeStatus,
        reason: Option<RollbackReason>,
    ) -> UpdateOutcome {
        UpdateOutcome {
            id: self.id.to_string(),
            from_version: self.from_version.clone(),
            target_version: self.target_version.clone(),
            status,
            reason,
        }
    }

    fn backup(&self, root: &Path) -> PathBuf {
        root.join(self.id.to_string())
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct State {
    protocol: u32,
    pub active_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_version: Option<String>,
    pub pending: Option<Pending>,
    pub outcome: Option<UpdateOutcome>,
}

impl State {
    pub(super) fn read(root: &Path, initial: &str) -> Result<Self> {
        if let Some(state) = Self::load(root)? {
            return Ok(state);
        }
        let state = Self {
            protocol: PROTOCOL,
            active_version: initial.into(),
            previous_version: None,
            pending: None,
            outcome: None,
        };
        state.validate()?;
        state.save(root)?;
        Ok(state)
    }

    pub(super) fn load(root: &Path) -> Result<Option<Self>> {
        let file = match File::open(root.join(STATE_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        Self::decode(file).map(Some)
    }

    pub(super) fn decode(file: File) -> Result<Self> {
        let state: Self = serde_json::from_reader(io::BufReader::new(file))?;
        state.validate()?;
        Ok(state)
    }

    pub(super) fn previous_committed(&self) -> Option<&str> {
        self.previous_version.as_deref().or_else(|| {
            self.outcome
                .as_ref()
                .filter(|outcome| outcome.status == UpdateOutcomeStatus::Committed)
                .map(|outcome| outcome.from_version.as_str())
        })
    }

    pub(super) fn commit(&mut self, pending: Pending) -> UpdateOutcome {
        let outcome = pending.outcome(UpdateOutcomeStatus::Committed, None);
        self.previous_version = Some(pending.from_version);
        self.active_version = pending.target_version;
        self.pending = None;
        self.outcome = Some(outcome.clone());
        outcome
    }

    pub(super) fn rollback(&mut self, outcome: UpdateOutcome) {
        self.previous_version = self.previous_committed().map(str::to_owned);
        self.pending = None;
        self.outcome = Some(outcome);
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            supports(self.protocol),
            "unsupported service state protocol"
        );
        ensure!(
            super::release::channel(&self.active_version).is_some(),
            "invalid active daemon version"
        );
        ensure!(
            self.previous_version
                .as_ref()
                .is_none_or(|version| is_newer(&self.active_version, version)),
            "invalid previous daemon version"
        );
        if let Some(pending) = &self.pending {
            ensure!(
                pending.from_version == self.active_version
                    && is_newer(&pending.target_version, &self.active_version)
                    && pending.database.is_absolute(),
                "invalid pending daemon update"
            );
        }
        if let Some(outcome) = &self.outcome {
            let expected = match outcome.status {
                UpdateOutcomeStatus::Committed => &outcome.target_version,
                UpdateOutcomeStatus::RolledBack | UpdateOutcomeStatus::Failed => {
                    &outcome.from_version
                }
            };
            ensure!(
                expected == &self.active_version
                    && is_newer(&outcome.target_version, &outcome.from_version),
                "invalid daemon update outcome"
            );
        }
        Ok(())
    }

    pub(super) fn save(&self, root: &Path) -> Result<()> {
        write_atomic(&root.join(STATE_FILE), |file| {
            serde_json::to_writer(&mut *file, self)?;
            file.sync_all()
        })?;
        sync_directory(root)?;
        Ok(())
    }
}

pub(super) fn sync_directory(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

pub(super) fn lock(path: &Path) -> io::Result<Flock<File>> {
    lock_with(path, FlockArg::LockExclusiveNonblock)
}

pub(super) fn artifact_lock(root: &Path, access: FlockArg) -> io::Result<Flock<File>> {
    lock_with(&root.join("runtime-artifacts.lock"), access)
}

fn lock_with(path: &Path, access: FlockArg) -> io::Result<Flock<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)?;
    Flock::lock(file, access).map_err(|(_, error)| error.into())
}

fn sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut path = database.as_os_str().to_os_string();
    path.push(suffix);
    path.into()
}

fn file_size(path: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn available(dir: &Path) -> io::Result<u64> {
    let stat = nix::sys::statvfs::statvfs(dir)?;
    Ok(
        u64::try_from(u128::from(stat.blocks_available()) * u128::from(stat.fragment_size()))
            .unwrap_or(u64::MAX),
    )
}

fn snapshot_size(database: &Path) -> io::Result<u64> {
    ensure_database(database)?;
    DATABASE_FILES.into_iter().try_fold(0_u64, |total, suffix| {
        Ok(total.saturating_add(file_size(&sidecar(database, suffix))?.unwrap_or_default()))
    })
}

pub(super) fn snapshot_fits(
    root: &Path,
    database: &Path,
    free: fn(&Path) -> io::Result<u64>,
) -> io::Result<bool> {
    let bytes = snapshot_size(database)?;
    Ok(free(root)? >= bytes && free(parent_directory(database))? >= bytes)
}

fn ensure_database(database: &Path) -> io::Result<()> {
    file_size(database)?.ok_or(io::ErrorKind::NotFound)?;
    Ok(())
}

pub(super) fn snapshot(
    root: &Path,
    pending: &Pending,
    free: fn(&Path) -> io::Result<u64>,
) -> Result<()> {
    let backup = pending.backup(root);
    if backup.try_exists()? {
        ensure_database(&backup.join("database"))?;
        return Ok(());
    }
    ensure!(
        snapshot_fits(root, &pending.database, free)?,
        "insufficient space for database snapshot"
    );
    let staging = tempfile::Builder::new()
        .prefix(super::STAGING_PREFIX)
        .tempdir_in(root)?;
    let destination = staging.path().join("database");
    for suffix in DATABASE_FILES {
        let source = sidecar(&pending.database, suffix);
        if file_size(&source)?.is_some() {
            let path = sidecar(&destination, suffix);
            write_atomic(&path, |file| {
                io::copy(&mut File::open(source)?, file)?;
                file.sync_all()
            })?;
        }
    }
    ensure_database(&destination)?;
    sync_directory(staging.path())?;
    fs::rename(staging.path(), backup)?;
    sync_directory(root)?;
    Ok(())
}

pub(super) fn restore(root: &Path, pending: &Pending) -> Result<bool> {
    let backup = pending.backup(root);
    if !backup.try_exists()? {
        return Ok(false);
    }
    let database = backup.join("database");
    ensure_database(&database)?;
    for suffix in DATABASE_FILES {
        let source = sidecar(&database, suffix);
        let target = sidecar(&pending.database, suffix);
        if file_size(&source)?.is_some() {
            let mut live = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .custom_flags(nix::libc::O_NOFOLLOW)
                .open(&target)?;
            let bytes = io::copy(&mut File::open(source)?, &mut live)?;
            live.set_len(bytes)?;
            live.sync_all()?;
        } else if let Err(error) = fs::remove_file(&target)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("remove {}", target.display()));
        }
    }
    sync_directory(parent_directory(&pending.database))?;
    Ok(true)
}
