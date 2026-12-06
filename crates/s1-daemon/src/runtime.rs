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
    PlanEntry, Question, SystemCode,
};
use s1_protocol::model::{
    Actor, CreationSource, PendingPermission, ThreadStatus, ThreadSummary, now_ms,
};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::permission::{Decision, PermissionMode, SessionScope, Verdict, command_is_delete};
use s1_protocol::settings::FollowUp;
use s1_protocol::task::{InteractionMode, TransferKind, TransferStatus};
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, Env, SavedAttachment, SessionConfig, StartError,
    SubagentUpdate, TurnOptions,
};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::hub::Hub;
use crate::launcher::Launcher;
use crate::store::{ContextTransfer, NewThread, PermissionStatus, QueuedMessage, Store};

const DELTA_FLUSH: Duration = Duration::from_millis(75);
const TOOL_FLUSH: Duration = Duration::from_millis(250);
const CLIENT_NAME: &str = "s1code";

#[derive(Clone)]
pub struct Shared {
    pub(crate) engine: Weak<crate::engine::Engine>,
    pub store: Arc<Store>,
    pub hub: Arc<Hub>,
    pub launcher: Arc<Launcher>,
    pub mcp: Arc<crate::mcp::Mcp>,
    pub runtimes: Arc<Runtimes>,
    pub checkpoints: Arc<crate::checkpoint::Checkpoints>,
    pub(crate) checkout_reservations: Arc<CheckoutReservations>,
    pub(crate) worktree_cleanup_requested: Arc<tokio::sync::Notify>,
    pub(crate) worktree_sizes: Arc<crate::worktree_cleanup::WorktreeSizes>,
}

#[derive(PartialEq, Eq, Hash)]
enum ReservationKey {
    Checkout(PathBuf),
    Request(String),
}

#[derive(Default)]
pub(crate) struct CheckoutReservations(
    Mutex<HashMap<ReservationKey, Weak<tokio::sync::Mutex<()>>>>,
);

impl CheckoutReservations {
    fn lock_for(&self, key: ReservationKey) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.0.lock().unwrap_or_else(|error| error.into_inner());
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
    pub(crate) fn checkout_lock(&self, path: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let path =
            crate::worktrees_directory::real_location(path).unwrap_or_else(|| path.to_owned());
        self.checkout_reservations
            .lock_for(ReservationKey::Checkout(path))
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

pub type Runtimes = std::sync::Mutex<HashMap<ThreadId, RuntimeHandle>>;

pub fn handle(shared: &Shared, thread: &ThreadId) -> RuntimeHandle {
    shared
        .runtimes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(thread.clone())
        .or_insert_with(|| spawn(shared.clone(), thread.clone()))
        .clone()
}

pub enum Command {
    Wake,
    Cancel,
    Resolve {
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    SwitchAgent {
        patch: ThreadUpdateParams,
        reply: oneshot::Sender<Result<ThreadSummary, RpcError>>,
    },
    ModeChanged(PermissionMode),
    InteractionModeChanged(InteractionMode),
    Steer(TurnId),
    AnswerQuestion {
        request_id: RequestId,
        answers: BTreeMap<String, Vec<String>>,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    Configure,
    Reload,
    Mirror {
        parent: ThreadId,
        proxy: Option<mpsc::UnboundedSender<DriverCommand>>,
        update: SubagentUpdate,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
    Rollback {
        params: s1_protocol::checkpoint::CheckpointRollbackParams,
        reply: oneshot::Sender<Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError>>,
    },
}

#[derive(Clone)]
pub struct RuntimeHandle {
    tx: mpsc::UnboundedSender<Command>,
}

impl RuntimeHandle {
    pub fn send(&self, command: Command) -> bool {
        self.tx.send(command).is_ok()
    }

    pub async fn resolve(
        &self,
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
    ) -> Result<(), RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(Command::Resolve {
            request_id,
            decision,
            by,
            reply,
        }) {
            return Err(RpcError::new(ErrorCode::Internal));
        }
        rx.await
            .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Internal)))
    }

    pub async fn answer_question(
        &self,
        request_id: RequestId,
        answers: BTreeMap<String, Vec<String>>,
    ) -> Result<(), RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(Command::AnswerQuestion {
            request_id,
            answers,
            reply,
        }) {
            return Err(RpcError::new(ErrorCode::Internal));
        }
        rx.await
            .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Internal)))
    }

    pub async fn switch_agent(&self, patch: ThreadUpdateParams) -> Result<ThreadSummary, RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(Command::SwitchAgent { patch, reply }) {
            return Err(RpcError::new(ErrorCode::Internal));
        }
        rx.await
            .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Internal)))
    }

    pub async fn roll_back(
        &self,
        params: s1_protocol::checkpoint::CheckpointRollbackParams,
    ) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(Command::Rollback { params, reply }) {
            return Err(RpcError::new(ErrorCode::Internal));
        }
        rx.await
            .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Internal)))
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
    let runtime = Runtime {
        shared,
        thread_id,
        rx,
        conn: None,
        turn: None,
        stream: None,
        pending_delta: String::new(),
        flush_at: None,
        dirty_tools: HashSet::new(),
        tools: HashMap::new(),
        permissions: HashMap::new(),
        approved_tools: HashSet::new(),
        session_allow: HashSet::new(),
        questions: HashMap::new(),
        plan: None,
        cwd: PathBuf::new(),
        reload_pending: false,
        output_window: None,
        interrupting: false,
        rejected: Vec::new(),
        subagents: HashMap::new(),
        working_subagents: HashSet::new(),
        proxy: None,
        mirroring: false,
        last_message: None,
    };
    tokio::spawn(runtime.run());
    RuntimeHandle { tx }
}

struct Conn {
    agent_id: String,
    steer: bool,
    commands: mpsc::UnboundedSender<DriverCommand>,
    events: mpsc::UnboundedReceiver<DriverEvent>,
}

struct Tool {
    item_id: ItemId,
    created_at: i64,
    status: ItemStatus,
    body: ItemBody,
}

struct Stream {
    item: Item,
    channel: DeltaChannel,
    key: Option<String>,
    started: Instant,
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
    conn: Option<Conn>,
    turn: Option<TurnId>,
    stream: Option<Stream>,
    pending_delta: String,
    flush_at: Option<Instant>,
    dirty_tools: HashSet<String>,
    tools: HashMap<String, Tool>,
    permissions: HashMap<RequestId, Pending>,
    approved_tools: HashSet<String>,
    session_allow: HashSet<String>,
    questions: HashMap<RequestId, (String, Item)>,
    plan: Option<(ItemId, Vec<PlanEntry>)>,
    cwd: PathBuf,
    reload_pending: bool,
    output_window: Option<(Instant, Instant)>,
    interrupting: bool,
    rejected: Vec<(String, Vec<SavedAttachment>)>,
    subagents: HashMap<String, ThreadId>,
    working_subagents: HashSet<String>,
    proxy: Option<mpsc::UnboundedSender<DriverCommand>>,
    mirroring: bool,
    last_message: Option<String>,
}

enum Next {
    Queued(Box<QueuedMessage>),
    Rejected(String, Vec<SavedAttachment>),
}

impl Runtime {
    async fn run(mut self) {
        if let Ok(thread) = self.shared.store.thread(&self.thread_id)
            && let Ok(project) = self.shared.store.project(&thread.project_id)
        {
            self.cwd = PathBuf::from(thread.worktree_path.unwrap_or(project.workspace_root));
        }
        loop {
            if self.turn.is_none() {
                self.start_next().await;
            }
            let flush_at = self.flush_at;
            tokio::select! {
                command = self.rx.recv() => match command {
                    None => break,
                    Some(Command::Shutdown { reply }) => {
                        self.shutdown();
                        let _ = reply.send(());
                        break;
                    }
                    Some(Command::Rollback { params, reply }) => {
                        let result = self.roll_back(&params).await;
                        let _ = reply.send(result);
                    }
                    Some(command) => self.on_command(command),
                },
                event = next_event(&mut self.conn) => match event {
                    Some(event) => self.on_driver_event(event),
                    None => self.on_driver_closed(),
                },
                _ = sleep_until(flush_at) => self.flush(),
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

    fn emit(&self, event: ThreadEvent) -> Option<u64> {
        match self.store().append(&self.thread_id, &event, now_ms()) {
            Ok(seq) => {
                self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                Some(seq)
            }
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "append failed: {err}");
                None
            }
        }
    }

    fn set_status(&self, status: ThreadStatus) {
        match self.store().set_status(&self.thread_id, status, now_ms()) {
            Ok(thread) => {
                self.shared.hub.publish_env(&EnvEvent::ThreadUpserted {
                    thread: Box::new(thread),
                });
                self.shared.mcp.notices.status_changed();
            }
            Err(err) => tracing::error!(thread = %self.thread_id, "status update failed: {err}"),
        }
    }

    fn system_item(&self, turn: &TurnId, code: SystemCode, params: Map<String, Value>) {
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
            ) && self.proxy.as_ref().is_some_and(|p| p.send(command).is_ok());
        }
        self.conn
            .as_ref()
            .is_some_and(|c| c.commands.send(command).is_ok())
    }

    async fn start_next(&mut self) {
        if self.rejected.is_empty()
            && self
                .store()
                .queue_len(&self.thread_id)
                .is_ok_and(|len| len == 0)
        {
            return;
        }
        let Ok((path, checkout)) = self.shared.reserve_thread(&self.thread_id).await else {
            return;
        };
        let Ok(thread) = self.store().thread(&self.thread_id) else {
            return;
        };
        if thread.worktree_setup.is_some() {
            return;
        }
        if thread.worktree_path.is_some()
            && (thread.worktree_removed || !path.join(".git").exists())
            && let Some(engine) = self.shared.engine.upgrade()
            && engine
                .restore_reserved_worktree(&self.thread_id, false)
                .await
                .is_err()
        {
            return;
        }
        if !self.rejected.is_empty() {
            let (texts, attachments): (Vec<_>, Vec<_>) =
                std::mem::take(&mut self.rejected).into_iter().unzip();
            let text = texts.join("\n\n");
            self.start_turn(
                Next::Rejected(text, attachments.into_iter().flatten().collect()),
                checkout,
            )
            .await;
            return;
        }
        let entry = match self.store().next_queued(&self.thread_id) {
            Ok(Some(entry)) => entry,
            Ok(None) => return,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                return;
            }
        };
        self.start_turn(Next::Queued(Box::new(entry)), checkout)
            .await;
    }

    async fn start_turn(&mut self, next: Next, checkout: tokio::sync::OwnedMutexGuard<()>) {
        let (turn_id, fresh, schema) = match &next {
            Next::Queued(entry) => (
                entry.turn_id.clone(),
                entry.fresh_context,
                entry.output_schema.as_ref(),
            ),
            Next::Rejected(..) => (TurnId::new(), false, None),
        };
        if fresh {
            self.reset_driver();
        }
        self.seed_own_history();
        let at = now_ms();
        if let Err(err) = self
            .store()
            .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
            .and_then(|()| self.store().record_turn_request(&turn_id, fresh, schema))
        {
            tracing::error!(thread = %self.thread_id, "turn insert failed: {err}");
            if let Next::Rejected(text, attachments) = next {
                self.rejected.push((text, attachments));
            }
            return;
        }
        self.emit(ThreadEvent::TurnStarted {
            turn_id: turn_id.clone(),
            trigger: TurnTrigger::User,
            at,
        });
        let wake = matches!(&next, Next::Queued(entry) if entry.client_msg_id.as_ref().is_some_and(|id| id.as_str().starts_with(crate::mcp::wake::WAKE_CLIENT_PREFIX)));
        let (mut text, attachments) = match next {
            Next::Queued(entry) => {
                if !self.deliver_message(&entry, &turn_id, at) {
                    self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
                    return;
                }
                (
                    crate::mcp::prompt::provider_text(&entry, |id| self.context_thread(id)),
                    self.saved_attachments(&entry),
                )
            }
            Next::Rejected(text, attachments) => (text, attachments),
        };
        self.set_status(ThreadStatus::Running);
        self.turn = Some(turn_id.clone());
        self.output_window = None;
        drop(checkout);
        if !wake
            && let Some(branch) = crate::branch_generation::rename_first_branch(
                &self.shared,
                &self.thread_id,
                &turn_id,
                &text,
                &attachments,
            )
            .await
        {
            self.system_item(
                &turn_id,
                SystemCode::BranchNotRenamed,
                Map::from_iter([("branch".into(), json!(branch))]),
            );
        }
        if let Err((error, code)) = self.ensure_conn().await {
            let mut params = Map::new();
            params.insert("error".into(), json!(error.code.as_str()));
            for (k, v) in error.params {
                params.insert(k, v);
            }
            self.system_item(&turn_id, code, params);
            self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
            return;
        }
        match crate::mcp::tools::transfer::transferred_context(self.store(), &self.thread_id) {
            Ok(Some(context)) => {
                text = format!("{}\n\n{text}", context.text);
                if context.side_chat {
                    self.system_item(&turn_id, SystemCode::SideChatContext, Map::new());
                }
            }
            Ok(None) => {}
            Err(err) => tracing::warn!(thread = %self.thread_id, "context transfer failed: {err}"),
        }
        self.checkpoint_baseline(&turn_id).await;
        if !self.driver(DriverCommand::Prompt {
            text,
            attachments,
            wake,
        }) {
            self.drop_conn();
            self.end_turn(
                StopReason::Failed,
                Some((SystemCode::AgentExited, String::new())),
                Usage::default(),
            );
        }
    }

    async fn ensure_conn(&mut self) -> Result<(), (RpcError, SystemCode)> {
        let thread = self
            .store()
            .thread(&self.thread_id)
            .map_err(|e| (e.into(), SystemCode::AgentError))?;
        if thread.worktree_removed
            || thread
                .worktree_path
                .as_deref()
                .is_some_and(|path| !Path::new(path).is_dir())
        {
            return Err((
                RpcError::not_found("worktree", &self.thread_id),
                SystemCode::AgentError,
            ));
        }
        if let Some(path) = &thread.worktree_path {
            self.cwd = PathBuf::from(path);
        } else if let Ok(project) = self.store().project(&thread.project_id) {
            self.cwd = PathBuf::from(project.workspace_root);
        }
        let Some(spec) = self.shared.launcher.spec(&thread.agent_id) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id),
                SystemCode::AgentNotFound,
            ));
        };
        if !self.shared.launcher.is_enabled(&thread.agent_id) {
            return Err((
                RpcError::new(ErrorCode::AgentDisabled).with("agent_id", thread.agent_id),
                SystemCode::AgentDisabled,
            ));
        }
        if self.conn.is_some() {
            return Ok(());
        }
        let mount = self.shared.mcp.mount(&thread, spec.kind);
        let (mcp, instructions) = match mount {
            Some(mount) => (Some(mount.server), mount.instructions),
            None => (None, Vec::new()),
        };
        let config = SessionConfig {
            thread_key: self.thread_id.to_string(),
            cwd: self.cwd.clone(),
            env: Env::new(),
            program: String::new(),
            args: Vec::new(),
            mode: thread.permission_mode,
            resume: self.store().agent_session(&self.thread_id).ok().flatten(),
            resume_at: self.store().resume_at(&self.thread_id).ok().flatten(),
            model: thread.model_id.clone(),
            effort: thread.effort.clone(),
            service_tier: None,
            title: Some(thread.title.clone()).filter(|t| !t.is_empty()),
            client_name: CLIENT_NAME.into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp,
            instructions,
            interaction_mode: thread.interaction_mode,
            auto_compact: true,
        };
        let Some(start) = self.shared.launcher.start(&thread.agent_id, config) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id.clone()),
                SystemCode::AgentNotFound,
            ));
        };
        let handle = start.await.map_err(|e| {
            let (code, system) = match &e {
                StartError::NotInstalled(_) => {
                    return (
                        RpcError::new(ErrorCode::AgentNotFound)
                            .with("agent_id", thread.agent_id.clone()),
                        SystemCode::AgentNotInstalled,
                    );
                }
                StartError::AuthRequired(_) => {
                    (ErrorCode::AgentAuthRequired, SystemCode::AgentAuthRequired)
                }
                StartError::Failed(_) => (ErrorCode::AgentStartFailed, SystemCode::AgentError),
            };
            (
                RpcError::new(code)
                    .with("agent_id", thread.agent_id.clone())
                    .with("detail", e.to_string()),
                system,
            )
        })?;
        self.conn = Some(Conn {
            agent_id: thread.agent_id.clone(),
            steer: self
                .shared
                .launcher
                .capabilities(&thread.agent_id)
                .is_some_and(|c| c.steer),
            commands: handle.commands,
            events: handle.events,
        });
        self.shared.mcp.rosters.open(&self.thread_id);
        Ok(())
    }

    fn on_command(&mut self, command: Command) {
        match command {
            Command::Wake => self.steer(),
            Command::Shutdown { .. } | Command::Rollback { .. } => {}
            Command::Configure => {
                if let Some(options) = self.turn_options() {
                    self.driver(DriverCommand::Configure(options));
                }
            }
            Command::Reload => {
                if self.turn.is_some() {
                    self.reload_pending = true;
                } else {
                    self.drop_conn();
                }
            }
            Command::Cancel => self.cancel(),
            Command::Resolve {
                request_id,
                decision,
                by,
                reply,
            } => {
                let result = self.resolve(&request_id, decision, by.as_deref());
                let _ = reply.send(result);
            }
            Command::SwitchAgent { patch, reply } => {
                let result = self.switch_agent(&patch);
                let _ = reply.send(result);
            }
            Command::ModeChanged(mode) => {
                self.forget_kind_allows();
                self.driver(DriverCommand::SetMode(mode));
            }
            Command::InteractionModeChanged(mode) => {
                self.driver(DriverCommand::SetInteractionMode(mode));
            }
            Command::Steer(turn) => self.steer_queued(&turn),
            Command::Mirror {
                parent,
                proxy,
                update,
            } => self.on_mirror(parent, proxy, update),
            Command::AnswerQuestion {
                request_id,
                answers,
                reply,
            } => {
                let _ = reply.send(self.answer_question(&request_id, answers));
            }
        }
    }

    fn turn_options(&self) -> Option<TurnOptions> {
        let thread = self.store().thread(&self.thread_id).ok()?;
        let settings = self.shared.launcher.settings().get();
        Some(TurnOptions {
            model: thread.model_id,
            effort: thread.effort,
            service_tier: settings.agent_or_default(&thread.agent_id).service_tier,
        })
    }

    fn steer(&mut self) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if self.conn.as_ref().is_none_or(|conn| !conn.steer)
            || self.interrupting
            || self.shared.launcher.settings().get().follow_up() != FollowUp::Steer
        {
            return;
        }
        loop {
            let entry = match self.store().next_queued(&self.thread_id) {
                Ok(Some(entry)) if !entry.own_turn => entry,
                Ok(_) => return,
                Err(err) => {
                    tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                    return;
                }
            };
            if !self.deliver_into_turn(entry, &turn_id) {
                return;
            }
        }
    }

    fn steer_queued(&mut self, queued: &TurnId) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if self.conn.as_ref().is_none_or(|conn| !conn.steer) {
            return;
        }
        match self.store().queued_run(&self.thread_id, queued) {
            Ok(Some(entry)) => {
                self.deliver_into_turn(entry, &turn_id);
            }
            Ok(None) => {}
            Err(err) => tracing::error!(thread = %self.thread_id, "queue read failed: {err}"),
        }
    }

    fn context_thread(&self, id: &str) -> Option<s1_provider::context::ThreadRecord> {
        self.store()
            .thread(&ThreadId::from_raw(id))
            .ok()
            .map(|thread| s1_provider::context::ThreadRecord {
                thread_id: thread.thread_id.to_string(),
                title: thread.title,
                environment_id: crate::mcp::LOCAL_ENVIRONMENT.into(),
            })
    }

    fn saved_attachments(&self, entry: &QueuedMessage) -> Vec<SavedAttachment> {
        let dir = self.shared.mcp.attachments.dir();
        entry
            .attachments
            .iter()
            .map(|attachment| SavedAttachment {
                path: crate::attachments::path_of(&dir, attachment),
                attachment: attachment.clone(),
            })
            .collect()
    }

    fn deliver_message(&self, entry: &QueuedMessage, turn_id: &TurnId, at: i64) -> bool {
        match self.store().deliver_queued(entry, turn_id, at) {
            Ok(events) => {
                for (seq, event) in events {
                    self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                }
                true
            }
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "deliver failed: {err}");
                false
            }
        }
    }

    fn deliver_into_turn(&mut self, entry: QueuedMessage, turn_id: &TurnId) -> bool {
        let text = crate::mcp::prompt::provider_text(&entry, |id| self.context_thread(id));
        if !self.deliver_message(&entry, turn_id, now_ms()) {
            return false;
        }
        self.shared.mcp.notices.status_changed();
        self.end_stream();
        let attachments = self.saved_attachments(&entry);
        self.driver(DriverCommand::Prompt {
            text,
            attachments,
            wake: false,
        })
    }

    fn on_driver_event(&mut self, event: DriverEvent) {
        match event {
            DriverEvent::Question {
                request_key,
                tool_key: _,
                questions,
            } => self.on_question(request_key, questions),
            DriverEvent::QuestionWithdrawn { request_key } => {
                self.on_question_withdrawn(&request_key)
            }
            DriverEvent::Subagent { key, update } => self.on_subagent(key, update),
            DriverEvent::BackgroundTasks(tasks) => {
                self.shared.mcp.rosters.replace(&self.thread_id, tasks);
                self.shared.mcp.notices.status_changed();
            }
            DriverEvent::Context(mut report) => {
                report.updated_at = now_ms();
                match self.store().set_context_report(&self.thread_id, &report) {
                    Ok(thread) => {
                        self.shared.hub.publish_env(&EnvEvent::ThreadUpserted {
                            thread: Box::new(thread),
                        });
                    }
                    Err(error) => tracing::warn!(%error, "failed to record context usage"),
                }
            }
            DriverEvent::Limits(limits) => {
                if let Some(conn) = &self.conn
                    && self.shared.launcher.record_limits(&conn.agent_id, limits)
                {
                    self.shared.hub.publish_env(&EnvEvent::AgentsChanged {
                        agents: self.shared.launcher.agents(),
                    });
                }
            }
            DriverEvent::GitStatus(status) => {
                match self
                    .store()
                    .set_git_status(&self.thread_id, status.as_ref())
                {
                    Ok(Some(thread)) => {
                        self.shared.hub.publish_env(&EnvEvent::ThreadUpserted {
                            thread: Box::new(thread),
                        });
                    }
                    Ok(None) => {}
                    Err(error) => tracing::warn!(%error, "failed to record workspace Git status"),
                }
            }
            DriverEvent::Ready { native_id } => {
                if let Err(err) = self
                    .store()
                    .set_agent_session(&self.thread_id, Some(&native_id))
                {
                    tracing::error!(thread = %self.thread_id, "agent session save failed: {err}");
                }
            }
            DriverEvent::TurnCursor { native_id } => {
                if let Some(turn) = self.turn_id()
                    && let Err(err) = self.store().set_turn_cursor(&turn, &native_id)
                {
                    tracing::error!(thread = %self.thread_id, "turn cursor save failed: {err}");
                }
                if let Err(err) = self.store().set_resume_at(&self.thread_id, None) {
                    tracing::error!(thread = %self.thread_id, "resume point clear failed: {err}");
                }
            }
            DriverEvent::ResumeFailed { detail } => {
                tracing::warn!(thread = %self.thread_id, "resume failed: {detail}");
                if let Err(err) = self.store().set_resume_at(&self.thread_id, None) {
                    tracing::error!(thread = %self.thread_id, "resume point clear failed: {err}");
                }
                let turn = self.turn_id().unwrap_or_default();
                let item = Item::new(
                    turn,
                    ItemStatus::Completed,
                    ItemBody::ContextReset {
                        reason: ContextResetReason::ResumeFailed,
                    },
                    now_ms(),
                );
                self.emit(ThreadEvent::ContextReset { item });
            }
            DriverEvent::Text {
                key,
                channel,
                delta,
            } => {
                if self.turn.is_some() {
                    if !delta.is_empty() {
                        let now = Instant::now();
                        let first = self.output_window.map_or(now, |(first, _)| first);
                        self.output_window = Some((first, now));
                    }
                    self.stream_text(channel, delta, Some(key));
                }
            }
            DriverEvent::TextDone { key, channel, text } => self.finish_text(key, channel, text),
            DriverEvent::Tool {
                key,
                status,
                body,
                urgent,
            } => self.on_tool(key, status, body, urgent),
            DriverEvent::Plan { entries } => {
                if self.turn.is_some() {
                    self.upsert_plan(entries);
                }
            }
            DriverEvent::Approval(request) => self.on_approval(request),
            DriverEvent::ApprovalWithdrawn { request_key } => {
                self.on_approval_withdrawn(&request_key)
            }
            DriverEvent::SteerRejected { text, attachments } => {
                tracing::warn!(thread = %self.thread_id, "steer rejected, carrying it to the next turn");
                self.rejected.push((text, attachments));
            }
            DriverEvent::TurnEnded {
                stop,
                failure,
                usage,
            } => self.end_turn(stop, failure, usage),
            DriverEvent::Exited { detail } => {
                self.end_subagents();
                self.conn = None;
                self.shared.mcp.rosters.close(&self.thread_id);
                self.request_checkout_cleanup();
                self.forget_kind_allows();
                if self.turn.is_some() {
                    self.end_turn(
                        StopReason::Failed,
                        Some((SystemCode::AgentExited, detail)),
                        Usage::default(),
                    );
                }
            }
        }
    }

    fn on_driver_closed(&mut self) {
        self.end_subagents();
        self.conn = None;
        self.shared.mcp.rosters.close(&self.thread_id);
        self.request_checkout_cleanup();
        if self.turn.is_some() {
            self.end_turn(
                StopReason::Failed,
                Some((SystemCode::AgentExited, String::new())),
                Usage::default(),
            );
        }
    }

    fn forget_kind_allows(&mut self) {
        self.session_allow.retain(|key| !key.starts_with("kind:"));
    }

    fn upsert_plan(&mut self, entries: Vec<PlanEntry>) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        if let Some((_, previous)) = &self.plan
            && *previous == entries
        {
            return;
        }
        let item_id = self
            .plan
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        let at = now_ms();
        let item = Item {
            item_id: item_id.clone(),
            turn_id,
            status: ItemStatus::Running,
            body: ItemBody::Plan {
                entries: entries.clone(),
            },
            created_at: at,
            updated_at: at,
        };
        self.emit(ThreadEvent::Plan { item });
        self.plan = Some((item_id, entries));
    }

    fn arm(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.flush_at = Some(match self.flush_at {
            Some(existing) if existing <= at => existing,
            _ => at,
        });
    }

    fn stream_text(&mut self, channel: DeltaChannel, text: String, key: Option<String>) {
        if text.is_empty() {
            return;
        }
        let switch = self
            .stream
            .as_ref()
            .is_some_and(|s| s.channel != channel || (key.is_some() && s.key != key));
        if switch {
            self.end_stream();
        }
        if self.stream.is_none() {
            let Some(turn_id) = self.turn_id() else {
                return;
            };
            let body = match channel {
                DeltaChannel::Message => ItemBody::AgentMsg {
                    text: String::new(),
                },
                DeltaChannel::Thought => ItemBody::Thought {
                    text: String::new(),
                    duration_ms: None,
                },
            };
            self.stream = Some(Stream {
                item: Item::new(turn_id, ItemStatus::Running, body, now_ms()),
                channel,
                key,
                started: Instant::now(),
            });
        }
        if let Some(stream) = &mut self.stream {
            if let ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } =
                &mut stream.item.body
            {
                acc.push_str(&text);
            }
            stream.item.updated_at = now_ms();
        }
        self.pending_delta.push_str(&text);
        self.arm(DELTA_FLUSH);
    }

    fn finish_text(&mut self, key: String, channel: DeltaChannel, text: Option<String>) {
        if self.turn.is_none() {
            return;
        }
        let streaming = self
            .stream
            .as_ref()
            .is_some_and(|s| s.key.as_deref() == Some(key.as_str()));
        if !streaming {
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                self.stream_text(channel, text, Some(key));
                self.end_stream();
            }
            return;
        }
        self.flush_delta();
        if let Some(final_text) = text
            && let Some(stream) = &mut self.stream
            && let ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } =
                &mut stream.item.body
            && *acc != final_text
        {
            *acc = final_text;
        }
        self.end_stream();
    }

    fn flush_delta(&mut self) {
        if self.pending_delta.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.pending_delta);
        let Some(stream) = &self.stream else { return };
        let event = ThreadEvent::AgentDelta {
            item_id: stream.item.item_id.clone(),
            turn_id: stream.item.turn_id.clone(),
            channel: stream.channel,
            text,
        };
        match self
            .store()
            .append_with_item(&self.thread_id, &event, Some(&stream.item), now_ms())
        {
            Ok(seq) => self.shared.hub.publish_thread(&self.thread_id, seq, &event),
            Err(err) => tracing::error!(thread = %self.thread_id, "delta append failed: {err}"),
        }
    }

    fn flush(&mut self) {
        self.flush_at = None;
        self.flush_delta();
        let dirty: Vec<String> = self.dirty_tools.drain().collect();
        for key in dirty {
            self.emit_tool(&key);
        }
    }

    fn end_stream(&mut self) {
        self.flush_delta();
        let Some(mut stream) = self.stream.take() else {
            return;
        };
        stream.item.status = ItemStatus::Completed;
        stream.item.updated_at = now_ms();
        if let ItemBody::Thought { duration_ms, .. } = &mut stream.item.body {
            *duration_ms = Some(stream.started.elapsed().as_millis() as u64);
        }
        if let ItemBody::AgentMsg { text } = &stream.item.body
            && self.mirroring
            && !text.trim().is_empty()
        {
            self.last_message = Some(text.clone());
        }
        match self
            .store()
            .finish_message(&self.thread_id, &stream.item, now_ms())
        {
            Ok(seq) => self.shared.hub.publish_thread(
                &self.thread_id,
                seq,
                &ThreadEvent::for_item(stream.item),
            ),
            Err(err) => tracing::error!(thread = %self.thread_id, "finish failed: {err}"),
        }
    }

    fn has_pending_permission(&self, tool_key: &str) -> bool {
        self.permissions.values().any(|p| p.tool_key == tool_key)
    }

    fn on_tool(&mut self, key: String, status: ItemStatus, mut body: ItemBody, urgent: bool) {
        if self.turn.is_none() {
            return;
        }
        if let ItemBody::Generic {
            result: Some(result),
            ..
        } = &mut body
        {
            crate::tool_images::retain_served_bytes(result);
        }
        let known = self.tools.contains_key(&key);
        if !known {
            self.end_stream();
        }
        let entry = self.tools.entry(key.clone()).or_insert_with(|| Tool {
            item_id: ItemId::new(),
            created_at: now_ms(),
            status,
            body: body.clone(),
        });
        entry.status = status;
        entry.body = body;
        if urgent || !known {
            self.dirty_tools.remove(&key);
            self.emit_tool(&key);
        } else {
            self.dirty_tools.insert(key);
            self.arm(TOOL_FLUSH);
        }
    }

    fn emit_tool(&mut self, key: &str) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        let approved = self.approved_tools.contains(key) && !self.has_pending_permission(key);
        let Some(tool) = self.tools.get(key) else {
            return;
        };
        let mut status = tool.status;
        if status == ItemStatus::Pending && approved {
            status = ItemStatus::Running;
        }
        let body = match self.subagents.get(key) {
            Some(child) => self.linked_body(
                child,
                self.working_subagents.contains(key),
                status,
                &tool.body,
            ),
            None => tool.body.clone(),
        };
        let item = Item {
            item_id: tool.item_id.clone(),
            turn_id,
            status,
            body,
            created_at: tool.created_at,
            updated_at: now_ms(),
        };
        let item_id = item.item_id.clone();
        if let Some(seq) = self.emit(ThreadEvent::for_item(item))
            && status.is_terminal()
            && let Err(err) = self
                .store()
                .compact_item_events(&self.thread_id, &item_id, seq)
        {
            tracing::error!(thread = %self.thread_id, "item compaction failed: {err}");
        }
    }

    fn scope_for(&self, request: &ApprovalRequest, action: ActionCode) -> Option<SessionScope> {
        if !request.offers_session || action == ActionCode::Delete {
            return None;
        }
        if request.session_covers_kind {
            return Some(SessionScope {
                key: format!("kind:{}", action.as_str()),
                label: None,
            });
        }
        SessionScope::for_request(action, request.command.as_deref())
    }

    fn on_question(&mut self, request_key: String, questions: Vec<Question>) {
        let Some(turn) = self.turn.clone() else {
            self.driver(DriverCommand::AnswerQuestion {
                request_key,
                answers: BTreeMap::new(),
            });
            return;
        };
        self.end_stream();
        let request_id = RequestId::new();
        let item = Item::new(
            turn,
            ItemStatus::Pending,
            ItemBody::Question {
                request_id: request_id.clone(),
                questions,
                answers: None,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item.clone()));
        self.questions
            .insert(request_id.clone(), (request_key, item));
        self.set_status(ThreadStatus::WaitingApproval);
        self.shared
            .mcp
            .notices
            .question_asked(&self.thread_id, &request_id);
    }

    fn settle_question(
        &mut self,
        request_id: &RequestId,
        status: ItemStatus,
        answers: Option<BTreeMap<String, Vec<String>>>,
    ) -> Option<String> {
        let (request_key, mut item) = self.questions.remove(request_id)?;
        if let ItemBody::Question {
            answers: stored, ..
        } = &mut item.body
        {
            *stored = answers;
        }
        item.status = status;
        item.updated_at = now_ms();
        self.emit(ThreadEvent::for_item(item));
        self.settle_status();
        self.shared
            .mcp
            .notices
            .question_settled(&self.thread_id, request_id);
        Some(request_key)
    }

    fn settle_status(&self) {
        if self.turn.is_none() {
            return;
        }
        if self.questions.is_empty() && self.permissions.is_empty() {
            self.set_status(ThreadStatus::Running);
        } else {
            self.set_status(ThreadStatus::WaitingApproval);
        }
    }

    fn answer_question(
        &mut self,
        request_id: &RequestId,
        answers: BTreeMap<String, Vec<String>>,
    ) -> Result<(), RpcError> {
        let request_key = self
            .settle_question(request_id, ItemStatus::Completed, Some(answers.clone()))
            .ok_or_else(|| RpcError::new(ErrorCode::NotFound).with("kind", "question"))?;
        self.driver(DriverCommand::AnswerQuestion {
            request_key,
            answers,
        });
        Ok(())
    }

    fn on_question_withdrawn(&mut self, request_key: &str) {
        let found = self
            .questions
            .iter()
            .find(|(_, (key, _))| key == request_key)
            .map(|(id, _)| id.clone());
        if let Some(request_id) = found {
            self.settle_question(&request_id, ItemStatus::Cancelled, None);
        }
    }

    fn on_approval(&mut self, request: ApprovalRequest) {
        if self.turn.is_none() {
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision: Decision::Deny,
            });
            return;
        }
        self.end_stream();
        let mut action = request.action;
        if action == ActionCode::Execute
            && request.command.as_deref().is_some_and(command_is_delete)
        {
            action = ActionCode::Delete;
        }
        let scope = self.scope_for(&request, action);
        let verdict = if request.always_ask {
            Verdict::Ask
        } else {
            self.mode().verdict(action)
        };
        let by_session = !request.always_ask
            && scope
                .as_ref()
                .is_some_and(|s| self.session_allow.contains(&s.key));
        let tool_key = request.tool_key.clone().unwrap_or_default();
        if verdict == Verdict::Allow || by_session {
            tracing::info!(
                target: "permission",
                thread = %self.thread_id,
                action = action.as_str(),
                command = request.command.as_deref().unwrap_or(""),
                by_session,
                "auto-allowed"
            );
            let decision = if by_session && request.session_covers_kind {
                Decision::AllowSession
            } else {
                Decision::AllowOnce
            };
            self.approved_tools.insert(tool_key.clone());
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision,
            });
            self.emit_tool(&tool_key);
            return;
        }
        let permission = PendingPermission {
            request_id: RequestId::new(),
            thread_id: self.thread_id.clone(),
            item_id: self.tools.get(&tool_key).map(|t| t.item_id.clone()),
            action,
            title: request.title.clone(),
            command: request.command.clone(),
            path: request.path.clone(),
            cwd: request
                .cwd
                .clone()
                .or_else(|| Some(self.cwd.display().to_string())),
            scope,
            created_at: now_ms(),
        };
        if let Err(err) = self.store().insert_permission(&permission, Some(&tool_key)) {
            tracing::error!(thread = %self.thread_id, "permission insert failed: {err}");
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision: Decision::Deny,
            });
            return;
        }
        self.permissions.insert(
            permission.request_id.clone(),
            Pending {
                always_ask: request.always_ask,
                request_key: request.request_key,
                tool_key: tool_key.clone(),
                permission: permission.clone(),
            },
        );
        self.emit(ThreadEvent::Permission {
            permission: permission.clone(),
            outcome: None,
        });
        self.shared
            .hub
            .publish_env(&EnvEvent::PermissionPending { permission });
        self.set_status(ThreadStatus::WaitingApproval);
        self.emit_tool(&tool_key);
    }

    fn on_approval_withdrawn(&mut self, request_key: &str) {
        let found = self
            .permissions
            .iter()
            .find(|(_, p)| p.request_key == request_key)
            .map(|(id, _)| id.clone());
        let Some(request_id) = found else {
            return;
        };
        let Some(pending) = self.permissions.remove(&request_id) else {
            return;
        };
        match self.store().resolve_permission(
            &request_id,
            PermissionOutcome::Cancelled,
            None,
            now_ms(),
        ) {
            Ok(permission) => {
                self.after_resolution(permission, PermissionOutcome::Cancelled, &pending.tool_key)
            }
            Err(err) => tracing::warn!(thread = %self.thread_id, "withdraw permission: {err}"),
        }
    }

    fn resolve(
        &mut self,
        request_id: &RequestId,
        decision: Decision,
        by: Option<&str>,
    ) -> Result<(), RpcError> {
        let Some(pending) = self.permissions.remove(request_id) else {
            return Err(match self.store().permission(request_id) {
                Ok((_, PermissionStatus::Pending)) => RpcError::new(ErrorCode::PermissionExpired),
                Ok(_) => RpcError::new(ErrorCode::AlreadyResolved),
                Err(err) => err.into(),
            });
        };
        let session_scope = match decision {
            Decision::AllowSession => pending.permission.scope.clone(),
            _ => None,
        };
        let outcome_code = match (decision, &session_scope) {
            (Decision::Deny, _) => PermissionOutcome::Denied,
            (Decision::AllowSession, Some(_)) => PermissionOutcome::ApprovedSession,
            _ => PermissionOutcome::ApprovedOnce,
        };
        let permission = self
            .store()
            .resolve_permission(request_id, outcome_code, by, now_ms())?;
        let answer = match (decision, &session_scope) {
            (Decision::AllowSession, None) => Decision::AllowOnce,
            (other, _) => other,
        };
        self.driver(DriverCommand::Answer {
            request_key: pending.request_key.clone(),
            decision: answer,
        });
        if !pending.always_ask
            && let Some(scope) = session_scope
        {
            self.session_allow.insert(scope.key);
        }
        if decision != Decision::Deny {
            self.approved_tools.insert(pending.tool_key.clone());
        }
        self.after_resolution(permission, outcome_code, &pending.tool_key);
        Ok(())
    }

    fn after_resolution(
        &mut self,
        permission: PendingPermission,
        outcome_code: PermissionOutcome,
        tool_key: &str,
    ) {
        let request_id = permission.request_id.clone();
        self.emit(ThreadEvent::Permission {
            permission,
            outcome: Some(outcome_code),
        });
        self.shared.hub.publish_env(&EnvEvent::PermissionResolved {
            request_id,
            thread_id: self.thread_id.clone(),
            outcome: outcome_code,
        });
        self.settle_status();
        self.emit_tool(tool_key);
    }

    fn cancel_questions(&mut self) {
        let pending: Vec<RequestId> = self.questions.keys().cloned().collect();
        for request_id in pending {
            self.settle_question(&request_id, ItemStatus::Cancelled, None);
        }
    }

    fn cancel_permissions(&mut self, outcome_code: PermissionOutcome) {
        let pending: Vec<Pending> = self.permissions.drain().map(|(_, p)| p).collect();
        for p in pending {
            match self.store().resolve_permission(
                &p.permission.request_id,
                outcome_code,
                None,
                now_ms(),
            ) {
                Ok(permission) => self.after_resolution(permission, outcome_code, &p.tool_key),
                Err(err) => tracing::warn!(thread = %self.thread_id, "cancel permission: {err}"),
            }
        }
    }

    fn end_turn(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        mut usage: Usage,
    ) {
        if usage.stream_ms.is_none() {
            usage.stream_ms = self
                .output_window
                .take()
                .map(|(first, last)| last.duration_since(first).as_millis() as u64)
                .filter(|ms| *ms > 0);
        }
        self.output_window = None;
        self.end_stream();
        self.flush();
        let Some(turn) = self.turn_id() else {
            return;
        };
        self.cancel_permissions(PermissionOutcome::Cancelled);
        self.cancel_questions();
        if let Some((code, text)) = failure {
            self.system_item(&turn, code, detail(&text));
        }
        self.finish_turn(&turn, stop, usage);
    }

    fn finish_turn(&mut self, turn: &TurnId, stop: StopReason, usage: Usage) {
        let at = now_ms();
        if let Err(err) = self.store().end_turn(turn, stop, usage.clone(), at) {
            tracing::error!(thread = %self.thread_id, "turn end save failed: {err}");
        }
        self.capture_checkpoint(turn);
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        tokio::spawn(async move {
            if let Err(error) = crate::git::status::refresh_thread(&shared, &thread).await {
                tracing::debug!(%thread, "unable to refresh Git status: {error}");
            }
        });
        if let Some((item_id, entries)) = self.plan.take() {
            let item = Item {
                item_id,
                turn_id: turn.clone(),
                status: ItemStatus::Completed,
                body: ItemBody::Plan { entries },
                created_at: at,
                updated_at: at,
            };
            self.emit(ThreadEvent::Plan { item });
        }
        self.emit(ThreadEvent::TurnEnded {
            turn_id: turn.clone(),
            stop_reason: stop,
            at,
            usage,
        });
        self.turn = None;
        self.interrupting = false;
        if std::mem::take(&mut self.mirroring) {
            self.report_to_parent(stop);
        }
        self.tools.clear();
        self.dirty_tools.clear();
        self.approved_tools.clear();
        if std::mem::take(&mut self.reload_pending) {
            self.drop_conn();
        }
        self.set_status(match stop {
            StopReason::Cancelled => ThreadStatus::Cancelled,
            StopReason::Failed => ThreadStatus::Failed,
            _ => ThreadStatus::Completed,
        });
        self.shared.worktree_sizes.invalidate(&self.cwd);
        self.request_checkout_cleanup();
        self.shared.mcp.notices.turn_ended(&self.thread_id, stop);
    }

    async fn checkpoint_baseline(&self, turn: &TurnId) {
        match self.store().turn_ordinal(turn) {
            Ok((thread, ordinal)) => {
                self.shared
                    .checkpoints
                    .baseline(self.store(), &thread, &self.cwd, ordinal.saturating_sub(1))
                    .await;
            }
            Err(err) => {
                tracing::warn!(thread = %self.thread_id, "checkpoint turn lookup failed: {err}")
            }
        }
    }

    fn capture_checkpoint(&self, turn: &TurnId) {
        self.shared.checkpoints.spawn_capture(
            self.shared.store.clone(),
            turn.clone(),
            self.cwd.clone(),
        );
    }

    fn cancel(&mut self) {
        if self.turn.is_none() {
            return;
        }
        self.interrupting = true;
        self.driver(DriverCommand::Interrupt);
        self.cancel_permissions(PermissionOutcome::Cancelled);
        self.cancel_questions();
    }

    fn switch_agent(&mut self, patch: &ThreadUpdateParams) -> Result<ThreadSummary, RpcError> {
        if self.turn.is_some() || self.store().queue_len(&self.thread_id)? > 0 {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        let thread = self.store().update_thread(patch, now_ms())?;
        self.reset_driver();
        Ok(thread)
    }

    async fn roll_back(
        &mut self,
        params: &s1_protocol::checkpoint::CheckpointRollbackParams,
    ) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError> {
        let (_, _reservation) = self.shared.reserve_thread(&self.thread_id).await?;
        if self.turn.is_some() || self.store().queue_len(&self.thread_id)? > 0 {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        let current = shared.store.thread(&thread)?;
        if current.worktree_removed {
            return Err(RpcError::not_found("worktree", &thread));
        }
        let cwd = match current.worktree_path {
            Some(path) => PathBuf::from(path),
            None => PathBuf::from(shared.store.project(&current.project_id)?.workspace_root),
        };
        crate::rollback::roll_back(&shared, &thread, &cwd, params, || self.reset_driver()).await
    }

    fn reset_driver(&mut self) {
        self.drop_conn();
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
                .enabled()
        {
            self.shared.worktree_cleanup_requested.notify_one();
        }
    }

    fn drop_conn(&mut self) {
        let had_session = if let Some(conn) = self.conn.take() {
            let _ = conn.commands.send(DriverCommand::Shutdown);
            true
        } else {
            false
        };
        self.shared.mcp.rosters.close(&self.thread_id);
        if had_session {
            self.request_checkout_cleanup();
        }
        self.forget_kind_allows();
    }

    fn shutdown(&mut self) {
        self.cancel();
        self.drop_conn();
    }

    fn on_subagent(&mut self, key: String, update: SubagentUpdate) {
        let known = self.subagents.contains_key(&key);
        let Some(child) = self.subagent_thread(&key, &update) else {
            return;
        };
        if !known && self.tools.contains_key(&key) {
            self.emit_tool(&key);
        }
        let ended = matches!(&update, SubagentUpdate::Event(event) if matches!(**event, DriverEvent::TurnEnded { .. }));
        if ended {
            self.working_subagents.remove(&key);
        } else {
            self.working_subagents.insert(key.clone());
        }
        if matches!(update, SubagentUpdate::Started { .. }) {
            return;
        }
        handle(&self.shared, &child).send(Command::Mirror {
            parent: self.thread_id.clone(),
            proxy: self.conn.as_ref().map(|c| c.commands.clone()),
            update,
        });
    }

    fn subagent_thread(&mut self, key: &str, update: &SubagentUpdate) -> Option<ThreadId> {
        if let Some(child) = self.subagents.get(key) {
            return Some(child.clone());
        }
        let (title, model) = match update {
            SubagentUpdate::Started { title, model } => (title.clone(), model.clone()),
            _ => (None, None),
        };
        let parent = self.store().thread(&self.thread_id).ok()?;
        let title = title
            .or_else(|| match self.tools.get(key).map(|t| &t.body) {
                Some(ItemBody::Generic { target, .. }) => target.clone(),
                _ => None,
            })
            .unwrap_or_default();
        let created = self.store().create_thread(
            NewThread {
                project_id: parent.project_id.clone(),
                parent_thread_id: Some(parent.thread_id.clone()),
                title,
                agent_id: parent.agent_id.clone(),
                model_id: model.or(parent.model_id.clone()),
                effort: None,
                permission_mode: parent.permission_mode,
                interaction_mode: parent.interaction_mode,
                created_by: Actor::Agent,
                creation_source: CreationSource::Provider,
            },
            now_ms(),
        );
        let child = match created {
            Ok(child) => child,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "subagent thread create failed: {err}");
                return None;
            }
        };
        let placed = match parent.worktree_path.as_deref().filter(|p| !p.is_empty()) {
            Some(path) => {
                self.store()
                    .set_worktree(&child.thread_id, path, parent.branch.as_deref())
            }
            None => self
                .store()
                .set_branch(&child.thread_id, parent.branch.as_deref())
                .and_then(|()| self.store().thread(&child.thread_id)),
        };
        self.shared.hub.publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(placed.unwrap_or(child.clone())),
        });
        self.subagents
            .insert(key.to_owned(), child.thread_id.clone());
        Some(child.thread_id)
    }

    fn linked_body(
        &self,
        child: &ThreadId,
        working: bool,
        status: ItemStatus,
        body: &ItemBody,
    ) -> ItemBody {
        let ItemBody::Generic {
            action: ActionCode::Delegate,
            target,
            result,
            ..
        } = body
        else {
            return body.clone();
        };
        let task_status = match status {
            ItemStatus::Pending => DelegationStatus::Starting,
            ItemStatus::Failed => DelegationStatus::Failed,
            ItemStatus::Cancelled => DelegationStatus::Cancelled,
            ItemStatus::Completed if !working => DelegationStatus::Completed,
            ItemStatus::Running | ItemStatus::Completed => DelegationStatus::Running,
        };
        ItemBody::Delegation {
            task_id: TaskId::from_raw(""),
            child_thread_id: Some(child.clone()),
            agent_id: self
                .store()
                .thread(&self.thread_id)
                .map(|t| t.agent_id)
                .unwrap_or_default(),
            task: target.clone().unwrap_or_default(),
            task_status,
            conclusion: result
                .as_ref()
                .and_then(Value::as_str)
                .filter(|_| !working)
                .map(str::to_owned),
        }
    }

    fn report_to_parent(&mut self, stop: StopReason) {
        let message = self.last_message.take();
        let Some(parent) = self
            .store()
            .thread(&self.thread_id)
            .ok()
            .and_then(|t| t.parent_thread_id)
        else {
            return;
        };
        let Some(mut item) = self.store().timeline(&parent).ok().and_then(|items| {
            items.into_iter().rev().find(|item| {
                matches!(&item.body, ItemBody::Delegation { child_thread_id: Some(child), .. } if *child == self.thread_id)
            })
        }) else {
            return;
        };
        let (status, settled) = match stop {
            StopReason::Failed => (ItemStatus::Failed, DelegationStatus::Failed),
            StopReason::Cancelled => (ItemStatus::Cancelled, DelegationStatus::Cancelled),
            _ => (ItemStatus::Completed, DelegationStatus::Completed),
        };
        if let ItemBody::Delegation {
            task_status,
            conclusion,
            ..
        } = &mut item.body
        {
            *task_status = settled;
            if message.is_some() {
                *conclusion = message;
            }
        }
        item.status = status;
        item.updated_at = now_ms();
        let event = ThreadEvent::for_item(item);
        match self.store().append(&parent, &event, now_ms()) {
            Ok(seq) => self.shared.hub.publish_thread(&parent, seq, &event),
            Err(err) => tracing::error!(thread = %parent, "subagent row update failed: {err}"),
        }
    }

    fn end_subagents(&mut self) {
        let ended = DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            failure: None,
            usage: Usage::default(),
        };
        self.working_subagents.clear();
        for child in self.subagents.values() {
            handle(&self.shared, child).send(Command::Mirror {
                parent: self.thread_id.clone(),
                proxy: None,
                update: SubagentUpdate::Event(Box::new(ended.clone())),
            });
        }
    }

    fn on_mirror(
        &mut self,
        parent: ThreadId,
        proxy: Option<mpsc::UnboundedSender<DriverCommand>>,
        update: SubagentUpdate,
    ) {
        if self.turn.is_some() && !self.mirroring {
            return;
        }
        if proxy.is_some() {
            self.proxy = proxy;
        }
        match update {
            SubagentUpdate::Started { .. } => {}
            SubagentUpdate::Prompt(text) => {
                self.begin_mirror();
                self.mirror_prompt(parent, text);
            }
            SubagentUpdate::Event(event) => match *event {
                DriverEvent::TurnEnded { .. } if self.turn.is_none() => {}
                DriverEvent::Ready { .. }
                | DriverEvent::ResumeFailed { .. }
                | DriverEvent::TurnCursor { .. }
                | DriverEvent::Exited { .. }
                | DriverEvent::SteerRejected { .. }
                | DriverEvent::BackgroundTasks(_)
                | DriverEvent::GitStatus(_)
                | DriverEvent::Limits(_)
                | DriverEvent::Subagent { .. } => {}
                event => {
                    self.begin_mirror();
                    self.on_driver_event(event);
                }
            },
        }
    }

    fn begin_mirror(&mut self) {
        if self.turn.is_some() {
            return;
        }
        let turn_id = TurnId::new();
        let at = now_ms();
        if let Err(err) = self
            .store()
            .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
        {
            tracing::error!(thread = %self.thread_id, "mirrored turn insert failed: {err}");
            return;
        }
        self.emit(ThreadEvent::TurnStarted {
            turn_id: turn_id.clone(),
            trigger: TurnTrigger::User,
            at,
        });
        self.turn = Some(turn_id);
        self.output_window = None;
        self.mirroring = true;
        self.last_message = None;
        self.set_status(ThreadStatus::Running);
    }

    fn mirror_prompt(&mut self, parent: ThreadId, text: String) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        self.end_stream();
        let agent_id = self
            .store()
            .thread(&parent)
            .map(|t| t.agent_id)
            .unwrap_or_default();
        let item = Item::new(
            turn_id,
            ItemStatus::Completed,
            ItemBody::UserMsg {
                text,
                client_msg_id: None,
                delegated_from: Some(DelegatedFrom {
                    parent_thread_id: parent,
                    agent_id,
                }),
                attachments: Vec::new(),
                context: None,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::for_item(item));
    }

    fn seed_own_history(&self) {
        let Ok(thread) = self.store().thread(&self.thread_id) else {
            return;
        };
        if thread.creation_source != CreationSource::Provider
            || self
                .store()
                .agent_session(&self.thread_id)
                .ok()
                .flatten()
                .is_some()
        {
            return;
        }
        let Some(source_run_id) = self
            .store()
            .runs(&self.thread_id)
            .ok()
            .and_then(|runs| runs.last().map(|run| run.turn_id.clone()))
        else {
            return;
        };
        let at = now_ms();
        let transfer = ContextTransfer {
            transfer_id: crate::mcp::tools::transfer::transfer_id(
                TransferKind::Fork,
                &self.thread_id,
                &self.thread_id,
            ),
            kind: TransferKind::Fork,
            source_thread_id: self.thread_id.clone(),
            target_thread_id: self.thread_id.clone(),
            source_run_id: Some(source_run_id),
            status: TransferStatus::Pending,
            error: None,
            created_by: Actor::System,
            created_at: at,
            updated_at: at,
        };
        if let Err(err) = self.store().insert_transfer(&transfer) {
            tracing::warn!(thread = %self.thread_id, "subagent history seed failed: {err}");
        }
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
