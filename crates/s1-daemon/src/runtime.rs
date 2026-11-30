use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_acp::AgentProcess;
use s1_acp::client::{AcpClient, AgentEvent, TerminalRequest, classify};
use s1_acp::jsonrpc::{Incoming, JsonRpcError, RpcFailure, RpcPeer};
use s1_acp::normalize::{NormalizeContext, ToolCallTracker, normalize_items};
use s1_acp::schema::{
    ContentBlock, PermissionOption, PermissionOptionKind, PromptResponse, RequestPermissionRequest,
    SessionUpdate, StopReason as AcpStopReason, ToolKind,
};
use s1_acp::terminal::{TerminalEvent, TerminalManager, TerminalSnapshot, display_command};
use s1_protocol::event::{
    DeltaChannel, EnvEvent, PermissionOutcome, StopReason, ThreadEvent, TurnTrigger, Usage,
};
use s1_protocol::ids::{ItemId, RequestId, ThreadId, TurnId};
use s1_protocol::item::{
    ActionCode, ContextResetReason, Item, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus,
    SystemCode,
};
use s1_protocol::model::{PendingPermission, ThreadStatus, now_ms};
use s1_protocol::permission::{Decision, PermissionMode, SessionScope, Verdict, command_is_delete};
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::{ApprovalRequest, DriverCommand, DriverEvent, Env, SessionConfig, StartError};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::hub::Hub;
use crate::launcher::{AgentLauncher, LaunchError};
use crate::modes;
use crate::store::{QueuedMessage, Store};

type SystemNote = (SystemCode, Map<String, Value>);
type TurnResult = Result<Result<PromptResponse, RpcFailure>, tokio::task::JoinError>;

const DELTA_FLUSH: Duration = Duration::from_millis(75);
const TOOL_FLUSH: Duration = Duration::from_millis(250);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(60);
const CLIENT_NAME: &str = "s1-daemon";

#[derive(Clone)]
pub struct Shared {
    pub store: Arc<Store>,
    pub hub: Arc<Hub>,
    pub launcher: Arc<dyn AgentLauncher>,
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
    FreshContext {
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
    ModeChanged(PermissionMode),
    Shutdown {
        reply: oneshot::Sender<()>,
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

    pub async fn fresh_context(&self) -> Result<(), RpcError> {
        let (reply, rx) = oneshot::channel();
        if !self.send(Command::FreshContext { reply }) {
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
    let (terminals, terminal_rx) = TerminalManager::new();
    let runtime = Runtime {
        shared,
        thread_id,
        rx,
        conn: None,
        terminals,
        terminal_rx,
        tracker: ToolCallTracker::default(),
        turn: None,
        stream: None,
        pending_delta: String::new(),
        flush_at: None,
        dirty_tools: HashSet::new(),
        permissions: HashMap::new(),
        approved_tools: HashSet::new(),
        session_allow: HashSet::new(),
        approved_exec: 0,
        plan: None,
        cwd: PathBuf::new(),
        native_tools: HashMap::new(),
    };
    tokio::spawn(runtime.run());
    RuntimeHandle { tx }
}

struct AcpConn {
    client: AcpClient,
    process: Option<AgentProcess>,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    session_id: String,
    modes: Vec<String>,
}

struct NativeConn {
    commands: mpsc::UnboundedSender<DriverCommand>,
    events: mpsc::UnboundedReceiver<DriverEvent>,
}

enum Conn {
    Acp(Box<AcpConn>),
    Native(NativeConn),
}

enum AgentInput {
    Acp(Option<Incoming>),
    Native(Option<DriverEvent>),
}

struct NativeTool {
    item_id: ItemId,
    created_at: i64,
    status: ItemStatus,
    body: ItemBody,
}

struct Turn {
    turn_id: TurnId,
    prompt: Option<JoinHandle<Result<PromptResponse, RpcFailure>>>,
}

struct Stream {
    item: Item,
    channel: DeltaChannel,
    message_id: Option<String>,
    started: Instant,
}

enum Reply {
    Acp {
        rpc_id: Value,
        options: Vec<PermissionOption>,
    },
    Native {
        request_key: String,
    },
}

struct PendingAcp {
    reply: Reply,
    tool_call_id: String,
    permission: PendingPermission,
}

struct Runtime {
    shared: Shared,
    thread_id: ThreadId,
    rx: mpsc::UnboundedReceiver<Command>,
    conn: Option<Conn>,
    terminals: TerminalManager,
    terminal_rx: mpsc::UnboundedReceiver<TerminalEvent>,
    tracker: ToolCallTracker,
    turn: Option<Turn>,
    stream: Option<Stream>,
    pending_delta: String,
    flush_at: Option<Instant>,
    dirty_tools: HashSet<String>,
    permissions: HashMap<RequestId, PendingAcp>,
    approved_tools: HashSet<String>,
    session_allow: HashSet<String>,
    approved_exec: u32,
    plan: Option<(ItemId, Vec<PlanEntry>)>,
    cwd: PathBuf,
    native_tools: HashMap<String, NativeTool>,
}

struct Ctx<'a> {
    cwd: &'a Path,
    terminals: &'a TerminalManager,
}

impl NormalizeContext for Ctx<'_> {
    fn cwd(&self) -> Option<&Path> {
        Some(self.cwd)
    }

    fn terminal(&self, terminal_id: &str) -> Option<TerminalSnapshot> {
        self.terminals.snapshot(terminal_id)
    }
}

enum Failure {
    Rpc(RpcError, SystemCode),
}

impl Runtime {
    async fn run(mut self) {
        if let Ok(thread) = self.shared.store.thread(&self.thread_id)
            && let Ok(project) = self.shared.store.project(&thread.project_id)
        {
            self.cwd = PathBuf::from(project.workspace_root);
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
                        self.shutdown().await;
                        let _ = reply.send(());
                        break;
                    }
                    Some(command) => self.on_command(command).await,
                },
                input = next_agent(&mut self.conn) => match input {
                    AgentInput::Acp(Some(message)) => self.on_incoming(message).await,
                    AgentInput::Acp(None) => self.on_agent_closed().await,
                    AgentInput::Native(Some(event)) => self.on_driver_event(event),
                    AgentInput::Native(None) => self.on_driver_closed(),
                },
                Some(event) = self.terminal_rx.recv() => self.on_terminal_event(event),
                result = join_turn(&mut self.turn) => self.on_turn_end(result).await,
                _ = sleep_until(flush_at) => self.flush(),
            }
        }
    }

    fn store(&self) -> &Store {
        &self.shared.store
    }

    fn turn_id(&self) -> Option<TurnId> {
        self.turn.as_ref().map(|t| t.turn_id.clone())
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
                self.shared
                    .hub
                    .publish_env(&EnvEvent::ThreadUpserted { thread });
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

    async fn start_next(&mut self) {
        let entry = match self.store().next_queued(&self.thread_id) {
            Ok(Some(entry)) => entry,
            Ok(None) => return,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                return;
            }
        };
        self.start_turn(entry).await;
    }

    async fn start_turn(&mut self, entry: QueuedMessage) {
        let turn_id = TurnId::new();
        let at = now_ms();
        if let Err(err) = self
            .store()
            .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
        {
            tracing::error!(thread = %self.thread_id, "turn insert failed: {err}");
            return;
        }
        self.emit(ThreadEvent::TurnStarted {
            turn_id: turn_id.clone(),
            trigger: TurnTrigger::User,
            at,
        });
        match self.store().deliver_queued(&entry, &turn_id, at) {
            Ok((seq, item)) => {
                self.shared.hub.publish_thread(
                    &self.thread_id,
                    seq,
                    &ThreadEvent::UserMsg { item },
                );
            }
            Err(err) => tracing::error!(thread = %self.thread_id, "deliver failed: {err}"),
        }
        self.set_status(ThreadStatus::Running);
        if let Err(Failure::Rpc(error, code)) = self.ensure_conn(&turn_id).await {
            let mut params = Map::new();
            params.insert("error".into(), json!(error.code.as_str()));
            for (k, v) in error.params {
                params.insert(k, v);
            }
            self.system_item(&turn_id, code, params);
            self.finish_turn(&turn_id, StopReason::Failed);
            return;
        }
        let text = entry.text;
        match &self.conn {
            Some(Conn::Acp(conn)) => {
                let client = conn.client.clone();
                let session = conn.session_id.clone();
                let prompt = tokio::spawn(async move {
                    let block: ContentBlock =
                        serde_json::from_value(json!({ "type": "text", "text": text }))?;
                    client.prompt(&session, vec![block]).await
                });
                self.turn = Some(Turn {
                    turn_id,
                    prompt: Some(prompt),
                });
            }
            Some(Conn::Native(conn)) => {
                let sent = conn.commands.send(DriverCommand::Prompt { text }).is_ok();
                self.turn = Some(Turn {
                    turn_id: turn_id.clone(),
                    prompt: None,
                });
                if !sent {
                    self.conn = None;
                    self.end_native_turn(
                        StopReason::Failed,
                        Some((SystemCode::AgentExited, String::new())),
                        Usage::default(),
                    );
                }
            }
            None => {}
        }
    }

    async fn ensure_conn(&mut self, turn: &TurnId) -> Result<(), Failure> {
        if self.conn.is_some() {
            return Ok(());
        }
        let thread = self
            .store()
            .thread(&self.thread_id)
            .map_err(|e| Failure::Rpc(e.into(), SystemCode::AgentError))?;
        let config = SessionConfig {
            thread_key: self.thread_id.to_string(),
            cwd: self.cwd.clone(),
            env: Env::new(),
            program: String::new(),
            mode: thread.permission_mode,
            resume: self.store().acp_session(&self.thread_id).ok().flatten(),
            model: thread.model_id.clone(),
            title: Some(thread.title.clone()).filter(|t| !t.is_empty()),
            client_name: "s1code".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
        };
        if let Some(start) = self.shared.launcher.start_native(&thread.agent_id, config) {
            let handle = start.await.map_err(|e| {
                let (code, system) = match &e {
                    StartError::NotInstalled(_) => {
                        (ErrorCode::AgentNotFound, SystemCode::AgentError)
                    }
                    StartError::AuthRequired(_) => {
                        (ErrorCode::AgentAuthRequired, SystemCode::AgentAuthRequired)
                    }
                    StartError::Failed(_) => (ErrorCode::AgentStartFailed, SystemCode::AgentError),
                };
                Failure::Rpc(
                    RpcError::new(code)
                        .with("agent_id", thread.agent_id.clone())
                        .with("detail", e.to_string()),
                    system,
                )
            })?;
            self.conn = Some(Conn::Native(NativeConn {
                commands: handle.commands,
                events: handle.events,
            }));
            return Ok(());
        }
        let launched = self
            .shared
            .launcher
            .launch(&thread.agent_id, &self.cwd, None)
            .map_err(|e| {
                let code = match &e {
                    LaunchError::Unknown(_) | LaunchError::NotInstalled(_) => {
                        ErrorCode::AgentNotFound
                    }
                    LaunchError::Io(_) => ErrorCode::AgentStartFailed,
                };
                Failure::Rpc(
                    RpcError::new(code)
                        .with("agent_id", thread.agent_id.clone())
                        .with("detail", e.to_string()),
                    SystemCode::AgentError,
                )
            })?;
        let mut incoming = launched.incoming;
        let mut process = launched.process;
        let client = AcpClient::new(launched.peer);
        let init = tokio::time::timeout(
            HANDSHAKE_TIMEOUT,
            client.initialize(CLIENT_NAME, env!("CARGO_PKG_VERSION")),
        )
        .await;
        let init = match init {
            Ok(Ok(init)) => init,
            other => {
                if let Some(p) = process.as_mut() {
                    p.shutdown().await;
                }
                return Err(handshake_failure(other.ok(), &thread.agent_id));
            }
        };
        let previous = self.store().acp_session(&self.thread_id).ok().flatten();
        let mut session = None;
        let mut modes_available = Vec::new();
        if let Some(prev) = previous.filter(|_| init.agent_capabilities.load_session) {
            match client.load_session(&prev, &self.cwd, &[]).await {
                Ok(value) => {
                    modes_available = mode_ids(value.get("modes"));
                    session = Some(prev);
                    while incoming.try_recv().is_ok() {}
                }
                Err(err) => {
                    tracing::warn!(thread = %self.thread_id, "session/load failed: {err}");
                    let item = Item::new(
                        turn.clone(),
                        ItemStatus::Completed,
                        ItemBody::ContextReset {
                            reason: ContextResetReason::ResumeFailed,
                        },
                        now_ms(),
                    );
                    self.emit(ThreadEvent::ContextReset { item });
                }
            }
        }
        let session = match session {
            Some(s) => s,
            None => match client.new_session(&self.cwd, &[]).await {
                Ok(resp) => {
                    modes_available = resp
                        .modes
                        .as_ref()
                        .map(|m| {
                            m.available_modes
                                .iter()
                                .map(|m| m.id.0.to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                    resp.session_id.0.to_string()
                }
                Err(err) => {
                    if let Some(p) = process.as_mut() {
                        p.shutdown().await;
                    }
                    return Err(handshake_failure::<()>(Some(Err(err)), &thread.agent_id));
                }
            },
        };
        let _ = self
            .store()
            .set_acp_session(&self.thread_id, Some(&session));
        if let Some(mode_id) = modes::mode_id(thread.permission_mode, &modes_available)
            && let Err(err) = client.set_mode(&session, &mode_id).await
        {
            tracing::warn!(thread = %self.thread_id, "set_mode {mode_id} failed: {err}");
        }
        self.conn = Some(Conn::Acp(Box::new(AcpConn {
            client,
            process,
            incoming,
            session_id: session,
            modes: modes_available,
        })));
        Ok(())
    }

    async fn on_command(&mut self, command: Command) {
        match command {
            Command::Wake | Command::Shutdown { .. } => {}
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
            Command::FreshContext { reply } => {
                let result = self.fresh_context().await;
                let _ = reply.send(result);
            }
            Command::ModeChanged(mode) => {
                self.forget_kind_allows();
                if let Some(Conn::Native(conn)) = &self.conn {
                    let _ = conn.commands.send(DriverCommand::SetMode(mode));
                } else if let Some(Conn::Acp(conn)) = &self.conn
                    && let Some(mode_id) = modes::mode_id(mode, &conn.modes)
                {
                    let client = conn.client.clone();
                    let session = conn.session_id.clone();
                    tokio::spawn(async move {
                        if let Err(err) = client.set_mode(&session, &mode_id).await {
                            tracing::warn!("set_mode {mode_id} failed: {err}");
                        }
                    });
                }
            }
        }
    }

    fn peer(&self) -> Option<&RpcPeer> {
        match &self.conn {
            Some(Conn::Acp(c)) => Some(c.client.peer()),
            _ => None,
        }
    }

    fn driver(&self, command: DriverCommand) -> bool {
        match &self.conn {
            Some(Conn::Native(c)) => c.commands.send(command).is_ok(),
            _ => false,
        }
    }

    fn respond(&self, id: Value, result: Result<Value, JsonRpcError>) {
        if let Some(peer) = self.peer() {
            let _ = peer.respond(id, result);
        }
    }

    async fn on_incoming(&mut self, message: Incoming) {
        match classify(message) {
            AgentEvent::Update(note) => self.on_update(note.update),
            AgentEvent::Permission { id, request } => self.on_permission(id, *request),
            AgentEvent::Terminal { id, request } => self.on_terminal_request(id, request),
            AgentEvent::Unsupported {
                id: Some(id),
                method,
            } => self.respond(id, Err(JsonRpcError::method_not_found(&method))),
            AgentEvent::Malformed {
                id: Some(id),
                error,
                ..
            } => self.respond(id, Err(JsonRpcError::invalid_params(error))),
            AgentEvent::Unsupported { .. } | AgentEvent::Malformed { .. } => {}
        }
    }

    fn on_driver_event(&mut self, event: DriverEvent) {
        match event {
            DriverEvent::Ready { native_id } => {
                let _ = self
                    .store()
                    .set_acp_session(&self.thread_id, Some(&native_id));
            }
            DriverEvent::ResumeFailed { detail } => {
                tracing::warn!(thread = %self.thread_id, "resume failed: {detail}");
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
                    self.stream_text(channel, delta, Some(key));
                }
            }
            DriverEvent::TextDone { key, channel, text } => self.finish_text(key, channel, text),
            DriverEvent::Tool {
                key,
                status,
                body,
                urgent,
            } => self.on_native_tool(key, status, body, urgent),
            DriverEvent::Plan { entries } => {
                if self.turn.is_some() {
                    self.upsert_plan(entries);
                }
            }
            DriverEvent::Approval(request) => self.on_native_approval(request),
            DriverEvent::ApprovalWithdrawn { request_key } => {
                self.on_approval_withdrawn(&request_key)
            }
            DriverEvent::TurnEnded {
                stop,
                failure,
                usage,
            } => self.end_native_turn(stop, failure, usage),
            DriverEvent::Exited { detail } => {
                self.conn = None;
                self.forget_kind_allows();
                if self.turn.is_some() {
                    self.end_native_turn(
                        StopReason::Failed,
                        Some((SystemCode::AgentExited, detail)),
                        Usage::default(),
                    );
                }
            }
        }
    }

    fn forget_kind_allows(&mut self) {
        self.session_allow.retain(|key| !key.starts_with("kind:"));
    }

    fn on_driver_closed(&mut self) {
        self.conn = None;
        if self.turn.is_some() {
            self.end_native_turn(
                StopReason::Failed,
                Some((SystemCode::AgentExited, String::new())),
                Usage::default(),
            );
        }
    }

    fn finish_text(&mut self, key: String, channel: DeltaChannel, text: Option<String>) {
        if self.turn.is_none() {
            return;
        }
        let streaming = self
            .stream
            .as_ref()
            .is_some_and(|s| s.message_id.as_deref() == Some(key.as_str()));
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

    fn on_native_tool(&mut self, key: String, status: ItemStatus, body: ItemBody, urgent: bool) {
        if self.turn.is_none() {
            return;
        }
        let known = self.native_tools.contains_key(&key);
        if !known {
            self.end_stream();
        }
        let entry = self
            .native_tools
            .entry(key.clone())
            .or_insert_with(|| NativeTool {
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

    fn emit_native_tool(&mut self, key: &str, turn_id: &TurnId) {
        let approved = self.approved_tools.contains(key) && !self.has_pending_permission(key);
        let Some(tool) = self.native_tools.get(key) else {
            return;
        };
        let mut status = tool.status;
        if status == ItemStatus::Pending && approved {
            status = ItemStatus::Running;
        }
        let item = Item {
            item_id: tool.item_id.clone(),
            turn_id: turn_id.clone(),
            status,
            body: tool.body.clone(),
            created_at: tool.created_at,
            updated_at: now_ms(),
        };
        let item_id = item.item_id.clone();
        if let Some(seq) = self.emit(ThreadEvent::Item { item })
            && status.is_terminal()
        {
            let _ = self
                .store()
                .compact_item_events(&self.thread_id, &item_id, seq);
        }
    }

    fn native_scope(&self, request: &ApprovalRequest, action: ActionCode) -> Option<SessionScope> {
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

    fn on_native_approval(&mut self, request: ApprovalRequest) {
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
        let scope = self.native_scope(&request, action);
        let verdict = if request.always_ask {
            Verdict::Ask
        } else {
            self.mode().verdict(action)
        };
        let by_session = scope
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
            item_id: self.native_tools.get(&tool_key).map(|t| t.item_id.clone()),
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
        if let Err(err) = self
            .store()
            .insert_permission(&permission, Some(&tool_key), "[]")
        {
            tracing::error!(thread = %self.thread_id, "permission insert failed: {err}");
            self.driver(DriverCommand::Answer {
                request_key: request.request_key,
                decision: Decision::Deny,
            });
            return;
        }
        self.permissions.insert(
            permission.request_id.clone(),
            PendingAcp {
                reply: Reply::Native {
                    request_key: request.request_key,
                },
                tool_call_id: tool_key.clone(),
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
        let found = self.permissions.iter().find_map(|(id, p)| match &p.reply {
            Reply::Native { request_key: key } if key == request_key => Some(id.clone()),
            _ => None,
        });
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
            Ok(permission) => self.after_resolution(
                permission,
                PermissionOutcome::Cancelled,
                &pending.tool_call_id,
            ),
            Err(err) => tracing::warn!(thread = %self.thread_id, "withdraw permission: {err}"),
        }
    }

    fn end_native_turn(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        usage: Usage,
    ) {
        self.end_stream();
        self.flush();
        let Some(turn) = self.turn_id() else {
            return;
        };
        self.cancel_permissions(PermissionOutcome::Cancelled);
        if let Some((code, text)) = failure {
            self.system_item(&turn, code, detail(&text));
        }
        self.finish_turn_with(&turn, stop, usage);
    }

    fn on_update(&mut self, update: SessionUpdate) {
        if self.turn.is_none() {
            return;
        }
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                let message_id = chunk.message_id.as_ref().map(|m| m.0.to_string());
                self.stream_text(DeltaChannel::Message, text_of(&chunk.content), message_id);
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                let message_id = chunk.message_id.as_ref().map(|m| m.0.to_string());
                self.stream_text(DeltaChannel::Thought, text_of(&chunk.content), message_id);
            }
            SessionUpdate::ToolCall(call) => {
                self.end_stream();
                let key = call.tool_call_id.0.to_string();
                self.tracker.on_call(call, now_ms());
                self.emit_tool(&key);
            }
            SessionUpdate::ToolCallUpdate(update) => {
                let key = update.tool_call_id.0.to_string();
                let structural = update.fields.status.is_some()
                    || update.fields.raw_input.is_some()
                    || update.fields.content.is_some()
                    || update.fields.title.is_some()
                    || update.fields.raw_output.is_some()
                    || self.tracker.get(&key).is_none();
                self.tracker.on_update(update, now_ms());
                if structural {
                    self.dirty_tools.remove(&key);
                    self.emit_tool(&key);
                } else {
                    self.dirty_tools.insert(key);
                    self.arm(TOOL_FLUSH);
                }
            }
            SessionUpdate::Plan(plan) => {
                let entries: Vec<PlanEntry> = plan
                    .entries
                    .iter()
                    .map(|e| PlanEntry {
                        content: e.content.clone(),
                        status: match serde_json::to_value(&e.status)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .as_deref()
                        {
                            Some("completed") => PlanEntryStatus::Completed,
                            Some("in_progress") => PlanEntryStatus::InProgress,
                            _ => PlanEntryStatus::Pending,
                        },
                    })
                    .collect();
                self.upsert_plan(entries);
            }
            _ => {}
        }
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

    fn stream_text(&mut self, channel: DeltaChannel, text: String, message_id: Option<String>) {
        if text.is_empty() {
            return;
        }
        let switch = self.stream.as_ref().is_some_and(|s| {
            s.channel != channel || (message_id.is_some() && s.message_id != message_id)
        });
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
                message_id,
                started: Instant::now(),
            });
        }
        if let Some(stream) = &mut self.stream {
            match &mut stream.item.body {
                ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } => {
                    acc.push_str(&text)
                }
                _ => {}
            }
            stream.item.updated_at = now_ms();
        }
        self.pending_delta.push_str(&text);
        self.arm(DELTA_FLUSH);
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

    fn has_pending_permission(&self, tool_call_id: &str) -> bool {
        self.permissions
            .values()
            .any(|p| p.tool_call_id == tool_call_id)
    }

    fn emit_tool(&mut self, key: &str) {
        let Some(turn_id) = self.turn_id() else {
            return;
        };
        if self.native_tools.contains_key(key) {
            self.emit_native_tool(key, &turn_id);
            return;
        }
        let Some(tracked) = self.tracker.get(key) else {
            return;
        };
        let ctx = Ctx {
            cwd: &self.cwd,
            terminals: &self.terminals,
        };
        let created_at = tracked.first_seen;
        let items = normalize_items(tracked, &ctx);
        let approved = self.approved_tools.contains(key) && !self.has_pending_permission(key);
        for (item_id, mut status, body) in items {
            if status == ItemStatus::Pending && approved {
                status = ItemStatus::Running;
            }
            let item = Item {
                item_id: item_id.clone(),
                turn_id: turn_id.clone(),
                status,
                body,
                created_at,
                updated_at: now_ms(),
            };
            if let Some(seq) = self.emit(ThreadEvent::Item { item })
                && status.is_terminal()
            {
                let _ = self
                    .store()
                    .compact_item_events(&self.thread_id, &item_id, seq);
            }
        }
    }

    fn on_permission(&mut self, rpc_id: Value, request: RequestPermissionRequest) {
        if self.turn.is_none() {
            self.respond(rpc_id, Ok(json!({ "outcome": { "outcome": "cancelled" } })));
            return;
        }
        self.end_stream();
        let key = request.tool_call.tool_call_id.0.to_string();
        let kind = request.tool_call.fields.kind;
        self.tracker.on_update(request.tool_call, now_ms());
        let Some(tracked) = self.tracker.get(&key) else {
            return;
        };
        let ctx = Ctx {
            cwd: &self.cwd,
            terminals: &self.terminals,
        };
        let body = normalize_items(tracked, &ctx)
            .into_iter()
            .next()
            .map(|(_, _, body)| body);
        let item_id = tracked.item_id.clone();
        let title = Some(tracked.call.title.clone()).filter(|t| !t.is_empty());
        let (mut action, command, path) = describe(body.as_ref(), kind);
        if action == ActionCode::Execute && command.as_deref().is_some_and(command_is_delete) {
            action = ActionCode::Delete;
        }
        let scope = SessionScope::for_request(action, command.as_deref());
        let verdict = self.mode().verdict(action);
        let allowed_by_session = scope
            .as_ref()
            .is_some_and(|s| self.session_allow.contains(&s.key));
        if verdict == Verdict::Allow || allowed_by_session {
            tracing::info!(
                target: "permission",
                thread = %self.thread_id,
                action = action.as_str(),
                command = command.as_deref().unwrap_or(""),
                by_session = allowed_by_session,
                "auto-allowed"
            );
            if action == ActionCode::Execute {
                self.approved_exec += 1;
            }
            self.approved_tools.insert(key.clone());
            self.respond(rpc_id, Ok(outcome(&request.options, true)));
            self.emit_tool(&key);
            return;
        }
        let permission = PendingPermission {
            request_id: RequestId::new(),
            thread_id: self.thread_id.clone(),
            item_id: Some(item_id),
            action,
            title,
            command,
            path,
            cwd: Some(self.cwd.display().to_string()),
            scope,
            created_at: now_ms(),
        };
        let options_json = serde_json::to_string(&request.options).unwrap_or_else(|_| "[]".into());
        if let Err(err) = self
            .store()
            .insert_permission(&permission, Some(&key), &options_json)
        {
            tracing::error!(thread = %self.thread_id, "permission insert failed: {err}");
            self.respond(rpc_id, Ok(outcome(&request.options, false)));
            return;
        }
        self.permissions.insert(
            permission.request_id.clone(),
            PendingAcp {
                reply: Reply::Acp {
                    rpc_id,
                    options: request.options,
                },
                tool_call_id: key.clone(),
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
        self.emit_tool(&key);
    }

    fn resolve(
        &mut self,
        request_id: &RequestId,
        decision: Decision,
        by: Option<&str>,
    ) -> Result<(), RpcError> {
        let Some(pending) = self.permissions.remove(request_id) else {
            return Err(match self.store().permission(request_id) {
                Ok((_, status)) if status == "pending" => {
                    RpcError::new(ErrorCode::PermissionExpired)
                }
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
        let allow = decision != Decision::Deny;
        match &pending.reply {
            Reply::Acp { rpc_id, options } => {
                self.respond(rpc_id.clone(), Ok(outcome(options, allow)))
            }
            Reply::Native { request_key } => {
                let decision = match (decision, &session_scope) {
                    (Decision::AllowSession, None) => Decision::AllowOnce,
                    (other, _) => other,
                };
                self.driver(DriverCommand::Answer {
                    request_key: request_key.clone(),
                    decision,
                });
            }
        }
        if let Some(scope) = session_scope {
            self.session_allow.insert(scope.key);
        }
        if allow && permission.action == ActionCode::Execute {
            self.approved_exec += 1;
        }
        if allow {
            self.approved_tools.insert(pending.tool_call_id.clone());
        }
        self.after_resolution(permission, outcome_code, &pending.tool_call_id);
        Ok(())
    }

    fn after_resolution(
        &mut self,
        permission: PendingPermission,
        outcome_code: PermissionOutcome,
        tool_call_id: &str,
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
        if self.permissions.is_empty() && self.turn.is_some() {
            self.set_status(ThreadStatus::Running);
        }
        self.emit_tool(tool_call_id);
    }

    fn cancel_permissions(&mut self, outcome_code: PermissionOutcome) {
        let pending: Vec<PendingAcp> = self.permissions.drain().map(|(_, p)| p).collect();
        for p in pending {
            if let Reply::Acp { rpc_id, .. } = &p.reply {
                self.respond(
                    rpc_id.clone(),
                    Ok(json!({ "outcome": { "outcome": "cancelled" } })),
                );
            }
            match self.store().resolve_permission(
                &p.permission.request_id,
                outcome_code,
                None,
                now_ms(),
            ) {
                Ok(permission) => self.after_resolution(permission, outcome_code, &p.tool_call_id),
                Err(err) => tracing::warn!(thread = %self.thread_id, "cancel permission: {err}"),
            }
        }
    }

    fn on_terminal_request(&mut self, id: Value, request: TerminalRequest) {
        if let TerminalRequest::Create(create) = &request {
            let command = display_command(&create.command, &create.args);
            let action = if command_is_delete(&command) {
                ActionCode::Delete
            } else {
                ActionCode::Execute
            };
            let scope = SessionScope::for_request(action, Some(&command));
            let by_mode = self.mode().verdict(action) == Verdict::Allow;
            let by_session = scope
                .as_ref()
                .is_some_and(|s| self.session_allow.contains(&s.key));
            if !by_mode && !by_session {
                if self.approved_exec == 0 {
                    self.respond(
                        id,
                        Err(JsonRpcError {
                            code: -32001,
                            message: "permission required".into(),
                            data: None,
                        }),
                    );
                    return;
                }
                self.approved_exec -= 1;
            }
        }
        let Some(peer) = self.peer().cloned() else {
            return;
        };
        let terminals = self.terminals.clone();
        let cwd = self.cwd.clone();
        tokio::spawn(async move {
            let result = terminals.handle(request, &cwd).await;
            let _ = peer.respond(id, result);
        });
    }

    fn on_terminal_event(&mut self, event: TerminalEvent) {
        let (terminal_id, immediate) = match &event {
            TerminalEvent::Output { terminal_id, .. } => (terminal_id, false),
            TerminalEvent::Exited { terminal_id, .. } => (terminal_id, true),
        };
        let Some(key) = self
            .tracker
            .find_by_terminal(terminal_id)
            .map(|t| t.call.tool_call_id.0.to_string())
        else {
            return;
        };
        if immediate {
            self.dirty_tools.remove(&key);
            self.emit_tool(&key);
        } else {
            self.dirty_tools.insert(key);
            self.arm(TOOL_FLUSH);
        }
    }

    async fn on_turn_end(&mut self, result: TurnResult) {
        self.end_stream();
        self.flush();
        let Some(turn) = self.turn.as_ref().map(|t| t.turn_id.clone()) else {
            return;
        };
        let (stop, failure): (StopReason, Option<SystemNote>) = match result {
            Ok(Ok(resp)) => (map_stop(resp.stop_reason), None),
            Ok(Err(RpcFailure::Remote(err))) if err.code == JsonRpcError::AUTH_REQUIRED => (
                StopReason::Failed,
                Some((SystemCode::AgentAuthRequired, detail(&err.message))),
            ),
            Ok(Err(RpcFailure::Remote(err))) => (
                StopReason::Failed,
                Some((SystemCode::AgentError, detail(&err.message))),
            ),
            Ok(Err(RpcFailure::Closed)) => {
                let mut params = Map::new();
                if let Some(Conn::Acp(conn)) = &self.conn
                    && let Some(process) = &conn.process
                {
                    params.insert("stderr".into(), json!(process.stderr_tail()));
                }
                self.conn = None;
                (StopReason::Failed, Some((SystemCode::AgentExited, params)))
            }
            Ok(Err(RpcFailure::Decode(err))) => (
                StopReason::Failed,
                Some((SystemCode::AgentError, detail(&err.to_string()))),
            ),
            Err(err) => (
                StopReason::Failed,
                Some((SystemCode::AgentError, detail(&err.to_string()))),
            ),
        };
        self.cancel_permissions(PermissionOutcome::Cancelled);
        if let Some((code, params)) = failure {
            self.system_item(&turn, code, params);
        }
        self.finish_turn(&turn, stop);
    }

    fn finish_turn(&mut self, turn: &TurnId, stop: StopReason) {
        self.finish_turn_with(turn, stop, Usage::default());
    }

    fn finish_turn_with(&mut self, turn: &TurnId, stop: StopReason, usage: Usage) {
        let at = now_ms();
        let _ = self.store().end_turn(turn, stop, usage, at);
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
        self.tracker.clear();
        self.native_tools.clear();
        self.dirty_tools.clear();
        self.approved_tools.clear();
        self.approved_exec = 0;
        self.set_status(match stop {
            StopReason::Cancelled => ThreadStatus::Cancelled,
            StopReason::Failed => ThreadStatus::Failed,
            _ => ThreadStatus::Completed,
        });
    }

    async fn on_agent_closed(&mut self) {
        let Some(Conn::Acp(mut conn)) = self.conn.take() else {
            return;
        };
        if let Some(process) = conn.process.as_mut() {
            let _ = tokio::time::timeout(Duration::from_secs(2), process.wait()).await;
        }
        if self.turn.is_some() {
            self.conn = None;
        }
    }

    fn cancel(&mut self) {
        if self.turn.is_none() {
            return;
        }
        match &self.conn {
            Some(Conn::Acp(conn)) => {
                let _ = conn.client.cancel(&conn.session_id);
            }
            Some(Conn::Native(conn)) => {
                let _ = conn.commands.send(DriverCommand::Interrupt);
            }
            None => {}
        }
        self.cancel_permissions(PermissionOutcome::Cancelled);
    }

    async fn fresh_context(&mut self) -> Result<(), RpcError> {
        if self.turn.is_some() {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        self.drop_conn().await;
        self.store()
            .set_acp_session(&self.thread_id, None)
            .map_err(RpcError::from)?;
        self.tracker.clear();
        self.session_allow.clear();
        let item = Item::new(
            TurnId::new(),
            ItemStatus::Completed,
            ItemBody::ContextReset {
                reason: ContextResetReason::UserRequested,
            },
            now_ms(),
        );
        self.emit(ThreadEvent::ContextReset { item });
        Ok(())
    }

    async fn drop_conn(&mut self) {
        match self.conn.take() {
            Some(Conn::Acp(mut conn)) => {
                if let Some(process) = conn.process.as_mut() {
                    process.shutdown().await;
                }
            }
            Some(Conn::Native(conn)) => {
                let _ = conn.commands.send(DriverCommand::Shutdown);
                self.forget_kind_allows();
            }
            None => {}
        }
        self.terminals.kill_all();
    }

    async fn shutdown(&mut self) {
        self.cancel();
        self.drop_conn().await;
    }
}

async fn next_agent(conn: &mut Option<Conn>) -> AgentInput {
    match conn {
        Some(Conn::Acp(c)) => AgentInput::Acp(c.incoming.recv().await),
        Some(Conn::Native(c)) => AgentInput::Native(c.events.recv().await),
        None => std::future::pending().await,
    }
}

async fn join_turn(turn: &mut Option<Turn>) -> TurnResult {
    match turn {
        Some(Turn {
            prompt: Some(prompt),
            ..
        }) => prompt.await,
        _ => std::future::pending().await,
    }
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn text_of(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Text(text) => text.text.clone(),
        _ => String::new(),
    }
}

fn mode_ids(modes: Option<&Value>) -> Vec<String> {
    modes
        .and_then(|m| m.get("availableModes"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn detail(message: &str) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("detail".into(), json!(message));
    params
}

fn handshake_failure<T>(result: Option<Result<T, RpcFailure>>, agent_id: &str) -> Failure {
    match result {
        Some(Err(RpcFailure::Remote(err))) if err.code == JsonRpcError::AUTH_REQUIRED => {
            Failure::Rpc(
                RpcError::new(ErrorCode::AgentAuthRequired).with("agent_id", agent_id),
                SystemCode::AgentAuthRequired,
            )
        }
        Some(Err(err)) => Failure::Rpc(
            RpcError::new(ErrorCode::AgentStartFailed)
                .with("agent_id", agent_id)
                .with("detail", err.to_string()),
            SystemCode::AgentError,
        ),
        _ => Failure::Rpc(
            RpcError::new(ErrorCode::AgentStartFailed)
                .with("agent_id", agent_id)
                .with("detail", "handshake timed out"),
            SystemCode::AgentError,
        ),
    }
}

fn map_stop(reason: AcpStopReason) -> StopReason {
    match reason {
        AcpStopReason::EndTurn => StopReason::EndTurn,
        AcpStopReason::MaxTokens => StopReason::MaxTokens,
        AcpStopReason::MaxTurnRequests => StopReason::MaxTurnRequests,
        AcpStopReason::Refusal => StopReason::Refusal,
        AcpStopReason::Cancelled => StopReason::Cancelled,
        _ => StopReason::EndTurn,
    }
}

fn describe(
    body: Option<&ItemBody>,
    kind: Option<ToolKind>,
) -> (ActionCode, Option<String>, Option<String>) {
    match body {
        Some(ItemBody::ExecCommand { command, .. }) => {
            (ActionCode::Execute, Some(command.clone()), None)
        }
        Some(ItemBody::EditDiff { action, path, .. }) => (*action, None, Some(path.clone())),
        Some(ItemBody::ReadSearch { action, target, .. }) => (*action, None, Some(target.clone())),
        Some(ItemBody::Generic { action, tool, .. }) => (*action, None, Some(tool.clone())),
        Some(ItemBody::Delegation { .. }) => (ActionCode::Delegate, None, None),
        _ => (
            match kind {
                Some(ToolKind::Read) => ActionCode::Read,
                Some(ToolKind::Search) => ActionCode::Search,
                Some(ToolKind::Edit) => ActionCode::Edit,
                Some(ToolKind::Delete) => ActionCode::Delete,
                Some(ToolKind::Move) => ActionCode::Move,
                Some(ToolKind::Execute) => ActionCode::Execute,
                Some(ToolKind::Fetch) => ActionCode::Fetch,
                _ => ActionCode::Call,
            },
            None,
            None,
        ),
    }
}

fn outcome(options: &[PermissionOption], allow: bool) -> Value {
    let preference: &[PermissionOptionKind] = if allow {
        &[
            PermissionOptionKind::AllowOnce,
            PermissionOptionKind::AllowAlways,
        ]
    } else {
        &[
            PermissionOptionKind::RejectOnce,
            PermissionOptionKind::RejectAlways,
        ]
    };
    preference
        .iter()
        .find_map(|kind| options.iter().find(|o| o.kind == *kind))
        .map(
            |o| json!({ "outcome": { "outcome": "selected", "optionId": o.option_id.0.as_ref() } }),
        )
        .unwrap_or_else(|| json!({ "outcome": { "outcome": "cancelled" } }))
}
