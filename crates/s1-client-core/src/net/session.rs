use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use s1_protocol::ids::ThreadId;
use s1_protocol::names::unit_name;
use s1_protocol::ops::{
    Empty, EnvSnapshot, EnvSubscribe, Hello, HelloParams, ThreadRef, ThreadSubscribe,
    ThreadSubscribeParams, ThreadSubscription, ThreadUnsubscribe,
};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
use s1_transport::{Connection, ConnectionWriter, TransportError, connect_local};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::launch::{DaemonLaunch, spawn_daemon};

const START_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(100);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub socket: PathBuf,
    pub launch: Option<DaemonLaunch>,
    pub client_name: String,
    pub client_version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineReason {
    DaemonUnreachable,
    DaemonMissing,
    DaemonStartFailed,
    DaemonStartTimeout,
    Disconnected,
    Rejected(ErrorCode),
}

impl OfflineReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rejected(code) => code.as_str(),
            other => unit_name(&other),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Online,
    Offline(OfflineReason),
}

#[derive(Debug)]
pub enum Update {
    Link(Link),
    Snapshot(Box<EnvSnapshot>),
    Event(EventFrame),
    Subscribed(ThreadId, ThreadSubscription),
    SubscribeFailed(ThreadId, RpcError),
}

enum Command {
    Watch(ThreadId, Option<u64>),
    Unwatch(ThreadId),
    Call {
        op: &'static str,
        params: Value,
        reply: oneshot::Sender<Result<Value, RpcError>>,
    },
}

#[derive(Clone)]
pub struct SessionHandle {
    tx: mpsc::UnboundedSender<Command>,
}

pub struct SessionInbox {
    rx: mpsc::UnboundedReceiver<Command>,
}

pub fn channel() -> (SessionHandle, SessionInbox) {
    let (tx, rx) = mpsc::unbounded_channel();
    (SessionHandle { tx }, SessionInbox { rx })
}

impl SessionHandle {
    pub fn watch(&self, thread: ThreadId, after_seq: Option<u64>) {
        let _ = self.tx.send(Command::Watch(thread, after_seq));
    }

    pub fn unwatch(&self, thread: ThreadId) {
        let _ = self.tx.send(Command::Unwatch(thread));
    }

    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let params = serde_json::to_value(params).map_err(RpcError::internal)?;
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Call {
                op: O::NAME,
                params,
                reply,
            })
            .map_err(|_| RpcError::new(ErrorCode::Disconnected))?;
        let value = rx
            .await
            .map_err(|_| RpcError::new(ErrorCode::Disconnected))??;
        serde_json::from_value(value).map_err(RpcError::internal)
    }
}

enum Pending {
    Hello,
    Env,
    Subscribe(ThreadId),
    Reply(oneshot::Sender<Result<Value, RpcError>>),
    Ignore,
}

enum Outcome {
    Closed,
    Failed(OfflineReason),
}

type Watched = HashMap<ThreadId, Option<u64>>;

pub async fn run(
    config: SessionConfig,
    mut inbox: SessionInbox,
    updates: mpsc::UnboundedSender<Update>,
) {
    let mut watched = Watched::new();
    let mut failures = 0u32;
    loop {
        if updates.send(Update::Link(Link::Connecting)).is_err() {
            return;
        }
        let outcome = match open(&config).await {
            Ok(conn) => {
                let mut wire = Wire::new(conn);
                let outcome = wire
                    .serve(&config, &mut inbox, &updates, &mut watched)
                    .await;
                if wire.reached_online {
                    failures = 0;
                }
                outcome
            }
            Err(reason) => Outcome::Failed(reason),
        };
        let reason = match outcome {
            Outcome::Closed => return,
            Outcome::Failed(reason) => reason,
        };
        if updates.send(Update::Link(Link::Offline(reason))).is_err() {
            return;
        }
        failures = failures.saturating_add(1);
        if !wait(backoff(failures), &mut inbox, &mut watched).await {
            return;
        }
    }
}

fn backoff(failures: u32) -> Duration {
    let factor = 1u32 << failures.min(5);
    (Duration::from_millis(150) * factor).min(MAX_BACKOFF)
}

async fn wait(delay: Duration, inbox: &mut SessionInbox, watched: &mut Watched) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return true,
            command = inbox.rx.recv() => match command {
                None => return false,
                Some(Command::Watch(thread, after)) => {
                    watched.entry(thread).or_insert(after);
                }
                Some(Command::Unwatch(thread)) => {
                    watched.remove(&thread);
                }
                Some(Command::Call { reply, .. }) => {
                    let _ = reply.send(Err(RpcError::new(ErrorCode::Disconnected)));
                }
            },
        }
    }
}

async fn open(config: &SessionConfig) -> Result<Connection, OfflineReason> {
    if let Ok(conn) = connect_local(&config.socket).await {
        return Ok(conn);
    }
    let Some(launch) = &config.launch else {
        return Err(OfflineReason::DaemonUnreachable);
    };
    if !launch.program.is_file() {
        return Err(OfflineReason::DaemonMissing);
    }
    spawn_daemon(launch, &config.socket).map_err(|_| OfflineReason::DaemonStartFailed)?;
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        if let Ok(conn) = connect_local(&config.socket).await {
            return Ok(conn);
        }
    }
    Err(OfflineReason::DaemonStartTimeout)
}

struct Wire {
    writer: ConnectionWriter,
    inbound: mpsc::UnboundedReceiver<ServerMessage>,
    reader: tokio::task::JoinHandle<()>,
    pending: HashMap<String, Pending>,
    next: u64,
    reached_online: bool,
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Wire {
    fn new(conn: Connection) -> Self {
        let (writer, mut reader) = conn.split();
        let (tx, inbound) = mpsc::unbounded_channel();
        let reader = tokio::spawn(async move {
            loop {
                match reader.recv_json::<ServerMessage>().await {
                    Ok(Some(message)) => {
                        if tx.send(message).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(TransportError::Json(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        Self {
            writer,
            inbound,
            reader,
            pending: HashMap::new(),
            next: 1,
            reached_online: false,
        }
    }

    async fn send(&mut self, op: &str, params: Value, pending: Pending) -> bool {
        let id = format!("c_{}", self.next);
        self.next += 1;
        let request = Request {
            id: id.clone(),
            op: op.to_owned(),
            params,
        };
        if self.writer.send_json(&request).await.is_err() {
            return false;
        }
        self.pending.insert(id, pending);
        true
    }

    async fn send_op<O: Op>(&mut self, params: &O::Params, pending: Pending) -> bool {
        match serde_json::to_value(params) {
            Ok(value) => self.send(O::NAME, value, pending).await,
            Err(_) => false,
        }
    }

    async fn subscribe(&mut self, thread: ThreadId, after_seq: Option<u64>) -> bool {
        let params = ThreadSubscribeParams {
            thread_id: thread.clone(),
            after_seq,
        };
        self.send_op::<ThreadSubscribe>(&params, Pending::Subscribe(thread))
            .await
    }

    async fn serve(
        &mut self,
        config: &SessionConfig,
        inbox: &mut SessionInbox,
        updates: &mpsc::UnboundedSender<Update>,
        watched: &mut Watched,
    ) -> Outcome {
        let hello = HelloParams {
            version: PROTOCOL_VERSION,
            client_name: config.client_name.clone(),
            client_version: config.client_version.clone(),
        };
        if !self.send_op::<Hello>(&hello, Pending::Hello).await
            || !self.send_op::<EnvSubscribe>(&Empty {}, Pending::Env).await
        {
            return Outcome::Failed(OfflineReason::Disconnected);
        }
        let resume: Vec<(ThreadId, Option<u64>)> =
            watched.iter().map(|(t, s)| (t.clone(), *s)).collect();
        for (thread, after) in resume {
            if !self.subscribe(thread, after).await {
                return Outcome::Failed(OfflineReason::Disconnected);
            }
        }
        loop {
            tokio::select! {
                command = inbox.rx.recv() => {
                    let Some(command) = command else {
                        return Outcome::Closed;
                    };
                    if !self.on_command(command, watched).await {
                        return Outcome::Failed(OfflineReason::Disconnected);
                    }
                }
                message = self.inbound.recv() => {
                    let Some(message) = message else {
                        return Outcome::Failed(OfflineReason::Disconnected);
                    };
                    match self.on_message(message, updates, watched) {
                        Ok(true) => {}
                        Ok(false) => return Outcome::Closed,
                        Err(reason) => return Outcome::Failed(reason),
                    }
                }
            }
        }
    }

    async fn on_command(&mut self, command: Command, watched: &mut Watched) -> bool {
        match command {
            Command::Watch(thread, after) => {
                if watched.contains_key(&thread) {
                    return true;
                }
                watched.insert(thread.clone(), after);
                self.subscribe(thread, after).await
            }
            Command::Unwatch(thread) => {
                if watched.remove(&thread).is_none() {
                    return true;
                }
                self.send_op::<ThreadUnsubscribe>(&ThreadRef { thread_id: thread }, Pending::Ignore)
                    .await
            }
            Command::Call { op, params, reply } => {
                self.send(op, params, Pending::Reply(reply)).await
            }
        }
    }

    fn on_message(
        &mut self,
        message: ServerMessage,
        updates: &mpsc::UnboundedSender<Update>,
        watched: &mut Watched,
    ) -> Result<bool, OfflineReason> {
        match message {
            ServerMessage::Response(response) => {
                let Some(pending) = self.pending.remove(&response.id) else {
                    return Ok(true);
                };
                self.on_response(pending, response, updates, watched)
            }
            ServerMessage::Event(frame) => {
                if let StreamId::Thread(thread) = &frame.stream
                    && let Some(slot) = watched.get_mut(thread)
                {
                    *slot = Some(slot.map_or(frame.seq, |s| s.max(frame.seq)));
                }
                Ok(updates.send(Update::Event(frame)).is_ok())
            }
        }
    }

    fn on_response(
        &mut self,
        pending: Pending,
        response: Response,
        updates: &mpsc::UnboundedSender<Update>,
        watched: &mut Watched,
    ) -> Result<bool, OfflineReason> {
        match pending {
            Pending::Hello => response
                .decode::<Hello>()
                .map(|_| true)
                .map_err(|e| OfflineReason::Rejected(e.code)),
            Pending::Env => {
                let snapshot = response
                    .decode::<EnvSubscribe>()
                    .map_err(|e| OfflineReason::Rejected(e.code))?;
                if updates.send(Update::Snapshot(Box::new(snapshot))).is_err() {
                    return Ok(false);
                }
                if !self.reached_online {
                    self.reached_online = true;
                    return Ok(updates.send(Update::Link(Link::Online)).is_ok());
                }
                Ok(true)
            }
            Pending::Subscribe(thread) => match response.decode::<ThreadSubscribe>() {
                Ok(subscription) => {
                    if let Some(slot) = watched.get_mut(&thread) {
                        let seq = match &subscription {
                            ThreadSubscription::Snapshot { snapshot_seq, .. } => *snapshot_seq,
                            ThreadSubscription::Catchup { from_seq } => *from_seq,
                        };
                        *slot = Some(slot.map_or(seq, |s| s.max(seq)));
                    }
                    Ok(updates
                        .send(Update::Subscribed(thread, subscription))
                        .is_ok())
                }
                Err(error) => {
                    watched.remove(&thread);
                    Ok(updates.send(Update::SubscribeFailed(thread, error)).is_ok())
                }
            },
            Pending::Reply(reply) => {
                let _ = reply.send(response.into_result());
                Ok(true)
            }
            Pending::Ignore => Ok(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_reasons_keep_their_wire_strings() {
        for (reason, text) in [
            (OfflineReason::DaemonUnreachable, "daemon_unreachable"),
            (OfflineReason::DaemonMissing, "daemon_missing"),
            (OfflineReason::DaemonStartFailed, "daemon_start_failed"),
            (OfflineReason::DaemonStartTimeout, "daemon_start_timeout"),
            (OfflineReason::Disconnected, "disconnected"),
            (
                OfflineReason::Rejected(ErrorCode::ProtocolMismatch),
                "protocol_mismatch",
            ),
        ] {
            assert_eq!(reason.as_str(), text);
        }
    }
}
