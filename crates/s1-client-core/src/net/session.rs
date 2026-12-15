use std::collections::{HashMap, VecDeque};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicI64, AtomicU64, Ordering},
};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    DaemonReleaseGet, DaemonRestart, DaemonUpdate, Empty, EnvSnapshot, EnvSubscribe, Hello,
    HelloParams, ThreadRef, ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription,
    ThreadUnsubscribe,
};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::update::{
    DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted, DaemonUpdateParams,
    ProtocolMismatchData,
};
#[cfg(not(target_arch = "wasm32"))]
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
#[cfg(not(target_arch = "wasm32"))]
use s1_transport::connect_local;
use s1_transport::{Connection, TransportError};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::Instant;

#[cfg(not(target_arch = "wasm32"))]
use super::launch::{DaemonLaunch, spawn_daemon};
use crate::link::{Link, OfflineReason};

#[cfg(not(target_arch = "wasm32"))]
const START_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(not(target_arch = "wasm32"))]
const POLL: Duration = Duration::from_millis(100);
#[cfg(not(target_arch = "wasm32"))]
const MAX_BACKOFF: Duration = Duration::from_secs(5);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub socket: PathBuf,
    pub launch: Option<DaemonLaunch>,
    pub client_name: String,
    pub client_version: String,
}

#[derive(Debug)]
pub enum Update {
    Link(Link),
    Primary(s1_protocol::ops::HelloResult),
    PrimaryMismatch(ProtocolMismatchData),
    Remote(super::remote::Status),
    Snapshot(Box<EnvSnapshot>),
    Event(EventFrame),
    Subscribed(ThreadId, ThreadSubscription),
    SubscribeFailed(ThreadId, RpcError),
}

enum Command {
    Watch(ThreadId, Option<u64>),
    Unwatch(ThreadId),
    Call {
        generation: u64,
        op: &'static str,
        params: Value,
        reply: oneshot::Sender<Result<Value, RpcError>>,
    },
    Maintenance(MaintenanceCall),
}

pub(super) struct MaintenanceCall {
    pub(super) request: Request,
    pub(super) reply: oneshot::Sender<Result<Value, RpcError>>,
}

const RESEND_LIMIT: u32 = 2;
const RESEND_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Presence {
    online: std::sync::atomic::AtomicBool,
    changed: tokio::sync::Notify,
}

impl Presence {
    fn set(&self, online: bool) {
        self.online.store(online, Ordering::Release);
        self.changed.notify_waiters();
    }

    async fn returned(&self, limit: std::time::Duration) -> bool {
        let expired = super::remote::delay(limit);
        tokio::pin!(expired);
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.online.load(Ordering::Acquire) {
                return true;
            }
            tokio::select! {
                () = &mut changed => (),
                () = &mut expired => return false,
            }
        }
    }
}

#[derive(Clone)]
pub struct SessionHandle {
    namespace: Arc<std::sync::Mutex<String>>,
    serial: Arc<AtomicU64>,
    generation: Option<Arc<AtomicU64>>,
    presence: Arc<Presence>,
    tx: mpsc::UnboundedSender<Command>,
}

pub struct SessionInbox {
    namespace: Arc<std::sync::Mutex<String>>,
    pub(super) generation: Option<Arc<AtomicU64>>,
    presence: Arc<Presence>,
    rx: mpsc::UnboundedReceiver<Command>,
    client: mpsc::WeakUnboundedSender<Command>,
}

pub fn channel() -> (SessionHandle, SessionInbox) {
    make_channel(None)
}
pub fn remote_channel() -> (SessionHandle, SessionInbox) {
    make_channel(Some(Arc::default()))
}
fn make_channel(generation: Option<Arc<AtomicU64>>) -> (SessionHandle, SessionInbox) {
    let (tx, rx) = mpsc::unbounded_channel();
    let client = tx.downgrade();
    let namespace: Arc<std::sync::Mutex<String>> = Arc::default();
    let presence: Arc<Presence> = Arc::default();
    (
        SessionHandle {
            namespace: namespace.clone(),
            serial: Arc::default(),
            tx,
            generation: generation.clone(),
            presence: presence.clone(),
        },
        SessionInbox {
            client,
            rx,
            generation,
            presence,
            namespace,
        },
    )
}

impl SessionHandle {
    pub fn message_id(&self) -> s1_protocol::ClientMsgId {
        let nonce = self.namespace.lock().unwrap_or_else(|e| e.into_inner());
        s1_protocol::ClientMsgId::from_raw(format!(
            "cm_{}_{}",
            nonce,
            self.serial.fetch_add(1, Ordering::Relaxed)
        ))
    }
    pub fn watch(&self, thread: ThreadId, after_seq: Option<u64>) {
        let _ = self.tx.send(Command::Watch(thread, after_seq));
    }

    pub fn unwatch(&self, thread: ThreadId) {
        let _ = self.tx.send(Command::Unwatch(thread));
    }

    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let generation = self
            .generation
            .as_ref()
            .map_or(1, |g| g.load(Ordering::Acquire));
        if generation.is_multiple_of(2) {
            return Err(RpcError::new(ErrorCode::Disconnected));
        }
        let params = serde_json::to_value(params).map_err(RpcError::internal)?;
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Call {
                generation,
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

    pub async fn request_resilient<O: Op>(
        &self,
        params: &O::Params,
    ) -> Result<O::Output, RpcError> {
        let mut resends = 0;
        loop {
            let lost = match self.request::<O>(params).await {
                Err(error) if error.code == ErrorCode::Disconnected && resends < RESEND_LIMIT => {
                    error
                }
                settled => return settled,
            };
            resends += 1;
            if !self.presence.returned(RESEND_WAIT).await {
                return Err(lost);
            }
        }
    }

    async fn maintenance<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let request = Request::new::<O>("maintenance", params).map_err(RpcError::internal)?;
        let (reply, receive) = oneshot::channel();
        self.tx
            .send(Command::Maintenance(MaintenanceCall { request, reply }))
            .map_err(|_| ErrorCode::Disconnected)?;
        let result = receive.await.map_err(|_| ErrorCode::Disconnected)??;
        serde_json::from_value(result).map_err(RpcError::internal)
    }

    pub async fn maintenance_release(
        &self,
        params: &DaemonReleaseQuery,
    ) -> Result<Option<DaemonRelease>, RpcError> {
        self.maintenance::<DaemonReleaseGet>(params).await
    }

    pub async fn maintenance_update(
        &self,
        params: &DaemonUpdateParams,
    ) -> Result<DaemonUpdateAccepted, RpcError> {
        self.maintenance::<DaemonUpdate>(params).await
    }

    pub async fn maintenance_restart(&self) -> Result<(), RpcError> {
        self.maintenance::<DaemonRestart>(&Empty {})
            .await
            .map(|_| ())
    }
}

impl SessionInbox {
    pub(super) fn probe_handle(&self) -> Option<SessionHandle> {
        Some(SessionHandle {
            tx: self.client.upgrade()?,
            serial: Arc::default(),
            namespace: self.namespace.clone(),
            generation: self.generation.clone(),
            presence: self.presence.clone(),
        })
    }
    pub(super) fn attach(&self, wire: &mut Wire) {
        wire.generation = self.generation.clone();
        wire.presence = Some(self.presence.clone());
    }
    pub(super) fn set_namespace(&self, value: String) {
        *self.namespace.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
    pub(super) async fn disconnected(&mut self, watched: &mut Watched) -> bool {
        let command = self.rx.recv().await;
        self.apply_offline(command, watched)
    }

    pub(super) async fn maintenance(&mut self, watched: &mut Watched) -> Option<MaintenanceCall> {
        loop {
            let command = self.rx.recv().await;
            if let Some(Command::Maintenance(call)) = command {
                return Some(call);
            }
            if self.apply_offline(command, watched) {
                return None;
            }
        }
    }
    fn apply_offline(&mut self, command: Option<Command>, watched: &mut Watched) -> bool {
        match command {
            None => return true,
            Some(Command::Watch(thread, after)) => {
                watched.entry(thread).or_insert(after);
            }
            Some(Command::Unwatch(thread)) => {
                watched.remove(&thread);
            }
            Some(
                Command::Call { reply, .. } | Command::Maintenance(MaintenanceCall { reply, .. }),
            ) => {
                let _ = reply.send(Err(RpcError::new(ErrorCode::Disconnected)));
            }
        }
        false
    }
}

enum Pending {
    Env,
    Subscribe(ThreadId),
    Reply(oneshot::Sender<Result<Value, RpcError>>),
    Ignore,
}

pub(super) enum Outcome {
    Closed,
    Failed(OfflineReason),
}

pub(super) type Watched = HashMap<ThreadId, Option<u64>>;

#[cfg(not(target_arch = "wasm32"))]
pub async fn run(config: SessionConfig, inbox: SessionInbox, updates: mpsc::Sender<Update>) {
    run_until(config, inbox, updates, std::future::pending()).await;
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn run_until(
    config: SessionConfig,
    mut inbox: SessionInbox,
    updates: mpsc::Sender<Update>,
    shutdown: impl Future<Output = ()>,
) {
    tokio::pin!(shutdown);
    let mut watched = Watched::new();
    let mut failures = 0u32;
    loop {
        tokio::select! {
            biased;
            () = &mut shutdown => return,
            sent = updates.send(Update::Link(Link::Connecting)) => if sent.is_err() { return; },
        }
        let connection = tokio::select! {
            biased;
            () = &mut shutdown => return,
            connection = connect_local(&config.socket) => connection,
        };
        let connection = match connection {
            Ok(conn) => Ok(conn),
            Err(_) => launch_and_connect(&config).await,
        };
        let outcome = match connection {
            Ok(conn) => tokio::select! {
                biased;
                () = &mut shutdown => return,
                outcome = run_local(conn, &config, &mut inbox, &updates, &mut watched, &mut failures) => outcome,
            },
            Err(reason) => Outcome::Failed(reason),
        };
        let reason = match outcome {
            Outcome::Closed => return,
            Outcome::Failed(reason) => reason,
        };
        super::remote::journal::note("local", format_args!("lost reason={reason:?}"));
        failures = failures.saturating_add(1);
        tokio::select! {
            biased;
            () = &mut shutdown => return,
            retry = async {
                updates.send(Update::Link(Link::Offline(reason))).await.is_ok()
                    && wait(backoff(failures), &mut inbox, &mut watched).await
            } => if !retry { return; },
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_local(
    mut conn: Connection,
    config: &SessionConfig,
    inbox: &mut SessionInbox,
    updates: &mpsc::Sender<Update>,
    watched: &mut Watched,
    failures: &mut u32,
) -> Outcome {
    let greeting = greet(
        &mut conn,
        &config.client_name,
        &config.client_version,
        None,
        PROTOCOL_VERSION,
    );
    let Ok(result) = tokio::time::timeout(START_TIMEOUT, greeting).await else {
        return Outcome::Failed(OfflineReason::Disconnected);
    };
    match result {
        Ok(hello) => {
            if updates.send(Update::Primary(hello)).await.is_err() {
                return Outcome::Closed;
            }
            let mut wire = Wire::new(conn);
            inbox.attach(&mut wire);
            let result = wire.serve(inbox, updates, watched).await;
            if wire.reached_online {
                *failures = 0;
            }
            result
        }
        Err(error) if error.code == ErrorCode::ProtocolMismatch => {
            let reason = OfflineReason::from(&error);
            let Ok(data) = ProtocolMismatchData::from_error(error) else {
                return Outcome::Failed(reason);
            };
            let can_restart = reason == OfflineReason::DaemonUpdateRequired
                && data.protocol_version.major < PROTOCOL_VERSION.major
                && data.update.installation
                    == Some(s1_protocol::update::DaemonInstallation::AppBundled);
            if updates.send(Update::PrimaryMismatch(data)).await.is_err()
                || updates
                    .send(Update::Link(Link::Offline(reason)))
                    .await
                    .is_err()
            {
                return Outcome::Closed;
            }
            loop {
                tokio::select! {
                    _reply = conn.recv_json::<ServerMessage>() => return Outcome::Failed(OfflineReason::Disconnected),
                    command = inbox.maintenance(watched) => {
                        let Some(call) = command else { return Outcome::Closed; };
                        let result = if can_restart && call.request.op == DaemonRestart::NAME {
                            tokio::time::timeout(START_TIMEOUT, exchange(&mut conn, &call.request)).await
                                .map_err(|_| RpcError::new(ErrorCode::Disconnected))
                                .and_then(|reply| reply.and_then(Response::into_result))
                        } else {
                            Err(ErrorCode::HandshakeRequired.into())
                        };
                        let disconnected = result.as_ref().is_err_and(|error| error.code == ErrorCode::Disconnected);
                        let _ = call.reply.send(result);
                        if disconnected {
                            return Outcome::Failed(OfflineReason::Disconnected);
                        }
                    }
                }
            }
        }
        Err(error) => Outcome::Failed(OfflineReason::from(&error)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn backoff(failures: u32) -> Duration {
    let factor = 1u32 << failures.min(5);
    (Duration::from_millis(150) * factor).min(MAX_BACKOFF)
}

#[cfg(not(target_arch = "wasm32"))]
async fn wait(delay: Duration, inbox: &mut SessionInbox, watched: &mut Watched) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return true,
            closed=inbox.disconnected(watched)=>if closed{return false},
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn launch_and_connect(config: &SessionConfig) -> Result<Connection, OfflineReason> {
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

#[cfg(not(target_arch = "wasm32"))]
pub async fn stop_local_daemon(socket: &std::path::Path) -> Result<(), RpcError> {
    use s1_protocol::ops::DaemonStop;
    use std::io::ErrorKind;

    let stop = async {
        let mut conn = match connect_local(socket).await {
            Ok(conn) => conn,
            Err(TransportError::Io(error))
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(());
            }
            Err(_) => return Err(ErrorCode::Disconnected.into()),
        };
        match greet(
            &mut conn,
            "s1code",
            s1_protocol::update::VERSION,
            None,
            PROTOCOL_VERSION,
        )
        .await
        {
            Ok(_) => (),
            Err(error) if error.code == ErrorCode::ProtocolMismatch => (),
            Err(error) => return Err(error),
        }
        let request = Request::new::<DaemonStop>("stop", &Empty {}).map_err(RpcError::internal)?;
        match exchange(&mut conn, &request).await?.decode::<DaemonStop>() {
            Ok(_) => Ok(()),
            Err(error) if error.code == ErrorCode::StopUnsupported => Ok(()),
            Err(error) => Err(error),
        }
    };
    tokio::time::timeout(START_TIMEOUT, stop)
        .await
        .map_err(|_| ErrorCode::Disconnected)?
}

pub(super) async fn greet(
    conn: &mut Connection,
    name: &str,
    version: &str,
    expected: Option<&str>,
    protocol: s1_protocol::ProtocolVersion,
) -> Result<s1_protocol::ops::HelloResult, RpcError> {
    let hello = HelloParams {
        version: protocol,
        client_name: name.into(),
        client_version: version.into(),
    };
    let request = Request::new::<Hello>("hello", &hello).map_err(RpcError::internal)?;
    let result = exchange(conn, &request).await?.decode::<Hello>()?;
    result.version.negotiate(protocol)?;
    if expected.is_some() && expected != result.environment_id.as_deref() {
        return Err(ErrorCode::InvalidParams.into());
    }
    Ok(result)
}

impl From<&RpcError> for OfflineReason {
    fn from(error: &RpcError) -> Self {
        if error.code == ErrorCode::Disconnected {
            return Self::Disconnected;
        }
        if error.code == ErrorCode::ProtocolMismatch {
            let failure = super::remote::hello_failure(error);
            if failure == super::remote::Failure::DaemonUpdateRequired {
                return Self::DaemonUpdateRequired;
            }
            if failure == super::remote::Failure::ClientUpdateRequired {
                return Self::ClientUpdateRequired;
            }
        }
        Self::Rejected(error.code)
    }
}

pub(super) async fn exchange(
    conn: &mut Connection,
    request: &Request,
) -> Result<Response, RpcError> {
    conn.send_json(request)
        .await
        .map_err(|_| ErrorCode::Disconnected)?;
    let Some(ServerMessage::Response(reply)) = conn
        .recv_json()
        .await
        .map_err(|_| ErrorCode::Disconnected)?
    else {
        return Err(ErrorCode::Disconnected.into());
    };
    if reply.id != request.id {
        return Err(ErrorCode::Disconnected.into());
    }
    Ok(reply)
}

const OUTBOUND_QUEUE: usize = 256;

pub(super) struct Wire {
    outbound: mpsc::Sender<Request>,
    queued: VecDeque<Request>,
    inbound: mpsc::Receiver<ServerMessage>,
    tasks: [futures::future::AbortHandle; 2],
    pending: HashMap<String, Pending>,
    next: u64,
    pub(super) last_inbound: Arc<AtomicI64>,
    pub(super) initial: Option<EnvSnapshot>,
    pub(super) reached_online: bool,
    pub(super) online_since: Option<i64>,
    generation: Option<Arc<AtomicU64>>,
    presence: Option<Arc<Presence>>,
    pub(super) descriptor_changed: Arc<tokio::sync::Notify>,
    pub(super) remote_status: Option<super::remote::Status>,
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Some(g) = &self.generation
            && self.reached_online
        {
            g.fetch_add(1, Ordering::AcqRel);
        }
        if let Some(presence) = &self.presence {
            presence.set(false);
        }
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn background(task: impl Future<Output = ()> + Send + 'static) -> futures::future::AbortHandle {
    let (handle, cancel) = futures::future::AbortHandle::new_pair();
    tokio::spawn(async move {
        let _ = futures::future::Abortable::new(task, cancel).await;
    });
    handle
}

#[cfg(target_arch = "wasm32")]
fn background(task: impl Future<Output = ()> + 'static) -> futures::future::AbortHandle {
    let (handle, cancel) = futures::future::AbortHandle::new_pair();
    super::remote::web::spawn(Box::pin(async move {
        let _ = futures::future::Abortable::new(task, cancel).await;
    }));
    handle
}

impl Wire {
    pub(super) fn new(conn: Connection) -> Self {
        let (mut writer, mut reader) = conn.split();
        let (tx, inbound) = mpsc::channel(128);
        let last_inbound = Arc::new(AtomicI64::new(super::remote::now()));
        let seen = last_inbound.clone();
        let reading = background(async move {
            loop {
                match reader.recv_json::<ServerMessage>().await {
                    Ok(Some(message)) => {
                        seen.store(super::remote::now(), Ordering::Release);
                        if tx.send(message).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(TransportError::Json(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        let (outbound, mut requests) = mpsc::channel::<Request>(16);
        let writing = background(async move {
            while let Some(request) = requests.recv().await {
                if writer.send_json(&request).await.is_err() {
                    break;
                }
            }
        });
        Self {
            outbound,
            queued: VecDeque::new(),
            inbound,
            tasks: [reading, writing],
            pending: HashMap::new(),
            next: 1,
            last_inbound,
            initial: None,
            reached_online: false,
            online_since: None,
            descriptor_changed: Default::default(),
            remote_status: None,
            generation: None,
            presence: None,
        }
    }

    fn send(&mut self, op: &str, params: Value, pending: Pending) {
        let id = format!("c_{}", self.next);
        self.next += 1;
        self.queued.push_back(Request {
            id: id.clone(),
            op: op.to_owned(),
            params,
        });
        self.pending.insert(id, pending);
    }

    fn send_op<O: Op>(&mut self, params: &O::Params, pending: Pending) -> bool {
        match serde_json::to_value(params) {
            Ok(value) => {
                self.send(O::NAME, value, pending);
                true
            }
            Err(_) => false,
        }
    }

    fn subscribe(&mut self, thread: ThreadId, after_seq: Option<u64>) -> bool {
        let params = ThreadSubscribeParams {
            thread_id: thread.clone(),
            after_seq,
        };
        self.send_op::<ThreadSubscribe>(&params, Pending::Subscribe(thread))
    }

    pub(super) async fn serve(
        &mut self,
        inbox: &mut SessionInbox,
        updates: &mpsc::Sender<Update>,
        watched: &mut Watched,
    ) -> Outcome {
        if let Some(snapshot) = self.initial.take() {
            if !self.synchronized(snapshot, updates).await {
                return Outcome::Closed;
            }
        } else if !self.send_op::<EnvSubscribe>(&Empty {}, Pending::Env) {
            return Outcome::Failed(OfflineReason::Disconnected);
        }
        let resume: Vec<(ThreadId, Option<u64>)> =
            watched.iter().map(|(t, s)| (t.clone(), *s)).collect();
        for (thread, after) in resume {
            if !self.subscribe(thread, after) {
                return Outcome::Failed(OfflineReason::Disconnected);
            }
        }
        loop {
            tokio::select! {
                permit = self.outbound.clone().reserve_owned(), if !self.queued.is_empty() => {
                    let Ok(permit) = permit else {
                        return Outcome::Failed(OfflineReason::Disconnected);
                    };
                    if let Some(request) = self.queued.pop_front() {
                        permit.send(request);
                    }
                }
                command = inbox.rx.recv(), if self.queued.len() < OUTBOUND_QUEUE => {
                    let Some(command) = command else {
                        return Outcome::Closed;
                    };
                    if !self.on_command(command, watched) {
                        return Outcome::Failed(OfflineReason::Disconnected);
                    }
                }
                message = self.inbound.recv() => {
                    let Some(message) = message else {
                        return Outcome::Failed(OfflineReason::Disconnected);
                    };
                    match self.on_message(message, updates, watched).await {
                        Ok(true) => {}
                        Ok(false) => return Outcome::Closed,
                        Err(reason) => {
                            for cursor in watched.values_mut(){*cursor=None}
                            return Outcome::Failed(reason)
                        },
                    }
                }
            }
        }
    }

    fn on_command(&mut self, command: Command, watched: &mut Watched) -> bool {
        match command {
            Command::Maintenance(MaintenanceCall { reply, .. }) => {
                let _ = reply.send(Err(ErrorCode::Disconnected.into()));
                true
            }
            Command::Watch(thread, after) => {
                if watched.contains_key(&thread) {
                    return true;
                }
                watched.insert(thread.clone(), after);
                self.subscribe(thread, after)
            }
            Command::Unwatch(thread) => {
                if watched.remove(&thread).is_none() {
                    return true;
                }
                self.send_op::<ThreadUnsubscribe>(&ThreadRef { thread_id: thread }, Pending::Ignore)
            }
            Command::Call {
                generation,
                op,
                params,
                reply,
            } => {
                if self
                    .generation
                    .as_ref()
                    .is_some_and(|g| g.load(Ordering::Acquire) != generation)
                {
                    let _ = reply.send(Err(ErrorCode::Disconnected.into()));
                    return true;
                }
                self.send(op, params, Pending::Reply(reply));
                true
            }
        }
    }

    async fn on_message(
        &mut self,
        message: ServerMessage,
        updates: &mpsc::Sender<Update>,
        watched: &mut Watched,
    ) -> Result<bool, OfflineReason> {
        match message {
            ServerMessage::Response(response) => {
                let Some(pending) = self.pending.remove(&response.id) else {
                    return Ok(true);
                };
                self.on_response(pending, response, updates, watched).await
            }
            ServerMessage::Event(frame) => {
                if self.remote_status.is_some()
                    && frame.stream == StreamId::Env
                    && frame.event["type"] == "settings_changed"
                {
                    self.descriptor_changed.notify_one();
                }
                if let StreamId::Thread(thread) = &frame.stream
                    && let Some(slot) = watched.get_mut(thread)
                {
                    *slot = Some(slot.map_or(frame.seq, |s| s.max(frame.seq)));
                }
                Ok(deliver(updates, Update::Event(frame)).await)
            }
        }
    }

    async fn synchronized(
        &mut self,
        snapshot: EnvSnapshot,
        updates: &mpsc::Sender<Update>,
    ) -> bool {
        if !deliver(updates, Update::Snapshot(Box::new(snapshot))).await {
            return false;
        }
        if !self.reached_online {
            if let Some(g) = &self.generation {
                g.fetch_add(1, Ordering::AcqRel);
            }
            self.online_since = Some(super::remote::now());
            self.reached_online = true;
            if let Some(presence) = &self.presence {
                presence.set(true);
            }
            let update = match self.remote_status.clone() {
                Some(status) => Update::Remote(status),
                None => Update::Link(Link::Online),
            };
            return deliver(updates, update).await;
        }
        true
    }
    async fn on_response(
        &mut self,
        pending: Pending,
        response: Response,
        updates: &mpsc::Sender<Update>,
        watched: &mut Watched,
    ) -> Result<bool, OfflineReason> {
        match pending {
            Pending::Env => {
                let snapshot = response
                    .decode::<EnvSubscribe>()
                    .map_err(|e| OfflineReason::Rejected(e.code))?;
                Ok(self.synchronized(snapshot, updates).await)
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
                    Ok(deliver(updates, Update::Subscribed(thread, subscription)).await)
                }
                Err(error) => {
                    let retryable =
                        matches!(error.code, ErrorCode::Disconnected | ErrorCode::Internal)
                            && error.allows_retry();
                    if !retryable {
                        watched.remove(&thread);
                    }
                    let delivered = deliver(updates, Update::SubscribeFailed(thread, error)).await;
                    if retryable {
                        return Err(OfflineReason::Disconnected);
                    }
                    Ok(delivered)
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

async fn deliver(tx: &mpsc::Sender<Update>, update: Update) -> bool {
    tx.send(update).await.is_ok()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn classifies_legacy_local_mismatches_without_maintenance_metadata() {
        for (major, reason) in [
            (
                PROTOCOL_VERSION.major - 1,
                OfflineReason::DaemonUpdateRequired,
            ),
            (
                PROTOCOL_VERSION.major + 1,
                OfflineReason::ClientUpdateRequired,
            ),
        ] {
            let server = s1_protocol::ProtocolVersion { major, minor: 0 };
            assert_eq!(
                OfflineReason::from(&server.negotiate(PROTOCOL_VERSION).unwrap_err()),
                reason
            );
        }
    }

    #[tokio::test]
    async fn stopping_a_local_session_prevents_reconnect_with_handles_outstanding() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("s");
        let listener = s1_transport::LocalListener::bind(&socket).await.unwrap();
        let (handle, inbox) = channel();
        let (updates, mut observed) = mpsc::channel(4);
        let (shutdown, signal) = oneshot::channel();
        let config = SessionConfig {
            socket,
            launch: None,
            client_name: "test".into(),
            client_version: "test".into(),
        };
        let run = tokio::spawn(run_until(config, inbox, updates, async {
            signal.await.unwrap();
        }));
        let mut connection = listener.accept().await.unwrap();
        assert_eq!(
            connection.recv_json::<Request>().await.unwrap().unwrap().op,
            Hello::NAME
        );
        shutdown.send(()).unwrap();
        run.await.unwrap();
        assert!(connection.recv_json::<Request>().await.unwrap().is_none());
        assert!(matches!(
            observed.recv().await,
            Some(Update::Link(Link::Connecting))
        ));
        assert!(observed.recv().await.is_none());
        assert_eq!(
            handle
                .request::<EnvSubscribe>(&Empty {})
                .await
                .unwrap_err()
                .code,
            ErrorCode::Disconnected
        );
    }

    #[tokio::test]
    async fn disable_probes_without_launching_and_preserves_daemon_refusals() {
        use s1_protocol::ops::DaemonStop;

        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("s");
        assert!(stop_local_daemon(&socket).await.is_ok());
        let listener = s1_transport::LocalListener::bind(&socket).await.unwrap();
        for (code, expected) in [
            (ErrorCode::StopUnsupported, Ok(())),
            (ErrorCode::UnknownOp, Err(ErrorCode::UnknownOp)),
        ] {
            let serve = async {
                let mut conn = listener.accept().await.unwrap();
                let hello = conn.recv_json::<Request>().await.unwrap().unwrap();
                assert_eq!(hello.op, Hello::NAME);
                conn.send_json(&ServerMessage::Response(Response::failure(
                    hello.id,
                    ErrorCode::ProtocolMismatch.into(),
                )))
                .await
                .unwrap();
                let stop = conn.recv_json::<Request>().await.unwrap().unwrap();
                assert_eq!(stop.op, DaemonStop::NAME);
                conn.send_json(&ServerMessage::Response(Response::failure(
                    stop.id,
                    code.into(),
                )))
                .await
                .unwrap();
            };
            let ((), result) = tokio::join!(serve, stop_local_daemon(&socket));
            assert_eq!(result.map_err(|e| e.code), expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_lost_with_its_socket_is_sent_again_once_the_session_returns() {
        let (handle, mut inbox) = channel();
        let thread = ThreadRef {
            thread_id: ThreadId::from_raw("thr_a"),
        };
        let peer = async {
            for answered in [false, true] {
                let Some(Command::Call { reply, .. }) = inbox.rx.recv().await else {
                    panic!("expected a call");
                };
                if answered {
                    reply.send(Ok(serde_json::json!({}))).unwrap();
                } else {
                    drop(reply);
                    inbox.presence.set(true);
                }
            }
        };
        let (sent, ()) = tokio::join!(handle.request_resilient::<ThreadUnsubscribe>(&thread), peer);
        sent.unwrap();

        inbox.presence.set(false);
        let gone = async {
            let Some(Command::Call { reply, .. }) = inbox.rx.recv().await else {
                panic!("expected a call");
            };
            drop(reply);
        };
        let (sent, ()) = tokio::join!(handle.request_resilient::<ThreadUnsubscribe>(&thread), gone);
        assert_eq!(sent.unwrap_err().code, ErrorCode::Disconnected);
    }

    #[tokio::test]
    async fn an_unreadable_snapshot_does_not_restart_unrelated_subscriptions() {
        let (client, _server) = tokio::io::duplex(4096);
        let mut wire = Wire::new(Connection::new(client));
        let broken = ThreadId::from_raw("broken");
        let other = ThreadId::from_raw("other");
        let mut watched = Watched::from([(broken.clone(), None), (other.clone(), Some(3))]);
        let (tx, mut rx) = mpsc::channel(1);
        let error = RpcError::new(ErrorCode::Internal).without_retry();
        let result = wire
            .on_response(
                Pending::Subscribe(broken.clone()),
                Response::failure("request", error.clone()),
                &tx,
                &mut watched,
            )
            .await;
        assert!(matches!(result, Ok(true)));
        assert!(!watched.contains_key(&broken));
        assert_eq!(watched.get(&other), Some(&Some(3)));
        assert!(
            matches!(rx.recv().await, Some(Update::SubscribeFailed(id, cause)) if id == broken && cause == error)
        );
        let transient = wire
            .on_response(
                Pending::Subscribe(other.clone()),
                Response::failure("next", RpcError::new(ErrorCode::Internal)),
                &tx,
                &mut watched,
            )
            .await;
        assert!(matches!(transient, Err(OfflineReason::Disconnected)));
        assert_eq!(watched.get(&other), Some(&Some(3)));
    }

    #[tokio::test]
    async fn a_slow_consumer_delays_the_stream_and_keeps_the_session() {
        const EVENTS: u64 = 600;
        let (client, server) = tokio::io::duplex(4096);
        let mut server = Connection::new(server);
        let (handle, mut inbox) = channel();
        let (updates, mut observed) = mpsc::channel(1);
        let mut wire = Wire::new(Connection::new(client));
        let mut watched = Watched::new();
        let serving = wire.serve(&mut inbox, &updates, &mut watched);
        let peer = async {
            for seq in 1..=EVENTS {
                let frame = EventFrame {
                    stream: StreamId::Env,
                    seq,
                    event: serde_json::json!({ "type": "noise" }),
                };
                server
                    .send_json(&ServerMessage::Event(frame))
                    .await
                    .unwrap();
            }
            let mut asked = Vec::new();
            while asked.len() < 3 {
                asked.push(server.recv_json::<Request>().await.unwrap().unwrap().op);
            }
            asked
        };
        let consumer = async {
            for thread in ["thr_a", "thr_b"] {
                handle.watch(ThreadId::from_raw(thread), None);
            }
            let mut seen = 0;
            while seen < EVENTS {
                tokio::task::yield_now().await;
                match observed.recv().await {
                    Some(Update::Event(frame)) => {
                        seen += 1;
                        assert_eq!(frame.seq, seen);
                    }
                    other => panic!("unexpected update: {other:?}"),
                }
            }
        };
        tokio::select! {
            outcome = serving => panic!("session ended: {}", matches!(outcome, Outcome::Closed)),
            (asked, ()) = async { tokio::join!(peer, consumer) } => {
                assert_eq!(asked, [EnvSubscribe::NAME, ThreadSubscribe::NAME, ThreadSubscribe::NAME]);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_local_hello_returns_to_reconnect() {
        let (client, _peer) = tokio::io::duplex(4096);
        let (_handle, mut inbox) = channel();
        let (updates, _rx) = mpsc::channel(1);
        let config = SessionConfig {
            socket: PathBuf::new(),
            launch: None,
            client_name: "test".into(),
            client_version: "1.0.0".into(),
        };
        let outcome = tokio::time::timeout(
            START_TIMEOUT + Duration::from_secs(1),
            run_local(
                Connection::new(client),
                &config,
                &mut inbox,
                &updates,
                &mut Watched::new(),
                &mut 0,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            Outcome::Failed(OfflineReason::Disconnected)
        ));
    }
}
