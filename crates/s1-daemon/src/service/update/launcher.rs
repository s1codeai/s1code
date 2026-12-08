use std::fs::{self, File};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use nix::fcntl::{Flock, FlockArg};
use s1_protocol::update::{DaemonUpdateFailure as Failure, RollbackReason, UpdateOutcomeStatus};
use tokio::process::Child;
use tokio::signal::unix::{Signal, SignalKind, signal};

use super::ipc::{
    ContextMessage, Ipc, LAUNCHER_CONTEXT_ENV, PROTOCOL, ToChild, ToLauncher, supports,
};
use super::release::{Preflight, channel, executable, publish, target_version, versions};
use super::state::{
    BACKUPS_DIR, Pending, State, artifact_lock, available, lock, restore, snapshot, snapshot_fits,
    sync_directory,
};
use super::{VERSION, prune};
use crate::atomic_file::{parent_directory, write_atomic_new};
use crate::engine::RESTART_EXIT_STATUS;
use crate::{process, store::Store};

const STOP_GRACE: Duration = Duration::from_secs(25);
const PREPARED_TIMEOUT: Duration = Duration::from_secs(90);
const LAUNCHER_LOCK: &str = "service-launcher.lock";
const RESPONSE_GRACE: Duration = Duration::from_secs(5);

pub fn preflight(database: &Path, protocol: u32) -> Result<()> {
    let failure = if !supports(protocol) {
        Some(Failure::LauncherRejected)
    } else {
        Store::check_update_schema(database).err()
    };
    println!(
        "{}",
        serde_json::to_string(&Preflight {
            version: VERSION.to_owned(),
            launcher_protocol: protocol,
            failure,
        })?
    );
    Ok(())
}

pub fn serve_lock(home: &Path, service: bool) -> Result<impl Drop> {
    let runtime = home.join("runtime");
    let _launcher = if service {
        None
    } else {
        fs::create_dir_all(&runtime)?;
        let launcher =
            lock(&runtime.join(LAUNCHER_LOCK)).context("service launcher owns this data home")?;
        ensure!(
            State::load(&runtime)?.is_none_or(|state| state.pending.is_none()),
            "service update recovery owns this data home"
        );
        Some(launcher)
    };
    lock(&home.join("daemon.lock")).context("daemon owns this data home")
}

pub(in crate::service) fn launcher_path(home: &Path) -> PathBuf {
    home.join("runtime").join("s1-launcher")
}

pub(in crate::service) fn install_launcher(home: &Path, source: &Path) -> Result<()> {
    let root = home.join("runtime");
    fs::create_dir_all(versions(&root))?;
    let installed = launcher_path(home);
    if installed.try_exists()? {
        return Ok(());
    }
    let _lock = lock(&root.join(LAUNCHER_LOCK))?;
    ensure!(
        channel(VERSION).is_some(),
        "invalid installed daemon version"
    );
    if executable(&root, VERSION).is_err() {
        let staging = tempfile::tempdir_in(versions(&root))?;
        copy_file(source, &staging.path().join("s1-daemon"))?;
        if let Some(web) = crate::remote::bundled_web(parent_directory(source)) {
            copy_tree(&web, &staging.path().join("web"))?;
        }
        publish(staging.path(), &root, VERSION)?;
    }
    write_atomic_new(&installed, |launcher| {
        let mut executable = File::open(source)?;
        io::copy(&mut executable, launcher)?;
        launcher.set_permissions(executable.metadata()?.permissions())?;
        launcher.sync_all()
    })?;
    sync_directory(&root)?;
    sync_directory(home)?;
    Ok(())
}

fn copy_file(source: &Path, target: &Path) -> io::Result<()> {
    fs::copy(source, target)?;
    File::open(target)?.sync_all()
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(target)?;
    for entry in source.read_dir()? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        } else if entry.file_type()?.is_file() {
            copy_file(&entry.path(), &target.join(entry.file_name()))?;
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

struct Service {
    _lock: Flock<File>,
    home: PathBuf,
    root: PathBuf,
    backups: PathBuf,
    socket: PathBuf,
    bind: SocketAddr,
    state: State,
    free: fn(&Path) -> io::Result<u64>,
    prepared_timeout: Duration,
}

pub async fn launch(home: &Path, socket: &Path, bind: SocketAddr) -> Result<()> {
    let (mut terminate, mut interrupt) = (
        signal(SignalKind::terminate())?,
        signal(SignalKind::interrupt())?,
    );
    let home = home.canonicalize()?;
    let root = home.join("runtime");
    let lock =
        lock(&root.join(LAUNCHER_LOCK)).context("another service launcher owns this data home")?;
    let backups = root.join(BACKUPS_DIR);
    fs::create_dir_all(&backups)?;
    sync_directory(&root)?;
    let state = State::read(&root, VERSION)?;
    let mut service = Service {
        _lock: lock,
        home,
        root,
        backups,
        socket: socket.to_owned(),
        bind,
        state,
        free: available,
        prepared_timeout: PREPARED_TIMEOUT,
    };
    service.run(&mut terminate, &mut interrupt).await
}

enum Active {
    Stop,
    Restart,
    Update,
}

impl Service {
    async fn run(&mut self, terminate: &mut Signal, interrupt: &mut Signal) -> Result<()> {
        if self.state.pending.is_some() {
            self.rollback(RollbackReason::RollbackInterrupted)?;
        }
        self.prune(self.lock_artifacts()).await;
        let mut child = self.spawn(&self.state.active_version, None)?;
        loop {
            match self.active(&mut child, terminate, interrupt).await? {
                Active::Stop => return Ok(()),
                Active::Restart => child = self.spawn(&self.state.active_version, None)?,
                Active::Update => {
                    let pending = self
                        .state
                        .pending
                        .clone()
                        .context("missing pending update")?;
                    let trial = self.trial(pending.clone(), terminate, interrupt).await?;
                    match trial {
                        Trial::Ready(mut candidate) => {
                            let outcome = self.state.commit(pending);
                            self.state.save(&self.root)?;
                            let artifacts = self.lock_artifacts();
                            if let Err(error) = candidate
                                .connection
                                .send(&ToChild::Committed { outcome })
                                .await
                            {
                                tracing::warn!(%error, "service child disconnected after commit");
                                candidate.stop().await?;
                                child = self.spawn(&self.state.active_version, None)?;
                            } else {
                                child = *candidate;
                            }
                            self.prune(artifacts).await;
                        }
                        Trial::Failed(reason) => {
                            self.rollback(reason)?;
                            self.prune(self.lock_artifacts()).await;
                            child = self.spawn(&self.state.active_version, None)?;
                        }
                        Trial::Stopped => {
                            self.rollback(RollbackReason::RollbackInterrupted)?;
                            self.prune(self.lock_artifacts()).await;
                            return Ok(());
                        }
                    }
                }
            }
        }
    }

    fn spawn(&self, version: &str, trial: Option<Pending>) -> Result<ManagedChild> {
        let program = executable(&self.root, version)?;
        let outcome = if trial.is_some() {
            None
        } else {
            self.state.outcome.clone()
        };
        let (parent, child) = std::os::unix::net::UnixStream::pair()?;
        let connection = Ipc::open(parent)?;
        let process = process::service_child(
            &program,
            &self.home,
            &self.socket,
            self.bind,
            LAUNCHER_CONTEXT_ENV,
            &serde_json::to_string(&ContextMessage {
                protocol: PROTOCOL,
                child_version: version.into(),
                trial,
                outcome,
            })?,
            child,
        )?;
        Ok(ManagedChild {
            process,
            connection,
            started: false,
        })
    }

    fn admit(&self, target: String) -> Result<Pending, Failure> {
        if self.state.pending.is_some() {
            return Err(Failure::AlreadyUpdating);
        }
        target_version(&target, &self.state.active_version, None)?;
        executable(&self.root, &target).map_err(|_| Failure::LauncherRejected)?;
        let database = Store::path(&self.home)
            .canonicalize()
            .map_err(|_| Failure::LauncherRejected)?;
        if !snapshot_fits(&self.backups, &database, self.free)
            .map_err(|_| Failure::LauncherRejected)?
        {
            return Err(Failure::InsufficientDisk);
        }
        Ok(Pending {
            id: uuid::Uuid::new_v4(),
            from_version: self.state.active_version.clone(),
            target_version: target,
            database,
        })
    }

    async fn active(
        &mut self,
        child: &mut ManagedChild,
        terminate: &mut Signal,
        interrupt: &mut Signal,
    ) -> Result<Active> {
        loop {
            tokio::select! {
                biased;
                _ = terminate.recv() => { child.stop().await?; return Ok(Active::Stop); }
                _ = interrupt.recv() => { child.stop().await?; return Ok(Active::Stop); }
                status = child.process.wait() => {
                    let status = status?;
                    if status.code() == Some(i32::from(RESTART_EXIT_STATUS)) {
                        return Ok(Active::Restart);
                    }
                    anyhow::bail!("service child exited: {status}");
                }
                message = child.connection.receive() => {
                    let Some(message) = message? else {
                        child.stop().await?;
                        let status = child.process.wait().await?;
                        if status.code() == Some(i32::from(RESTART_EXIT_STATUS)) {
                            return Ok(Active::Restart);
                        }
                        anyhow::bail!("service child disconnected: {status}");
                    };
                    match message {
                        ToLauncher::Starting if !child.started => child.begin().await?,
                        ToLauncher::RequestUpdate { target_version } if child.started => match self.admit(target_version) {
                            Ok(pending) => {
                                let update_id = pending.id.to_string();
                                self.state.pending = Some(pending);
                                self.state.save(&self.root)?;
                                if child.connection.send(&ToChild::UpdateAccepted { update_id: update_id.clone() }).await.is_ok() {
                                    let completed = tokio::time::timeout(RESPONSE_GRACE, child.response_sent(&update_id));
                                    tokio::select! {
                                        _ = terminate.recv() => {
                                            child.stop().await?;
                                            self.rollback(RollbackReason::RollbackInterrupted)?;
                                            self.prune(self.lock_artifacts()).await;
                                            return Ok(Active::Stop);
                                        }
                                        _ = interrupt.recv() => {
                                            child.stop().await?;
                                            self.rollback(RollbackReason::RollbackInterrupted)?;
                                            self.prune(self.lock_artifacts()).await;
                                            return Ok(Active::Stop);
                                        }
                                        _ = completed => (),
                                    }
                                }
                                child.stop().await?;
                                return Ok(Active::Update);
                            }
                            Err(reason) => child.connection.send(&ToChild::UpdateRejected { reason }).await?,
                        },
                        ToLauncher::Starting | ToLauncher::RequestUpdate { .. }
                        | ToLauncher::Prepared { .. } | ToLauncher::RestartReady { .. } => {
                            anyhow::bail!("unexpected active service child message");
                        }
                    }
                }
            }
        }
    }

    fn validate_database(&self, pending: &Pending) -> Result<()> {
        let path = Store::path(&self.home);
        let current = match path.canonicalize() {
            Ok(current) => current,
            Err(error) if error.kind() == io::ErrorKind::NotFound => path,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            current == pending.database,
            "pending update belongs to a different database"
        );
        Ok(())
    }

    async fn trial(
        &self,
        pending: Pending,
        terminate: &mut Signal,
        interrupt: &mut Signal,
    ) -> Result<Trial> {
        {
            let _daemon = serve_lock(&self.home, true)?;
            self.validate_database(&pending)?;
            if let Err(error) = snapshot(&self.backups, &pending, self.free) {
                tracing::warn!(%error, update_id = %pending.id, "could not snapshot daemon database");
                return Ok(Trial::Failed(RollbackReason::DatabaseBackupFailed));
            }
        }
        if executable(&self.root, &pending.target_version).is_err() {
            return Ok(Trial::Failed(RollbackReason::TargetRuntimeMissing));
        }
        let mut candidate = match self.spawn(&pending.target_version, Some(pending.clone())) {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!(%error, update_id = %pending.id, "could not spawn daemon trial");
                return Ok(Trial::Failed(RollbackReason::CandidateStartFailed));
            }
        };
        let update_id = pending.id.to_string();
        let prepared = tokio::select! {
            biased;
            _ = terminate.recv() => None,
            _ = interrupt.recv() => None,
            prepared = candidate.prepared(&update_id, self.prepared_timeout) => Some(prepared),
        };
        match prepared {
            Some(Ok(())) => Ok(Trial::Ready(Box::new(candidate))),
            Some(Err(reason)) => {
                candidate.stop().await?;
                Ok(Trial::Failed(reason))
            }
            None => {
                candidate.stop().await?;
                Ok(Trial::Stopped)
            }
        }
    }

    fn rollback(&mut self, reason: RollbackReason) -> Result<()> {
        let pending = self
            .state
            .pending
            .as_ref()
            .context("missing pending update")?;
        let _daemon = serve_lock(&self.home, true)?;
        self.validate_database(pending)?;
        let restored = restore(&self.backups, pending)?;
        let status = if restored {
            UpdateOutcomeStatus::RolledBack
        } else {
            UpdateOutcomeStatus::Failed
        };
        self.state.rollback(pending.outcome(status, Some(reason)));
        self.state.save(&self.root)?;
        Ok(())
    }

    fn lock_artifacts(&self) -> Option<Flock<File>> {
        match artifact_lock(&self.root, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => Some(lock),
            Err(error) => {
                tracing::warn!(%error, runtime = %self.root.display(), "could not lock daemon runtime for pruning");
                None
            }
        }
    }

    async fn prune(&self, artifacts: Option<Flock<File>>) {
        if let Some(_artifacts) = artifacts
            && let Err(error) = prune::prune(&self.root).await
        {
            tracing::warn!(error = %format_args!("{error:#}"), runtime = %self.root.display(), "could not prune daemon runtimes");
        }
    }
}

enum Trial {
    Ready(Box<ManagedChild>),
    Failed(RollbackReason),
    Stopped,
}

struct ManagedChild {
    process: Child,
    connection: Ipc,
    started: bool,
}

impl ManagedChild {
    async fn begin(&mut self) -> io::Result<()> {
        self.connection.send(&ToChild::Start).await?;
        self.started = true;
        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        if self.process.try_wait()?.is_none() {
            let _ =
                tokio::time::timeout(RESPONSE_GRACE, self.connection.send(&ToChild::Stop)).await;
            if tokio::time::timeout(STOP_GRACE, self.process.wait())
                .await
                .is_err()
            {
                process::kill_group(&mut self.process).await;
            }
            self.process.wait().await?;
        }
        Ok(())
    }

    async fn response_sent(&mut self, expected: &str) {
        loop {
            match self.connection.receive().await {
                Ok(Some(ToLauncher::RestartReady { update_id })) if update_id == expected => return,
                Ok(Some(ToLauncher::RequestUpdate { .. })) => {
                    if self
                        .connection
                        .send(&ToChild::UpdateRejected {
                            reason: Failure::AlreadyUpdating,
                        })
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(
                    Some(
                        ToLauncher::Starting
                        | ToLauncher::RestartReady { .. }
                        | ToLauncher::Prepared { .. },
                    )
                    | None,
                )
                | Err(_) => return,
            }
        }
    }

    async fn prepared(&mut self, expected: &str, timeout: Duration) -> Result<(), RollbackReason> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            tokio::select! {
                biased;
                status = self.process.wait() => return Err(RollbackReason::CandidateExited { exit_code: status.ok().and_then(|status| status.code()) }),
                message = self.connection.receive() => match message {
                    Ok(Some(ToLauncher::Starting)) if !self.started => {
                        self.begin().await.map_err(|_| RollbackReason::InvalidPrepared)?;
                    }
                    Ok(Some(ToLauncher::Prepared { update_id })) if self.started && update_id == expected => return Ok(()),
                    Ok(None) => return match tokio::time::timeout_at(deadline, self.process.wait()).await {
                        Ok(status) => Err(RollbackReason::CandidateExited { exit_code: status.ok().and_then(|status| status.code()) }),
                        Err(_) => Err(RollbackReason::PreparedTimeout),
                    },
                    Ok(Some(ToLauncher::Starting | ToLauncher::Prepared { .. } | ToLauncher::RestartReady { .. } | ToLauncher::RequestUpdate { .. })) | Err(_) => return Err(RollbackReason::InvalidPrepared),
                },
                () = tokio::time::sleep_until(deadline) => return Err(RollbackReason::PreparedTimeout),
            }
        }
    }
}

#[cfg(test)]
mod tests;
