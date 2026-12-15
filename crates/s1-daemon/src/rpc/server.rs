mod desktop;

#[cfg(test)]
pub(crate) use desktop::OPS as DESKTOP_OPS;

use std::collections::HashMap;
use std::sync::Arc;

use crate::sync::LockExt;

use s1_protocol::ids::ThreadId;
use s1_protocol::item::Item;
use s1_protocol::ops::{
    DaemonInfoGet, DaemonReleaseGet, DaemonRestart, DaemonStop, DaemonUpdate, Empty, EnvSubscribe,
    Hello, HistoryPage, TerminalAttach, TerminalDetach, ThreadHistory, ThreadSubscribe,
    ThreadSubscription, ThreadUnsubscribe, TurnSummary,
};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::{ErrorCode, RpcError};
use s1_transport::{Connection, ConnectionWriter, LocalListener, TransportError};
use tokio::sync::{Notify, broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::engine::Engine;
use crate::store::Store;

tokio::task_local! { pub(crate) static SETUP_OWNER: String; }

const SNAPSHOT_ITEMS: u32 = 50;
const REPLY_FLUSH_GRACE: std::time::Duration = std::time::Duration::from_millis(500);
static DETACHED: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(128);
const CATCHUP_LIMIT: u64 = 2000;
const CLIENT_BACKLOG: usize = 256;

#[cfg(test)]
pub(crate) const SESSION_OPS: &[&str] = &[
    s1_protocol::ops::EnvironmentDescribe::NAME,
    s1_protocol::ops::ConnectWait::NAME,
    s1_protocol::ops::ConnectProof::NAME,
    s1_protocol::ops::ConnectInstall::NAME,
    s1_protocol::ops::ConnectHost::NAME,
    s1_protocol::ops::PairIssue::NAME,
    s1_protocol::ops::AccessGet::NAME,
    s1_protocol::ops::ServeConfigure::NAME,
    s1_protocol::ops::NetworkAccessConfigure::NAME,
    s1_protocol::ops::PairRevoke::NAME,
    s1_protocol::ops::SessionRevoke::NAME,
    s1_protocol::ops::OtherSessionsRevoke::NAME,
    s1_protocol::ops::DevicesList::NAME,
    s1_protocol::ops::DeviceRevoke::NAME,
    EnvSubscribe::NAME,
    DaemonStop::NAME,
    ThreadSubscribe::NAME,
    ThreadUnsubscribe::NAME,
    TerminalAttach::NAME,
    TerminalDetach::NAME,
    ThreadHistory::NAME,
];

pub async fn serve(engine: Arc<Engine>, listener: LocalListener) {
    loop {
        match listener.accept().await {
            Ok(conn) => {
                let engine = engine.clone();
                tokio::spawn(async move { handle_connection(engine, conn).await });
            }
            Err(err) => {
                tracing::warn!("accept failed: {err}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Principal {
    LocalOwner,
    DebugWeb,
    PairedClient {
        grants: s1_protocol::remote::Grants,
        session: SessionRef,
    },
}

#[derive(Clone)]
pub struct SessionRef(Arc<std::sync::Mutex<String>>);

impl SessionRef {
    pub fn new(id: String) -> Self {
        Self(Arc::new(std::sync::Mutex::new(id)))
    }

    pub fn current(&self) -> String {
        self.0.locked().clone()
    }

    pub fn follow(&self, id: String) {
        *self.0.locked() = id;
    }
}

impl PartialEq for SessionRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SessionRef {}

impl Principal {
    fn kind(&self) -> &'static str {
        match self {
            Self::LocalOwner => "local",
            Self::DebugWeb => "debug-web",
            Self::PairedClient { .. } => "paired",
        }
    }
}

enum Ended {
    Session,
    Lagged,
    Daemon,
    Peer,
    Transport,
}

pub async fn handle_connection(engine: Arc<Engine>, conn: Connection) {
    handle_as(engine, conn, Principal::LocalOwner, std::future::pending()).await
}

pub async fn handle_as(
    engine: Arc<Engine>,
    conn: Connection,
    principal: Principal,
    invalid: impl Future<Output = ()>,
) {
    handle(engine, conn, principal, invalid, false).await;
}

pub(crate) async fn handle(
    engine: Arc<Engine>,
    conn: Connection,
    principal: Principal,
    invalid: impl Future<Output = ()>,
    maintenance: bool,
) {
    tokio::pin!(invalid);
    let (writer, mut reader) = conn.split();
    let (out, out_rx) = mpsc::channel::<ServerMessage>(128);
    let (handoffs, handoff_rx) = mpsc::channel::<(ServerMessage, AfterWrite)>(1);
    let mut writer_task = tokio::spawn(write_responses(engine.clone(), writer, out_rx, handoff_rx));
    let lagged = Arc::new(Notify::new());
    let mut closing = engine.closing();
    let mut client = Client {
        engine,
        out,
        handoffs,
        operations: Arc::new(tokio::sync::Semaphore::new(16)),
        backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        greeted: false,
        incompatible: false,
        maintenance,
        principal,
        desktop_owner: None,
        subscriptions: HashMap::new(),
        lagged: lagged.clone(),
    };
    let ended = loop {
        let received = tokio::select! {
            biased;
            _ = &mut invalid => break Ended::Session,
            _ = lagged.notified() => break Ended::Lagged,
            Ok(_) = closing.wait_for(|closed| *closed) => break Ended::Daemon,
            received = reader.recv_json::<Request>() => received,
        };
        match received {
            Ok(Some(request)) => {
                tokio::select! {
                    biased;
                    _ = &mut invalid => break Ended::Session,
                    _ = lagged.notified() => break Ended::Lagged,
                    () = client.on_request(request) => (),
                }
            }
            Ok(None) => break Ended::Peer,
            Err(TransportError::Json(err)) => {
                tracing::debug!("malformed request: {err}");
                continue;
            }
            Err(err) => {
                tracing::debug!("connection error: {err}");
                break Ended::Transport;
            }
        }
    };
    let peer = client.principal.kind();
    match ended {
        Ended::Lagged => {
            tracing::warn!(
                client = peer,
                "closing connection whose env subscription lagged"
            )
        }
        Ended::Session => tracing::info!(client = peer, "connection closed: session ended"),
        Ended::Transport => tracing::info!(client = peer, "connection closed: transport error"),
        Ended::Daemon | Ended::Peer => tracing::debug!(client = peer, "connection closed"),
    }
    for (_, task) in client.subscriptions.drain() {
        task.abort();
    }
    if let Some(owner) = client.desktop_owner {
        client.engine.unregister_desktop_update(owner);
    }
    drop(client);
    if tokio::time::timeout(REPLY_FLUSH_GRACE, &mut writer_task)
        .await
        .is_err()
    {
        writer_task.abort();
        let _ = writer_task.await;
    }
    drop(closing);
}

async fn write_responses(
    response_engine: Arc<Engine>,
    mut writer: ConnectionWriter,
    mut out_rx: mpsc::Receiver<ServerMessage>,
    mut handoff_rx: mpsc::Receiver<(ServerMessage, AfterWrite)>,
) {
    loop {
        tokio::select! {
            Some(message) = out_rx.recv() => {
                if writer.send_json(&message).await.is_err() {
                    break;
                }
            }
            Some((message, action)) = handoff_rx.recv() => {
                let result = writer.send_json(&message).await;
                match action {
                    AfterWrite::Update(id) => response_engine.update_response_written(id).await,
                    AfterWrite::Desktop(id) => if result.is_ok() {
                        response_engine.commit_desktop_update(id);
                    },
                    AfterWrite::Stop => if result.is_ok() && let Err(error) = response_engine.request_stop() {
                        tracing::error!(%error, "daemon stop failed after acknowledgement");
                    },
                }
                if result.is_err() {
                    break;
                }
            }
            else => break,
        }
    }
}

enum AfterWrite {
    Update(String),
    Desktop(s1_protocol::update::DesktopUpdateId),
    Stop,
}

struct Client {
    engine: Arc<Engine>,
    out: mpsc::Sender<ServerMessage>,
    operations: Arc<tokio::sync::Semaphore>,
    backlog: Arc<tokio::sync::Semaphore>,
    handoffs: mpsc::Sender<(ServerMessage, AfterWrite)>,
    greeted: bool,
    incompatible: bool,
    maintenance: bool,
    principal: Principal,
    desktop_owner: Option<uuid::Uuid>,
    subscriptions: HashMap<StreamId, JoinHandle<()>>,
    lagged: Arc<Notify>,
}

fn admit_operation(
    client: Arc<tokio::sync::Semaphore>,
    daemon: &tokio::sync::Semaphore,
) -> Option<(
    tokio::sync::OwnedSemaphorePermit,
    tokio::sync::SemaphorePermit<'_>,
)> {
    Some((client.try_acquire_owned().ok()?, daemon.try_acquire().ok()?))
}

fn response(id: &str, result: Result<serde_json::Value, RpcError>) -> ServerMessage {
    ServerMessage::Response(match result {
        Ok(value) => Response::success(id, value),
        Err(error) => Response::failure(id, error),
    })
}

fn page_turns(
    store: &Store,
    thread: &ThreadId,
    items: &[Item],
) -> Result<Vec<TurnSummary>, RpcError> {
    store.turns_for(thread, items).map_err(|error| {
        tracing::error!(%thread, %error, "reading turn summaries failed");
        if error.is_invalid_data() {
            RpcError::new(ErrorCode::Internal).without_retry()
        } else {
            error.into()
        }
    })
}

impl Client {
    fn track(&mut self, stream: StreamId, task: JoinHandle<()>) {
        if let Some(old) = self.subscriptions.insert(stream, task) {
            old.abort();
        }
    }

    fn untrack(&mut self, stream: &StreamId) {
        if let Some(task) = self.subscriptions.remove(stream) {
            task.abort();
        }
    }

    async fn reply(&self, id: &str, result: Result<serde_json::Value, RpcError>) {
        let _ = self.out.send(response(id, result)).await;
    }

    fn permits_op(&self, op: &str) -> bool {
        if op == Hello::NAME || self.greeted && !self.maintenance {
            return true;
        }
        if self.incompatible
            && matches!(self.principal, Principal::LocalOwner)
            && matches!(op, DaemonRestart::NAME | DaemonStop::NAME)
        {
            return true;
        }
        (self.incompatible || self.maintenance && self.greeted)
            && matches!(
                op,
                DaemonInfoGet::NAME | DaemonReleaseGet::NAME | DaemonUpdate::NAME
            )
    }

    async fn on_request(&mut self, request: Request) {
        if !self.permits_op(&request.op) {
            self.reply(
                &request.id,
                Err(RpcError::new(ErrorCode::HandshakeRequired)),
            )
            .await;
            return;
        }
        let redact = match &self.principal {
            Principal::LocalOwner | Principal::DebugWeb => false,
            Principal::PairedClient { grants, .. } => {
                if let Err(error) = crate::remote::permissions::authorize(grants, &request) {
                    self.reply(&request.id, Err(error)).await;
                    return;
                }
                !grants.contains(s1_protocol::remote::Scope::Providers)
            }
        };
        match request.op.as_str() {
            s1_protocol::ops::ConnectWait::NAME => self.wait_connect(request).await,
            s1_protocol::ops::ConnectProof::NAME
            | s1_protocol::ops::ConnectInstall::NAME
            | s1_protocol::ops::ConnectHost::NAME
            | s1_protocol::ops::PairIssue::NAME
            | s1_protocol::ops::AccessGet::NAME
            | s1_protocol::ops::NetworkAccessConfigure::NAME
            | s1_protocol::ops::ServeConfigure::NAME
            | s1_protocol::ops::PairRevoke::NAME
            | s1_protocol::ops::SessionRevoke::NAME
            | s1_protocol::ops::OtherSessionsRevoke::NAME
            | s1_protocol::ops::DevicesList::NAME
            | s1_protocol::ops::DeviceRevoke::NAME => {
                let result = match &self.principal {
                    Principal::LocalOwner => {
                        crate::remote::admin(&self.engine, &request, None).await
                    }
                    Principal::PairedClient { session, grants } => {
                        let session = session.current();
                        crate::remote::admin(&self.engine, &request, Some((&session, grants))).await
                    }
                    Principal::DebugWeb => Err(RpcError::new(ErrorCode::LocalOwnerRequired)),
                };
                self.reply(&request.id, result).await;
            }
            s1_protocol::ops::EnvironmentDescribe::NAME => {
                let result = request
                    .params::<s1_protocol::ops::EnvironmentDescribe>()
                    .and_then(|_| {
                        let origin = self.engine.remote.get().ok_or(ErrorCode::Disconnected)?;
                        serde_json::to_value(
                            origin
                                .descriptor(&self.engine)
                                .map_err(RpcError::internal)?,
                        )
                        .map_err(RpcError::internal)
                    });
                self.reply(&request.id, result).await;
            }
            s1_protocol::ops::DesktopUpdatePrepare::NAME => {
                self.prepare_desktop_update(request).await
            }
            op if desktop::OPS.contains(&op) => self.desktop_update(request).await,
            DaemonStop::NAME => self.stop(&request).await,
            Hello::NAME => self.hello(&request).await,
            EnvSubscribe::NAME => self.subscribe_env(&request, redact).await,
            s1_protocol::ops::SettingsGet::NAME | s1_protocol::ops::SettingsUpdate::NAME
                if redact =>
            {
                let settings = self.engine.handle(&request).await.and_then(|value| {
                    let mut settings = serde_json::from_value(value).map_err(RpcError::internal)?;
                    crate::remote::permissions::redact(&mut settings);
                    serde_json::to_value(settings).map_err(RpcError::internal)
                });
                self.reply(&request.id, settings).await;
            }
            ThreadSubscribe::NAME => self.subscribe_thread(&request).await,
            ThreadUnsubscribe::NAME => {
                let result = request.params::<ThreadUnsubscribe>().map(|p| {
                    self.untrack(&StreamId::Thread(p.thread_id));
                    serde_json::json!(Empty {})
                });
                self.reply(&request.id, result).await;
            }
            TerminalAttach::NAME => self.terminal_attach(&request).await,
            TerminalDetach::NAME => {
                let result = request.params::<TerminalDetach>().map(|p| {
                    self.untrack(&StreamId::Terminal(p.terminal_id));
                    serde_json::json!(Empty {})
                });
                self.reply(&request.id, result).await;
            }
            ThreadHistory::NAME => self.thread_history(&request).await,
            op if crate::rpc::dispatch::is_detached(op) => self.detach(request).await,
            _ => {
                let result = self.engine.handle(&request).await;
                self.reply(&request.id, result).await;
            }
        }
    }

    async fn stop(&self, request: &Request) {
        let allowed = request.params::<DaemonStop>().and_then(|_| {
            if self.principal != Principal::LocalOwner {
                return Err(ErrorCode::LocalOwnerRequired.into());
            }
            self.engine
                .stop_unavailable()
                .map_or(Ok(()), |code| Err(code.into()))
        });
        if let Err(error) = allowed {
            self.reply(&request.id, Err(error)).await;
            return;
        }
        let reply = response(&request.id, Ok(serde_json::json!(Empty {})));
        if self.handoffs.try_send((reply, AfterWrite::Stop)).is_err() {
            self.lagged.notify_one();
        }
    }

    async fn terminal_attach(&mut self, request: &Request) {
        let attached = request.params::<TerminalAttach>().and_then(|p| {
            let (attachment, forward) =
                self.engine
                    .terminals()
                    .attach(&p.terminal_id, p.after, self.out.clone())?;
            let value = serde_json::to_value(attachment).map_err(RpcError::internal)?;
            Ok((value, StreamId::Terminal(p.terminal_id), forward))
        });
        match attached {
            Ok((value, stream, forward)) => {
                self.reply(&request.id, Ok(value)).await;
                self.track(stream, tokio::spawn(forward));
            }
            Err(err) => self.reply(&request.id, Err(err)).await,
        }
    }

    async fn thread_history(&self, request: &Request) {
        let result = request.params::<ThreadHistory>().and_then(|p| {
            let store = self.engine.store();
            let (items, has_more) =
                store.history(&p.thread_id, &p.before_item, p.limit.min(200))?;
            let turns = page_turns(store, &p.thread_id, &items)?;
            serde_json::to_value(HistoryPage {
                items,
                turns,
                has_more,
            })
            .map_err(RpcError::internal)
        });
        self.reply(&request.id, result).await;
    }

    async fn wait_connect(&self, request: Request) {
        if self.principal == Principal::DebugWeb {
            self.reply(&request.id, Err(ErrorCode::LocalOwnerRequired.into()))
                .await;
            return;
        }
        let out = self.out.clone();
        let engine = self.engine.clone();
        let Some(permits) = admit_operation(self.operations.clone(), &DETACHED) else {
            self.reply(&request.id, Err(ErrorCode::Disconnected.into()))
                .await;
            return;
        };
        tokio::spawn(async move {
            let _permits = permits;
            let wait = async {
                let previous = request.params::<s1_protocol::ops::ConnectWait>()?;
                let origin = engine.remote.get().ok_or(ErrorCode::Disconnected)?;
                origin.wait_connect(&engine, &previous).await?;
                Ok(serde_json::json!({}))
            };
            tokio::select! {_=out.closed()=>(),result=wait=>{let _=out.send(response(&request.id,result)).await;}}
        });
    }

    async fn detach(&self, request: Request) {
        let owner = match &self.principal {
            Principal::PairedClient { session, .. } => format!("paired/{}", session.current()),
            Principal::LocalOwner => "local".to_owned(),
            Principal::DebugWeb => "debug-web".to_owned(),
        };
        let Ok(queued) = self.backlog.clone().try_acquire_owned() else {
            tracing::warn!(op = %request.op, "refusing a request beyond the client backlog");
            self.reply(&request.id, Err(ErrorCode::Disconnected.into()))
                .await;
            return;
        };
        let engine = self.engine.clone();
        let out = self.out.downgrade();
        let handoffs = self.handoffs.downgrade();
        let operations = self.operations.clone();
        tokio::spawn(async move {
            let _queued = queued;
            let Ok(_client) = operations.acquire_owned().await else {
                return;
            };
            let Ok(_daemon) = DETACHED.acquire().await else {
                return;
            };
            if out.strong_count() == 0 {
                return;
            }
            let result = SETUP_OWNER.scope(owner, engine.handle(&request)).await;
            let update_id = (request.op == DaemonUpdate::NAME)
                .then(|| {
                    result
                        .as_ref()
                        .ok()?
                        .get("update_id")?
                        .as_str()
                        .map(str::to_owned)
                })
                .flatten();
            let response = response(&request.id, result);
            if let Some(id) = update_id {
                if let Some(handoffs) = handoffs.upgrade() {
                    let _ = handoffs.send((response, AfterWrite::Update(id))).await;
                }
            } else if let Some(out) = out.upgrade() {
                let _ = out.send(response).await;
            }
        });
    }

    async fn hello(&mut self, request: &Request) {
        use s1_protocol::{PROTOCOL_VERSION, remote::Scope, update::ProtocolMismatchData};
        let restrict = |update: &mut s1_protocol::update::UpdateCapabilities| {
            if let Principal::PairedClient { grants, .. } = &self.principal {
                update.agent_update_denied = !grants.contains(Scope::Providers);
                update.daemon_update_denied = !grants.contains(Scope::Maintain);
            }
        };
        let result = request
            .params::<Hello>()
            .and_then(|p| self.engine.hello(p))
            .map_err(|error| {
                if error.code != ErrorCode::ProtocolMismatch {
                    return error;
                }
                let mut update = self.engine.update_capabilities();
                restrict(&mut update);
                ProtocolMismatchData {
                    daemon_version: s1_protocol::update::VERSION.to_owned(),
                    protocol_version: PROTOCOL_VERSION,
                    update,
                }
                .add_to_error(error)
                .unwrap_or_else(RpcError::internal)
            })
            .and_then(|mut hello| {
                if let Principal::PairedClient { grants, .. } = &self.principal {
                    hello.settings_write = grants.contains(Scope::Settings);
                    if let Some(access) = &mut hello.forge_access {
                        access.manage_links = grants.contains(Scope::Operate);
                        access.source_control = grants.contains(Scope::SourceControl);
                    }
                }
                restrict(&mut hello.update);
                serde_json::to_value(hello).map_err(RpcError::internal)
            });
        self.greeted = result.is_ok();
        self.incompatible = result
            .as_ref()
            .is_err_and(|error| error.code == ErrorCode::ProtocolMismatch);
        self.reply(&request.id, result).await;
    }

    async fn subscribe_env(&mut self, request: &Request, redact: bool) {
        let mut live = self.engine.hub().subscribe_env();
        let env_seq = self.engine.hub().env_seq();
        let mut snapshot = match self.engine.env_snapshot(env_seq).await {
            Ok(snapshot) => snapshot,
            Err(err) => return self.reply(&request.id, Err(err)).await,
        };
        if redact {
            crate::remote::permissions::redact(&mut snapshot.settings);
        }
        self.reply(
            &request.id,
            serde_json::to_value(snapshot).map_err(RpcError::internal),
        )
        .await;
        let out = self.out.clone();
        let lagged = self.lagged.clone();
        let task = tokio::spawn(async move {
            loop {
                match live.recv().await {
                    Ok(mut frame) if frame.seq > env_seq => {
                        if redact {
                            let Some(event) = frame.env_event() else {
                                lagged.notify_one();
                                break;
                            };
                            if let s1_protocol::EnvEvent::SettingsChanged { mut settings } = event {
                                crate::remote::permissions::redact(&mut settings);
                                frame = EventFrame::env(
                                    frame.seq,
                                    &s1_protocol::EnvEvent::SettingsChanged { settings },
                                );
                            }
                        }
                        if out.send(ServerMessage::Event(frame)).await.is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("env subscriber lagged by {n}");
                        lagged.notify_one();
                        break;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        self.track(StreamId::Env, task);
    }

    async fn subscribe_thread(&mut self, request: &Request) {
        let params = match request.params::<ThreadSubscribe>() {
            Ok(p) => p,
            Err(err) => return self.reply(&request.id, Err(err)).await,
        };
        let store = self.engine.store().clone();
        let thread = match store.thread(&params.thread_id) {
            Ok(t) => t,
            Err(err) => return self.reply(&request.id, Err(err.into())).await,
        };
        let live = self.engine.hub().subscribe_thread(&thread.thread_id);
        let catchup = params.after_seq.filter(|after| {
            thread.worktree_setup.is_none()
                && store
                    .can_catch_up(&thread.thread_id, *after, CATCHUP_LIMIT)
                    .unwrap_or_else(|error| {
                        tracing::warn!(thread = %thread.thread_id, %error, "checking replay size failed");
                        false
                    })
        });
        let (result, cursor, replay) = match catchup {
            Some(after) => (
                Ok(ThreadSubscription::Catchup { from_seq: after }),
                after,
                true,
            ),
            None => match store.snapshot(&thread.thread_id, SNAPSHOT_ITEMS) {
                Ok((snapshot_seq, items, has_more)) => {
                    let turns = match page_turns(&store, &thread.thread_id, &items) {
                        Ok(turns) => turns,
                        Err(error) => return self.reply(&request.id, Err(error)).await,
                    };
                    let result = store
                        .git_progress_through(&thread.thread_id, snapshot_seq)
                        .map(|git_action_progress| ThreadSubscription::Snapshot {
                            snapshot_seq,
                            items,
                            turns,
                            has_more,
                            git_action_progress,
                        })
                        .map_err(RpcError::from);
                    (result, snapshot_seq, false)
                }
                Err(err) => (Err(RpcError::from(err)), 0, false),
            },
        };
        let ok = result.is_ok();
        self.reply(
            &request.id,
            result.and_then(|r| serde_json::to_value(r).map_err(RpcError::internal)),
        )
        .await;
        if !ok {
            return;
        }
        let out = self.out.clone();
        let thread_id = thread.thread_id.clone();
        let shared = self.engine.runtime_shared().clone();
        let id = thread_id.clone();
        let task = tokio::spawn(async move {
            let forwarding = forward_thread(store, id.clone(), live, cursor, replay, out);
            tokio::pin!(forwarding);
            tokio::select! {
                () = &mut forwarding => {}
                () = crate::git::head_watch::watch_thread(&shared, &id) => forwarding.await,
            }
        });
        self.track(StreamId::Thread(thread_id), task);
    }
}

async fn forward_thread(
    store: Arc<Store>,
    thread: ThreadId,
    mut live: broadcast::Receiver<EventFrame>,
    mut cursor: u64,
    replay: bool,
    out: mpsc::Sender<ServerMessage>,
) {
    if replay && !send_stored(&store, &thread, &mut cursor, &out).await {
        return;
    }
    loop {
        match live.recv().await {
            Ok(frame) if frame.seq > cursor.saturating_add(1) => {
                if !send_stored(&store, &thread, &mut cursor, &out).await {
                    return;
                }
            }
            Ok(frame) if frame.seq > cursor => {
                cursor = frame.seq;
                if out.send(ServerMessage::Event(frame)).await.is_err() {
                    return;
                }
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {
                if !send_stored(&store, &thread, &mut cursor, &out).await {
                    return;
                }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn send_stored(
    store: &Store,
    thread: &ThreadId,
    cursor: &mut u64,
    out: &mpsc::Sender<ServerMessage>,
) -> bool {
    loop {
        let batch = match store.events_after(thread, *cursor, 500) {
            Ok(batch) => batch,
            Err(err) => {
                tracing::error!("catch-up read failed: {err}");
                return false;
            }
        };
        if batch.is_empty() {
            return true;
        }
        for (seq, event) in batch {
            *cursor = seq;
            if out
                .send(ServerMessage::Event(EventFrame::thread(
                    thread.clone(),
                    seq,
                    &event,
                )))
                .await
                .is_err()
            {
                return false;
            }
        }
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    #[test]
    fn detached_operations_release_both_budgets_on_rejection_and_completion() {
        let client = Arc::new(tokio::sync::Semaphore::new(2));
        let global = tokio::sync::Semaphore::new(1);
        let running = admit_operation(client.clone(), &global).unwrap();
        assert!(admit_operation(client.clone(), &global).is_none());
        assert_eq!(client.available_permits(), 1);
        drop(running);
        assert_eq!(client.available_permits(), 2);
        assert_eq!(global.available_permits(), 1);
    }
}
