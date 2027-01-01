mod approvals;
mod cloud;
pub(crate) mod context;
mod secrets;
mod stream;
mod subagents;
mod turn;
mod unsaved;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use s1_protocol::event::{
    DeltaChannel, EnvEvent, PermissionOutcome, StopReason, ThreadEvent, TurnTrigger, Usage,
};
use s1_protocol::ids::{ItemId, RequestId, TaskId, ThreadId, TurnId};
use s1_protocol::item::{
    ActionCode, ContextResetReason, DelegatedFrom, DelegationStatus, Item, ItemBody, ItemStatus,
    PlanEntry, Question, SecretStatus, SystemCode,
};
use s1_protocol::message::{MessagePhase, substantial};
use s1_protocol::model::{
    Actor, AgentKind, CreationSource, PendingPermission, ThreadStatus, ThreadSummary, Timestamp,
    now_ms,
};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::permission::{Decision, PermissionMode, SessionScope, Verdict, command_is_delete};
use s1_protocol::settings::FollowUp;
use s1_protocol::task::{InteractionMode, TransferKind};
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, Env, Prompt, SavedAttachment, SessionConfig,
    StartError, SubagentUpdate, TurnOptions,
};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::agent::launcher::Launcher;
use crate::rpc::hub::Hub;
use crate::store::background::{BackgroundNote, LossCause, RestartTurn};
use crate::store::{ContextTransfer, PermissionStatus, QueuedMessage, Store};
use crate::sync::LockExt;

const DELTA_FLUSH: Duration = Duration::from_millis(50);
const TOOL_FLUSH: Duration = Duration::from_millis(250);
const CACHE_LIFETIME: Duration = Duration::from_secs(60 * 60);
const CLIENT_NAME: &str = "s1code";
const KIND_SCOPE_PREFIX: &str = "kind:";

#[derive(Clone)]
pub struct Shared {
    pub(crate) engine: Weak<crate::engine::Engine>,
    pub store: Arc<Store>,
    pub hub: Arc<Hub>,
    pub launcher: Arc<Launcher>,
    pub mcp: Arc<crate::mcp::Mcp>,
    pub(crate) titles: Arc<crate::titles::TitleJobs>,
    pub runtimes: Arc<Runtimes>,
    pub checkpoints: Arc<crate::checkpoint::Checkpoints>,
    pub(crate) checkout_reservations: Arc<CheckoutReservations>,
    pub(crate) head_watches: Arc<crate::git::head_watch::HeadWatches>,
    pub(crate) fetches: Arc<crate::git::background_fetch::Fetches>,
    pub(crate) worktree_cleanup_requested: Arc<tokio::sync::Notify>,
    pub(crate) worktree_sizes: Arc<crate::worktree::cleanup::WorktreeSizes>,
}

#[derive(PartialEq, Eq, Hash)]
enum ReservationKey {
    Checkout(PathBuf),
    RemoteCheckout(PathBuf),
    FetchRemote(PathBuf, String),
    Request(String),
}

#[derive(Default)]
pub(crate) struct CheckoutReservations(
    Mutex<HashMap<ReservationKey, Weak<tokio::sync::Mutex<()>>>>,
);

impl CheckoutReservations {
    fn lock_for(&self, key: ReservationKey) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.0.locked();
        if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
            return lock;
        }
        locks.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(key, Arc::downgrade(&lock));
        lock
    }
}

impl Shared {
    pub(crate) fn update_thread(
        &self,
        patch: &ThreadUpdateParams,
        session: Option<&str>,
    ) -> crate::store::StoreResult<ThreadSummary> {
        self.titles.update_thread(&self.store, patch, session)
    }

    pub(crate) fn checkout_lock(&self, path: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let path =
            crate::worktree::directory::real_location(path).unwrap_or_else(|| path.to_owned());
        self.checkout_reservations
            .lock_for(ReservationKey::Checkout(path))
    }

    pub(crate) async fn reserve_remote_checkout(
        &self,
        path: &Path,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let root = crate::git::repo::toplevel(path)
            .await
            .unwrap_or_else(|| path.to_owned());
        let root = crate::worktree::directory::real_location(&root).unwrap_or(root);
        self.checkout_reservations
            .lock_for(ReservationKey::RemoteCheckout(root))
            .lock_owned()
            .await
    }

    pub(crate) async fn reserve_fetch_remote(
        &self,
        common: &Path,
        remote: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.checkout_reservations
            .lock_for(ReservationKey::FetchRemote(
                common.to_owned(),
                remote.to_owned(),
            ))
            .lock_owned()
            .await
    }

    pub(crate) async fn reserve_request(&self, command: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.checkout_reservations
            .lock_for(ReservationKey::Request(command.to_owned()))
            .lock_owned()
            .await
    }

    pub(crate) fn checkout_path(&self, id: &ThreadId) -> crate::store::StoreResult<PathBuf> {
        let thread = self.store.thread(id)?;
        Ok(PathBuf::from(
            match thread.worktree_path.filter(|path| !path.is_empty()) {
                Some(path) => path,
                None => self.store.project(&thread.project_id)?.workspace_root,
            },
        ))
    }

    pub(crate) async fn reserve_thread(
        &self,
        id: &ThreadId,
    ) -> crate::store::StoreResult<(PathBuf, tokio::sync::OwnedMutexGuard<()>)> {
        loop {
            let path = self.checkout_path(id)?;
            let guard = self.checkout_lock(&path).lock_owned().await;
            if self.checkout_path(id)? == path {
                return Ok((path, guard));
            }
        }
    }
}

pub(crate) fn checkout_of(thread: &ThreadSummary, project_root: &str) -> PathBuf {
    PathBuf::from(thread.worktree_path.as_deref().unwrap_or(project_root))
}

pub(crate) fn checkout_missing(thread: &ThreadSummary, path: &Path) -> bool {
    thread.worktree_path.is_some() && (thread.worktree_removed || !path.join(".git").exists())
}

pub type Runtimes = std::sync::Mutex<HashMap<ThreadId, RuntimeHandle>>;

pub fn handle(shared: &Shared, thread: &ThreadId) -> RuntimeHandle {
    shared
        .runtimes
        .locked()
        .entry(thread.clone())
        .or_insert_with(|| spawn(shared.clone(), thread.clone()))
        .clone()
}

pub enum Command {
    Wake,
    FollowCloudAgent,
    Cancel(Option<TurnId>),
    Resolve {
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    SteerInto {
        update: s1_protocol::ops::QueueUpdateParams,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    SwitchAgent {
        patch: ThreadUpdateParams,
        reply: oneshot::Sender<Result<ThreadSummary, RpcError>>,
    },
    ModeChanged,
    Steer {
        queued: TurnId,
        target: TurnId,
    },
    AnswerQuestion {
        request_id: RequestId,
        answers: BTreeMap<String, Vec<String>>,
        by: Actor,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    DismissQuestion {
        request_id: RequestId,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    Configure,
    ReleaseForAuth {
        instances: Vec<String>,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    Reload,
    Mirror {
        parent: ThreadId,
        parent_item: Option<ItemId>,
        proxy: Option<Proxy>,
        update: SubagentUpdate,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
    Rollback {
        params: s1_protocol::checkpoint::CheckpointRollbackParams,
        reply: oneshot::Sender<Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError>>,
    },
    Show {
        body: ItemBody,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    OpenSecret {
        item_id: ItemId,
        body: ItemBody,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    AnswerSecret {
        item_id: ItemId,
        answer: s1_protocol::ops::SecretReply,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    CloseSecret {
        item_id: ItemId,
    },
}

#[derive(Clone)]
pub struct RuntimeHandle {
    tx: mpsc::UnboundedSender<Command>,
    abandon: Arc<watch::Sender<bool>>,
}

impl RuntimeHandle {
    pub fn send(&self, command: Command) -> bool {
        self.tx.send(command).is_ok()
    }

    pub(crate) fn abandon_start(&self) {
        self.abandon.send_replace(true);
    }

    async fn ask<T>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<T, RpcError>>) -> Command,
    ) -> Result<T, RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(command(reply)) {
            return Err(RpcError::new(ErrorCode::Internal));
        }
        rx.await
            .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Internal)))
    }

    pub async fn resolve(
        &self,
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
    ) -> Result<(), RpcError> {
        self.ask(|reply| Command::Resolve {
            request_id,
            decision,
            by,
            reply,
        })
        .await
    }

    pub async fn answer_question(
        &self,
        request_id: RequestId,
        answers: BTreeMap<String, Vec<String>>,
        by: Actor,
    ) -> Result<(), RpcError> {
        self.ask(|reply| Command::AnswerQuestion {
            request_id,
            answers,
            by,
            reply,
        })
        .await
    }

    pub async fn dismiss_question(&self, request_id: RequestId) -> Result<(), RpcError> {
        self.ask(|reply| Command::DismissQuestion { request_id, reply })
            .await
    }

    pub async fn steer_into(
        &self,
        update: s1_protocol::ops::QueueUpdateParams,
    ) -> Result<(), RpcError> {
        self.ask(|reply| Command::SteerInto { update, reply }).await
    }

    pub async fn switch_agent(&self, patch: ThreadUpdateParams) -> Result<ThreadSummary, RpcError> {
        self.ask(|reply| Command::SwitchAgent { patch, reply })
            .await
    }

    pub async fn roll_back(
        &self,
        params: s1_protocol::checkpoint::CheckpointRollbackParams,
    ) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError> {
        self.ask(|reply| Command::Rollback { params, reply }).await
    }

    pub async fn show(&self, body: ItemBody) -> Result<(), RpcError> {
        self.ask(|reply| Command::Show { body, reply }).await
    }

    pub async fn open_secret(&self, item_id: ItemId, body: ItemBody) -> Result<(), RpcError> {
        self.ask(|reply| Command::OpenSecret {
            item_id,
            body,
            reply,
        })
        .await
    }

    pub async fn answer_secret(
        &self,
        item_id: ItemId,
        answer: s1_protocol::ops::SecretReply,
    ) -> Result<(), RpcError> {
        self.ask(|reply| Command::AnswerSecret {
            item_id,
            answer,
            reply,
        })
        .await
    }

    pub fn close_secret(&self, item_id: ItemId) {
        self.send(Command::CloseSecret { item_id });
    }

    pub(crate) async fn release_for_auth(&self, instances: Vec<String>) -> Result<(), RpcError> {
        self.ask(|reply| Command::ReleaseForAuth { instances, reply })
            .await
    }

    pub async fn shutdown(&self) {
        let (reply, rx) = oneshot::channel();
        if self.send(Command::Shutdown { reply }) {
            let _ = rx.await;
        }
    }
}

pub fn spawn(shared: Shared, thread_id: ThreadId) -> RuntimeHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let (abandon, abandoned) = watch::channel(false);
    let runtime = Runtime {
        shared,
        thread_id,
        rx,
        abandoned,
        conn: None,
        turn: None,
        background_note: None,
        workstream_note: None,
        may_stay_quiet: None,
        kept_quiet: false,
        provider_work: None,
        stream: None,
        ended_text: HashMap::new(),
        next_phase: None,
        pending_delta: String::new(),
        flush_at: None,
        dirty_tools: HashSet::new(),
        tools: HashMap::new(),
        permissions: HashMap::new(),
        approved_tools: HashSet::new(),
        session_allow: HashSet::new(),
        questions: HashMap::new(),
        secret_cards: HashMap::new(),
        plan: None,
        cwd: PathBuf::new(),
        reload_pending: false,
        generated: None,
        interrupting: false,
        rejected: Vec::new(),
        subagents: HashMap::new(),
        proxy: None,
        mirroring: false,
        mirror_item: None,
        last_message: None,
        unsaved: unsaved::Unsaved::default(),
    };
    tokio::spawn(runtime.run());
    RuntimeHandle {
        tx,
        abandon: Arc::new(abandon),
    }
}

pub struct Proxy {
    key: String,
    commands: mpsc::UnboundedSender<DriverCommand>,
}

struct Conn {
    installation_revision: u64,
    agent_id: String,
    extra_roots: Vec<PathBuf>,
    workstream: WorkstreamView,
    steer: bool,
    settings: DriverSettings,
    commands: mpsc::UnboundedSender<DriverCommand>,
    events: mpsc::UnboundedReceiver<DriverEvent>,
}

#[derive(Default)]
struct WorkstreamView {
    rendered: u64,
    seen: u64,
    told: Option<crate::workstream::chats::Told>,
    compacted: bool,
    ended: Option<Instant>,
}

impl WorkstreamView {
    fn uncached(&self) -> bool {
        self.compacted || self.ended.is_some_and(|at| at.elapsed() >= CACHE_LIFETIME)
    }

    fn compact(&mut self) {
        self.compacted = true;
        self.told = None;
        self.seen = self.rendered;
    }
}

struct ProjectNews {
    revision: Option<u64>,
    text: String,
}

#[derive(Clone)]
struct DriverSettings {
    mode: PermissionMode,
    interaction: InteractionMode,
    options: TurnOptions,
}

impl From<&ThreadSummary> for DriverSettings {
    fn from(thread: &ThreadSummary) -> Self {
        Self {
            mode: thread.permission_mode,
            interaction: thread.interaction_mode,
            options: TurnOptions {
                model: thread.model_id.clone(),
                effort: thread.effort.clone(),
                service_tier: thread.service_tier.clone(),
            },
        }
    }
}

struct Tool {
    item_id: ItemId,
    turn_id: TurnId,
    background: bool,
    created_at: i64,
    status: ItemStatus,
    body: ItemBody,
    settled: bool,
}

struct Stream {
    item: Item,
    channel: DeltaChannel,
    key: Option<String>,
    started: Instant,
    phase_told: bool,
}

struct Pending {
    always_ask: bool,
    request_key: String,
    tool_key: String,
    permission: PendingPermission,
}

struct Runtime {
    shared: Shared,
    thread_id: ThreadId,
    rx: mpsc::UnboundedReceiver<Command>,
    abandoned: watch::Receiver<bool>,
    conn: Option<Conn>,
    turn: Option<TurnId>,
    background_note: Option<BackgroundNote>,
    workstream_note: Option<u64>,
    may_stay_quiet: Option<Timestamp>,
    kept_quiet: bool,
    provider_work: Option<crate::agent::maintenance::Work>,
    stream: Option<Stream>,
    ended_text: HashMap<String, Item>,
    next_phase: Option<(String, MessagePhase)>,
    pending_delta: String,
    flush_at: Option<Instant>,
    dirty_tools: HashSet<String>,
    tools: HashMap<String, Tool>,
    permissions: HashMap<RequestId, Pending>,
    approved_tools: HashSet<String>,
    session_allow: HashSet<String>,
    questions: HashMap<RequestId, (String, Item)>,
    secret_cards: HashMap<ItemId, Item>,
    plan: Option<(ItemId, Vec<PlanEntry>)>,
    cwd: PathBuf,
    reload_pending: bool,
    generated: Option<(u64, u64)>,
    interrupting: bool,
    rejected: Vec<Prompt>,
    subagents: HashMap<String, ThreadId>,
    proxy: Option<Proxy>,
    mirroring: bool,
    mirror_item: Option<ItemId>,
    last_message: Option<String>,
    unsaved: unsaved::Unsaved,
}

enum Next {
    Restart(RestartTurn),
    Queued(Box<QueuedMessage>),
    Rejected(Vec<Prompt>),
}

impl Runtime {
    async fn run(mut self) {
        if let Ok(thread) = self.shared.store.thread(&self.thread_id)
            && let Ok(project) = self.shared.store.project(&thread.project_id)
        {
            self.cwd = checkout_of(&thread, &project.workspace_root);
        }
        self.restore_message_questions();
        loop {
            if self.turn.is_none() {
                self.start_next().await;
            }
            let flush_at = self.flush_at;
            let retry_at = self.unsaved.retry_at;
            tokio::select! {
                command = self.rx.recv() => match command {
                    None => break,
                    Some(Command::Shutdown { reply }) => {
                        self.shutdown(LossCause::Restart);
                        let _ = reply.send(());
                        break;
                    }
                    Some(Command::Rollback { params, reply }) => {
                        let result = self.roll_back(&params).await;
                        let _ = reply.send(result);
                    }
                    Some(Command::FollowCloudAgent) => self.follow_cloud_agent().await,
                    Some(command) => self.on_command(command),
                },
                event = next_event(&mut self.conn) => match event {
                    Some(event) => self.on_driver_event(event),
                    None => self.on_driver_closed(),
                },
                _ = sleep_until(flush_at) => self.flush(),
                _ = sleep_until(retry_at) => {
                    self.save_unsaved();
                }
            }
        }
    }

    fn store(&self) -> &Store {
        &self.shared.store
    }

    fn turn_id(&self) -> Option<TurnId> {
        self.turn.clone()
    }

    fn mode(&self) -> PermissionMode {
        self.store()
            .thread(&self.thread_id)
            .map(|t| t.permission_mode)
            .unwrap_or(PermissionMode::ApprovalRequired)
    }

    fn announce_turn(&mut self, turn_id: &TurnId, trigger: TurnTrigger, at: Timestamp) {
        self.emit(ThreadEvent::TurnStarted {
            turn_id: turn_id.clone(),
            trigger,
            at,
        });
    }

    fn publish(
        &self,
        thread: &ThreadId,
        appended: crate::store::StoreResult<u64>,
        event: &ThreadEvent,
        what: &str,
    ) {
        match appended {
            Ok(seq) => self.shared.hub.publish_thread(thread, seq, event),
            Err(err) => tracing::error!(thread = %thread, "{what} failed: {err}"),
        }
    }

    fn set_status(&self, status: ThreadStatus) {
        match self.store().set_status(&self.thread_id, status, now_ms()) {
            Ok(thread) => {
                self.shared.hub.thread_upserted(&thread);
                self.shared.mcp.notices.status_changed();
            }
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "status update failed: {err}");
                if let Ok(mut thread) = self.store().thread(&self.thread_id) {
                    thread.status = status;
                    self.shared.hub.thread_upserted(&thread);
                }
            }
        }
    }

    fn system_item(&mut self, turn: &TurnId, code: SystemCode, params: Map<String, Value>) {
        let item = Item::new(
            turn.clone(),
            ItemStatus::Completed,
            ItemBody::System { code, params },
            now_ms(),
        );
        self.emit(ThreadEvent::System { item });
    }

    fn driver(&self, command: DriverCommand) -> bool {
        if self.mirroring {
            return matches!(
                command,
                DriverCommand::Answer { .. } | DriverCommand::AnswerQuestion { .. }
            ) && self
                .proxy
                .as_ref()
                .is_some_and(|proxy| proxy.commands.send(command).is_ok());
        }
        self.conn
            .as_ref()
            .is_some_and(|c| c.commands.send(command).is_ok())
    }

    fn on_command(&mut self, command: Command) {
        match command {
            Command::Wake => self.steer(),
            Command::Shutdown { .. } | Command::Rollback { .. } | Command::FollowCloudAgent => {}
            Command::Configure => self.follow_settings(),
            Command::ReleaseForAuth { instances, reply } => {
                if self
                    .conn
                    .as_ref()
                    .is_some_and(|conn| instances.contains(&conn.agent_id))
                {
                    self.shutdown(LossCause::Exit);
                }
                let _ = reply.send(Ok(()));
            }
            Command::Reload => {
                if self.turn.is_some() {
                    self.reload_pending = true;
                } else {
                    self.drop_conn(Some(LossCause::Exit));
                }
            }
            Command::Cancel(target) => {
                if target.is_none() || self.turn == target {
                    self.cancel();
                }
                if self.turn.is_none() {
                    self.close_abandoned_turn();
                }
            }
            Command::Resolve {
                request_id,
                decision,
                by,
                reply,
            } => {
                let result = self.resolve(&request_id, decision, by.as_deref());
                let _ = reply.send(result);
            }
            Command::SteerInto { update, reply } => {
                let _ = reply.send(self.steer_into(&update));
            }
            Command::SwitchAgent { patch, reply } => {
                let result = self.switch_agent(&patch);
                let _ = reply.send(result);
            }
            Command::ModeChanged => {
                self.forget_kind_allows();
                self.follow_settings();
            }
            Command::Steer { queued, target } => {
                if !self.interrupting && self.turn.as_ref() == Some(&target) {
                    self.steer_queued(&queued);
                }
            }
            Command::Mirror {
                parent,
                parent_item,
                proxy,
                update,
            } => self.on_mirror(parent, parent_item, proxy, update),
            Command::AnswerQuestion {
                request_id,
                answers,
                by,
                reply,
            } => {
                let _ = reply.send(self.answer_question(&request_id, answers, by));
            }
            Command::DismissQuestion { request_id, reply } => {
                let _ = reply.send(self.dismiss_question(&request_id));
            }
            Command::Show { body, reply } => {
                let _ = reply.send(self.show(body));
            }
            Command::OpenSecret {
                item_id,
                body,
                reply,
            } => {
                let _ = reply.send(self.open_secret(item_id, body));
            }
            Command::AnswerSecret {
                item_id,
                answer,
                reply,
            } => {
                let _ = reply.send(self.answer_secret(&item_id, answer));
            }
            Command::CloseSecret { item_id } => {
                self.settle_secret(&item_id, SecretStatus::Cancelled);
            }
        }
    }

    fn follow_settings(&mut self) {
        match self.store().thread(&self.thread_id) {
            Ok(thread) => self.follow(DriverSettings::from(&thread)),
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "thread read failed")
            }
        }
    }

    fn follow(&mut self, next: DriverSettings) {
        if self.mirroring {
            return;
        }
        let Some(conn) = &mut self.conn else {
            return;
        };
        let last = std::mem::replace(&mut conn.settings, next.clone());
        if last.mode != next.mode {
            self.forget_kind_allows();
            self.driver(DriverCommand::SetMode(next.mode));
        }
        if last.interaction != next.interaction {
            self.driver(DriverCommand::SetInteractionMode(next.interaction));
        }
        if last.options != next.options {
            self.driver(DriverCommand::Configure(next.options));
        }
    }

    fn forget_kind_allows(&mut self) {
        self.session_allow
            .retain(|key| !key.starts_with(KIND_SCOPE_PREFIX));
    }

    fn cancel(&mut self) {
        if let Err(error) = crate::remote::peer::cards::cancel(
            self.store(),
            &self.shared.hub,
            &self.thread_id,
            now_ms(),
        ) {
            tracing::error!(thread=%self.thread_id,%error,"link request cancellation failed");
        }
        if self.mirroring {
            self.stop_mirrored();
            return;
        }
        if self.turn.is_none() {
            match self.store().thread(&self.thread_id) {
                Ok(thread)
                    if !thread.background.is_empty()
                        || self
                            .conn
                            .as_ref()
                            .and_then(|conn| self.shared.launcher.spec(&conn.agent_id))
                            .is_some_and(|spec| spec.kind == s1_protocol::AgentKind::Claude) =>
                {
                    self.driver(DriverCommand::Interrupt);
                    if thread.background.iter().any(|task| {
                        self.shared
                            .mcp
                            .rosters
                            .native_running(&self.thread_id, &task.task_id)
                    }) {
                        self.drop_conn(None);
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(thread = %self.thread_id, %error, "background stop failed")
                }
            }
            return;
        }
        self.interrupting = true;
        self.driver(DriverCommand::Interrupt);
        self.cancel_permissions(PermissionOutcome::Cancelled);
        self.cancel_questions();
        self.cancel_secrets();
    }

    fn close_abandoned_turn(&mut self) {
        if !self.save_unsaved() {
            return;
        }
        match self.store().open_turn(&self.thread_id) {
            Ok(Some(turn)) => {
                self.finish_turn(&turn.id, StopReason::Cancelled, Usage::default());
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "open turn read failed");
            }
        }
    }

    fn switch_agent(&mut self, patch: &ThreadUpdateParams) -> Result<ThreadSummary, RpcError> {
        if self.turn.is_some() || self.store().queue_len(&self.thread_id)? > 0 {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        self.shared.update_thread(patch, None)?;
        self.reset_driver();
        Ok(self.store().thread(&self.thread_id)?)
    }

    fn reset_driver(&mut self) {
        self.drop_conn(None);
        self.session_allow.clear();
    }

    fn request_checkout_cleanup(&self) {
        if self
            .store()
            .thread(&self.thread_id)
            .is_ok_and(|thread| thread.worktree_path.is_some())
            && self
                .shared
                .launcher
                .settings()
                .get()
                .worktree_cleanup
                .automatic()
        {
            self.shared.worktree_cleanup_requested.notify_one();
        }
    }

    fn drop_conn(&mut self, cause: Option<LossCause>) {
        let had_session = if let Some(conn) = self.conn.take() {
            let _ = conn.commands.send(DriverCommand::Shutdown);
            true
        } else {
            false
        };
        self.end_subagents();
        self.retain_commands(&[]);
        if let Some(cause) = cause {
            self.release_background(cause);
        } else {
            self.shared.mcp.rosters.close(&self.thread_id);
            self.publish_background();
        }
        if had_session {
            self.request_checkout_cleanup();
        }
        self.forget_kind_allows();
    }

    fn shutdown(&mut self, cause: LossCause) {
        if cause == LossCause::Restart && self.follows_cloud_agent() {
            self.drop_conn(Some(cause));
            return;
        }
        if self.turn.is_some() {
            self.driver(DriverCommand::Interrupt);
        }
        self.drop_conn(Some(cause));
        if self.turn.is_some() {
            self.end_turn(StopReason::Cancelled, None, Usage::default());
        }
    }
}

fn plan_item(
    item_id: ItemId,
    turn_id: TurnId,
    status: ItemStatus,
    entries: Vec<PlanEntry>,
    at: i64,
) -> Item {
    Item {
        item_id,
        turn_id,
        status,
        body: ItemBody::Plan { entries },
        created_at: at,
        updated_at: at,
        ordinal: None,
        phase: None,
        omits_steps: false,
    }
}

async fn next_event(conn: &mut Option<Conn>) -> Option<DriverEvent> {
    match conn {
        Some(c) => c.events.recv().await,
        None => std::future::pending().await,
    }
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn detail(message: &str) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("detail".into(), json!(message));
    params
}
