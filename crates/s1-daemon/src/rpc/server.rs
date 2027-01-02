mod desktop;
mod preview;
pub(crate) mod timeline;

use timeline::{ThreadFollow, ThreadOutput, forward_thread, open_thread};

use super::outbox::{AfterWrite, Bulk, Flow, Lines, Outbox, StreamPacket};

#[cfg(test)]
pub(crate) use desktop::OPS as DESKTOP_OPS;

use std::collections::HashMap;
use std::sync::Arc;

use crate::sync::LockExt;

use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    AssetCover, DaemonInfoGet, DaemonReleaseGet, DaemonRestart, DaemonStop, DaemonUpdate, Empty,
    EnvSubscribe, Hello, HistoryPage, TerminalAttach, TerminalDetach, ThreadHistory,
    ThreadSubscribe, ThreadUnsubscribe,
};
use s1_protocol::ops::{EditReceipt, EnvEdit, EnvSync, ProjectUpdate, SettingsUpdate, Timeline};
use s1_protocol::ops::{
    ForwardClose, ForwardOpen, ForwardRead, ForwardSubscribe, ForwardUnsubscribe, ForwardWrite,
    PreviewSubscribe, PreviewUnsubscribe,
};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::{ErrorCode, RpcError};
use s1_transport::{Connection, ConnectionWriter, LocalListener, Mark, TransportError};
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::engine::Engine;
use crate::store::Store;

tokio::task_local! { pub(crate) static SETUP_OWNER: String; }
tokio::task_local! { pub(crate) static TERMINAL_VIEWER: uuid::Uuid; }

const REPLY_FLUSH_GRACE: std::time::Duration = std::time::Duration::from_millis(500);
const DETACHED_LIMIT: usize = 128;
static DETACHED: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(DETACHED_LIMIT);
const CLIENT_BACKLOG: usize = 256;
static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
static OPENINGS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(16);
static HISTORY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(16);
static COVERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
static INTERACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(64);

#[derive(Default)]
struct SendOrder(HashMap<StreamId, oneshot::Receiver<()>>);

impl SendOrder {
    fn reserve(
        &mut self,
        request: &Request,
    ) -> Option<impl Future<Output = Option<oneshot::Sender<()>>> + use<>> {
        let id = |field: &str| request.params.get(field)?.as_str();
        let thread = |field| id(field).map(|id| StreamId::Thread(ThreadId::from_raw(id)));
        let (stream, holds) = match request.op.as_str() {
            s1_protocol::ops::MessageSend::NAME
            | s1_protocol::ops::MessageDispatch::NAME
            | s1_protocol::ops::CheckpointRollback::NAME
            | s1_protocol::ops::SideDiscard::NAME
            | s1_protocol::ops::ThreadUpdate::NAME => (thread("thread_id")?, true),
            s1_protocol::ops::ThreadFork::NAME | s1_protocol::ops::SideLaunch::NAME => {
                (thread("parent_thread_id")?, false)
            }
            s1_protocol::ops::TerminalWrite::NAME | s1_protocol::ops::TerminalResize::NAME => {
                let id = s1_protocol::ids::TerminalId::from_raw(id("terminal_id")?);
                (StreamId::Terminal(id), true)
            }
            _unordered => return None,
        };
        self.0
            .retain(|_, end| matches!(end.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
        let (release, wait) = oneshot::channel();
        let previous = self.0.insert(stream, wait);
        Some(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            holds.then_some(release)
        })
    }
}

const ADMINISTRATION: &[&str] = &[
    s1_protocol::ops::ConnectProof::NAME,
    s1_protocol::ops::ConnectInstall::NAME,
    s1_protocol::ops::ConnectHost::NAME,
    s1_protocol::ops::PairIssue::NAME,
    s1_protocol::ops::ComputerInvite::NAME,
    s1_protocol::ops::ComputerClaim::NAME,
    s1_protocol::ops::ComputerFinish::NAME,
    s1_protocol::ops::AccessGet::NAME,
    s1_protocol::ops::NetworkAccessConfigure::NAME,
    s1_protocol::ops::TailnetAccessConfigure::NAME,
    s1_protocol::ops::ServeConfigure::NAME,
    s1_protocol::ops::PairRevoke::NAME,
    s1_protocol::ops::SessionRevoke::NAME,
    s1_protocol::ops::OtherSessionsRevoke::NAME,
    s1_protocol::ops::DevicesList::NAME,
    s1_protocol::ops::DeviceRevoke::NAME,
    s1_protocol::ops::DeviceAccessSet::NAME,
    s1_protocol::ops::SharingConfigure::NAME,
    s1_protocol::ops::DeviceLeave::NAME,
];

#[cfg(test)]
pub(crate) const SESSION_OPS: &[&str] = &[
    s1_protocol::ops::EnvironmentDescribe::NAME,
    s1_protocol::ops::RemoteEcho::NAME,
    s1_protocol::ops::ConnectWait::NAME,
    s1_protocol::ops::ConnectProof::NAME,
    s1_protocol::ops::ConnectInstall::NAME,
    s1_protocol::ops::ConnectHost::NAME,
    s1_protocol::ops::PeerCreate::NAME,
    s1_protocol::ops::PeerList::NAME,
    s1_protocol::ops::PeerHandoff::NAME,
    s1_protocol::ops::PeerHandoffOptions::NAME,
    s1_protocol::ops::PeerAnswer::NAME,
    s1_protocol::ops::PeerRead::NAME,
    s1_protocol::ops::PeerNames::NAME,
    s1_protocol::ops::PeerClose::NAME,
    s1_protocol::ops::PeerPair::NAME,
    s1_protocol::ops::PeerIssue::NAME,
    s1_protocol::ops::PeerRemove::NAME,
    s1_protocol::ops::PairIssue::NAME,
    s1_protocol::ops::ComputerInvite::NAME,
    s1_protocol::ops::ComputerClaim::NAME,
    s1_protocol::ops::ComputerWait::NAME,
    s1_protocol::ops::ComputerRespond::NAME,
    s1_protocol::ops::ComputerFinish::NAME,
    s1_protocol::ops::AccessGet::NAME,
    s1_protocol::ops::ServeConfigure::NAME,
    s1_protocol::ops::NetworkAccessConfigure::NAME,
    s1_protocol::ops::TailnetAccessConfigure::NAME,
    s1_protocol::ops::PairRevoke::NAME,
    s1_protocol::ops::SessionRevoke::NAME,
    s1_protocol::ops::OtherSessionsRevoke::NAME,
    s1_protocol::ops::DevicesList::NAME,
    s1_protocol::ops::DeviceRevoke::NAME,
    s1_protocol::ops::DeviceAccessSet::NAME,
    s1_protocol::ops::SharingConfigure::NAME,
    s1_protocol::ops::DeviceLeave::NAME,
    EnvSubscribe::NAME,
    EnvSync::NAME,
    DaemonStop::NAME,
    ThreadSubscribe::NAME,
    ThreadUnsubscribe::NAME,
    TerminalAttach::NAME,
    TerminalDetach::NAME,
    ForwardOpen::NAME,
    ForwardRead::NAME,
    ForwardWrite::NAME,
    ForwardClose::NAME,
    ForwardSubscribe::NAME,
    ForwardUnsubscribe::NAME,
    PreviewSubscribe::NAME,
    PreviewUnsubscribe::NAME,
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

pub(crate) fn operations_in_flight() -> bool {
    DETACHED.available_permits() < DETACHED_LIMIT
}

pub async fn handle_connection(engine: Arc<Engine>, conn: Connection) {
    let _attached = engine.local_clients.attach();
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
    let mut closing = engine.closing();
    let (mut client, mut writer_task) = start_client(engine, principal, maintenance, writer);
    let flow = client.flow.clone();
    reader.observe_marks(move |mark| match mark {
        Mark::Pong(mark) => flow.answered(mark),
        Mark::Ping(_) => (),
    });
    let lagged = client.lagged.clone();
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
                "closing a connection that fell too far behind"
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

fn start_client(
    engine: Arc<Engine>,
    principal: Principal,
    maintenance: bool,
    writer: ConnectionWriter,
) -> (Client, JoinHandle<()>) {
    let (out, out_rx) = mpsc::channel::<StreamPacket>(128);
    let (control, control_rx) = mpsc::channel(64);
    let (bulk, bulk_rx) = mpsc::channel(16);
    let (handoffs, handoff_rx) = mpsc::channel(1);
    let flow = Arc::new(Flow::new());
    let lines = Lines {
        control: control_rx,
        handoffs: handoff_rx,
        out: out_rx,
        bulk: bulk_rx,
    };
    let writer_task = tokio::spawn(Outbox::new(writer, flow.clone()).run(engine.clone(), lines));
    let lagged = Arc::new(Notify::new());
    let client = Client {
        forwards: preview::Forwards::default(),
        engine,
        out,
        handoffs,
        control,
        bulk: Arc::new(Bulk::new(bulk, flow.clone())),
        flow,
        order: SendOrder::default(),
        reads: Arc::new(tokio::sync::Semaphore::new(4)),
        read_backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        openings: Arc::new(tokio::sync::Semaphore::new(2)),
        covers: Arc::new(tokio::sync::Semaphore::new(3)),
        cover_backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        history: Arc::new(tokio::sync::Semaphore::new(2)),
        history_backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        interactive: Arc::new(tokio::sync::Semaphore::new(8)),
        interactive_backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        operations: Arc::new(tokio::sync::Semaphore::new(16)),
        backlog: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        late_replies: Arc::new(tokio::sync::Semaphore::new(CLIENT_BACKLOG)),
        greeted: false,
        incompatible: false,
        maintenance,
        principal,
        desktop_owner: None,
        computer_invites: None,
        terminal_viewer: Default::default(),
        subscriptions: HashMap::new(),
        lagged,
    };
    (client, writer_task)
}

struct Client {
    forwards: preview::Forwards,
    bulk: Arc<Bulk>,
    flow: Arc<Flow>,
    engine: Arc<Engine>,
    out: mpsc::Sender<StreamPacket>,
    control: mpsc::Sender<ServerMessage>,
    order: SendOrder,
    reads: Arc<tokio::sync::Semaphore>,
    read_backlog: Arc<tokio::sync::Semaphore>,
    openings: Arc<tokio::sync::Semaphore>,
    covers: Arc<tokio::sync::Semaphore>,
    cover_backlog: Arc<tokio::sync::Semaphore>,
    history: Arc<tokio::sync::Semaphore>,
    history_backlog: Arc<tokio::sync::Semaphore>,
    interactive: Arc<tokio::sync::Semaphore>,
    interactive_backlog: Arc<tokio::sync::Semaphore>,
    operations: Arc<tokio::sync::Semaphore>,
    backlog: Arc<tokio::sync::Semaphore>,
    late_replies: Arc<tokio::sync::Semaphore>,
    handoffs: mpsc::Sender<(ServerMessage, AfterWrite)>,
    greeted: bool,
    incompatible: bool,
    maintenance: bool,
    principal: Principal,
    desktop_owner: Option<uuid::Uuid>,
    computer_invites: Option<crate::remote::computers::Issuer>,
    terminal_viewer: crate::workbench::terminal::Viewer,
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

fn page_error(thread: &ThreadId, error: crate::store::StoreError) -> RpcError {
    if error.is_invalid_data() {
        tracing::error!(%thread, %error, "invalid timeline data");
        RpcError::new(ErrorCode::Internal).without_retry()
    } else {
        error.into()
    }
}

fn history_page(store: &Store, request: &Request) -> Result<serde_json::Value, RpcError> {
    let params = request.params::<Timeline<ThreadHistory>>()?;
    serde_json::to_value(history_for(store, params)?).map_err(RpcError::internal)
}

pub(crate) fn history_for(
    store: &Store,
    params: s1_protocol::ops::TimelineParams<s1_protocol::ops::ThreadHistoryParams>,
) -> Result<HistoryPage, RpcError> {
    let reads = timeline::Reads::from(&params);
    let p = params.read;
    store
        .read_timeline(|reader| {
            let (items, has_more) = if params.lead_outline && reader.is_lead(&p.thread_id)? {
                reader.lead_history(&p.thread_id, &p.before_item)?
            } else {
                reader.history_page(
                    &p.thread_id,
                    &p.before_item,
                    p.limit.min(200),
                    params.compact_commands,
                )?
            };
            let items = reads.only(items);
            let turns = reader.turns_for(&p.thread_id, &items)?;
            Ok(HistoryPage {
                items,
                turns,
                has_more,
            })
        })
        .map_err(|error| page_error(&p.thread_id, error))
}

impl Client {
    fn track(&mut self, stream: StreamId, task: JoinHandle<()>) {
        self.subscriptions
            .retain(|_, running| !running.is_finished());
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
        self.enqueue(&self.control, response(id, result));
    }

    async fn refuse_busy(&self, id: &str) {
        let error = if self.flow.splits() {
            RpcError::new(ErrorCode::ServerBusy).without_retry()
        } else {
            ErrorCode::Disconnected.into()
        };
        self.reply(id, Err(error)).await;
    }

    fn stream(
        &mut self,
        stream: StreamId,
        reply: ServerMessage,
        events: impl Future<Output = ()> + Send + 'static,
    ) {
        let opened = self.enqueue(&self.out, StreamPacket::Opening(stream.clone(), reply));
        let forward = async move {
            if opened.await.is_ok() {
                events.await;
            }
        };
        self.track(stream, tokio::spawn(forward));
    }

    fn enqueue<T: Send + 'static>(
        &self,
        line: &mpsc::Sender<T>,
        message: T,
    ) -> oneshot::Receiver<()> {
        let (queued, done) = oneshot::channel();
        match line.try_send(message) {
            Ok(()) => {
                let _ = queued.send(());
            }
            Err(mpsc::error::TrySendError::Full(message)) => {
                let Ok(place) = self.late_replies.clone().try_acquire_owned() else {
                    self.lagged.notify_one();
                    return done;
                };
                let line = line.clone();
                tokio::spawn(async move {
                    if line.send(message).await.is_ok() {
                        let _ = queued.send(());
                    }
                    drop(place);
                });
            }
            Err(mpsc::error::TrySendError::Closed(_)) => (),
        }
        done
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

    fn authorize_request(&self, request: &Request) -> Result<bool, RpcError> {
        if !self.permits_op(&request.op) {
            return Err(ErrorCode::HandshakeRequired.into());
        }
        match &self.principal {
            Principal::LocalOwner | Principal::DebugWeb => Ok(false),
            Principal::PairedClient { grants, .. } => {
                crate::remote::permissions::authorize(grants, request)?;
                Ok(!grants.contains(s1_protocol::remote::Scope::Providers))
            }
        }
    }

    async fn on_request(&mut self, request: Request) {
        let redact = match self.authorize_request(&request) {
            Ok(redact) => redact,
            Err(error) => {
                self.reply(&request.id, Err(error)).await;
                return;
            }
        };
        match request.op.as_str() {
            name if name == s1_protocol::ops::ConnectWait::NAME
                || name == s1_protocol::ops::ComputerWait::NAME
                || name == s1_protocol::ops::ComputerRespond::NAME
                || crate::remote::peer::handles_rpc(name) =>
            {
                self.wait_remote(request).await
            }
            name if ADMINISTRATION.contains(&name) => self.administer(&request).await,
            s1_protocol::ops::EnvironmentDescribe::NAME => {
                let result = self.describe(&request);
                self.reply(&request.id, result).await;
            }
            s1_protocol::ops::RemoteEcho::NAME => {
                let result = request
                    .params::<s1_protocol::ops::RemoteEcho>()
                    .map(|_| serde_json::json!(Empty {}));
                self.reply(&request.id, result).await;
            }
            s1_protocol::ops::DesktopUpdatePrepare::NAME => {
                self.prepare_desktop_update(request).await
            }
            op if desktop::OPS.contains(&op) => self.desktop_update(request).await,
            DaemonStop::NAME => self.stop(&request).await,
            Hello::NAME => self.hello(&request).await,
            EnvSubscribe::NAME | EnvSync::NAME => self.subscribe_env(&request, redact).await,
            SettingsUpdate::NAME | ProjectUpdate::NAME
                if request.params["receipt_only"] == true =>
            {
                let result = self.edit_receipt(&request).await;
                self.reply(&request.id, result).await;
            }
            s1_protocol::ops::SettingsGet::NAME | SettingsUpdate::NAME if redact => {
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
            ForwardOpen::NAME
            | ForwardRead::NAME
            | ForwardWrite::NAME
            | ForwardClose::NAME
            | ForwardSubscribe::NAME
            | ForwardUnsubscribe::NAME
            | PreviewSubscribe::NAME
            | PreviewUnsubscribe::NAME => self.preview_request(request).await,
            TerminalAttach::NAME => self.terminal_attach(&request).await,
            TerminalDetach::NAME => {
                let result = request.params::<TerminalDetach>().map(|p| {
                    self.terminal_viewer.detach(&p.terminal_id);
                    self.untrack(&StreamId::Terminal(p.terminal_id));
                    serde_json::json!(Empty {})
                });
                self.reply(&request.id, result).await;
            }
            ThreadHistory::NAME => self.detach(request).await,
            op if crate::rpc::dispatch::is_detached(op) => self.detach(request).await,
            _ => {
                let result = self.engine.handle(&request).await;
                self.reply(&request.id, result).await;
            }
        }
    }

    async fn edit_receipt(&self, request: &Request) -> Result<serde_json::Value, RpcError> {
        let applied_seq = if request.op == ProjectUpdate::NAME {
            let params = request.params::<EnvEdit<ProjectUpdate>>()?;
            self.engine.update_project(params.change)?.1
        } else {
            let params = request.params::<EnvEdit<SettingsUpdate>>()?;
            self.engine.save_settings(params.change).await?.1
        };
        serde_json::to_value(EditReceipt::<()>::Applied { applied_seq }).map_err(RpcError::internal)
    }

    fn describe(&self, request: &Request) -> Result<serde_json::Value, RpcError> {
        request.params::<s1_protocol::ops::EnvironmentDescribe>()?;
        let origin = self.engine.remote.get().ok_or(ErrorCode::Disconnected)?;
        let descriptor = origin
            .descriptor(&self.engine)
            .map_err(RpcError::internal)?;
        serde_json::to_value(descriptor).map_err(RpcError::internal)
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
            let (attachment, events) = self.engine.terminals().attach(
                &p.terminal_id,
                p.after,
                self.out.clone(),
                &mut self.terminal_viewer,
            )?;
            let value = serde_json::to_value(attachment).map_err(RpcError::internal)?;
            Ok((value, StreamId::Terminal(p.terminal_id), events))
        });
        match attached {
            Ok((value, stream, events)) => {
                self.stream(stream, response(&request.id, Ok(value)), events);
            }
            Err(err) => self.reply(&request.id, Err(err)).await,
        }
    }

    async fn administer(&mut self, request: &Request) {
        let result = match &self.principal {
            Principal::LocalOwner if request.op == s1_protocol::ops::ComputerInvite::NAME => self
                .computer_invites
                .get_or_insert_with(|| crate::remote::computers::Issuer::new(self.engine.clone()))
                .issue(request),
            Principal::LocalOwner => crate::remote::admin(&self.engine, request, None).await,
            Principal::PairedClient { session, grants } => {
                let session = session.current();
                crate::remote::admin(&self.engine, request, Some((&session, grants))).await
            }
            Principal::DebugWeb => Err(RpcError::new(ErrorCode::LocalOwnerRequired)),
        };
        self.reply(&request.id, result).await;
    }

    async fn wait_remote(&self, request: Request) {
        let (grants, session) = match &self.principal {
            Principal::DebugWeb => {
                self.reply(&request.id, Err(ErrorCode::LocalOwnerRequired.into()))
                    .await;
                return;
            }
            Principal::PairedClient { grants, session } => {
                (Some(grants.clone()), Some(session.current()))
            }
            Principal::LocalOwner => (None, None),
        };
        let out = self.control.clone();
        let engine = self.engine.clone();
        let Some(permits) = admit_operation(self.operations.clone(), &DETACHED) else {
            self.refuse_busy(&request.id).await;
            return;
        };
        tokio::spawn(async move {
            let _permits = permits;
            let wait = async {
                let origin = engine.remote.get().ok_or(ErrorCode::Disconnected)?;
                if matches!(
                    request.op.as_str(),
                    s1_protocol::ops::ComputerWait::NAME | s1_protocol::ops::ComputerRespond::NAME
                ) {
                    return crate::remote::computers::handle(
                        &engine,
                        origin,
                        &request,
                        session.as_deref(),
                    )
                    .await;
                }
                if crate::remote::peer::handles_rpc(&request.op) {
                    return crate::remote::peer::admin(&engine, origin, &request, grants.as_ref())
                        .await;
                }
                let previous = request.params::<s1_protocol::ops::ConnectWait>()?;
                origin.wait_connect(&engine, &previous).await?;
                Ok(serde_json::json!({}))
            };
            tokio::select! {_=out.closed()=>(),result=wait=>{let _=out.send(response(&request.id,result)).await;}}
        });
    }

    async fn detach(&mut self, request: Request) {
        let history = request.op == ThreadHistory::NAME;
        let interactive = crate::rpc::dispatch::interactive(&request.op);
        let (backlog, operations, global) = if history {
            (&self.history_backlog, &self.history, &HISTORY)
        } else if request.op == AssetCover::NAME {
            (&self.cover_backlog, &self.covers, &COVERS)
        } else if crate::rpc::dispatch::slow_read(&request.op) {
            (&self.read_backlog, &self.reads, &READS)
        } else if interactive {
            (&self.interactive_backlog, &self.interactive, &INTERACTIVE)
        } else {
            (&self.backlog, &self.operations, &DETACHED)
        };
        let owner = match &self.principal {
            Principal::PairedClient { session, .. } => format!("paired/{}", session.current()),
            Principal::LocalOwner => "local".to_owned(),
            Principal::DebugWeb => "debug-web".to_owned(),
        };
        let Ok(queued) = backlog.clone().try_acquire_owned() else {
            tracing::warn!(op = %request.op, "refusing a request beyond the client backlog");
            self.refuse_busy(&request.id).await;
            return;
        };
        let engine = self.engine.clone();
        let out = self.control.downgrade();
        let handoffs = self.handoffs.downgrade();
        let operations = operations.clone();
        let bulk = Arc::downgrade(&self.bulk);
        let ordered = self.order.reserve(&request);
        let viewer = self.terminal_viewer.id();
        let received = std::time::Instant::now();
        tokio::spawn(async move {
            let _queued = queued;
            let turn = match ordered {
                Some(wait) => wait.await,
                None => None,
            };
            let Ok(_client) = operations.acquire_owned().await else {
                return;
            };
            let Ok(_daemon) = global.acquire().await else {
                return;
            };
            if out.strong_count() == 0 {
                return;
            }
            let started = std::time::Instant::now();
            let result = if history {
                let store = engine.store().clone();
                let read = request.clone();
                crate::engine::blocking(move || history_page(&store, &read))
                    .await
                    .and_then(|v| v)
            } else {
                TERMINAL_VIEWER
                    .scope(viewer, SETUP_OWNER.scope(owner, engine.handle(&request)))
                    .await
            };
            drop(_daemon);
            drop(turn);
            tracing::debug!(op=%request.op,wait_ms=started.duration_since(received).as_millis(),work_ms=started.elapsed().as_millis(),ok=result.is_ok(),"rpc handled");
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
            } else if !interactive {
                if let Some(bulk) = bulk.upgrade() {
                    bulk.send(response, history).await;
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
            .and_then(|p| {
                if p.joins_parts {
                    self.flow.split_messages();
                }
                self.engine.hello(p)
            })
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
                match &self.principal {
                    Principal::PairedClient { grants, .. } => {
                        hello.session_access = Some(grants.access());
                        hello.settings_write = grants.contains(Scope::Settings);
                        hello.capabilities.preview_forward = grants.contains(Scope::PreviewForward);
                        hello.capabilities.agent_browser =
                            grants.contains(Scope::Providers) && grants.contains(Scope::Settings);
                        if let Some(access) = &mut hello.forge_access {
                            access.manage_links = grants.contains(Scope::Operate);
                            access.source_control = grants.contains(Scope::SourceControl);
                        }
                    }
                    Principal::LocalOwner => {
                        hello.capabilities.attachment_transfer = false;
                        hello.capabilities.attachment_handoff = true;
                    }
                    Principal::DebugWeb => hello.capabilities.attachment_transfer = false,
                }
                restrict(&mut hello.update);
                serde_json::to_value(hello).map_err(RpcError::internal)
            });
        let repeated = self.greeted;
        self.greeted = result.is_ok();
        self.incompatible = result
            .as_ref()
            .is_err_and(|error| error.code == ErrorCode::ProtocolMismatch);
        if repeated {
            self.reply(&request.id, result).await;
        } else {
            self.enqueue(
                &self.out,
                StreamPacket::Opening(StreamId::Env, response(&request.id, result)),
            );
        }
    }

    async fn environment_reply(
        &self,
        request: &Request,
        seq: u64,
        redact: bool,
    ) -> Result<serde_json::Value, RpcError> {
        use s1_protocol::env_sync::SnapshotDelta;
        if request.op == EnvSync::NAME {
            let base = request.params::<EnvSync>()?;
            let scope = match &self.principal {
                Principal::PairedClient { grants, .. } => grants.encode(),
                Principal::DebugWeb | Principal::LocalOwner => self.principal.kind().to_owned(),
            };
            let instance = format!("{}:{scope}", self.engine.hub().instance);
            let mut delta = if let Some(cursor) = base.thread_cursor {
                let after = (base.instance == instance && cursor > 0).then_some(cursor);
                self.engine.live_changes(seq, instance, after)?
            } else {
                SnapshotDelta::encode(self.engine.live_snapshot(seq)?, instance, &base)?
            };
            if redact {
                crate::remote::permissions::redact(&mut delta.snapshot.settings);
            }
            delta.omit_known_lists(&base)?;
            tracing::debug!(
                threads = delta.count,
                changed = delta.snapshot.threads.len(),
                "environment synchronized"
            );
            return serde_json::to_value(delta).map_err(RpcError::internal);
        }
        let mut snapshot = if request
            .params::<s1_protocol::ops::EnvWatch>()?
            .background_repositories
        {
            self.engine.live_snapshot(seq)?
        } else {
            self.engine.env_snapshot(seq).await?
        };
        if redact {
            crate::remote::permissions::redact(&mut snapshot.settings);
        }
        serde_json::to_value(snapshot).map_err(RpcError::internal)
    }

    async fn subscribe_env(&mut self, request: &Request, redact: bool) {
        let mut live = self.engine.hub().subscribe_env();
        let env_seq = self.engine.hub().env_seq();
        let snapshot = match self.environment_reply(request, env_seq, redact).await {
            Ok(snapshot) => snapshot,
            Err(error) => return self.reply(&request.id, Err(error)).await,
        };
        let out = self.out.clone();
        let lagged = self.lagged.clone();
        let events = async move {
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
                        if out.send(StreamPacket::Event(frame)).await.is_err() {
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
        };
        self.stream(StreamId::Env, response(&request.id, Ok(snapshot)), events);
    }

    async fn subscribe_thread(&mut self, request: &Request) {
        let params = match request.params::<Timeline<ThreadSubscribe>>() {
            Ok(params) => params,
            Err(error) => return self.reply(&request.id, Err(error)).await,
        };
        let Ok(queued) = self.history_backlog.clone().try_acquire_owned() else {
            return self.refuse_busy(&request.id).await;
        };
        let id = params.read.thread_id.clone();
        let stream = StreamId::Thread(id.clone());
        let store = self.engine.store().clone();
        let output = ThreadOutput::new(
            self.out.clone(),
            self.lagged.clone(),
            store.clone(),
            &params,
        );
        let watched = self.engine.clone();
        let (mut begin, ready) = oneshot::channel::<ThreadFollow>();
        let events = async move {
            let Ok(ThreadFollow {
                live,
                cursor,
                replay,
            }) = ready.await
            else {
                return;
            };
            let forwarding = forward_thread(store, id.clone(), live, cursor, replay, output);
            tokio::pin!(forwarding);
            let watching = async {
                tokio::join!(
                    crate::git::head_watch::watch_thread(watched.runtime_shared(), &id),
                    crate::workstream::on_disk::watch(&watched, &id),
                )
            };
            tokio::select! {
                () = &mut forwarding => {}
                _ = watching => forwarding.await,
            }
        };
        self.track(stream.clone(), tokio::spawn(events));
        let engine = self.engine.clone();
        let openings = self.openings.clone();
        let out = self.out.downgrade();
        let request_id = request.id.clone();
        tokio::spawn(async move {
            let _queued = queued;
            let opening = async move {
                let slot = openings.acquire_owned().await.map_err(RpcError::internal)?;
                let global = OPENINGS.acquire().await.map_err(RpcError::internal)?;
                crate::engine::blocking(move || {
                    let _permits = (slot, global);
                    open_thread(&engine, params)
                })
                .await?
            };
            let result = tokio::select! {
                biased;
                () = begin.closed() => Err(RpcError::new(ErrorCode::Disconnected).without_retry()),
                result = opening => result,
            };
            let Some(out) = out.upgrade() else { return };
            let (reply, follow) = match result {
                Ok((value, follow)) => (Ok(value), Some(follow)),
                Err(error) => (Err(error), None),
            };
            let packet = StreamPacket::Opening(stream, response(&request_id, reply));
            if out.send(packet).await.is_ok()
                && let Some(follow) = follow
            {
                let _ = begin.send(follow);
            }
        });
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use crate::agent::launcher::Launcher;
    use s1_protocol::item::{Item, ItemBody};
    use s1_protocol::model::ThreadSummary;
    use s1_protocol::ops::ThreadSubscription;
    use s1_protocol::ops::{
        AttachmentDiscard, AttachmentPrepare, AttachmentStore, AttachmentUpload, GitActionInfoGet,
        GitStatusRefresh, MessageSend, SideLaunch, ThreadFork, ThreadUpdate,
    };
    use s1_provider::{AgentRegistry, Env};
    use std::task::{Context, Waker};

    fn engine_with_a_thread() -> (Arc<Engine>, ThreadSummary) {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let project = store.create_project("/test", "test", None, 1).unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 2)
            .unwrap();
        let launcher = Launcher::new(AgentRegistry::empty(), Env::new());
        (Engine::new(store, Arc::new(launcher), "test"), thread)
    }

    fn request(op: &str, params: serde_json::Value) -> Request {
        Request {
            id: op.into(),
            op: op.into(),
            params,
        }
    }

    #[tokio::test]
    async fn a_new_daemon_does_not_advertise_invites_that_lost_their_return_channel() {
        use s1_protocol::remote::{Grants, PairOptions};
        let (engine, _) = engine_with_a_thread();
        let home = tempfile::tempdir().unwrap();
        let now = engine.clock().now_ms();
        let seed = |digest: &str| {
            engine
                .store()
                .grant(
                    digest,
                    &PairOptions::default(),
                    &Grants::standard(),
                    now,
                    now + 300000,
                    None,
                )
                .unwrap()
        };
        let computer = seed("computer:lost");
        let ordinary = seed("device");
        let _ready = crate::remote::prepare(&engine, None, home.path())
            .await
            .unwrap();
        let links = engine
            .store()
            .access_snapshot(None, &Grants::standard(), now, &|_| false)
            .unwrap()
            .links;
        assert!(!links.iter().any(|link| link.id == computer));
        assert!(links.iter().any(|link| link.id == ordinary));
    }

    #[tokio::test]
    async fn closing_the_inviting_window_only_withdraws_its_unused_computer_links() {
        use s1_protocol::ops::{ComputerInvite, PairIssue};
        use s1_protocol::remote::Grants;

        let (engine, _) = engine_with_a_thread();
        let home = tempfile::tempdir().unwrap();
        let _ready = crate::remote::prepare(&engine, None, home.path())
            .await
            .unwrap();
        let links = || {
            engine
                .store()
                .access_snapshot(None, &Grants::standard(), engine.clock().now_ms(), &|_| {
                    false
                })
                .unwrap()
                .links
        };
        let (io, _peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut first, first_writer) =
            start_client(engine.clone(), Principal::LocalOwner, false, writer);
        let (io, _peer2) = tokio::io::duplex(65536);
        let (writer, _reader2) = Connection::new(io).split();
        let (mut second, second_writer) =
            start_client(engine.clone(), Principal::LocalOwner, false, writer);
        first.greeted = true;
        second.greeted = true;
        first
            .on_request(request(PairIssue::NAME, serde_json::json!({})))
            .await;
        let device = links().pop().unwrap().id;
        second
            .on_request(request(ComputerInvite::NAME, serde_json::json!({})))
            .await;
        let other = links()
            .into_iter()
            .find(|link| link.id != device)
            .unwrap()
            .id;
        first
            .on_request(request(ComputerInvite::NAME, serde_json::json!({})))
            .await;
        let mine = links()
            .into_iter()
            .find(|link| link.id != device && link.id != other)
            .unwrap()
            .id;
        drop(first);
        let remaining = links();
        assert!(!remaining.iter().any(|link| link.id == mine));
        assert!(remaining.iter().any(|link| link.id == other));
        drop(second);
        assert!(!links().iter().any(|link| link.id == other));
        assert!(links().iter().any(|link| link.id == device));
        first_writer.abort();
        second_writer.abort();
    }

    #[tokio::test]
    async fn attachments_are_taken_while_background_work_fills_its_queue() {
        let (engine, _) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let mut peer = Connection::new(peer);
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let slots = client.operations.available_permits() as u32;
        let _running = client.operations.clone().acquire_many_owned(slots).await;
        let _waiting = client
            .backlog
            .clone()
            .acquire_many_owned(CLIENT_BACKLOG as u32 - 4)
            .await;
        let file = serde_json::json!({
            "type":"file","id":"other","name":"a.txt","mimeType":"text/plain","sizeBytes":1
        });
        for (op, params) in [
            (
                AttachmentPrepare::NAME,
                serde_json::json!({"name":"a.txt","mime_type":"text/plain","size_bytes":1}),
            ),
            (
                AttachmentUpload::NAME,
                serde_json::json!({"name":"a.txt","mime_type":"text/plain","data_base64":"?"}),
            ),
            (
                AttachmentStore::NAME,
                serde_json::json!({"attachment":file}),
            ),
            (
                AttachmentDiscard::NAME,
                serde_json::json!({"attachment_ids":[]}),
            ),
        ] {
            client.on_request(request(op, params)).await;
            let answered = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                peer.recv_json::<Response>(),
            )
            .await
            .unwrap_or_else(|_| panic!("{op} waits behind background work"));
            assert_eq!(answered.unwrap().unwrap().id, op);
        }
        writer.abort();
    }

    #[tokio::test]
    async fn a_side_chat_waits_for_earlier_changes_to_its_parent_and_holds_nothing_up() {
        let mut order = SendOrder::default();
        let chat = serde_json::json!({"thread_id": "t"});
        let parent = serde_json::json!({"parent_thread_id": "t"});
        let mut reserve = |op: &str, params: &serde_json::Value| {
            Box::pin(order.reserve(&request(op, params.clone())).unwrap())
        };
        let change = reserve(ThreadUpdate::NAME, &chat).await;
        let mut side = reserve(SideLaunch::NAME, &parent);
        let mut fork = reserve(ThreadFork::NAME, &parent);
        let mut message = reserve(MessageSend::NAME, &chat);
        let mut context = Context::from_waker(Waker::noop());
        assert!(side.as_mut().poll(&mut context).is_pending());
        assert!(fork.as_mut().poll(&mut context).is_pending());
        assert!(message.as_mut().poll(&mut context).is_pending());
        drop(change);
        let _side = side.await;
        let _fork = fork.await;
        message.await;
    }

    #[tokio::test]
    async fn unchanged_files_and_images_return_a_receipt_only_after_a_fresh_read() {
        use s1_protocol::ops::{WorkspaceFileRead, WorkspaceImageRead};
        use serde_json::json;

        let root = tempfile::tempdir().unwrap();
        let (engine, _) = engine_with_a_thread();
        let store = engine.store();
        let project = store
            .create_project(root.path().to_str().unwrap(), "temp", None, 1)
            .unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 2)
            .unwrap();
        let mut data = String::new();
        for number in 0..4096 {
            data.push_str(&format!(
                "source line {number} checksum {:x}\n",
                number * 7321
            ));
        }
        for (op, path) in [
            (WorkspaceFileRead::NAME, "log.txt"),
            (WorkspaceImageRead::NAME, "test.png"),
        ] {
            let file = root.path().join(path);
            std::fs::write(&file, &data).unwrap();
            let mut input = json!({"thread_id":thread.thread_id, "path":path});
            let plain = engine.handle(&request(op, input.clone())).await.unwrap();
            input["if_none_match"] = json!("");
            let first = engine.handle(&request(op, input.clone())).await.unwrap();
            let tag = first["etag"].as_str().expect("missing response validator");
            assert_eq!(first["body"], plain);
            input["if_none_match"] = json!(tag);
            let same = engine.handle(&request(op, input.clone())).await.unwrap();
            assert_eq!(same, json!({"not_modified":tag}));
            let size = |value| {
                let reply = Response::success("read", value);
                s1_transport::Packed::smallest(serde_json::to_vec(&reply).unwrap()).size()
            };
            let full = size(plain);
            let warm = size(same);
            eprintln!("{op} packed reply full={full} unchanged={warm}");
            assert!(full > warm * 100);
            std::fs::write(&file, data.replace("source", "edited")).unwrap();
            let edit = engine.handle(&request(op, input.clone())).await.unwrap();
            assert_ne!(edit["etag"], tag);
            assert_ne!(edit["body"], first["body"]);
            std::fs::remove_file(&file).unwrap();
            assert!(engine.handle(&request(op, input)).await.is_err());
        }
    }

    #[tokio::test]
    async fn a_cursor_cannot_reuse_a_listing_across_changes_to_grants_or_host() {
        use s1_protocol::env_sync::{Base, SnapshotDelta};
        use s1_protocol::remote::Grants;

        let (engine, thread) = engine_with_a_thread();
        let (io, _peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        let mut base = Base::default();
        for (index, grants) in [
            Grants::standard(),
            Grants::standard(),
            Grants::read_only(),
            Grants::read_only(),
        ]
        .into_iter()
        .enumerate()
        {
            client.principal = Principal::PairedClient {
                grants,
                session: SessionRef::new("client".into()),
            };
            if index == 3 {
                base.resume.instance = "another-host".into();
            }
            let query = Request::new::<EnvSync>("sync", &base.resume).unwrap();
            let reply = client.environment_reply(&query, 1, true).await.unwrap();
            let result = serde_json::from_value::<SnapshotDelta>(reply)
                .unwrap()
                .restore(&base)
                .unwrap();
            if index == 1 {
                assert!(result.snapshot.threads.is_empty());
                assert_eq!(result.removed, Some(vec![]));
            } else {
                assert_eq!(result.snapshot.threads, std::slice::from_ref(&thread));
                assert_eq!(result.removed, None);
            }
            base = result.base;
        }
        writer.abort();
    }

    #[tokio::test]
    async fn unchanged_workspace_metadata_survives_reconnect_without_a_second_copy_on_the_wire() {
        use s1_protocol::env_sync::{Base, SnapshotDelta};
        let (engine, _) = engine_with_a_thread();
        for number in 0..400 {
            engine
                .store()
                .create_project(
                    &format!("/tmp/workspace-{number}"),
                    &format!("Repo {number}"),
                    None,
                    10,
                )
                .unwrap();
        }
        let (io, _peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        let base = Base::default();
        let query = Request::new::<EnvSync>("initial", &base.resume).unwrap();
        let first: SnapshotDelta =
            serde_json::from_value(client.environment_reply(&query, 1, false).await.unwrap())
                .unwrap();
        let saved = first.restore(&base).unwrap();
        let query = Request::new::<EnvSync>("resume", &saved.base.resume).unwrap();
        let again = client.environment_reply(&query, 2, false).await.unwrap();
        assert_eq!(again["snapshot"]["projects"].as_array().unwrap().len(), 0);
        let delta: SnapshotDelta = serde_json::from_value(again).unwrap();
        let next = delta.restore(&saved.base).unwrap();
        assert_eq!(next.snapshot.projects, saved.snapshot.projects);
        assert_eq!(next.snapshot.projects.len(), 401);
        writer.abort();
    }

    #[tokio::test]
    async fn a_single_edit_in_a_large_workspace_only_sends_the_changed_thread() {
        use s1_protocol::ops::ThreadUpdateParams;
        use serde_json::json;

        let (engine, first) = engine_with_a_thread();
        let store = engine.store().clone();
        for index in 1..5000 {
            let mut new = crate::store::fixtures::new_thread(first.project_id.clone());
            new.title = format!("Inspect workspace checkout {index}");
            store.create_thread(new, index + 3).unwrap();
        }
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let mut peer = Connection::new(peer);
        let mut params = json!({"instance":"", "hashes":[], "thread_cursor":0});
        let mut original_size = 0;
        for turn in 0..3 {
            if turn == 1 {
                let mut change = ThreadUpdateParams::new(first.thread_id.clone());
                change.title = Some("Updated title".to_owned());
                store.update_thread(&change, None, 10000).unwrap();
            }
            let start = std::time::Instant::now();
            client.on_request(request(EnvSync::NAME, params)).await;
            let reply = peer.recv_json::<Response>().await.unwrap().unwrap();
            let handled = start.elapsed();
            let bytes = serde_json::to_vec(&reply).unwrap();
            let raw = bytes.len();
            let compressed = s1_transport::Packed::smallest(bytes).size();
            let value = reply.into_result().unwrap();
            let rows = value["snapshot"]["threads"].as_array().unwrap();
            eprintln!(
                "sync {turn}: rows={} raw={raw} packed={compressed} handled={handled:?}",
                rows.len()
            );
            assert_eq!(value["count"], 5000);
            if turn == 0 {
                original_size = compressed;
                assert_eq!(rows.len(), 5000);
            } else {
                assert_eq!(rows.len(), usize::from(turn == 1));
                if turn == 1 {
                    assert_eq!(rows[0]["title"], "Updated title");
                }
                assert!(
                    compressed * 100 < original_size,
                    "{compressed} of {original_size}"
                );
            }
            params = json!({"instance":value["instance"], "hashes":[], "thread_cursor":value["changes"]["cursor"]});
        }
        for (_, task) in client.subscriptions.drain() {
            task.abort();
        }
        writer.abort();
    }

    #[tokio::test]
    async fn live_environment_snapshots_do_not_wait_for_repository_probes() {
        for (op, params) in [
            (
                EnvSync::NAME,
                serde_json::json!({"instance":"","hashes":[]}),
            ),
            (
                EnvSubscribe::NAME,
                serde_json::json!({"background_repositories":true}),
            ),
        ] {
            let (engine, thread) = engine_with_a_thread();
            let (io, peer) = tokio::io::duplex(65536);
            let (writer, _reader) = Connection::new(io).split();
            let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
            client.greeted = true;
            let mut opening = Box::pin(client.on_request(request(op, params)));
            assert!(
                opening
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_ready(),
                "{op}"
            );
            drop(opening);
            let mut peer = Connection::new(peer);
            let response = peer.recv_json::<Response>().await.unwrap().unwrap();
            let snapshot = if op == EnvSync::NAME {
                response.decode::<EnvSync>().unwrap().snapshot
            } else {
                response.decode::<EnvSubscribe>().unwrap()
            };
            assert_eq!(snapshot.threads[0].thread_id, thread.thread_id);
            assert_eq!(snapshot.projects[0].project_id, thread.project_id);
            for (_, task) in client.subscriptions.drain() {
                task.abort();
            }
            writer.abort();
        }
    }

    #[tokio::test]
    async fn terminal_input_and_rollbacks_only_delay_writes_to_the_same_target() {
        use s1_protocol::ops::{CheckpointRollback, TerminalList, TerminalResize, TerminalWrite};

        for op in [
            TerminalWrite::NAME,
            TerminalResize::NAME,
            TerminalList::NAME,
            CheckpointRollback::NAME,
        ] {
            assert!(crate::rpc::dispatch::is_detached(op), "{op}");
        }
        let mut order = SendOrder::default();
        let tty = serde_json::json!({"terminal_id": "same-id"});
        let chat = serde_json::json!({"thread_id": "same-id"});
        let mut reserve = |op: &str, params: &serde_json::Value| {
            Box::pin(order.reserve(&request(op, params.clone())).unwrap())
        };
        let paste = reserve(TerminalWrite::NAME, &tty).await;
        let mut resize = reserve(TerminalResize::NAME, &tty);
        let mut key = reserve(TerminalWrite::NAME, &tty);
        let mut context = Context::from_waker(Waker::noop());
        assert!(resize.as_mut().poll(&mut context).is_pending());
        assert!(key.as_mut().poll(&mut context).is_pending());
        let mut rollback = reserve(CheckpointRollback::NAME, &chat);
        let std::task::Poll::Ready(guard) = rollback.as_mut().poll(&mut context) else {
            panic!("an unrelated terminal held up the chat")
        };
        let mut message = reserve(MessageSend::NAME, &chat);
        assert!(message.as_mut().poll(&mut context).is_pending());
        drop(guard);
        assert!(message.as_mut().poll(&mut context).is_ready());
        drop(paste);
        let resizing = resize.await;
        assert!(key.as_mut().poll(&mut context).is_pending());
        drop(resizing);
        assert!(key.as_mut().poll(&mut context).is_ready());
    }

    #[tokio::test]
    async fn only_a_client_that_knows_about_busy_hosts_hears_of_one() {
        for (joins_parts, code) in [
            (true, ErrorCode::ServerBusy),
            (false, ErrorCode::Disconnected),
        ] {
            let (engine, thread) = engine_with_a_thread();
            let (io, peer) = tokio::io::duplex(65536);
            let (writer, _reader) = Connection::new(io).split();
            let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
            let mut peer = Connection::new(peer);
            let hello = serde_json::json!({
                "version": s1_protocol::PROTOCOL_VERSION, "client_name": "test",
                "client_version": "test", "joins_parts": joins_parts
            });
            let _reads = client
                .history_backlog
                .clone()
                .acquire_many_owned(CLIENT_BACKLOG as u32)
                .await
                .unwrap();
            let history = serde_json::json!({"thread_id": thread.thread_id});
            let mut results = Vec::new();
            for request in [
                request(Hello::NAME, hello),
                request(ThreadHistory::NAME, history),
            ] {
                client.on_request(request).await;
                match peer.recv_json().await.unwrap().unwrap() {
                    ServerMessage::Response(reply) => {
                        results.push(reply.into_result().map(drop).map_err(|error| error.code));
                    }
                    ServerMessage::Event(event) => panic!("unexpected {event:?}"),
                }
            }
            assert_eq!(results, [Ok(()), Err(code)]);
            writer.abort();
        }
    }

    #[tokio::test]
    async fn a_reconnecting_reader_receives_adjacent_text_in_one_frame_at_the_latest_sequence() {
        use s1_protocol::event::{DeltaChannel, ThreadEvent};
        use serde_json::json;
        let (engine, thread) = engine_with_a_thread();
        let turn = s1_protocol::TurnId::new();
        let item = s1_protocol::ItemId::new();
        let mut expected = String::new();
        for index in 1..=512 {
            let text = format!("第 {index} 行\n");
            expected.push_str(&text);
            let event = ThreadEvent::AgentDelta {
                item_id: item.clone(),
                turn_id: turn.clone(),
                channel: DeltaChannel::Message,
                text,
            };
            engine.store().append(&thread.thread_id, &event, 3).unwrap();
        }
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        let mut peer = Connection::new(peer);
        client.greeted = true;
        for compact in [false, true] {
            let params = json!({"thread_id":thread.thread_id,"after_seq":0,"compact_commands":true,"coalesce_events":compact});
            client
                .on_request(request(ThreadSubscribe::NAME, params))
                .await;
            let opened = peer.recv_json::<Response>().await.unwrap().unwrap();
            let start = opened.decode::<ThreadSubscribe>().unwrap();
            assert_eq!(start, ThreadSubscription::Catchup { from_seq: 0 });
            let mut count = 0;
            let mut packed = 0;
            let mut actual = String::new();
            loop {
                let frame = peer.recv_json::<EventFrame>().await.unwrap().unwrap();
                count += 1;
                packed +=
                    s1_transport::Packed::smallest(serde_json::to_vec(&frame).unwrap()).size();
                let (chat, ThreadEvent::AgentDelta { text, .. }) = frame.thread_event().unwrap()
                else {
                    panic!("expected streamed text");
                };
                assert_eq!(chat, thread.thread_id);
                actual.push_str(&text);
                if frame.seq == 512 {
                    break;
                }
            }
            eprintln!("replay compact={compact} frames={count} packed={packed}");
            assert_eq!(actual, expected);
            assert_eq!(count, if compact { 1 } else { 512 });
            client.untrack(&StreamId::Thread(thread.thread_id.clone()));
        }
        writer.abort();
    }

    #[test]
    fn a_snapshot_between_turn_start_and_the_first_item_keeps_the_active_turn() {
        use s1_protocol::event::{ThreadEvent, TurnTrigger};
        use s1_protocol::ops::{ThreadSubscribeParams, TimelineParams};

        let (engine, thread) = engine_with_a_thread();
        let id = &thread.thread_id;
        let turn = s1_protocol::TurnId::new();
        let trigger = TurnTrigger::User;
        let store = engine.store();
        store.start_turn(id, &turn, trigger, 3).unwrap();
        let started = ThreadEvent::TurnStarted {
            turn_id: turn.clone(),
            trigger,
            at: 3,
        };
        let seq = store.append(id, &started, 3).unwrap();
        let subscribe = |compact_commands| {
            let params = TimelineParams {
                read: ThreadSubscribeParams {
                    thread_id: id.clone(),
                    after_seq: None,
                },
                compact_commands,
                coalesce_events: compact_commands,
                lead_outline: false,
                project_asks: false,
                project_cards: false,
                project_news: false,
            };
            let (reply, follow) = open_thread(&engine, params).unwrap();
            let mut state = s1_client_core::ThreadState::new(id.clone());
            state.apply_subscription(serde_json::from_value(reply).unwrap());
            assert_eq!(state.last_seq, follow.cursor);
            state
        };
        let mut state = subscribe(true);
        assert_eq!(state.last_seq, seq);
        assert!(state.item_ids().is_empty());
        assert_eq!(state.running_turn().map(|t| &t.turn_id), Some(&turn));
        assert_eq!(subscribe(false).turns(), state.turns());
        assert!(store.turns_for(id, &[]).unwrap().is_empty());
        let item = Item::new(
            turn.clone(),
            s1_protocol::ItemStatus::Completed,
            ItemBody::AgentMsg {
                text: "Ready".into(),
            },
            4,
        );
        let event = ThreadEvent::for_item(item.clone());
        let next = store.append(id, &event, 4).unwrap();
        state.apply(next, event);
        let reopened = subscribe(false);
        assert_eq!(reopened.item_ids(), state.item_ids());
        assert_eq!(state.turns().len(), 1);
        assert_eq!(reopened.turns(), state.turns());
        assert_eq!(reopened.running_turn().unwrap().turn_id, item.turn_id);
    }

    #[tokio::test]
    async fn an_app_that_cannot_read_a_project_card_never_receives_one() {
        use s1_protocol::ops::ThreadTurn;
        use serde_json::json;
        let (engine, thread) = engine_with_a_thread();
        let id = thread.thread_id;
        let item = |n: i64, body: serde_json::Value| -> Item {
            let mut item = json!({
                "item_id":format!("i{n}"),"turn_id":"t","status":"completed","created_at":n,"updated_at":n
            });
            item.as_object_mut()
                .unwrap()
                .extend(body.as_object().unwrap().clone());
            serde_json::from_value(item).unwrap()
        };
        let card = json!({"kind":"ask","ask":{"thread_id":id,"about":"decision","post_id":"pst_1","title":"Delete it?"}});
        let said = json!({"kind":"agent_msg","text":"On it."});
        for (n, body) in [said.clone(), card.clone(), said].into_iter().enumerate() {
            let item = item(n as i64, body);
            let event = s1_protocol::ThreadEvent::for_item(item);
            engine.store().append(&id, &event, 3).unwrap();
        }
        for (reads, ids) in [(false, vec!["i0", "i2"]), (true, vec!["i0", "i1", "i2"])] {
            let shown = |items: &serde_json::Value| -> Vec<String> {
                let items = items.as_array().unwrap().iter();
                items
                    .map(|item| item["item_id"].as_str().unwrap().to_owned())
                    .collect()
            };
            let params = json!({"thread_id":id,"compact_commands":true,"project_asks":reads,"project_cards":reads,"project_news":reads,"limit":50});
            let with = |more: serde_json::Value| {
                let mut params = params.clone();
                params
                    .as_object_mut()
                    .unwrap()
                    .extend(more.as_object().unwrap().clone());
                params
            };
            let subscribe = |params| serde_json::from_value(params).unwrap();
            let (opened, _) = open_thread(&engine, subscribe(params.clone())).unwrap();
            assert_eq!(shown(&opened["items"]), ids);
            let (_, caught_up) =
                open_thread(&engine, subscribe(with(json!({"after_seq":0})))).unwrap();
            let replayed: Vec<_> = caught_up
                .replay
                .iter()
                .map(|(_, event)| event.item_id().unwrap().as_str())
                .collect();
            assert_eq!(replayed, ids);
            let earlier = with(json!({"before_item":"i2"}));
            let earlier = request(ThreadHistory::NAME, earlier);
            let earlier = history_page(engine.store(), &earlier).unwrap();
            assert_eq!(shown(&earlier["items"]), ids[..ids.len() - 1]);
            let turn = request(ThreadTurn::NAME, with(json!({"turn_id":"t"})));
            let turn = engine.handle(&turn).await.unwrap();
            assert_eq!(shown(&turn["items"]), ids);

            let (source, live) = tokio::sync::broadcast::channel(4);
            let (tx, mut received) = mpsc::channel(4);
            let output = timeline::ThreadOutput::new(
                tx,
                Arc::default(),
                engine.store().clone(),
                &subscribe(params.clone()),
            );
            let follow = timeline::forward_thread(
                engine.store().clone(),
                id.clone(),
                live,
                0,
                vec![],
                output,
            );
            let card = s1_protocol::ThreadEvent::for_item(item(1, card.clone()));
            source
                .send(EventFrame::thread(id.clone(), 1, &card))
                .unwrap();
            drop(source);
            follow.await;
            assert_eq!(received.recv().await.is_some(), reads);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_snapshot_does_not_block_echo_or_drop_an_event_on_the_same_connection() {
        use s1_protocol::ops::RemoteEcho;
        use serde_json::json;
        let (engine, thread) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) =
            start_client(engine.clone(), Principal::LocalOwner, false, writer);
        let mut peer = Connection::new(peer);
        client.greeted = true;
        let hold = client.openings.clone().acquire_many_owned(2).await.unwrap();
        let params = json!({"thread_id":thread.thread_id,"compact_commands":true});
        client
            .on_request(request(ThreadSubscribe::NAME, params))
            .await;
        client
            .on_request(request(RemoteEcho::NAME, json!({})))
            .await;
        let answered = peer.recv_json::<Response>().await.unwrap().unwrap();
        assert_eq!(answered.id, RemoteEcho::NAME);
        let item = Item::new(
            s1_protocol::TurnId::new(),
            s1_protocol::ItemStatus::Completed,
            ItemBody::AgentMsg {
                text: "while queued".into(),
            },
            3,
        );
        let event = s1_protocol::ThreadEvent::for_item(item.clone());
        engine.store().append(&thread.thread_id, &event, 3).unwrap();
        drop(hold);
        let opened = peer.recv_json::<Response>().await.unwrap().unwrap();
        let response = opened.decode::<ThreadSubscribe>().unwrap();
        let ThreadSubscription::Snapshot {
            items,
            snapshot_seq,
            ..
        } = response
        else {
            panic!("expected an initial snapshot");
        };
        assert_eq!(
            items,
            [Item {
                ordinal: Some(1),
                ..item
            }]
        );
        assert_eq!(snapshot_seq, 1);
        client.untrack(&StreamId::Thread(thread.thread_id));
        writer.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn leaving_a_queued_chat_cancels_its_read_and_replies_once_before_the_next_open() {
        use serde_json::json;
        let (engine, thread) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        let mut peer = Connection::new(peer);
        client.greeted = true;
        let hold = client.openings.clone().acquire_many_owned(2).await.unwrap();
        let params = json!({"thread_id":thread.thread_id,"compact_commands":true});
        client
            .on_request(request(ThreadSubscribe::NAME, params.clone()))
            .await;
        client
            .on_request(request(ThreadUnsubscribe::NAME, params.clone()))
            .await;
        let mut next = request(ThreadSubscribe::NAME, params);
        next.id = "new".into();
        client.on_request(next).await;
        let mut replies = Vec::new();
        for _ in 0..2 {
            let response = peer.recv_json::<Response>().await.unwrap().unwrap();
            replies.push((response.id, response.ok));
        }
        assert!(replies.contains(&(ThreadSubscribe::NAME.into(), false)));
        assert!(replies.contains(&(ThreadUnsubscribe::NAME.into(), true)));
        drop(hold);
        let response = peer.recv_json::<Response>().await.unwrap().unwrap();
        assert_eq!(response.id, "new");
        assert!(response.decode::<ThreadSubscribe>().is_ok());
        client.untrack(&StreamId::Thread(thread.thread_id));
        writer.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn history_does_not_queue_behind_file_reads_or_network_lookups() {
        let (engine, thread) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let _files = client.reads.clone().acquire_many_owned(4).await.unwrap();
        let _network = client
            .operations
            .clone()
            .acquire_many_owned(16)
            .await
            .unwrap();
        let params =
            serde_json::json!({"thread_id":thread.thread_id,"before_item":"first","limit":20});
        client
            .on_request(request(ThreadHistory::NAME, params))
            .await;
        let mut peer = Connection::new(peer);
        let reply = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            peer.recv_json::<ServerMessage>(),
        )
        .await
        .expect("history blocked")
        .unwrap()
        .unwrap();
        assert!(matches!(reply, ServerMessage::Response(reply) if reply.id == ThreadHistory::NAME));
        writer.abort();
    }

    #[tokio::test]
    async fn chat_commands_do_not_queue_behind_slow_operations() {
        use s1_protocol::ops::{QueueUpdate, ThreadDelete};
        let (engine, thread) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let _slow = client
            .operations
            .clone()
            .acquire_many_owned(16)
            .await
            .unwrap();
        let mut peer = Connection::new(peer);
        for op in [QueueUpdate::NAME, ThreadDelete::NAME] {
            let params = serde_json::json!({
                "thread_id":thread.thread_id, "item_id":"gone", "action":"remove"
            });
            client.on_request(request(op, params)).await;
            let reply = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                peer.recv_json::<ServerMessage>(),
            )
            .await
            .expect(op)
            .unwrap()
            .unwrap();
            assert!(matches!(reply, ServerMessage::Response(reply) if reply.id == op));
        }
        writer.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn independent_results_do_not_queue_in_front_of_chat_events() {
        use s1_protocol::ops::{ForgePullRequestActivity, PullRequestPanelGet, WorkspaceFileRead};
        let (engine, _) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let (events, _held) = mpsc::channel(1);
        client.out = events;
        let mut peer = Connection::new(peer);
        for op in [
            PullRequestPanelGet::NAME,
            ForgePullRequestActivity::NAME,
            WorkspaceFileRead::NAME,
        ] {
            client.on_request(request(op, serde_json::json!({}))).await;
            let reply = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                peer.recv_json::<ServerMessage>(),
            )
            .await
            .expect(op)
            .unwrap()
            .unwrap();
            assert!(matches!(reply, ServerMessage::Response(reply) if reply.id == op));
        }
        writer.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn lookups_on_the_network_leave_the_places_of_local_reads_alone() {
        let (engine, thread) = engine_with_a_thread();
        let (io, peer) = tokio::io::duplex(65536);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let _reads = client.reads.clone().acquire_many_owned(4).await.unwrap();
        let chat = serde_json::json!({"thread_id": thread.thread_id});
        let mut peer = Connection::new(peer);
        for op in [GitStatusRefresh::NAME, GitActionInfoGet::NAME] {
            client.on_request(request(op, chat.clone())).await;
            let answered =
                tokio::time::timeout(std::time::Duration::from_secs(60), peer.recv_json()).await;
            let ServerMessage::Response(reply) = answered.expect(op).unwrap().unwrap() else {
                panic!()
            };
            assert_eq!(reply.id, op);
        }
        writer.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn full_downlink_and_saturated_reads_leave_control_capacity() {
        let (engine, thread) = engine_with_a_thread();
        let store = engine.store().clone();
        let mut changes = engine.hub().subscribe_env();
        let (io, _stalled) = tokio::io::duplex(1);
        let (writer, _reader) = Connection::new(io).split();
        let (mut client, writer) = start_client(engine, Principal::LocalOwner, false, writer);
        client.greeted = true;
        let _reads = client.reads.clone().acquire_many_owned(4).await.unwrap();
        while client.out.capacity() > 0 {
            client
                .out
                .try_send(StreamPacket::Opening(
                    StreamId::Env,
                    response("bulk", Ok(serde_json::json!("body"))),
                ))
                .unwrap();
        }
        let control = async {
            for (op, params) in [
                (
                    "git.summary",
                    serde_json::json!({"thread_id":thread.thread_id}),
                ),
                ("settings.get", serde_json::json!({})),
                (
                    "thread.update",
                    serde_json::json!({"thread_id":thread.thread_id,"pinned":true}),
                ),
                (
                    "turn.cancel",
                    serde_json::json!({"thread_id":thread.thread_id,"turn_id":"gone"}),
                ),
                (
                    "permission.resolve",
                    serde_json::json!({"request_id":"expired","decision":"deny"}),
                ),
            ] {
                client.on_request(request(op, params)).await;
            }
            changes.recv().await.unwrap();
        };
        tokio::time::timeout(std::time::Duration::from_secs(1), control)
            .await
            .unwrap();
        assert!(
            store
                .thread(&thread.thread_id)
                .unwrap()
                .organization
                .pinned_at
                .is_some()
        );
        assert!(client.control.capacity() < client.control.max_capacity());
        assert_eq!(client.read_backlog.available_permits(), CLIENT_BACKLOG - 1);
        writer.abort();
    }

    fn compacted(output: serde_json::Value) -> (Option<i32>, s1_protocol::item::CommandOutput) {
        let mut item: Item = serde_json::from_value(serde_json::json!({
            "item_id":"i","turn_id":"t","status":"failed","created_at":1,"updated_at":2,
            "kind":"exec_command","command":"check","exit_code":3,"output":output
        }))
        .unwrap();
        item.compact_command();
        match item.body {
            ItemBody::ExecCommand {
                exit_code, output, ..
            } => (exit_code, output),
            body => panic!("{body:?}"),
        }
    }

    #[test]
    fn compact_history_counts_only_the_output_the_client_will_receive() {
        let (engine, thread) = engine_with_a_thread();
        let store = engine.store();
        let id = &thread.thread_id;
        for n in 0..=50 {
            let item: Item = serde_json::from_value(serde_json::json!({
                "item_id":format!("i{n}"),"turn_id":"t","status":"completed","created_at":n,"updated_at":n,
                "kind":"exec_command","command":"check","exit_code":0,"output":{"head":"x".repeat(65536)}
            })).unwrap();
            store
                .append(id, &s1_protocol::ThreadEvent::for_item(item), n)
                .unwrap();
        }
        let read = |compact| {
            let params = serde_json::json!({"thread_id":id,"before_item":"i50","limit":50,"compact_commands":compact});
            history_page(store, &request(ThreadHistory::NAME, params)).unwrap()
        };
        let old = read(false);
        assert_eq!(old["has_more"], true);
        let page = read(true);
        let items = page["items"].as_array().unwrap();
        eprintln!(
            "compact page: {} items, {} bytes",
            items.len(),
            serde_json::to_vec(&page).unwrap().len()
        );
        assert_eq!(items.len(), 50);
        assert_eq!(items[0]["item_id"], "i0");
        assert_eq!(items[49]["output"]["deferred"], true);
        assert_eq!(page["has_more"], false);
        assert_eq!(read(false), old);
    }

    #[test]
    fn compact_output_keeps_status_and_the_utf8_end_of_a_failed_command() {
        let end = "出错🚀".repeat(3000);
        for output in [
            serde_json::json!({"head": end}),
            serde_json::json!({"head": "q".repeat(6000), "tail": end, "omitted_bytes": 9}),
            serde_json::json!({"head": format!("{end}\n")}),
        ] {
            let (exit_code, output) = compacted(output);
            assert_eq!(exit_code, Some(3));
            assert!(output.deferred && output.head.is_empty());
            assert!(output.tail.len() <= 384 && output.tail.trim_end().ends_with("出错🚀"));
        }
    }

    #[test]
    fn compact_output_starts_on_a_whole_line() {
        let lines: String = (100..300)
            .map(|n| format!("test case_{n} ... ok\n"))
            .collect();
        let (_, output) = compacted(serde_json::json!({"head": lines}));
        assert!(output.tail.len() > 300 && output.tail.ends_with("test case_299 ... ok\n"));
        assert!(output.tail.starts_with("test "), "{}", output.tail);
    }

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
