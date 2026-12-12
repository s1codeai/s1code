use std::collections::{HashMap, HashSet};
use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::shell::is_compact_command;
use s1_protocol::task::BackgroundKind;
use s1_provider::BackgroundTask;
use s1_provider::json::{non_blank, owned_text_of};
use s1_provider::process::AgentChild;
use s1_provider::process::agent_command;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, EventSink, JsonLines, SessionConfig, StartError,
    spawn_piped, start_error, wrap_instructions,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::sync::mpsc;

use crate::agy::mirror::{CHILD_POLL, Subagents, ToolCalls};
use crate::agy::transcript::Profile as ChildProfile;
use crate::client_policy::{ChangedPaths, Disposition, disposition, permission_tool};
use crate::mcp::{AcpBridge, session_server};
use crate::normalize::{Meter, compaction_row};
use crate::peer::{Framing, Incoming, Peer};
use crate::profile::{AcpProfile, ClientPolicy};
use crate::protocol::{
    SessionMeta, auto_outcome, error_message, initialize, is_v2, outcome, parse_session_meta,
    session_capability,
};
use crate::updates::{permission_event, project_update};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const RESTART_FOR_MODE: &str = "ACP agent restarts to apply the permission mode";

pub async fn start(profile: AcpProfile, config: SessionConfig) -> Result<DriverHandle, StartError> {
    let mut command = agent_command(&config.program, &config.env);
    command
        .args(&profile.subcommand)
        .args(&config.args)
        .env_clear()
        .envs(&config.env);
    if let Some((variable, value)) = profile.mode_env(config.mode) {
        command.env(variable, value);
    }
    command.current_dir(&config.cwd);
    s1_provider::process::configure_background_group(&mut command);
    let (child, io) =
        spawn_piped(&mut command).map_err(|error| start_error(&config.program, error))?;
    start_peer(profile, config, io, Some(child)).await
}

pub async fn start_io<W, R>(
    profile: AcpProfile,
    config: SessionConfig,
    writer: W,
    reader: R,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    start_peer(profile, config, JsonLines::new(writer, reader), None).await
}

async fn start_peer<W, R>(
    profile: AcpProfile,
    config: SessionConfig,
    io: JsonLines<W, R>,
    child: Option<AgentChild>,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let mut peer = Peer::new(io, child, Framing::Strict);
    let (handle, events, commands) = DriverHandle::channel();
    let opened = tokio::time::timeout(HANDSHAKE_TIMEOUT, open(&mut peer, &config, &events))
        .await
        .map_err(|_| StartError::Failed("ACP handshake timed out".into()))??;
    events.ready(opened.session_id.clone());
    tokio::spawn(async move {
        let mut session = Session::new(&mut peer, &events, profile, opened, config);
        let result = session.run(commands).await;
        if let Err(error) = result {
            events.exited(error.to_string());
        }
        session.end_background().await;
    });
    Ok(handle)
}

struct Opened {
    session_id: String,
    meta: SessionMeta,
    can_close: bool,
    v2: bool,
}

impl Opened {
    fn mode_request(&self, mode_id: &str) -> Option<(&'static str, Value)> {
        if self.meta.has_legacy_modes {
            Some((
                "session/set_mode",
                json!({"sessionId": self.session_id, "modeId": mode_id}),
            ))
        } else {
            self.meta
                .mode_config_id
                .as_deref()
                .map(|id| ("session/set_config_option", self.option_params(id, mode_id)))
        }
    }

    fn option_params(&self, id: &str, value: &str) -> Value {
        let mut params = json!({"sessionId": self.session_id, "configId": id, "value": value});
        if self.v2 {
            params["type"] = json!("id");
        }
        params
    }
}

async fn open<W, R>(
    peer: &mut Peer<W, R>,
    config: &SessionConfig,
    events: &EventSink,
) -> io::Result<Opened>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let hello = peer
        .call("initialize", {
            let mut params = initialize(&config.client_name, &config.client_version);
            params["clientCapabilities"]["terminal"] = json!(true);
            params
        })
        .await?;
    let v2 = is_v2(&hello);
    let can_resume = session_capability(&hello, "resume");
    let can_load = hello["agentCapabilities"]["loadSession"] == true
        || hello["agentCapabilities"]["load_session"] == true
        || session_capability(&hello, "load");
    let can_close = session_capability(&hello, "close");

    let mut servers = Vec::new();
    if let Some(server) = &config.mcp {
        let (wire, bridge) = session_server(&hello, server)?;
        if bridge {
            peer.mount_bridge(AcpBridge::new(server)?);
        }
        if !wire.is_null() {
            servers.push(wire);
        }
    }
    let params = json!({"cwd": config.cwd, "mcpServers": servers});

    let resume_method = if can_resume {
        Some("session/resume")
    } else if can_load {
        Some("session/load")
    } else {
        None
    };
    if let (Some(session), Some(method)) = (&config.resume, resume_method) {
        let mut load = params.clone();
        load["sessionId"] = json!(session);
        match peer.call(method, load).await {
            Ok(result) => {
                if method == "session/load" {
                    peer.notifications.retain(|frame| {
                        matches!(
                            frame["params"]["update"]["sessionUpdate"].as_str(),
                            Some("config_option_update" | "usage_update")
                        )
                    });
                }
                return Ok(Opened {
                    session_id: session.clone(),
                    meta: parse_session_meta(&result),
                    can_close,
                    v2,
                });
            }
            Err(error) => events.resume_failed(error.to_string()),
        }
    }

    let result = peer.call("session/new", params).await?;
    let session_id = result["sessionId"]
        .as_str()
        .ok_or_else(|| io::Error::other("Missing ACP session id"))?
        .to_owned();
    Ok(Opened {
        session_id,
        meta: parse_session_meta(&result),
        can_close,
        v2,
    })
}

async fn configure_turn<W, R>(
    peer: &mut Peer<W, R>,
    opened: &Opened,
    mode_id: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let session = &opened.session_id;
    let meta = &opened.meta;
    if let Some((method, params)) = mode_id.and_then(|id| opened.mode_request(id)) {
        peer.call(method, params).await?;
    }

    let mut effort_option = meta.effort_config_id.clone();
    if let Some(model) = model.or(meta.current_model.as_deref()) {
        if meta.has_legacy_models {
            peer.call(
                "session/set_model",
                json!({"sessionId": session, "modelId": model}),
            )
            .await?;
        } else if let Some(config_id) = &meta.model_config_id {
            let result = set_option(peer, opened, config_id, model).await?;
            let update = peer.notifications.iter().rev().find_map(|frame| {
                (frame["params"]["sessionId"] == *session
                    && frame["params"]["update"]["sessionUpdate"] == "config_option_update")
                    .then_some(&frame["params"]["update"])
            });
            let latest = update.unwrap_or(&result);
            if latest["configOptions"].is_array() {
                effort_option = parse_session_meta(latest).effort_config_id;
            }
        }
    }

    if let (Some(level), Some(config_id)) = (effort, effort_option) {
        set_option(peer, opened, &config_id, level).await?;
    }
    Ok(())
}

async fn set_option<W, R>(
    peer: &mut Peer<W, R>,
    opened: &Opened,
    id: &str,
    value: &str,
) -> io::Result<Value>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    peer.call("session/set_config_option", opened.option_params(id, value))
        .await
}

pub(crate) fn pending_call(fields: &serde_json::Map<String, Value>) -> bool {
    matches!(
        fields.get("status").and_then(Value::as_str),
        None | Some("pending" | "in_progress" | "running")
    )
}

struct PendingApproval {
    id: Value,
    options: Value,
    terminal: Option<Value>,
}

struct Turn {
    request: u64,
    model: Option<String>,
    compacting: bool,
    acknowledged: bool,
    completion: Option<Value>,
    mode_requests: HashSet<u64>,
    mode_failure: Option<String>,
}

enum Input {
    Command(Option<DriverCommand>),
    Peer(Incoming),
    Terminal(crate::terminals::Update),
    Tick,
}

struct Session<'a, W, R> {
    peer: &'a mut Peer<W, R>,
    events: &'a EventSink,
    profile: AcpProfile,
    opened: Opened,
    config: SessionConfig,
    launch_env: Option<(&'static str, &'static str)>,
    relaunch: bool,
    mode: PermissionMode,
    model: Option<String>,
    effort: Option<String>,
    instructed: bool,
    turn: Option<Turn>,
    approvals: HashMap<String, PendingApproval>,
    tools: ToolCalls,
    terminals: crate::terminals::Terminals,
    detached: Vec<BackgroundTask>,
    subagents: Subagents,
    meter: Meter,
}

impl<'a, W, R> Session<'a, W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    fn new(
        peer: &'a mut Peer<W, R>,
        events: &'a EventSink,
        profile: AcpProfile,
        opened: Opened,
        mut config: SessionConfig,
    ) -> Self {
        let subagents = if profile.subagent_mirror {
            Subagents::new(&opened.session_id, ChildProfile::new(&config.env))
        } else {
            Subagents::disabled()
        };
        Self {
            launch_env: profile.mode_env(config.mode),
            relaunch: false,
            mode: config.mode,
            model: config.model.take(),
            effort: config.effort.take(),
            instructed: false,
            turn: None,
            approvals: HashMap::new(),
            tools: HashMap::new(),
            terminals: crate::terminals::Terminals::new(),
            detached: Vec::new(),
            subagents,
            meter: Meter::default(),
            peer,
            events,
            profile,
            opened,
            config,
        }
    }

    async fn run(
        &mut self,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
    ) -> io::Result<()> {
        let mut ticker = tokio::time::interval(CHILD_POLL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let input = if let Some(frame) = self.peer.notifications.pop_front() {
                Input::Peer(Incoming::Frame(frame))
            } else {
                tokio::select! {
                    command = commands.recv() => Input::Command(command),
                    incoming = self.peer.incoming() => Input::Peer(incoming?),
                    Some(update) = self.terminals.updates.recv() => Input::Terminal(update),
                    _ = ticker.tick(), if self.subagents.active() => Input::Tick,
                }
            };
            let flow = match input {
                Input::Terminal(update) => {
                    let (replies, updates) = self.terminals.apply(update, &self.tools);
                    for reply in replies {
                        self.peer.send(reply).await?;
                    }
                    for update in updates {
                        self.on_update(&update);
                    }
                    ControlFlow::Continue(())
                }
                Input::Tick => {
                    self.subagents.poll(&self.tools, self.events);
                    ControlFlow::Continue(())
                }
                Input::Peer(Incoming::BridgeReply(Some(reply))) => {
                    self.peer.send(reply).await?;
                    ControlFlow::Continue(())
                }
                Input::Peer(Incoming::BridgeReply(None)) => ControlFlow::Continue(()),
                Input::Command(command) => self.on_command(command).await?,
                Input::Peer(Incoming::Frame(frame)) => self.on_frame(&frame).await?,
            };
            if self.relaunch && self.turn.is_none() && flow.is_continue() {
                self.end_background().await;
                self.events.exited(RESTART_FOR_MODE);
                return Ok(());
            }
            if flow.is_break() {
                return Ok(());
            }
        }
    }

    async fn on_command(&mut self, command: Option<DriverCommand>) -> io::Result<ControlFlow<()>> {
        match command {
            None | Some(DriverCommand::Shutdown) => {
                self.close().await;
                return Ok(ControlFlow::Break(()));
            }
            Some(DriverCommand::Prompt {
                text, attachments, ..
            }) if self.turn.is_some() => self.events.steer_rejected(text, attachments),
            Some(DriverCommand::Prompt { text, .. }) => self.begin_turn(text).await?,
            Some(DriverCommand::SetMode(next)) => self.set_mode(next).await?,
            Some(DriverCommand::Configure(options)) => {
                self.model = options.model;
                self.effort = options.effort;
            }
            Some(DriverCommand::Interrupt) => {
                self.cancel_turn().await?;
                if self.turn.is_none() && !self.detached.is_empty() {
                    self.close().await;
                    self.end_background().await;
                    self.events.exited("ACP session stopped");
                    return Ok(ControlFlow::Break(()));
                }
            }
            Some(DriverCommand::Answer {
                request_key,
                decision,
            }) => self.answer(&request_key, decision).await?,
            Some(_) => {}
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn end_background(&mut self) {
        if !self.detached.is_empty() {
            self.peer.stop_process(CLOSE_TIMEOUT).await;
            self.publish(Vec::new());
        }
    }

    async fn close(&mut self) {
        if self.opened.can_close {
            let close = self.peer.call(
                "session/close",
                json!({"sessionId": self.opened.session_id}),
            );
            let _ = tokio::time::timeout(CLOSE_TIMEOUT, close).await;
        }
    }

    async fn begin_turn(&mut self, text: String) -> io::Result<()> {
        let configured = configure_turn(
            self.peer,
            &self.opened,
            self.profile.mode_id(self.mode),
            self.model.as_deref(),
            self.effort.as_deref(),
        )
        .await;
        for notification in std::mem::take(&mut self.peer.notifications) {
            let params = &notification["params"];
            if params["sessionId"] == self.opened.session_id
                && notification["method"] == "session/update"
            {
                self.on_update(&params["update"]);
            }
        }
        if let Err(error) = configured {
            self.events.turn_ended(
                StopReason::Failed,
                Some(error.to_string()),
                Usage::default(),
            );
            return Ok(());
        }
        let compacting = is_compact_command(&text) && self.opened.meta.commands.contains("compact");
        let model = self
            .model
            .clone()
            .or_else(|| self.opened.meta.current_model.clone());
        let content = if !compacting && !self.instructed && !self.config.instructions.is_empty() {
            self.instructed = true;
            wrap_instructions(&self.config.instructions, &text)
        } else {
            text
        };
        let request = self
            .peer
            .request(
                "session/prompt",
                json!({
                    "sessionId": self.opened.session_id,
                    "prompt": [{"type": "text", "text": content}]
                }),
            )
            .await?;
        self.turn = Some(Turn {
            request,
            model,
            compacting,
            acknowledged: false,
            completion: None,
            mode_requests: HashSet::new(),
            mode_failure: None,
        });
        Ok(())
    }

    async fn set_mode(&mut self, next: PermissionMode) -> io::Result<()> {
        self.mode = next;
        self.relaunch = self.profile.mode_env(next) != self.launch_env;
        let Some(turn) = &mut self.turn else {
            return Ok(());
        };
        if let Some((method, params)) = self
            .profile
            .mode_id(next)
            .and_then(|id| self.opened.mode_request(id))
        {
            turn.mode_requests
                .insert(self.peer.request(method, params).await?);
        }
        Ok(())
    }

    async fn cancel_turn(&mut self) -> io::Result<()> {
        self.peer
            .send(json!({
                "method": "session/cancel",
                "params": {"sessionId": self.opened.session_id}
            }))
            .await?;
        for (key, approval) in std::mem::take(&mut self.approvals) {
            let response = if approval.terminal.is_some() {
                crate::terminals::error(&approval.id, "Terminal cancelled")
            } else {
                json!({"id": approval.id, "result": {"outcome": {"outcome": "cancelled"}}})
            };
            self.peer.send(response).await?;
            let withdrawn = DriverEvent::ApprovalWithdrawn {
                request_key: key.clone(),
            };
            self.events
                .emit(self.subagents.request_event(&key, withdrawn));
        }
        self.subagents.requests.clear();
        Ok(())
    }

    async fn answer(&mut self, request_key: &str, decision: Decision) -> io::Result<()> {
        self.subagents.requests.remove(request_key);
        let Some(approval) = self.approvals.remove(request_key) else {
            return Ok(());
        };
        if let Some(frame) = approval.terminal {
            if decision == Decision::Deny || self.turn.is_none() {
                return self
                    .peer
                    .send(crate::terminals::error(&approval.id, "Terminal denied"))
                    .await;
            }
            return self.reply_terminal(&frame).await;
        }
        let selected = outcome(&approval.options, decision);
        self.peer
            .send(json!({"id": approval.id, "result": {"outcome": selected}}))
            .await
    }

    async fn reply_terminal(&mut self, frame: &Value) -> io::Result<()> {
        if let Some(reply) = self.terminals.request(frame, &self.config) {
            self.peer.send(reply).await?;
        }
        Ok(())
    }

    async fn on_terminal(&mut self, frame: &Value) -> io::Result<()> {
        if frame["method"] != "terminal/create" {
            return self.reply_terminal(frame).await;
        }
        let id = &frame["id"];
        if self.turn.is_none() {
            return self
                .peer
                .send(crate::terminals::error(id, "No active turn"))
                .await;
        }
        let allowed = match self.profile.client_policy {
            ClientPolicy::FullAccessOnly => self.mode == PermissionMode::FullAccess,
            ClientPolicy::AllModes => {
                disposition(
                    self.mode,
                    &self.config.cwd,
                    Some("execute"),
                    &ChangedPaths::Unknown,
                ) == Disposition::Allow
            }
        };
        if allowed {
            return self.reply_terminal(frame).await;
        }
        let key = id.to_string();
        let params = &frame["params"];
        let env: Vec<_> = params["env"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["name"].as_str())
            .collect();
        self.approvals.insert(
            key.clone(),
            PendingApproval {
                id: id.clone(),
                options: Value::Null,
                terminal: Some(frame.clone()),
            },
        );
        self.events
            .emit(DriverEvent::Approval(s1_provider::ApprovalRequest {
                command: Some(
                    json!({"command":params["command"],"args":params["args"],"env":env})
                        .to_string(),
                ),
                cwd: owned_text_of(params, "cwd"),
                always_ask: true,
                ..s1_provider::ApprovalRequest::new(key, s1_protocol::item::ActionCode::Execute)
            }));
        Ok(())
    }

    async fn on_frame(&mut self, frame: &Value) -> io::Result<ControlFlow<()>> {
        if self.peer.dispatch_mcp(frame) {
            return Ok(ControlFlow::Continue(()));
        }
        let params = &frame["params"];
        let ours = params["sessionId"] == self.opened.session_id;
        let turn_result = match frame["method"].as_str() {
            Some("session/update") if ours => self.on_update(&params["update"]),
            Some(method)
                if ours && method.starts_with("terminal/") && frame.get("id").is_some() =>
            {
                self.on_terminal(frame).await?;
                None
            }
            Some("session/request_permission") if ours && self.turn.is_some() => {
                self.on_permission_request(frame).await?;
                None
            }
            Some(_) => {
                self.peer.unsupported(frame).await?;
                None
            }
            None => self.on_response(frame).await?,
        };
        if let Some(result) = turn_result {
            self.finish_turn(&result);
        }
        Ok(ControlFlow::Continue(()))
    }

    fn on_update(&mut self, update: &Value) -> Option<Value> {
        if let Some(turn) = &mut self.turn
            && self.opened.v2
            && update["sessionUpdate"] == "state_update"
            && update["state"] == "idle"
        {
            if turn.acknowledged {
                return Some(update.clone());
            }
            turn.completion = Some(update.clone());
            return None;
        }
        let linked = self.terminals.link(update);
        let update = linked.as_ref().unwrap_or(update);
        project_update(
            update,
            &mut self.opened.meta,
            &mut self.meter,
            &mut self.tools,
            &mut self.subagents,
            self.events,
        );
        if let Some(id) = update["toolCallId"].as_str()
            && self.detached.iter().any(|task| task.task_id == id)
        {
            let tasks = self
                .detached
                .iter()
                .filter_map(|task| self.pending_tool(&task.task_id))
                .collect();
            self.publish(tasks);
        }
        None
    }

    fn pending_tool(&self, id: &str) -> Option<BackgroundTask> {
        let tool = self.tools.get(id)?;
        if !pending_call(tool) {
            return None;
        }
        let command = crate::normalize::command(tool);
        Some(BackgroundTask {
            task_id: id.to_owned(),
            tool_key: command.map(|_| id.to_owned()),
            kind: BackgroundKind::Command,
            description: tool
                .get("title")
                .and_then(Value::as_str)
                .and_then(non_blank)
                .map(str::to_owned),
            command: command.map(str::to_owned),
            auto_awaited: true,
            scheduled_at: None,
        })
    }

    fn publish(&mut self, tasks: Vec<BackgroundTask>) {
        if self.detached != tasks {
            self.detached.clone_from(&tasks);
            self.events.emit(DriverEvent::BackgroundTasks(tasks));
        }
    }

    async fn on_permission_request(&mut self, frame: &Value) -> io::Result<()> {
        let params = &frame["params"];
        let tool = permission_tool(params, &frame["id"]);
        let key = frame["id"].to_string();
        let tracked = tool["toolCallId"]
            .as_str()
            .and_then(|id| self.tools.get(id));
        let kind = tool["kind"]
            .as_str()
            .or_else(|| tracked?.get("kind")?.as_str());
        let changed = tracked
            .map_or(ChangedPaths::Known(Default::default()), |known| {
                ChangedPaths::of_tool_call(&Value::Object(known.clone()))
            })
            .merge(ChangedPaths::of_tool_call(&tool));
        let auto_approve = match self.profile.client_policy {
            ClientPolicy::AllModes => {
                disposition(self.mode, &self.config.cwd, kind, &changed) == Disposition::Allow
            }
            ClientPolicy::FullAccessOnly => self.mode == PermissionMode::FullAccess,
        };
        if auto_approve {
            return self
                .peer
                .send(json!({"id": frame["id"], "result": {
                    "outcome": auto_outcome(&params["options"])
                }}))
                .await;
        }
        self.approvals.insert(
            key.clone(),
            PendingApproval {
                id: frame["id"].clone(),
                options: params["options"].clone(),
                terminal: None,
            },
        );
        self.events.emit(permission_event(
            key,
            &tool,
            &self.tools,
            &mut self.subagents,
        ));
        Ok(())
    }

    async fn on_response(&mut self, frame: &Value) -> io::Result<Option<Value>> {
        let Some(turn) = &mut self.turn else {
            return Ok(None);
        };
        let id = frame["id"].as_u64();
        if id.is_some_and(|id| turn.mode_requests.remove(&id)) {
            if let Some(error) = frame.get("error") {
                let detail = error_message(error).unwrap_or("ACP mode change failed");
                turn.mode_failure = Some(detail.to_owned());
                self.cancel_turn().await?;
            }
            return Ok(None);
        }
        if id != Some(turn.request) {
            return Ok(None);
        }
        Ok(if let Some(error) = frame.get("error") {
            Some(json!({"error": error}))
        } else if self.opened.v2 {
            turn.acknowledged = true;
            turn.completion.take()
        } else {
            Some(frame["result"].clone())
        })
    }

    fn finish_turn(&mut self, result: &Value) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        let failure = result
            .get("error")
            .filter(|error| !error.is_null())
            .map(|error| {
                error_message(error)
                    .unwrap_or("ACP request failed")
                    .to_owned()
            });
        let failure = turn.mode_failure.or(failure);
        let stop = if failure.is_some() {
            StopReason::Failed
        } else {
            match result["stopReason"].as_str() {
                Some("cancelled") => StopReason::Cancelled,
                Some("max_tokens") => StopReason::MaxTokens,
                Some("max_turn_requests") => StopReason::MaxTurnRequests,
                Some("refusal") => StopReason::Refusal,
                Some("end_turn") => StopReason::EndTurn,
                None if self.opened.v2 => StopReason::EndTurn,
                _ => StopReason::Failed,
            }
        };
        self.subagents.finish(stop, &self.tools, self.events);
        let usage = Usage {
            model_id: turn.model,
            ..self.meter.turn(&result["usage"])
        };
        if let Some(report) = self.meter.report() {
            self.events.emit(DriverEvent::Context(report));
        }
        if turn.compacting && stop == StopReason::EndTurn {
            self.events
                .emit(compaction_row(&self.opened.session_id, turn.request));
        }
        let mut tasks: Vec<_> = self
            .tools
            .keys()
            .filter_map(|id| self.pending_tool(id))
            .collect();
        tasks.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        self.tools.retain(|_, tool| pending_call(tool));
        self.publish(tasks);
        self.events.turn_ended(stop, failure, usage);
        self.approvals.clear();
    }
}
