use std::collections::{HashMap, HashSet};
use std::io;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, SystemCode};
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, DriverHandle, SessionConfig, StartError,
    SubagentUpdate, wrap_instructions,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::agy_children::{self, Entry, Profile as ChildProfile};
use crate::profile::AcpProfile;
use crate::protocol::{
    Meter, SessionMeta, action, outcome, parse_session_meta, plan_entries, tool_body,
};

const CHILD_POLL: Duration = Duration::from_secs(1);
const LAUNCH_TOOLS: [&str; 2] = ["invoke_subagent", "start_subagent"];

pub async fn start(profile: AcpProfile, config: SessionConfig) -> Result<DriverHandle, StartError> {
    let mut cmd = Command::new(&config.program);
    cmd.args(&profile.subcommand)
        .args(&config.args)
        .env_clear()
        .envs(&config.env)
        .current_dir(&config.cwd)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            StartError::NotInstalled(format!("{} not found", config.program))
        } else {
            StartError::Failed(e.to_string())
        }
    })?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| StartError::Failed("Missing ACP input".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| StartError::Failed("Missing ACP output".into()))?;
    start_io(profile, config, stdin, BufReader::new(stdout), Some(child)).await
}

pub async fn start_io<W, R>(
    profile: AcpProfile,
    config: SessionConfig,
    writer: W,
    reader: R,
    child: Option<Child>,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let mut peer = Peer::new(writer, reader, child);
    let (tx, events) = mpsc::unbounded_channel();
    let opened = tokio::time::timeout(Duration::from_secs(30), peer.open(&config, &tx))
        .await
        .map_err(|_| StartError::Failed("ACP handshake timed out".into()))?
        .map_err(|e| StartError::Failed(e.to_string()))?;
    let (commands, rx) = mpsc::unbounded_channel();
    let _ = tx.send(DriverEvent::Ready {
        native_id: opened.session_id.clone(),
    });
    tokio::spawn(async move {
        if let Err(err) = peer.run(profile, opened, rx, &tx, config).await {
            let _ = tx.send(DriverEvent::Exited {
                detail: err.to_string(),
            });
        }
    });
    Ok(DriverHandle { commands, events })
}

struct Opened {
    session_id: String,
    meta: SessionMeta,
    can_close: bool,
}

struct Peer<W, R> {
    _child: Option<Child>,
    input: W,
    lines: Lines<R>,
    serial: u64,
}

impl<W, R> Peer<W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    fn new(input: W, reader: R, child: Option<Child>) -> Self {
        Self {
            _child: child,
            input,
            lines: reader.lines(),
            serial: 0,
        }
    }

    async fn send(&mut self, mut message: Value) -> io::Result<()> {
        message["jsonrpc"] = json!("2.0");
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(b'\n');
        self.input.write_all(&bytes).await?;
        self.input.flush().await
    }

    async fn request(&mut self, method: &str, params: Value) -> io::Result<u64> {
        self.serial += 1;
        self.send(json!({"id": self.serial, "method": method, "params": params}))
            .await?;
        Ok(self.serial)
    }

    async fn receive(&mut self) -> io::Result<Value> {
        let line = self
            .lines
            .next_line()
            .await?
            .ok_or_else(|| io::Error::other("ACP connection closed"))?;
        serde_json::from_str(&line).map_err(|e| io::Error::other(e.to_string()))
    }

    async fn unsupported(&mut self, frame: &Value) -> io::Result<()> {
        if let Some(id) = frame.get("id") {
            self.send(
                json!({"id": id, "error": {"code": -32601, "message": "Unsupported client method"}}),
            )
            .await?;
        }
        Ok(())
    }

    async fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        tokio::time::timeout(Duration::from_secs(30), self.exchange(method, params)).await?
    }

    async fn exchange(&mut self, method: &str, params: Value) -> io::Result<Value> {
        let id = self.request(method, params).await?;
        loop {
            let frame = self.receive().await?;
            if frame.get("method").is_some() {
                self.unsupported(&frame).await?;
            } else if frame["id"] == id {
                if let Some(error) = frame.get("error") {
                    return Err(io::Error::other(error.to_string()));
                }
                return Ok(frame["result"].clone());
            }
        }
    }

    async fn negotiate(&mut self) -> io::Result<Value> {
        let params_v2 = json!({"protocolVersion": 2, "clientCapabilities": {}});
        match self.call("initialize", params_v2).await {
            Ok(hello) if matches!(hello["protocolVersion"].as_u64(), Some(1 | 2)) => Ok(hello),
            Ok(_) | Err(_) => {
                let hello = self
                    .call(
                        "initialize",
                        json!({"protocolVersion": 1, "clientCapabilities": {}}),
                    )
                    .await?;
                if !matches!(hello["protocolVersion"].as_u64(), Some(1 | 2)) {
                    return Err(io::Error::other("Unsupported ACP version"));
                }
                Ok(hello)
            }
        }
    }

    async fn open(
        &mut self,
        config: &SessionConfig,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) -> io::Result<Opened> {
        let hello = self.negotiate().await?;
        let http_mcp = hello["agentCapabilities"]["mcpCapabilities"]["http"] == true;
        let can_resume = hello["agentCapabilities"]["sessionCapabilities"]["resume"].is_object()
            || hello["agentCapabilities"]["session_capabilities"]["resume"].is_object();
        let can_load = hello["agentCapabilities"]["loadSession"] == true
            || hello["agentCapabilities"]["load_session"] == true
            || hello["agentCapabilities"]["sessionCapabilities"]["load"].is_object();
        let can_close = hello["agentCapabilities"]["sessionCapabilities"]["close"].is_object()
            || hello["agentCapabilities"]["session_capabilities"]["close"].is_object();

        let servers: Vec<Value> = config
            .mcp
            .iter()
            .filter(|_| http_mcp)
            .map(|server| {
                json!({
                    "type": "http",
                    "name": server.name,
                    "url": server.url,
                    "headers": [{"name": "Authorization", "value": server.authorization}]
                })
            })
            .collect();
        let params = json!({"cwd": config.cwd, "mcpServers": servers});

        if let Some(session) = &config.resume {
            let mut load = params.clone();
            load["sessionId"] = json!(session);
            let method = if can_resume {
                Some("session/resume")
            } else if can_load {
                Some("session/load")
            } else {
                None
            };
            if let Some(method) = method {
                match self.call(method, load).await {
                    Ok(result) => {
                        return Ok(Opened {
                            session_id: session.clone(),
                            meta: parse_session_meta(&result),
                            can_close,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(DriverEvent::ResumeFailed {
                            detail: err.to_string(),
                        });
                    }
                }
            }
        }

        let result = self.call("session/new", params).await?;
        let session_id = result["sessionId"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing ACP session id"))?
            .to_owned();
        Ok(Opened {
            session_id,
            meta: parse_session_meta(&result),
            can_close,
        })
    }

    async fn apply_mode(
        &mut self,
        session: &str,
        profile: &AcpProfile,
        meta: &SessionMeta,
        mode: s1_protocol::permission::PermissionMode,
        in_turn: bool,
        pending_mode_changes: &mut HashSet<u64>,
    ) -> io::Result<()> {
        let Some(mode_id) = profile.mode_id(mode) else {
            return Ok(());
        };
        if meta.has_legacy_modes {
            if in_turn {
                let id = self
                    .request(
                        "session/set_mode",
                        json!({"sessionId": session, "modeId": mode_id}),
                    )
                    .await?;
                pending_mode_changes.insert(id);
            } else {
                self.call(
                    "session/set_mode",
                    json!({"sessionId": session, "modeId": mode_id}),
                )
                .await?;
            }
        } else if let Some(config_id) = &meta.mode_config_id {
            if in_turn {
                let id = self
                    .request(
                        "session/set_config_option",
                        json!({"sessionId": session, "configId": config_id, "value": mode_id}),
                    )
                    .await?;
                pending_mode_changes.insert(id);
            } else {
                self.call(
                    "session/set_config_option",
                    json!({"sessionId": session, "configId": config_id, "value": mode_id}),
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn run(
        &mut self,
        profile: AcpProfile,
        opened: Opened,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
        config: SessionConfig,
    ) -> io::Result<()> {
        let session = opened.session_id;
        let mut meta = opened.meta;
        let mut mode = config.mode;
        let mut model = config.model;
        let mut effort = config.effort;
        let mut instructed = false;
        let mut prompt: Option<u64> = None;
        let mut mode_changes = HashSet::new();
        let mut approvals: HashMap<String, (Value, Value)> = HashMap::new();
        let mut tools: HashMap<String, serde_json::Map<String, Value>> = HashMap::new();
        let mut subagents = if profile.subagent_mirror {
            Subagents::new(&session, ChildProfile::new(&config.env))
        } else {
            Subagents::disabled()
        };
        let mut meter = Meter::default();
        let mut ticker = tokio::time::interval(CHILD_POLL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        enum Input {
            Command(Option<DriverCommand>),
            Frame(Value),
            Tick,
        }

        loop {
            let input = tokio::select! {
                command = commands.recv() => Input::Command(command),
                frame = self.receive() => Input::Frame(frame?),
                _ = ticker.tick(), if subagents.active() => Input::Tick,
            };
            match input {
                Input::Tick => subagents.poll(&tools, tx),
                Input::Command(command) => match command {
                    None | Some(DriverCommand::Shutdown) => {
                        if opened.can_close {
                            let _ = tokio::time::timeout(
                                Duration::from_secs(2),
                                self.call("session/close", json!({"sessionId": session})),
                            )
                            .await;
                        }
                        return Ok(());
                    }
                    Some(DriverCommand::Prompt {
                        text, attachments, ..
                    }) if prompt.is_some() => {
                        let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                    }
                    Some(DriverCommand::Prompt { text, .. }) => {
                        self.apply_mode(&session, &profile, &meta, mode, false, &mut mode_changes)
                            .await?;
                        if let Some(id) = model.as_ref().or(meta.current_model.as_ref()) {
                            if meta.has_legacy_models {
                                self.call(
                                    "session/set_model",
                                    json!({"sessionId": session, "modelId": id}),
                                )
                                .await?;
                            } else if let Some(config_id) = meta.model_config_id.clone()
                                && let Ok(updated) = self
                                    .call(
                                        "session/set_config_option",
                                        json!({
                                            "sessionId": session,
                                            "configId": config_id,
                                            "value": id
                                        }),
                                    )
                                    .await
                            {
                                let refreshed = parse_session_meta(&updated);
                                if refreshed.model_config_id.is_some() {
                                    meta.effort_config_id = refreshed.effort_config_id;
                                }
                            }
                        }
                        if let Some(level) = effort.as_ref()
                            && let Some(config_id) = meta.effort_config_id.clone()
                        {
                            let _ = self
                                .call(
                                    "session/set_config_option",
                                    json!({
                                        "sessionId": session,
                                        "configId": config_id,
                                        "value": level
                                    }),
                                )
                                .await;
                        }
                        let content = if !instructed && !config.instructions.is_empty() {
                            instructed = true;
                            wrap_instructions(&config.instructions, &text)
                        } else {
                            text
                        };
                        prompt = Some(
                            self.request(
                                "session/prompt",
                                json!({
                                    "sessionId": session,
                                    "prompt": [{"type": "text", "text": content}]
                                }),
                            )
                            .await?,
                        );
                    }
                    Some(DriverCommand::SetMode(next)) => {
                        mode = next;
                        if prompt.is_some() {
                            self.apply_mode(
                                &session,
                                &profile,
                                &meta,
                                next,
                                true,
                                &mut mode_changes,
                            )
                            .await?;
                        }
                    }
                    Some(DriverCommand::Configure(options)) => {
                        model = options.model;
                        effort = options.effort;
                    }
                    Some(DriverCommand::Interrupt) => {
                        self.send(json!({
                            "method": "session/cancel",
                            "params": {"sessionId": session}
                        }))
                        .await?;
                        for (key, (id, _)) in approvals.drain() {
                            self.send(
                                json!({"id": id, "result": {"outcome": {"outcome": "cancelled"}}}),
                            )
                            .await?;
                            let _ = tx.send(subagents.request_event(
                                &key,
                                DriverEvent::ApprovalWithdrawn {
                                    request_key: key.clone(),
                                },
                            ));
                        }
                    }
                    Some(DriverCommand::Answer {
                        request_key,
                        decision,
                    }) => {
                        subagents.requests.remove(&request_key);
                        if let Some((id, options)) = approvals.remove(&request_key) {
                            self.send(json!({
                                "id": id,
                                "result": {"outcome": outcome(&options, decision)}
                            }))
                            .await?;
                        }
                    }
                    Some(_) => {}
                },
                Input::Frame(frame) => {
                    let params = &frame["params"];
                    match frame["method"].as_str() {
                        Some("session/update")
                            if params["sessionId"] == session
                                && params["update"]["sessionUpdate"] == "usage_update" =>
                        {
                            if let Some(report) = meter.gauge(&params["update"]) {
                                let _ = tx.send(DriverEvent::Context(report));
                            }
                        }
                        Some("session/update") if params["sessionId"] == session => {
                            emit_update(&params["update"], tx, &mut tools, &mut subagents)
                        }
                        Some("session/request_permission")
                            if params["sessionId"] == session && prompt.is_some() =>
                        {
                            let key = frame["id"].to_string();
                            approvals.insert(
                                key.clone(),
                                (frame["id"].clone(), params["options"].clone()),
                            );
                            let _ = tx.send(permission_event(
                                key,
                                &params["toolCall"],
                                &tools,
                                &mut subagents,
                            ));
                        }
                        Some(_) => self.unsupported(&frame).await?,
                        None if frame["id"]
                            .as_u64()
                            .is_some_and(|id| mode_changes.remove(&id)) =>
                        {
                            if let Some(error) = frame.get("error") {
                                return Err(io::Error::other(error.to_string()));
                            }
                        }
                        None if prompt.is_some() && frame["id"].as_u64() == prompt => {
                            let failure = frame
                                .get("error")
                                .map(|error| (SystemCode::AgentError, error.to_string()));
                            let stop = match frame["result"]["stopReason"].as_str() {
                                Some("cancelled") => StopReason::Cancelled,
                                Some("max_tokens") => StopReason::MaxTokens,
                                Some("max_turn_requests") => StopReason::MaxTurnRequests,
                                Some("refusal") => StopReason::Refusal,
                                Some("end_turn") => StopReason::EndTurn,
                                _ => StopReason::Failed,
                            };
                            subagents.finish(stop, &tools, tx);
                            let usage = meter.turn(&frame["result"]["usage"]);
                            if let Some(report) = meter.report() {
                                let _ = tx.send(DriverEvent::Context(report));
                            }
                            let _ = tx.send(DriverEvent::TurnEnded {
                                stop,
                                failure,
                                usage,
                            });
                            prompt = None;
                            approvals.clear();
                            tools.clear();
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

fn text_field(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn is_launch(update: &Value) -> bool {
    let named = |name: &str| {
        LAUNCH_TOOLS
            .iter()
            .any(|tool| name.trim().trim_end_matches('?').ends_with(tool))
    };
    update["kind"].as_str().is_none_or(|kind| kind == "other")
        && update["_meta"]["is_mcp_tool_call"] != true
        && (update["name"].as_str().is_some_and(named)
            || update["title"].as_str().is_some_and(named))
}

fn launch_body(update: &Value) -> ItemBody {
    let input = &update["rawInput"];
    ItemBody::Generic {
        viewed_image_path: None,
        action: ActionCode::Delegate,
        tool: update["name"].as_str().unwrap_or(LAUNCH_TOOLS[0]).into(),
        target: text_field(input, "Role").or_else(|| text_field(input, "TypeName")),
        result: None,
    }
}

struct AcpCall {
    key: String,
    update: Value,
    entry: Option<String>,
}

struct Shown {
    status: ItemStatus,
    body: ItemBody,
    name: String,
    args: serde_json::Map<String, Value>,
}

struct Launch {
    key: String,
    role: Option<String>,
    child: Option<String>,
    prompted: bool,
    calls: Vec<AcpCall>,
    shown: HashMap<String, Shown>,
    said: HashSet<String>,
    owned: HashSet<String>,
    report: Option<String>,
}

impl Launch {
    fn new(key: &str, role: Option<String>) -> Self {
        Self {
            key: key.to_owned(),
            role,
            child: None,
            prompted: false,
            calls: Vec::new(),
            shown: HashMap::new(),
            said: HashSet::new(),
            owned: HashSet::new(),
            report: None,
        }
    }

    fn send(&self, tx: &mpsc::UnboundedSender<DriverEvent>, event: DriverEvent) {
        let _ = tx.send(DriverEvent::subagent(&self.key, event));
    }

    fn apply(&mut self, entries: Vec<Entry>, tx: &mpsc::UnboundedSender<DriverEvent>) {
        for entry in entries {
            match entry {
                Entry::Prompt { key, text } => {
                    if self.said.insert(key) {
                        let _ = tx.send(DriverEvent::Subagent {
                            key: self.key.clone(),
                            update: SubagentUpdate::Prompt(text),
                        });
                    }
                }
                Entry::Text { key, channel, text } => {
                    if self.said.insert(key.clone()) {
                        self.send(
                            tx,
                            DriverEvent::Text {
                                key: key.clone(),
                                channel,
                                delta: text.clone(),
                            },
                        );
                        self.send(
                            tx,
                            DriverEvent::TextDone {
                                key,
                                channel,
                                text: Some(text),
                            },
                        );
                    }
                }
                Entry::Tool {
                    key,
                    name,
                    args,
                    status,
                    body,
                } => {
                    if self.owned.contains(&key) {
                        continue;
                    }
                    if !self.shown.contains_key(&key)
                        && let Some(call) = self.calls.iter_mut().find(|call| {
                            call.entry.is_none()
                                && agy_children::same_call(&name, &args, &call.update)
                        })
                    {
                        call.entry = Some(key.clone());
                        self.owned.insert(key);
                        continue;
                    }
                    if self
                        .shown
                        .get(&key)
                        .is_some_and(|shown| shown.status == status && shown.body == body)
                    {
                        continue;
                    }
                    self.send(
                        tx,
                        DriverEvent::Tool {
                            key: key.clone(),
                            status,
                            body: body.clone(),
                            urgent: true,
                        },
                    );
                    self.shown.insert(
                        key,
                        Shown {
                            status,
                            body,
                            name,
                            args,
                        },
                    );
                }
            }
        }
    }

    fn adopt(&mut self, id: &str, update: &Value) -> Option<String> {
        if let Some(call) = self.calls.iter_mut().find(|call| call.key == id) {
            call.update = update.clone();
            return None;
        }
        let entry = self
            .shown
            .iter()
            .find(|(key, shown)| {
                !self.owned.contains(*key)
                    && agy_children::same_call(&shown.name, &shown.args, update)
            })
            .map(|(key, _)| key.clone());
        if let Some(entry) = &entry {
            self.owned.insert(entry.clone());
        }
        self.calls.push(AcpCall {
            key: id.to_owned(),
            update: update.clone(),
            entry: entry.clone(),
        });
        entry
    }
}

#[derive(Default)]
pub(crate) struct Subagents {
    enabled: bool,
    parent: String,
    profile: ChildProfile,
    claimed: HashSet<String>,
    launches: Vec<Launch>,
    owners: HashMap<String, String>,
    pub(crate) requests: HashMap<String, String>,
    aliases: HashMap<String, String>,
}

impl Subagents {
    fn disabled() -> Self {
        Self::default()
    }

    pub(crate) fn new(parent: &str, mut profile: ChildProfile) -> Self {
        let claimed = profile
            .brain(parent)
            .map(|brain| agy_children::records(&brain, parent))
            .unwrap_or_default()
            .into_iter()
            .map(|record| record.conversation)
            .collect();
        Self {
            enabled: true,
            parent: parent.to_owned(),
            profile,
            claimed,
            ..Self::default()
        }
    }

    fn active(&self) -> bool {
        self.enabled && !self.launches.is_empty()
    }

    fn launch_mut(&mut self, key: &str) -> Option<&mut Launch> {
        self.launches.iter_mut().find(|launch| launch.key == key)
    }

    fn launch(&mut self, id: &str, update: &Value, tx: &mpsc::UnboundedSender<DriverEvent>) {
        let input = &update["rawInput"];
        let role = text_field(input, "Role").or_else(|| text_field(input, "TypeName"));
        if self.launch_mut(id).is_none() {
            self.launches.push(Launch::new(id, role.clone()));
            let _ = tx.send(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Started {
                    title: role,
                    model: None,
                },
            });
        }
        if let Some(prompt) = text_field(input, "Prompt")
            && let Some(launch) = self.launch_mut(id)
            && !launch.prompted
        {
            launch.prompted = true;
            let _ = tx.send(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Prompt(prompt),
            });
        }
    }

    fn claim(&mut self, child: &str, role: Option<&str>) -> Option<String> {
        if let Some(key) = self.owners.get(child) {
            return Some(key.clone());
        }
        if self.claimed.contains(child) {
            return None;
        }
        let open = |launch: &&mut Launch| launch.child.is_none();
        let launch = match role {
            Some(role) => self
                .launches
                .iter_mut()
                .filter(open)
                .find(|launch| launch.role.as_deref() == Some(role)),
            None => None,
        };
        let launch = match launch {
            Some(launch) => launch,
            None => self.launches.iter_mut().find(open)?,
        };
        launch.child = Some(child.to_owned());
        let key = launch.key.clone();
        self.claimed.insert(child.to_owned());
        self.owners.insert(child.to_owned(), key.clone());
        Some(key)
    }

    fn owner(&mut self, id: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let (prefix, _) = id.split_once(':')?;
        if prefix == self.parent || self.launches.is_empty() {
            return None;
        }
        self.claim(prefix, None)
            .or_else(|| self.launches.last().map(|launch| launch.key.clone()))
    }

    fn child_tool(
        &mut self,
        owner: &str,
        id: &str,
        update: &Value,
        event: (ItemStatus, ItemBody),
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        let key = match self.aliases.get(id) {
            Some(alias) => alias.clone(),
            None => match self
                .launch_mut(owner)
                .and_then(|launch| launch.adopt(id, update))
            {
                Some(entry) => {
                    self.aliases.insert(id.to_owned(), entry.clone());
                    entry
                }
                None => id.to_owned(),
            },
        };
        let (status, body) = event;
        let _ = tx.send(DriverEvent::subagent(
            owner,
            DriverEvent::Tool {
                key,
                status,
                body,
                urgent: true,
            },
        ));
    }

    fn tool_key(&self, id: &str) -> String {
        self.aliases
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    fn request_event(&self, request_key: &str, event: DriverEvent) -> DriverEvent {
        match self.requests.get(request_key) {
            Some(owner) => DriverEvent::subagent(owner, event),
            None => event,
        }
    }

    pub(crate) fn poll(
        &mut self,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        if !self.enabled || self.launches.is_empty() {
            return;
        }
        let parent = self.parent.clone();
        let Some(brain) = self.profile.brain(&parent) else {
            return;
        };
        if self.launches.iter().any(|launch| launch.child.is_none()) {
            for record in agy_children::records(&brain, &parent) {
                self.claim(&record.conversation, record.role.as_deref());
            }
        }
        let mut settled = Vec::new();
        for launch in &mut self.launches {
            let Some(child) = launch.child.clone() else {
                continue;
            };
            let steps = agy_children::read_steps(&agy_children::transcript_path(&brain, &child));
            let projection = agy_children::project(&child, &parent, &steps);
            launch.apply(projection.entries, tx);
            if projection.report.is_some() {
                launch.report = projection.report;
            }
            let asking = self.requests.values().any(|owner| *owner == launch.key);
            if projection.settled
                && !asking
                && let Some(content) = agy_children::reported(&brain, &parent, &child)
            {
                if launch.report.is_none() {
                    launch.report = content;
                }
                settled.push(launch.key.clone());
            }
        }
        for key in settled {
            self.complete(&key, StopReason::EndTurn, tools, tx);
        }
    }

    fn complete(
        &mut self,
        key: &str,
        stop: StopReason,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        let Some(index) = self.launches.iter().position(|launch| launch.key == key) else {
            return;
        };
        let launch = self.launches.remove(index);
        let cancelled = stop == StopReason::Cancelled;
        launch.send(
            tx,
            DriverEvent::TurnEnded {
                stop: if cancelled {
                    StopReason::Cancelled
                } else {
                    StopReason::EndTurn
                },
                failure: None,
                usage: Usage::default(),
            },
        );
        if let Some(update) = tools.get(key) {
            let update = Value::Object(update.clone());
            let mut body = launch_body(&update);
            if let ItemBody::Generic { result, .. } = &mut body {
                *result = launch.report.map(Value::String);
            }
            let _ = tx.send(DriverEvent::Tool {
                key: key.to_owned(),
                status: if update["status"] == "failed" {
                    ItemStatus::Failed
                } else if cancelled {
                    ItemStatus::Cancelled
                } else {
                    ItemStatus::Completed
                },
                urgent: true,
                body,
            });
        }
    }

    pub(crate) fn finish(
        &mut self,
        stop: StopReason,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        if !self.enabled {
            return;
        }
        self.poll(tools, tx);
        let keys: Vec<String> = self
            .launches
            .iter()
            .map(|launch| launch.key.clone())
            .collect();
        for key in keys {
            self.complete(&key, stop, tools, tx);
        }
        self.owners.clear();
        self.requests.clear();
        self.aliases.clear();
    }
}

pub(crate) fn permission_event(
    key: String,
    tool: &Value,
    tools: &HashMap<String, serde_json::Map<String, Value>>,
    subagents: &mut Subagents,
) -> DriverEvent {
    let id = tool["toolCallId"].as_str();
    let merged = id
        .and_then(|id| tools.get(id))
        .map(|stored| {
            let mut map = stored.clone();
            if let Some(obj) = tool.as_object() {
                map.extend(obj.clone());
            }
            Value::Object(map)
        })
        .unwrap_or_else(|| tool.clone());
    if let Some(owner) = id.and_then(|id| subagents.owner(id)) {
        subagents.requests.insert(key.clone(), owner);
    }
    subagents.request_event(
        &key,
        DriverEvent::Approval(ApprovalRequest {
            request_key: key.clone(),
            tool_key: id.map(|id| subagents.tool_key(id)),
            action: action(&merged),
            title: merged["title"].as_str().map(str::to_owned),
            path: merged["locations"][0]["path"].as_str().map(str::to_owned),
            command: None,
            cwd: None,
            offers_session: false,
            session_covers_kind: false,
            always_ask: true,
        }),
    )
}

pub(crate) fn emit_update(
    update: &Value,
    tx: &mpsc::UnboundedSender<DriverEvent>,
    tools: &mut HashMap<String, serde_json::Map<String, Value>>,
    subagents: &mut Subagents,
) {
    let event = match update["sessionUpdate"].as_str() {
        Some(kind @ ("agent_message_chunk" | "agent_thought_chunk")) => {
            let Some(text) = update["content"]["text"].as_str() else {
                return;
            };
            DriverEvent::Text {
                key: kind.into(),
                channel: if kind == "agent_message_chunk" {
                    DeltaChannel::Message
                } else {
                    DeltaChannel::Thought
                },
                delta: text.into(),
            }
        }
        Some("plan") => {
            let Some(entries) = plan_entries(update) else {
                return;
            };
            DriverEvent::Plan { entries }
        }
        Some("tool_call" | "tool_call_update") => {
            let Some(id) = update["toolCallId"].as_str() else {
                return;
            };
            let Some(fields) = update.as_object() else {
                return;
            };
            let stored = tools.entry(id.into()).or_default();
            stored.extend(fields.clone());
            let update = Value::Object(stored.clone());
            if subagents.enabled && is_launch(&update) {
                subagents.launch(id, &update, tx);
                let _ = tx.send(DriverEvent::Tool {
                    key: id.into(),
                    status: if update["status"] == "failed" {
                        ItemStatus::Failed
                    } else {
                        ItemStatus::Running
                    },
                    urgent: true,
                    body: launch_body(&update),
                });
                return;
            }
            let status = match update["status"].as_str() {
                Some("completed") => ItemStatus::Completed,
                Some("failed") => ItemStatus::Failed,
                Some("pending") => ItemStatus::Pending,
                _ => ItemStatus::Running,
            };
            let body = tool_body(&update, id);
            if let Some(owner) = subagents.owner(id) {
                subagents.child_tool(&owner, id, &update, (status, body), tx);
                return;
            }
            DriverEvent::Tool {
                key: id.into(),
                status,
                urgent: true,
                body,
            }
        }
        _ => return,
    };
    let _ = tx.send(event);
}
