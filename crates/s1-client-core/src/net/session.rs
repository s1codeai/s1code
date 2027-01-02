use std::collections::{BTreeMap, HashMap, VecDeque};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};
use std::time::Duration;

use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    DaemonReleaseGet, DaemonRestart, DaemonUpdate, Empty, EnvSnapshot, EnvSubscribe, Hello,
    HelloParams, ThreadRef, ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription,
    ThreadUnsubscribe,
};
use s1_protocol::ops::{EnvWatch, Timeline, TimelineParams};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::update::{
    DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted, DaemonUpdateParams,
    ProtocolMismatchData,
};
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
#[cfg(not(target_arch = "wasm32"))]
use s1_transport::connect_local;
use s1_transport::{Connection, Mark, Traffic, TransportError};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::Instant;

use super::clock::Clock;
#[cfg(not(target_arch = "wasm32"))]
use super::launch::{DaemonLaunch, spawn_daemon};
use super::remote::uplink::Uplink;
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
    Cached(Box<EnvSnapshot>),
    Snapshot(Box<EnvSnapshot>),
    Refresh(Box<EnvSnapshot>, Vec<ThreadId>),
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
        framed: oneshot::Sender<u64>,
    },
    Maintenance(MaintenanceCall),
}

pub(super) struct Asked {
    pub(super) reply: oneshot::Receiver<Result<Value, RpcError>>,
    pub(super) framed: oneshot::Receiver<u64>,
}

struct Outgoing {
    serial: u64,
    request: Request,
    framed: Option<oneshot::Sender<u64>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Signs {
    pub(super) heard: u64,
    pub(super) sent: u64,
    pub(super) confirmed: u64,
}

#[derive(Default)]
struct Ledger {
    confirmed: u64,
    unanswered: VecDeque<(u64, u64)>,
}

#[derive(Clone, Default)]
pub(super) struct Pulse {
    heard: Arc<AtomicU64>,
    ledger: Arc<std::sync::Mutex<Ledger>>,
    traffic: Traffic,
}

impl Pulse {
    fn new(traffic: Traffic) -> Self {
        let pulse = Self {
            traffic,
            ..Self::default()
        };
        pulse.ledger().confirmed = pulse.traffic.framed();
        pulse
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hear(&self) {
        self.heard.fetch_add(1, Ordering::Release);
    }

    fn framed(&self, serial: u64) -> u64 {
        let end = self.traffic.framed();
        self.ledger().unanswered.push_back((serial, end));
        end
    }

    fn answered(&self, serial: u64) {
        let mut ledger = self.ledger();
        while let Some((_, end)) = ledger.unanswered.pop_front_if(|(sent, _)| *sent <= serial) {
            ledger.confirmed = end;
        }
    }

    pub(super) fn signs(&self) -> Signs {
        Signs {
            heard: self.heard.load(Ordering::Acquire),
            sent: self.traffic.sent(),
            confirmed: self.ledger().confirmed,
        }
    }
}

pub(super) struct MaintenanceCall {
    pub(super) request: Request,
    pub(super) reply: oneshot::Sender<Result<Value, RpcError>>,
}

const RESEND_LIMIT: u32 = 2;
const RESEND_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
const SLOW_REPLY: Duration = Duration::from_secs(3);
const QUIET_STEP: Duration = Duration::from_millis(500);
const REPLY_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
const READ_DEADLINE: Duration = Duration::from_secs(45);
const LEAVE_DEADLINE: Duration = Duration::from_secs(3);
const LONGEST_FRAME_MS: f64 = 180_000.0;
const WORTH_NOTING_MS: f64 = 1000.0;

struct Course {
    op: &'static str,
    clock: Clock,
    written: Option<f64>,
}

impl Course {
    fn new(op: &'static str) -> Self {
        Self {
            op,
            clock: Clock::start(),
            written: None,
        }
    }

    fn slow(&self, took: f64, refused: Option<ErrorCode>) -> Option<String> {
        (took >= WORTH_NOTING_MS).then(|| {
            let written = self
                .written
                .map_or("unknown".to_owned(), |at| format!("{at:.0}"));
            let outcome = refused.map_or("answered", ErrorCode::as_str);
            format!(
                "slow request op={} written_ms={written} took_ms={took:.0} outcome={outcome}",
                self.op
            )
        })
    }
}

#[derive(Default)]
pub(super) struct Presence {
    environment: std::sync::Mutex<String>,
    online: std::sync::atomic::AtomicBool,
    changed: tokio::sync::Notify,
    #[cfg(not(target_arch = "wasm32"))]
    retry_local: tokio::sync::Notify,
    slow: tokio::sync::Notify,
    pulse: std::sync::Mutex<Pulse>,
    applied: std::sync::Mutex<Watched>,
    uplink: Uplink,
    forward_window: AtomicUsize,
}

impl Presence {
    fn pulse(&self) -> Pulse {
        self.pulse.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    async fn unanswered(&self, framed: oneshot::Receiver<u64>, course: &mut Course) {
        let pulse = self.pulse();
        let overdue = async {
            if let Ok(end) = framed.await {
                pulse.traffic.sent_up_to(end).await;
                course.written = Some(course.clock.now());
            }
            super::remote::delay(REPLY_LIMIT).await;
        };
        let stuck = async {
            let mut before = pulse.signs();
            let mut quiet = Duration::ZERO;
            while quiet < SLOW_REPLY {
                super::remote::delay(QUIET_STEP).await;
                let signs = pulse.signs();
                quiet = if signs == before {
                    quiet + QUIET_STEP
                } else {
                    Duration::ZERO
                };
                before = signs;
            }
            self.slow.notify_one();
            std::future::pending().await
        };
        tokio::select! { () = overdue => (), () = stuck => () }
    }

    fn arrive(&self, status: Option<&super::remote::Status>, handoff: bool, forward_window: usize) {
        self.forward_window.store(forward_window, Ordering::Release);
        if let Some(id) = status
            .and_then(|status| status.hello.as_ref())
            .and_then(|hello| hello.environment_id.as_ref())
        {
            self.environment
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone_from(id);
        }
        self.uplink.open(status, handoff);
        self.set(true);
    }

    pub(super) fn note(&self, event: std::fmt::Arguments<'_>) {
        let environment = self.environment.lock().unwrap_or_else(|e| e.into_inner());
        super::remote::journal::note(&environment, event);
    }

    fn leave(&self) {
        self.uplink.close();
        self.set(false);
    }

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
    generation: Option<Arc<AtomicU64>>,
    presence: Arc<Presence>,
    tx: mpsc::UnboundedSender<Command>,
}

pub struct SessionInbox {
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
    let presence: Arc<Presence> = Arc::default();
    (
        SessionHandle {
            tx,
            generation: generation.clone(),
            presence: presence.clone(),
        },
        SessionInbox {
            client,
            rx,
            generation,
            presence,
        },
    )
}

fn reply_deadline(op: &str) -> Option<Duration> {
    use s1_protocol::ops::{
        DeviceLeave, ForgeIssueGet, ForgeIssueTimeline, ForgePullRequestActivity,
        ForgePullRequestDiff, ForgePullRequestGet, GitActionInfoGet, GitCommitsList, GitDiffGet,
        GitHistoryGet, GitRefsList, GitSummaryGet, IssueCommentsGet, PullRequestPanelGet,
        PullRequestPanelStackGet, ThreadIssueGet,
    };
    matches!(
        op,
        GitSummaryGet::NAME
            | GitDiffGet::NAME
            | GitRefsList::NAME
            | GitCommitsList::NAME
            | GitHistoryGet::NAME
            | GitActionInfoGet::NAME
            | PullRequestPanelGet::NAME
            | PullRequestPanelStackGet::NAME
            | ForgePullRequestGet::NAME
            | ForgePullRequestActivity::NAME
            | ForgePullRequestDiff::NAME
            | ForgeIssueGet::NAME
            | ForgeIssueTimeline::NAME
            | IssueCommentsGet::NAME
            | ThreadIssueGet::NAME
    )
    .then_some(READ_DEADLINE)
    .or_else(|| (op == DeviceLeave::NAME).then_some(LEAVE_DEADLINE))
}

async fn within<T>(
    deadline: Option<Duration>,
    answered: impl std::future::Future<Output = Result<T, RpcError>>,
) -> Result<T, RpcError> {
    let Some(limit) = deadline else {
        return answered.await;
    };
    tokio::select! {
        biased;
        answer = answered => answer,
        () = super::remote::delay(limit) => Err(RpcError::new(ErrorCode::RequestTimeout)),
    }
}

fn interactive(op: &str) -> bool {
    use s1_protocol::ops::{
        CancelTurn, MessageDispatch, MessageSend, PermissionResolve, QueueUpdate, RunCancel,
        SideLaunch, ThreadCreate, ThreadLaunch, ThreadProvision, ThreadUpdate,
    };
    matches!(
        op,
        SideLaunch::NAME
            | ThreadLaunch::NAME
            | ThreadCreate::NAME
            | ThreadProvision::NAME
            | MessageSend::NAME
            | MessageDispatch::NAME
            | QueueUpdate::NAME
            | ThreadUpdate::NAME
            | CancelTurn::NAME
            | RunCancel::NAME
            | PermissionResolve::NAME
    )
}

impl SessionHandle {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn retry_local(&self) {
        self.presence.retry_local.notify_one();
    }

    pub fn applied(&self, thread: &ThreadId, seq: u64) {
        if let Some(cursor) = self
            .presence
            .applied
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(thread)
        {
            *cursor = Some(seq);
        }
    }

    pub fn watch(&self, thread: ThreadId, after_seq: Option<u64>) {
        self.presence
            .applied
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(thread.clone())
            .or_insert(after_seq);
        let _ = self.tx.send(Command::Watch(thread, after_seq));
    }

    pub fn unwatch(&self, thread: ThreadId) {
        self.presence
            .applied
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&thread);
        let _ = self.tx.send(Command::Unwatch(thread));
    }

    pub(super) async fn slow_request(&self) {
        self.presence.slow.notified().await
    }

    pub(super) fn suspect(&self) {
        self.presence.slow.notify_one();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn forward_window(&self) -> usize {
        self.presence
            .forward_window
            .load(Ordering::Acquire)
            .clamp(1, s1_protocol::browser::FORWARD_WINDOW)
    }

    pub(super) fn uplink(&self) -> &Uplink {
        &self.presence.uplink
    }

    pub(super) fn note(&self, event: std::fmt::Arguments<'_>) {
        self.presence.note(event);
    }

    pub(super) fn ask<O: Op>(&self, params: &O::Params) -> Result<Asked, RpcError> {
        let generation = self
            .generation
            .as_ref()
            .map_or(1, |g| g.load(Ordering::Acquire));
        if generation.is_multiple_of(2) {
            return Err(RpcError::new(ErrorCode::Disconnected));
        }
        let params = serde_json::to_value(params).map_err(RpcError::internal)?;
        let (reply, answer) = oneshot::channel();
        let (framed, end) = oneshot::channel();
        self.tx
            .send(Command::Call {
                generation,
                op: O::NAME,
                params,
                reply,
                framed,
            })
            .map_err(|_| RpcError::new(ErrorCode::Disconnected))?;
        Ok(Asked {
            reply: answer,
            framed: end,
        })
    }

    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let Asked { reply, framed } = self.ask::<O>(params)?;
        let answered = async {
            reply
                .await
                .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Disconnected)))
        };
        let result = if self.generation.is_some() && interactive(O::NAME) {
            let mut course = Course::new(O::NAME);
            let result = tokio::select! {
                value = answered => value,
                () = self.presence.unanswered(framed, &mut course) => {
                    Err(RpcError::new(ErrorCode::Disconnected)
                        .with("reason", "unconfirmed")
                        .without_retry())
                }
            };
            let refused = result.as_ref().err().map(|error| error.code);
            if let Some(line) = course.slow(course.clock.now(), refused) {
                self.presence.note(format_args!("{line}"));
            }
            result
        } else {
            within(reply_deadline(O::NAME), answered).await
        };
        serde_json::from_value(result?).map_err(RpcError::internal)
    }

    pub async fn request_resilient<O: Op>(
        &self,
        params: &O::Params,
    ) -> Result<O::Output, RpcError> {
        let mut lost = None;
        let mut resends = 0;
        loop {
            let error = match self.request::<O>(params).await {
                Err(error) if error.code == ErrorCode::Disconnected => error,
                Err(error) if !error.settles(lost.is_some()) => return Err(lost.unwrap_or(error)),
                settled => return settled,
            };
            if !error.allows_retry()
                || resends == RESEND_LIMIT
                || !self.presence.returned(RESEND_WAIT).await
            {
                return Err(error);
            }
            resends += 1;
            lost = Some(error);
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
            generation: self.generation.clone(),
            presence: self.presence.clone(),
        })
    }
    pub(super) fn attach(&self, wire: &mut Wire) {
        wire.generation = self.generation.clone();
        *self
            .presence
            .pulse
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = wire.pulse.clone();
        wire.presence = Some(self.presence.clone());
    }
    pub(super) fn cursors(&self, watched: &Watched) -> Vec<(ThreadId, Option<u64>)> {
        let applied = self
            .presence
            .applied
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        watched
            .iter()
            .map(|(thread, seen)| {
                let cursor = applied
                    .get(thread)
                    .map_or(*seen, |confirmed| (*seen).min(*confirmed));
                (thread.clone(), cursor)
            })
            .collect()
    }

    pub(super) fn settle(&mut self, watched: &mut Watched) {
        while let Ok(command) = self.rx.try_recv() {
            self.apply_offline(Some(command), watched);
        }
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
            Err(TransportError::Io(error)) if endpoint_absent(&error) => {
                tokio::select! {
                    biased;
                    () = &mut shutdown => return,
                    connection = launch_and_connect(&config) => connection,
                }
            }
            Err(error) => {
                super::remote::journal::note("local", format_args!("connect failed: {error}"));
                Err(OfflineReason::DaemonUnreachable)
            }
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
            let result_context = hello.capabilities.result_context;
            let handoff = hello.capabilities.attachment_handoff;
            let forward_window = hello.capabilities.preview_forward_window;
            if updates.send(Update::Primary(hello)).await.is_err() {
                return Outcome::Closed;
            }
            let mut wire = Wire::new(conn);
            wire.result_context = result_context;
            wire.handoff = handoff;
            wire.forward_window = forward_window;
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
    let presence = inbox.presence.clone();
    loop {
        tokio::select! {
            _ = presence.retry_local.notified() => return true,
            _ = tokio::time::sleep_until(deadline) => return true,
            closed=inbox.disconnected(watched)=>if closed{return false},
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn endpoint_absent(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

#[cfg(not(target_arch = "wasm32"))]
async fn launch_and_connect(config: &SessionConfig) -> Result<Connection, OfflineReason> {
    let Some(launch) = &config.launch else {
        return Err(OfflineReason::DaemonUnreachable);
    };
    let _guard = launch
        .reserve_start()
        .map_err(|error| {
            super::remote::journal::note("local", format_args!("launch lock failed: {error}"));
            OfflineReason::DaemonStartFailed
        })?
        .ok_or(OfflineReason::DaemonBusy)?;
    if !launch.program.is_file() {
        return Err(OfflineReason::DaemonMissing);
    }
    spawn_daemon(launch, &config.socket).map_err(|error| {
        super::remote::journal::note("local", format_args!("spawn failed: {error}"));
        OfflineReason::DaemonStartFailed
    })?;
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
    request_local_stop(socket, false).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn stop_local_for_quit(socket: &std::path::Path) -> Result<(), RpcError> {
    request_local_stop(socket, true).await
}

#[cfg(not(target_arch = "wasm32"))]
async fn request_local_stop(socket: &std::path::Path, require_ack: bool) -> Result<(), RpcError> {
    use s1_protocol::ops::DaemonStop;

    let stop = async {
        let mut conn = match connect_local(socket).await {
            Ok(conn) => conn,
            Err(TransportError::Io(error)) if !require_ack && endpoint_absent(&error) => {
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
            Err(error) if !require_ack && error.code == ErrorCode::StopUnsupported => Ok(()),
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
        joins_parts: false,
    };
    let request = Request::new::<Hello>("hello", &hello).map_err(RpcError::internal)?;
    greeted(exchange(conn, &request).await?, protocol, expected)
}

fn greeted(
    reply: Response,
    protocol: s1_protocol::ProtocolVersion,
    expected: Option<&str>,
) -> Result<s1_protocol::ops::HelloResult, RpcError> {
    let result = reply.decode::<Hello>()?;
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

pub(super) struct Opening {
    conn: Connection,
    asked: Vec<ThreadId>,
    early: VecDeque<ServerMessage>,
}

impl Opening {
    pub(super) fn new(conn: Connection) -> Self {
        Self {
            conn,
            asked: Vec::new(),
            early: VecDeque::new(),
        }
    }

    pub(super) async fn send(&mut self, request: &Request) -> Result<(), RpcError> {
        self.conn
            .send_json(request)
            .await
            .map_err(|_| ErrorCode::Disconnected.into())
    }

    pub(super) async fn subscribe(
        &mut self,
        thread: &ThreadId,
        after: Option<u64>,
    ) -> Result<(), RpcError> {
        self.asked.push(thread.clone());
        let request = Request {
            id: request_id(self.asked.len() as u64),
            op: ThreadSubscribe::NAME.to_owned(),
            params: serde_json::to_value(subscription(thread, after))
                .map_err(RpcError::internal)?,
        };
        self.send(&request).await
    }

    pub(super) async fn receive(&mut self, request: &Request) -> Result<Response, RpcError> {
        loop {
            let message = self
                .conn
                .recv_json()
                .await
                .map_err(|_| ErrorCode::Disconnected)?
                .ok_or(ErrorCode::Disconnected)?;
            match message {
                ServerMessage::Response(reply) if reply.id == request.id => return Ok(reply),
                other @ (ServerMessage::Response(_) | ServerMessage::Event(_)) => {
                    self.early.push_back(other)
                }
            }
        }
    }

    pub(super) async fn greet(
        &mut self,
        hello: &Request,
        expected: &str,
    ) -> Result<s1_protocol::ops::HelloResult, RpcError> {
        let reply = self.receive(hello).await?;
        greeted(reply, PROTOCOL_VERSION, Some(expected))
    }

    pub(super) fn wire(self) -> Wire {
        let mut wire = Wire::new(self.conn);
        for thread in self.asked {
            wire.pending.insert(wire.next, Pending::Subscribe(thread));
            wire.next += 1;
        }
        wire.early = self.early;
        wire
    }
}

fn request_id(serial: u64) -> String {
    format!("c_{serial}")
}

fn subscription(
    thread: &ThreadId,
    after_seq: Option<u64>,
) -> TimelineParams<ThreadSubscribeParams> {
    TimelineParams {
        read: ThreadSubscribeParams {
            thread_id: thread.clone(),
            after_seq,
        },
        compact_commands: true,
        coalesce_events: true,
        lead_outline: true,
        project_asks: true,
        project_cards: true,
        project_news: true,
    }
}

const OUTBOUND_QUEUE: usize = 256;

#[derive(Default)]
pub(super) enum Initial {
    #[default]
    Ask,
    Snapshot(Box<EnvSnapshot>, Option<Vec<ThreadId>>),
    Current(u64),
}

pub(super) struct Wire {
    outbound: mpsc::Sender<Outgoing>,
    queued: VecDeque<Outgoing>,
    early: VecDeque<ServerMessage>,
    inbound: mpsc::Receiver<ServerMessage>,
    tasks: [futures::future::AbortHandle; 2],
    pending: BTreeMap<u64, Pending>,
    next: u64,
    pub(super) pulse: Pulse,
    pub(super) initial: Initial,
    pub(super) env_seq: u64,
    pub(super) reached_online: bool,
    pub(super) online_since: Option<i64>,
    generation: Option<Arc<AtomicU64>>,
    presence: Option<Arc<Presence>>,
    pub(super) descriptor_changed: Arc<tokio::sync::Notify>,
    environment_name: Option<String>,
    pub(super) remote_status: Option<super::remote::Status>,
    pub(super) result_context: bool,
    handoff: bool,
    pub(super) forward_window: usize,
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Some(g) = &self.generation
            && self.reached_online
        {
            g.fetch_add(1, Ordering::AcqRel);
        }
        if let Some(presence) = &self.presence {
            presence.leave();
        }
        for task in &self.tasks {
            task.abort();
        }
        std::mem::take(&mut self.pending)
            .into_values()
            .for_each(drop);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn background(
    task: impl Future<Output = ()> + Send + 'static,
) -> futures::future::AbortHandle {
    let (handle, cancel) = futures::future::AbortHandle::new_pair();
    tokio::spawn(async move {
        let _ = futures::future::Abortable::new(task, cancel).await;
    });
    handle
}

#[cfg(target_arch = "wasm32")]
pub(super) fn background(task: impl Future<Output = ()> + 'static) -> futures::future::AbortHandle {
    let (handle, cancel) = futures::future::AbortHandle::new_pair();
    super::remote::web::spawn(Box::pin(async move {
        let _ = futures::future::Abortable::new(task, cancel).await;
    }));
    handle
}

impl Wire {
    pub(super) fn new(mut conn: Connection) -> Self {
        let pulse = Pulse::new(conn.traffic());
        let chunks = pulse.clone();
        let clock = Clock::start();
        let mut partial_since = None;
        conn.observe_partial_frames(move |bytes| {
            if bytes == 0 {
                partial_since = None;
                return;
            }
            let now = clock.now();
            if now - *partial_since.get_or_insert(now) < LONGEST_FRAME_MS {
                chunks.hear();
            }
        });
        let (mut writer, mut reader) = conn.split();
        let (tx, inbound) = mpsc::channel(128);
        let (pings, mut asked) = mpsc::unbounded_channel();
        let marked = pulse.clone();
        reader.observe_marks(move |mark| match mark {
            Mark::Ping(mark) => {
                marked.hear();
                let _leaving = pings.send(mark);
            }
            Mark::Pong(_) => (),
        });
        let seen = pulse.clone();
        let reading = background(async move {
            loop {
                match reader.recv_json::<ServerMessage>().await {
                    Ok(Some(message)) => {
                        seen.hear();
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
        let (outbound, mut requests) = mpsc::channel::<Outgoing>(16);
        let written = pulse.clone();
        let writing = background(async move {
            loop {
                let outgoing = tokio::select! {
                    Some(mark) = asked.recv() => {
                        if writer.answer(mark).await.is_err() {
                            break;
                        }
                        continue;
                    }
                    outgoing = requests.recv() => outgoing,
                };
                let Some(Outgoing {
                    serial,
                    request,
                    framed,
                }) = outgoing
                else {
                    break;
                };
                if writer.send_json(&request).await.is_err() {
                    break;
                }
                let end = written.framed(serial);
                if let Some(framed) = framed {
                    let _unwatched = framed.send(end);
                }
            }
        });
        Self {
            outbound,
            queued: VecDeque::new(),
            early: VecDeque::new(),
            inbound,
            tasks: [reading, writing],
            pending: BTreeMap::new(),
            next: 1,
            pulse,
            initial: Initial::default(),
            env_seq: 0,
            reached_online: false,
            online_since: None,
            descriptor_changed: Default::default(),
            environment_name: None,
            remote_status: None,
            result_context: false,
            handoff: false,
            forward_window: 0,
            generation: None,
            presence: None,
        }
    }

    fn send(
        &mut self,
        op: &str,
        params: Value,
        pending: Pending,
        framed: Option<oneshot::Sender<u64>>,
    ) {
        let serial = self.next;
        self.next += 1;
        self.queued.push_back(Outgoing {
            serial,
            request: Request {
                id: request_id(serial),
                op: op.to_owned(),
                params,
            },
            framed,
        });
        self.pending.insert(serial, pending);
    }

    fn send_op<O: Op>(&mut self, params: &O::Params, pending: Pending) -> bool {
        match serde_json::to_value(params) {
            Ok(value) => {
                self.send(O::NAME, value, pending, None);
                true
            }
            Err(_) => false,
        }
    }

    fn subscribe(&mut self, thread: ThreadId, after_seq: Option<u64>) -> bool {
        self.send_op::<Timeline<ThreadSubscribe>>(
            &subscription(&thread, after_seq),
            Pending::Subscribe(thread),
        )
    }

    fn subscribing(&self, thread: &ThreadId) -> bool {
        self.pending
            .values()
            .any(|pending| matches!(pending, Pending::Subscribe(asked) if asked == thread))
    }

    pub(super) async fn serve(
        &mut self,
        inbox: &mut SessionInbox,
        updates: &mpsc::Sender<Update>,
        watched: &mut Watched,
    ) -> Outcome {
        match std::mem::take(&mut self.initial) {
            Initial::Ask => {
                if !self.send_op::<EnvWatch>(&EnvWatch::LIVE, Pending::Env) {
                    return Outcome::Failed(OfflineReason::Disconnected);
                }
            }
            Initial::Snapshot(snapshot, removed) => {
                if !self.synchronized(snapshot, removed, updates).await {
                    return Outcome::Closed;
                }
            }
            Initial::Current(seq) => {
                self.env_seq = seq;
                if !self.arrived(updates).await {
                    return Outcome::Closed;
                }
            }
        }
        for (thread, after) in inbox.cursors(watched) {
            if !self.subscribing(&thread) && !self.subscribe(thread, after) {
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
                message = next_message(&mut self.early, &mut self.inbound) => {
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
                for pending in self.pending.values_mut() {
                    if matches!(pending, Pending::Subscribe(id) if *id == thread) {
                        *pending = Pending::Ignore;
                    }
                }
                self.send_op::<ThreadUnsubscribe>(&ThreadRef { thread_id: thread }, Pending::Ignore)
            }
            Command::Call {
                generation,
                op,
                params,
                reply,
                framed,
            } => {
                if self
                    .generation
                    .as_ref()
                    .is_some_and(|g| g.load(Ordering::Acquire) != generation)
                {
                    let _ = reply.send(Err(ErrorCode::Disconnected.into()));
                    return true;
                }
                if !self.result_context && requires_result_context(op, &params) {
                    let _ = reply.send(Err(ErrorCode::ResultContextUnsupported.into()));
                    return true;
                }
                self.send(op, params, Pending::Reply(reply), Some(framed));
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
                let serial = response
                    .id
                    .strip_prefix("c_")
                    .and_then(|serial| serial.parse().ok());
                let Some((serial, pending)) =
                    serial.and_then(|serial| Some((serial, self.pending.remove(&serial)?)))
                else {
                    return Ok(true);
                };
                self.pulse.answered(serial);
                self.on_response(pending, response, updates, watched).await
            }
            ServerMessage::Event(frame) => {
                if self.remote_status.is_some()
                    && frame.stream == StreamId::Env
                    && frame.seq > self.env_seq
                    && frame.event["type"] == "settings_changed"
                {
                    let name = frame.event["settings"]["environment_name"]
                        .as_str()
                        .unwrap_or_default();
                    if self.environment_name.as_deref() != Some(name) {
                        self.environment_name = Some(name.to_owned());
                        self.descriptor_changed.notify_one();
                    }
                }
                let seq = frame.seq;
                let cursor = match &frame.stream {
                    StreamId::Thread(thread) => watched.get_mut(thread),
                    StreamId::Env => {
                        self.env_seq = self.env_seq.max(seq);
                        None
                    }
                    StreamId::Terminal(_) | StreamId::Preview(_) | StreamId::ForwardPorts => None,
                };
                if !deliver(updates, Update::Event(frame)).await {
                    return Ok(false);
                }
                if let Some(slot) = cursor {
                    *slot = Some(slot.map_or(seq, |s| s.max(seq)));
                }
                Ok(true)
            }
        }
    }

    async fn synchronized(
        &mut self,
        snapshot: Box<EnvSnapshot>,
        removed: Option<Vec<ThreadId>>,
        updates: &mpsc::Sender<Update>,
    ) -> bool {
        self.env_seq = snapshot.env_seq;
        self.environment_name = Some(snapshot.settings.environment_name.clone());
        let state = match removed {
            Some(ids) => Update::Refresh(snapshot, ids),
            None => Update::Snapshot(snapshot),
        };
        deliver(updates, state).await && self.arrived(updates).await
    }

    async fn arrived(&mut self, updates: &mpsc::Sender<Update>) -> bool {
        if !self.reached_online {
            if let Some(g) = &self.generation {
                g.fetch_add(1, Ordering::AcqRel);
            }
            self.online_since = Some(super::remote::now());
            self.reached_online = true;
            if let Some(presence) = &self.presence {
                presence.arrive(
                    self.remote_status.as_ref(),
                    self.handoff,
                    self.forward_window,
                );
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
                Ok(self.synchronized(Box::new(snapshot), None, updates).await)
            }
            Pending::Subscribe(thread) => match response.decode::<ThreadSubscribe>() {
                Ok(subscription) => {
                    let seq = match &subscription {
                        ThreadSubscription::Snapshot { snapshot_seq, .. } => *snapshot_seq,
                        ThreadSubscription::Catchup { from_seq } => *from_seq,
                    };
                    let cursor = watched.get_mut(&thread);
                    if !deliver(updates, Update::Subscribed(thread, subscription)).await {
                        return Ok(false);
                    }
                    if let Some(slot) = cursor {
                        *slot = Some(seq);
                    }
                    Ok(true)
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

fn requires_result_context(op: &str, params: &Value) -> bool {
    use s1_protocol::ops::{MessageDispatch, MessageSend};
    matches!(op, MessageSend::NAME | MessageDispatch::NAME)
        && params["context"]["records"]
            .as_array()
            .is_some_and(|records| records.iter().any(|record| record["kind"] == "result"))
}

async fn next_message(
    early: &mut VecDeque<ServerMessage>,
    inbound: &mut mpsc::Receiver<ServerMessage>,
) -> Option<ServerMessage> {
    match early.pop_front() {
        Some(message) => Some(message),
        None => inbound.recv().await,
    }
}

async fn deliver(tx: &mpsc::Sender<Update>, update: Update) -> bool {
    tx.send(update).await.is_ok()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_read_ends_in_a_timeout_and_writes_keep_waiting() {
        use s1_protocol::ops::{GitDiffGet, GitRunStackedAction};
        assert_eq!(reply_deadline(GitDiffGet::NAME), Some(READ_DEADLINE));
        assert_eq!(reply_deadline(GitRunStackedAction::NAME), None);
        let silent = futures::future::pending::<Result<(), RpcError>>();
        let ended = within(reply_deadline(GitDiffGet::NAME), silent).await;
        assert_eq!(ended.unwrap_err().code, ErrorCode::RequestTimeout);
        let write = within(None, futures::future::pending::<Result<(), RpcError>>());
        tokio::pin!(write);
        tokio::time::advance(READ_DEADLINE * 4).await;
        assert!(futures::poll!(&mut write).is_pending());
    }

    #[tokio::test]
    async fn requests_lost_together_hear_of_it_in_the_order_they_were_made() {
        use futures::{FutureExt, StreamExt, stream::FuturesUnordered};
        let (client, _server) = tokio::io::duplex(4096);
        let mut wire = Wire::new(Connection::new(client));
        let mut waiting: FuturesUnordered<_> = (0..32)
            .map(|made| {
                let (reply, answer) = oneshot::channel();
                let op = s1_protocol::ops::ThreadUpdate::NAME;
                wire.send(op, Value::Null, Pending::Reply(reply), None);
                answer.map(move |answer| answer.is_err().then_some(made))
            })
            .collect();
        assert!(waiting.next().now_or_never().is_none());
        drop(wire);
        let told: Vec<_> = waiting.collect().await;
        assert_eq!(told, (0..32).map(Some).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn a_reconnected_legacy_host_never_receives_a_result_snapshot() {
        use s1_protocol::ops::{MessageDispatch, MessageSend};
        let (client, _server) = tokio::io::duplex(4096);
        let mut wire = Wire::new(Connection::new(client));
        let mut watched = Watched::new();
        for op in [MessageDispatch::NAME, MessageSend::NAME] {
            let (reply, response) = oneshot::channel();
            let (framed, _end) = oneshot::channel();
            let command = Command::Call {
                generation: 1,
                op,
                params: serde_json::json!({"context":{"records":[{"kind":"result"}]}}),
                reply,
                framed,
            };
            assert!(wire.on_command(command, &mut watched));
            assert!(wire.queued.is_empty());
            assert_eq!(
                response.await.unwrap().unwrap_err().code,
                ErrorCode::ResultContextUnsupported
            );
        }
        assert!(!requires_result_context(
            MessageDispatch::NAME,
            &serde_json::json!({
                "context":{"records":[{"kind":"terminal"}]}
            })
        ));
    }

    #[tokio::test]
    async fn changing_preferences_only_probes_the_host_when_its_name_changes() {
        use futures::FutureExt;
        use serde_json::json;

        let (client, _server) = tokio::io::duplex(4096);
        let mut wire = Wire::new(Connection::new(client));
        let saved: super::super::remote::Saved = serde_json::from_value(json!({
            "id":"fae55131-29bc-4927-b737-fff6dd256c77","label":"Host","paired_origin":"https://host.invalid",
            "token":"unit","routes":[{"id":"direct","origin":"https://host.invalid","network":"public"}]
        })).unwrap();
        wire.remote_status = Some(saved.status());
        let (updates, _seen) = mpsc::channel(10);
        let mut watched = Watched::new();
        let snapshot = serde_json::from_value(json!({
            "env_seq": 1, "projects": [], "threads": [], "permissions": [], "agents": [],
            "settings": {"environment_name":"Host"}
        }))
        .unwrap();
        assert!(wire.synchronized(snapshot, None, &updates).await);
        for (seq, name, expected) in [
            (2, "Host", false),
            (3, "New", true),
            (4, "New", false),
            (5, "", true),
        ] {
            let event = s1_protocol::EnvEvent::SettingsChanged {
                settings: Box::new(s1_protocol::settings::Settings {
                    environment_name: name.into(),
                    ..Default::default()
                }),
            };
            let frame = EventFrame::env(seq, &event);
            assert!(
                wire.on_message(ServerMessage::Event(frame), &updates, &mut watched)
                    .await
                    .unwrap()
            );
            assert_eq!(
                wire.descriptor_changed.notified().now_or_never().is_some(),
                expected,
                "sequence {seq}"
            );
        }
    }

    #[test]
    fn only_a_slow_request_is_noted_and_only_by_its_stages() {
        let mut course = Course::new(s1_protocol::ops::ThreadUpdate::NAME);
        assert_eq!(course.slow(999.0, None), None);
        assert_eq!(
            course.slow(3000.4, Some(ErrorCode::Disconnected)).unwrap(),
            "slow request op=thread.update written_ms=unknown took_ms=3000 outcome=disconnected"
        );
        course.written = Some(12.0);
        assert_eq!(
            course.slow(1500.0, None).unwrap(),
            "slow request op=thread.update written_ms=12 took_ms=1500 outcome=answered"
        );
    }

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

    #[tokio::test(start_paused = true)]
    async fn retry_skips_backoff_without_replacing_the_session() {
        let (handle, mut inbox) = channel();
        let now = Instant::now();
        handle.retry_local();
        assert!(wait(MAX_BACKOFF, &mut inbox, &mut Watched::new()).await);
        assert_eq!(Instant::now(), now);
    }

    #[tokio::test]
    async fn a_live_owner_without_a_socket_blocks_launch_until_it_releases_the_home() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("run")).unwrap();
        let owner =
            std::fs::File::create(home.path().join(s1_protocol::platform::DAEMON_LOCK)).unwrap();
        owner.try_lock().unwrap();
        let config = SessionConfig {
            socket: home.path().join("run/daemon.sock"),
            launch: Some(DaemonLaunch::new(
                home.path().join("missing"),
                home.path().into(),
            )),
            client_name: "test".into(),
            client_version: "test".into(),
        };
        assert_eq!(
            launch_and_connect(&config).await.err(),
            Some(OfflineReason::DaemonBusy)
        );
        drop(owner);
        assert_eq!(
            launch_and_connect(&config).await.err(),
            Some(OfflineReason::DaemonMissing)
        );
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn shutdown_interrupts_startup_and_releases_the_launch_lock() {
        let home = tempfile::tempdir().unwrap();
        let launch = DaemonLaunch::new("/usr/bin/true".into(), home.path().into());
        let config = SessionConfig {
            socket: home.path().join("s"),
            launch: Some(launch.clone()),
            client_name: "test".into(),
            client_version: "test".into(),
        };
        let (_handle, inbox) = channel();
        let (updates, _observed) = mpsc::channel(4);
        let (shutdown, signal) = oneshot::channel();
        let session = run_until(config, inbox, updates, async { signal.await.unwrap() });
        tokio::pin!(session);
        assert!(futures::poll!(&mut session).is_pending());
        assert!(launch.reserve_start().unwrap().is_none());
        shutdown.send(()).unwrap();
        assert!(futures::poll!(&mut session).is_ready());
        assert!(launch.reserve_start().unwrap().is_some());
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
        assert_eq!(
            stop_local_for_quit(&socket).await.unwrap_err().code,
            ErrorCode::Disconnected
        );
        let listener = s1_transport::LocalListener::bind(&socket).await.unwrap();
        for (strict, code, expected) in [
            (false, ErrorCode::StopUnsupported, Ok(())),
            (
                true,
                ErrorCode::StopUnsupported,
                Err(ErrorCode::StopUnsupported),
            ),
            (false, ErrorCode::UnknownOp, Err(ErrorCode::UnknownOp)),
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
            let ((), result) = tokio::join!(serve, request_local_stop(&socket, strict));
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

    #[tokio::test(start_paused = true)]
    async fn a_busy_host_does_not_settle_a_request_that_may_have_been_carried_out() {
        let (handle, mut inbox) = channel();
        let thread = ThreadRef {
            thread_id: ThreadId::from_raw("thr_a"),
        };
        for (lost, expected) in [
            (true, ErrorCode::Disconnected),
            (false, ErrorCode::ServerBusy),
        ] {
            let peer = async {
                for lost in lost.then_some(true).into_iter().chain([false]) {
                    let Some(Command::Call { reply, .. }) = inbox.rx.recv().await else {
                        panic!("expected a call");
                    };
                    if lost {
                        drop(reply);
                        inbox.presence.set(true);
                    } else {
                        let busy = RpcError::new(ErrorCode::ServerBusy).without_retry();
                        reply.send(Err(busy)).unwrap();
                    }
                }
            };
            let (sent, ()) =
                tokio::join!(handle.request_resilient::<ThreadUnsubscribe>(&thread), peer);
            assert_eq!(sent.unwrap_err().code, expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_command_probes_once_and_does_not_resend_on_the_same_socket() {
        let (handle, mut inbox) = remote_channel();
        inbox
            .generation
            .as_ref()
            .unwrap()
            .store(1, Ordering::Release);
        inbox.presence.set(true);
        let params = s1_protocol::ops::ThreadUpdateParams::new("thread".into());
        let peer = async {
            let Some(Command::Call { mut reply, .. }) = inbox.rx.recv().await else {
                panic!()
            };
            handle.slow_request().await;
            reply.closed().await;
            assert!(inbox.rx.try_recv().is_err());
        };
        let (result, ()) = tokio::join!(
            handle.request_resilient::<s1_protocol::ops::ThreadUpdate>(&params),
            peer
        );
        let error = result.unwrap_err();
        assert_eq!(error.code, ErrorCode::Disconnected);
        assert!(!error.allows_retry());
    }

    #[tokio::test]
    async fn reconnect_uses_the_applied_cursor_when_the_update_consumer_is_behind() {
        let (client, server) = tokio::io::duplex(8192);
        let mut server = Connection::new(server);
        let mut wire = Wire::new(Connection::new(client));
        let (handle, mut inbox) = channel();
        let thread = ThreadId::from_raw("thread");
        handle.watch(thread.clone(), Some(3));
        handle.applied(&thread, 5);
        let mut watched = Watched::from([(thread, Some(9))]);
        let (updates, _rx) = mpsc::channel(1);
        let peer = async {
            let first = server.recv_json::<Request>().await.unwrap().unwrap();
            assert_eq!(first.op, EnvSubscribe::NAME);
            let resume = server.recv_json::<Request>().await.unwrap().unwrap();
            assert_eq!(resume.params["after_seq"], 5);
        };
        tokio::select! {_=wire.serve(&mut inbox,&updates,&mut watched)=>panic!(),()=peer=>()}
    }

    #[tokio::test]
    async fn switching_back_to_a_chat_ignores_its_obsolete_subscription_reply() {
        let (client, _server) = tokio::io::duplex(4096);
        let mut wire = Wire::new(Connection::new(client));
        let mut watched = Watched::new();
        let (tx, mut rx) = mpsc::channel(4);
        let id = ThreadId::from_raw("returning");
        assert!(wire.on_command(Command::Watch(id.clone(), None), &mut watched));
        assert!(wire.on_command(Command::Unwatch(id.clone()), &mut watched));
        assert!(wire.on_command(Command::Watch(id.clone(), Some(10)), &mut watched));
        let obsolete = Response::failure(
            "c_1",
            RpcError::new(ErrorCode::Disconnected).without_retry(),
        );
        let result = wire
            .on_message(ServerMessage::Response(obsolete), &tx, &mut watched)
            .await;
        assert!(matches!(result, Ok(true)));
        assert_eq!(watched.get(&id), Some(&Some(10)));
        assert!(rx.try_recv().is_err());
        let current = Response::success("c_3", serde_json::json!({"mode":"catchup","from_seq":10}));
        let result = wire
            .on_message(ServerMessage::Response(current), &tx, &mut watched)
            .await;
        assert!(matches!(result, Ok(true)));
        assert!(
            matches!(rx.try_recv(), Ok(Update::Subscribed(thread, ThreadSubscription::Catchup { from_seq: 10 })) if thread==id)
        );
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
