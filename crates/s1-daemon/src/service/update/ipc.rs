use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use s1_protocol::update::{DaemonUpdateFailure, UpdateOutcome};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex, Notify, oneshot, watch};

use super::VERSION;
use super::state::Pending;

pub(super) const PROTOCOL: u32 = 1;
pub const LAUNCHER_CONTEXT_ENV: &str = "S1_SERVICE_LAUNCHER_CONTEXT";
const IPC_TIMEOUT: Duration = Duration::from_secs(10);
const MESSAGE_LIMIT: u64 = 16 * 1024;

pub(super) fn supports(protocol: u32) -> bool {
    protocol == 1
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ContextMessage {
    pub protocol: u32,
    pub child_version: String,
    pub trial: Option<Pending>,
    pub outcome: Option<UpdateOutcome>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(super) enum ToLauncher {
    Starting,
    RequestUpdate { target_version: String },
    RestartReady { update_id: String },
    Prepared { update_id: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(super) enum ToChild {
    Start,
    UpdateAccepted { update_id: String },
    UpdateRejected { reason: DaemonUpdateFailure },
    Committed { outcome: UpdateOutcome },
    Stop,
}

pub struct ServiceChild {
    context: ContextMessage,
    outcome: std::sync::OnceLock<UpdateOutcome>,
    writer: Mutex<OwnedWriteHalf>,
    accepted: Mutex<Option<oneshot::Sender<Result<String, DaemonUpdateFailure>>>>,
    start: Notify,
    committed: Notify,
    stop: watch::Sender<bool>,
}

impl ServiceChild {
    pub fn from_environment() -> Result<Option<Arc<Self>>> {
        let raw = match std::env::var(LAUNCHER_CONTEXT_ENV) {
            Ok(raw) => raw,
            Err(std::env::VarError::NotPresent) => return Ok(None),
            Err(error @ std::env::VarError::NotUnicode(_)) => return Err(error.into()),
        };
        let context: ContextMessage = serde_json::from_str(&raw)?;
        ensure!(
            supports(context.protocol),
            "unsupported service launcher protocol"
        );
        ensure!(
            context.child_version == VERSION,
            "unexpected service child version"
        );
        if let Some(trial) = &context.trial {
            ensure!(
                trial.target_version == VERSION && context.outcome.is_none(),
                "invalid trial context"
            );
        }
        let fd = nix::unistd::dup(std::io::stdin())?;
        let stream = std::os::unix::net::UnixStream::from(fd);
        stream.peer_addr().context("missing service launcher IPC")?;
        nix::unistd::dup2_stdin(std::fs::File::open("/dev/null")?)?;
        nix::fcntl::fcntl(
            &stream,
            nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::FD_CLOEXEC),
        )?;
        let Ipc { reader, writer } = Ipc::open(stream)?;
        let child = Arc::new(Self {
            context,
            outcome: Default::default(),
            writer: Mutex::new(writer),
            accepted: Mutex::new(None),
            start: Notify::new(),
            committed: Notify::new(),
            stop: watch::Sender::new(false),
        });
        tokio::spawn(child.clone().receive(reader));
        Ok(Some(child))
    }

    async fn receive(self: Arc<Self>, mut reader: BufReader<OwnedReadHalf>) {
        loop {
            match receive::<ToChild>(&mut reader).await {
                Ok(Some(ToChild::Start)) => self.start.notify_one(),
                Ok(Some(ToChild::UpdateAccepted { update_id })) => {
                    self.deliver(Ok(update_id)).await;
                }
                Ok(Some(ToChild::UpdateRejected { reason })) => self.deliver(Err(reason)).await,
                Ok(Some(ToChild::Committed { outcome })) => {
                    let valid = self.context.trial.as_ref().is_some_and(|trial| {
                        outcome
                            == trial
                                .outcome(s1_protocol::update::UpdateOutcomeStatus::Committed, None)
                    });
                    if !valid || self.outcome.set(outcome).is_err() {
                        break;
                    }
                    self.committed.notify_one();
                }
                Ok(Some(ToChild::Stop) | None) => break,
                Err(error) => {
                    tracing::warn!(%error, "service launcher IPC closed");
                    break;
                }
            }
        }
        self.stop.send_replace(true);
        self.deliver(Err(DaemonUpdateFailure::LauncherRejected))
            .await;
    }

    async fn deliver(&self, outcome: Result<String, DaemonUpdateFailure>) {
        if let Some(reply) = self.accepted.lock().await.take() {
            let _ = reply.send(outcome);
        }
    }

    pub async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(|stop| *stop).await;
    }

    pub async fn authorize_start(&self) -> Result<()> {
        self.send(&ToLauncher::Starting).await?;
        tokio::select! {
            biased;
            () = self.stopped() => anyhow::bail!("service launcher disconnected before startup"),
            () = self.start.notified() => Ok(()),
        }
    }

    pub fn is_trial(&self) -> bool {
        self.context.trial.is_some() && self.outcome.get().is_none()
    }

    pub(crate) fn outcome(&self) -> Option<UpdateOutcome> {
        self.outcome
            .get()
            .or(self.context.outcome.as_ref())
            .cloned()
    }

    pub(crate) fn protocol(&self) -> u32 {
        self.context.protocol
    }

    pub async fn activate(&self) -> Result<()> {
        if let Some(trial) = &self.context.trial {
            self.send(&ToLauncher::Prepared {
                update_id: trial.id.to_string(),
            })
            .await?;
            tokio::select! {
                biased;
                () = self.stopped() => anyhow::bail!("service trial stopped before activation"),
                () = self.committed.notified() => (),
            }
        }
        ensure!(
            !*self.stop.borrow(),
            "service launcher stopped before activation"
        );
        Ok(())
    }

    pub(crate) async fn request_update(
        &self,
        target_version: String,
    ) -> Result<String, DaemonUpdateFailure> {
        let (send, receive) = oneshot::channel();
        {
            let mut accepted = self.accepted.lock().await;
            if accepted.is_some() {
                return Err(DaemonUpdateFailure::AlreadyUpdating);
            }
            if *self.stop.borrow() {
                return Err(DaemonUpdateFailure::LauncherRejected);
            }
            *accepted = Some(send);
        }
        let result = tokio::time::timeout(IPC_TIMEOUT, async {
            self.send(&ToLauncher::RequestUpdate { target_version })
                .await
                .map_err(|_| DaemonUpdateFailure::LauncherRejected)?;
            receive
                .await
                .map_err(|_| DaemonUpdateFailure::LauncherRejected)?
        })
        .await
        .unwrap_or(Err(DaemonUpdateFailure::LauncherRejected));
        if result.is_err() {
            self.accepted.lock().await.take();
        }
        result
    }

    pub(crate) async fn restart_ready(&self, update_id: String) {
        if let Err(error) = self.send(&ToLauncher::RestartReady { update_id }).await {
            tracing::warn!(%error, "could not acknowledge service update response");
        }
    }

    async fn send(&self, message: &ToLauncher) -> io::Result<()> {
        let mut writer = self.writer.lock().await;
        send(&mut writer, message).await
    }
}

pub(super) struct Ipc {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
}

impl Ipc {
    pub(super) fn open(stream: std::os::unix::net::UnixStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let (reader, writer) = UnixStream::from_std(stream)?.into_split();
        Ok(Self {
            reader: BufReader::new(reader),
            writer,
        })
    }

    pub(super) async fn receive(&mut self) -> io::Result<Option<ToLauncher>> {
        receive(&mut self.reader).await
    }

    pub(super) async fn send(&mut self, message: &ToChild) -> io::Result<()> {
        send(&mut self.writer, message).await
    }
}

async fn send(writer: &mut OwnedWriteHalf, message: &impl Serialize) -> io::Result<()> {
    let mut encoded = serde_json::to_vec(message)?;
    encoded.push(b'\n');
    if encoded.len() as u64 > MESSAGE_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    writer.write_all(&encoded).await
}

async fn receive<T: DeserializeOwned>(
    reader: &mut BufReader<OwnedReadHalf>,
) -> io::Result<Option<T>> {
    let mut encoded = Vec::new();
    if reader
        .take(MESSAGE_LIMIT)
        .read_until(b'\n', &mut encoded)
        .await?
        == 0
    {
        return Ok(None);
    }
    if encoded.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(serde_json::from_slice(&encoded)?))
}
