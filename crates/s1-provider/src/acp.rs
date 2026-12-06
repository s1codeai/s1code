use std::collections::{HashMap, HashSet};
use std::io;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::{Capabilities, ModelInfo};
use s1_protocol::permission::{Decision, PermissionMode};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;

use crate::agy_children::{self, Entry, Profile};
use crate::driver::*;

const CHILD_POLL: Duration = Duration::from_secs(1);

pub struct AgyProvider;

impl Provider for AgyProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            permission_modes: vec![
                PermissionMode::ApprovalRequired,
                PermissionMode::AutoAcceptEdits,
                PermissionMode::Auto,
            ],
            compact: true,
            ..Capabilities::default()
        }
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async move {
            let output = Command::new(command.program)
                .arg("models")
                .env_clear()
                .envs(command.env)
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output();
            match tokio::time::timeout(Duration::from_secs(10), output).await {
                Ok(Ok(output)) => ProviderStatus {
                    installed: true,
                    authenticated: Some(output.status.success()),
                    models: String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .filter_map(|line| {
                            let (id, name) = line.split_once('\t')?;
                            Some(ModelInfo::new(id, name))
                        })
                        .collect(),
                    ..ProviderStatus::default()
                },
                _ => ProviderStatus::default(),
            }
        })
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        Box::pin(async move {
            let mut peer = Peer::spawn(&config)?;
            let (tx, events) = mpsc::unbounded_channel();
            let (session, default_model) =
                tokio::time::timeout(Duration::from_secs(30), peer.open(&config, &tx))
                    .await
                    .map_err(|_| StartError::Failed("ACP handshake timed out".into()))?
                    .map_err(|e| StartError::Failed(e.to_string()))?;
            let (commands, rx) = mpsc::unbounded_channel();
            let _ = tx.send(DriverEvent::Ready {
                native_id: session.clone(),
            });
            tokio::spawn(async move {
                if let Err(err) = peer.run(&session, rx, &tx, config, default_model).await {
                    let _ = tx.send(DriverEvent::Exited {
                        detail: err.to_string(),
                    });
                }
            });
            Ok(DriverHandle { commands, events })
        })
    }
}

fn is_compact_command(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/compact")
}

fn command_names(update: &Value) -> HashSet<String> {
    update["availableCommands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["name"].as_str())
        .map(str::to_owned)
        .collect()
}

fn compaction_row(session: &str, request: u64) -> DriverEvent {
    DriverEvent::Tool {
        key: format!("compact:{session}:{request}"),
        status: ItemStatus::Completed,
        body: ItemBody::Generic {
            viewed_image_path: None,
            action: ActionCode::Call,
            tool: "context_compaction".into(),
            target: None,
            result: None,
        },
        urgent: false,
    }
}

struct Peer {
    _child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    serial: u64,
}

impl Peer {
    fn spawn(config: &SessionConfig) -> Result<Self, StartError> {
        let mut child = Command::new(&config.program)
            .arg("acp")
            .args(&config.args)
            .env_clear()
            .envs(&config.env)
            .current_dir(&config.cwd)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| StartError::Failed(e.to_string()))?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| StartError::Failed("Missing ACP input".into()))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| StartError::Failed("Missing ACP output".into()))?;
        Ok(Self {
            _child: child,
            input,
            lines: BufReader::new(output).lines(),
            serial: 0,
        })
    }

    async fn send(&mut self, mut message: Value) -> io::Result<()> {
        message["jsonrpc"] = json!("2.0");
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(b'\n');
        self.input.write_all(&bytes).await
    }

    async fn request(&mut self, method: &str, params: Value) -> io::Result<u64> {
        self.serial += 1;
        self.send(json!({"id":self.serial,"method":method,"params":params}))
            .await?;
        Ok(self.serial)
    }

    async fn receive(&mut self) -> io::Result<Value> {
        let line = self
            .lines
            .next_line()
            .await?
            .ok_or_else(|| io::Error::other("ACP connection closed"))?;
        Ok(serde_json::from_str(&line)?)
    }

    async fn unsupported(&mut self, frame: &Value) -> io::Result<()> {
        if let Some(id) = frame.get("id") {
            self.send(
                json!({"id":id,"error":{"code":-32601,"message":"Unsupported client method"}}),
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

    async fn open(
        &mut self,
        config: &SessionConfig,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) -> io::Result<(String, Option<String>)> {
        let hello = self
            .call(
                "initialize",
                json!({"protocolVersion":1,"clientCapabilities":{}}),
            )
            .await?;
        if hello["protocolVersion"] != 1 {
            return Err(io::Error::other("Unsupported ACP version"));
        }
        let servers = config.mcp.iter().filter(|_| hello["agentCapabilities"]["mcpCapabilities"]["http"] == true)
            .map(|server| json!({"type":"http","name":server.name,"url":server.url,"headers":[{"name":"Authorization","value":server.authorization}]})).collect::<Vec<_>>();
        let params = json!({"cwd":config.cwd,"mcpServers":servers});
        if let Some(session) = &config.resume {
            let mut load = params.clone();
            load["sessionId"] = json!(session);
            match self.call("session/load", load).await {
                Ok(result) => return Ok((session.clone(), current_model(&result))),
                Err(err) => {
                    let _ = tx.send(DriverEvent::ResumeFailed {
                        detail: err.to_string(),
                    });
                }
            }
        }
        let result = self.call("session/new", params).await?;
        let session = result["sessionId"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing ACP session id"))?;
        Ok((session.to_owned(), current_model(&result)))
    }

    async fn run(
        &mut self,
        session: &str,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
        config: SessionConfig,
        default_model: Option<String>,
    ) -> io::Result<()> {
        let mut mode = config.mode;
        let mut model = config.model;
        let mut prompt = None;
        let mut compacting = false;
        let mut slash_commands: HashSet<String> = HashSet::new();
        let mut mode_changes = HashSet::new();
        let mut approvals: HashMap<String, (Value, Value)> = HashMap::new();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new(session, Profile::new(&config.env));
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
                Input::Command(command) => {
                    match command {
                        None | Some(DriverCommand::Shutdown) => return Ok(()),
                        Some(DriverCommand::Prompt {
                            text, attachments, ..
                        }) if prompt.is_some() => {
                            let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                        }
                        Some(DriverCommand::Prompt { text, .. }) => {
                            self.call(
                                "session/set_mode",
                                json!({"sessionId":session,"modeId":native_mode(mode)?}),
                            )
                            .await?;
                            let turn_model = model.as_ref().or(default_model.as_ref());
                            if let Some(id) = turn_model {
                                self.call(
                                    "session/set_model",
                                    json!({"sessionId":session,"modelId":id}),
                                )
                                .await?;
                            }
                            compacting =
                                is_compact_command(&text) && slash_commands.contains("compact");
                            let id = self.request("session/prompt", json!({"sessionId":session,"prompt":[{"type":"text","text":text}]})).await?;
                            prompt = Some((id, turn_model.cloned()));
                        }
                        Some(DriverCommand::SetMode(next)) => {
                            mode = next;
                            if prompt.is_some() {
                                let id = self
                                    .request(
                                        "session/set_mode",
                                        json!({"sessionId":session,"modeId":native_mode(next)?}),
                                    )
                                    .await?;
                                mode_changes.insert(id);
                            }
                        }
                        Some(DriverCommand::Configure(options)) => model = options.model,
                        Some(DriverCommand::Interrupt) => {
                            self.send(
                                json!({"method":"session/cancel","params":{"sessionId":session}}),
                            )
                            .await?;
                            for (key, (id, _)) in approvals.drain() {
                                self.send(
                                    json!({"id":id,"result":{"outcome":{"outcome":"cancelled"}}}),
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
                                self.send(json!({"id":id,"result":{"outcome":outcome(&options, decision)}})).await?;
                            }
                        }
                        Some(_) => {}
                    }
                }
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
                        Some("session/update")
                            if params["sessionId"] == session
                                && params["update"]["sessionUpdate"]
                                    == "available_commands_update" =>
                        {
                            slash_commands = command_names(&params["update"]);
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
                            let _ =
                                tx.send(permission_event(key, &params["toolCall"], &mut subagents));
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
                        None if prompt
                            .as_ref()
                            .is_some_and(|(id, _)| frame["id"].as_u64() == Some(*id)) =>
                        {
                            let failure = frame.get("error").map(|error| {
                                (s1_protocol::item::SystemCode::AgentError, error.to_string())
                            });
                            let stop = match frame["result"]["stopReason"].as_str() {
                                Some("cancelled") => StopReason::Cancelled,
                                Some("max_tokens") => StopReason::MaxTokens,
                                Some("max_turn_requests") => StopReason::MaxTurnRequests,
                                Some("refusal") => StopReason::Refusal,
                                Some("end_turn") => StopReason::EndTurn,
                                _ => StopReason::Failed,
                            };
                            subagents.finish(stop, &tools, tx);
                            let usage = Usage {
                                model_id: prompt.take().and_then(|(_, model)| model),
                                ..meter.turn(&frame["result"]["usage"])
                            };
                            if let Some(report) = meter.report() {
                                let _ = tx.send(DriverEvent::Context(report));
                            }
                            if std::mem::take(&mut compacting) && stop == StopReason::EndTurn {
                                let _ = tx.send(compaction_row(
                                    session,
                                    frame["id"].as_u64().unwrap_or_default(),
                                ));
                            }
                            let _ = tx.send(DriverEvent::TurnEnded {
                                stop,
                                failure,
                                usage,
                            });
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

#[derive(Debug, Default)]
struct Meter {
    gauge: Option<(u64, u64)>,
    breakdown: Option<[u64; 4]>,
}

impl Meter {
    fn gauge(&mut self, update: &Value) -> Option<ContextReport> {
        let used = update["used"].as_u64()?;
        let size = update["size"].as_u64()?;
        self.gauge = Some((used, size));
        self.report()
    }

    fn turn(&mut self, usage: &Value) -> Usage {
        let field = |key: &str| usage[key].as_u64();
        let input = field("inputTokens");
        let output = field("outputTokens");
        if let (Some(input), Some(output)) = (input, output) {
            self.breakdown = Some([
                field("cachedReadTokens").unwrap_or(0),
                input,
                output,
                field("thoughtTokens").unwrap_or(0),
            ]);
        }
        Usage {
            input_tokens: input,
            output_tokens: output,
            context_tokens: self.gauge.map(|(used, _)| used).filter(|used| *used > 0),
            context_window: self.gauge.map(|(_, size)| size).filter(|size| *size > 0),
            ..Usage::default()
        }
    }

    fn report(&self) -> Option<ContextReport> {
        let (used, size) = self.gauge?;
        let [cached, input, output, thought] = self.breakdown.unwrap_or_default();
        ContextReport::from_turn_tokens(used, size, cached, input, output, thought)
    }
}

fn native_mode(mode: PermissionMode) -> io::Result<&'static str> {
    match mode {
        PermissionMode::ApprovalRequired => Ok("default"),
        PermissionMode::AutoAcceptEdits => Ok("accept-edits"),
        PermissionMode::Auto => Ok("auto"),
        PermissionMode::FullAccess => Err(io::Error::other("Unsupported ACP permission mode")),
    }
}

fn current_model(result: &Value) -> Option<String> {
    result["models"]["currentModelId"]
        .as_str()
        .map(str::to_owned)
}

fn outcome(options: &Value, decision: Decision) -> Value {
    let kind = match decision {
        Decision::Deny => "reject_once",
        Decision::AllowOnce | Decision::AllowSession => "allow_once",
    };
    options
        .as_array()
        .and_then(|options| options.iter().find(|o| o["kind"] == kind))
        .and_then(|option| option["optionId"].as_str())
        .map_or_else(
            || json!({"outcome":"cancelled"}),
            |id| json!({"outcome":"selected","optionId":id}),
        )
}

fn action(tool: &Value) -> ActionCode {
    let action = serde_json::from_value(tool["kind"].clone()).unwrap_or(ActionCode::Call);
    if matches!(
        action,
        ActionCode::Search | ActionCode::Fetch | ActionCode::Call
    ) && tool["title"]
        .as_str()
        .is_some_and(s1_protocol::item::is_web_search_tool)
    {
        ActionCode::Search
    } else {
        action
    }
}

const LAUNCH_TOOLS: [&str; 2] = ["invoke_subagent", "start_subagent"];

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
struct Subagents {
    parent: String,
    profile: Profile,
    claimed: HashSet<String>,
    launches: Vec<Launch>,
    owners: HashMap<String, String>,
    requests: HashMap<String, String>,
    aliases: HashMap<String, String>,
}

impl Subagents {
    fn new(parent: &str, mut profile: Profile) -> Self {
        let claimed = profile
            .brain(parent)
            .map(|brain| agy_children::records(&brain, parent))
            .unwrap_or_default()
            .into_iter()
            .map(|record| record.conversation)
            .collect();
        Self {
            parent: parent.to_owned(),
            profile,
            claimed,
            ..Self::default()
        }
    }

    fn active(&self) -> bool {
        !self.launches.is_empty()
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

    fn poll(
        &mut self,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        if self.launches.is_empty() {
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

    fn finish(
        &mut self,
        stop: StopReason,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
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

fn permission_event(key: String, tool: &Value, subagents: &mut Subagents) -> DriverEvent {
    let id = tool["toolCallId"].as_str();
    if let Some(owner) = id.and_then(|id| subagents.owner(id)) {
        subagents.requests.insert(key.clone(), owner);
    }
    subagents.request_event(
        &key,
        DriverEvent::Approval(ApprovalRequest {
            request_key: key.clone(),
            tool_key: id.map(|id| subagents.tool_key(id)),
            action: action(tool),
            title: tool["title"].as_str().map(str::to_owned),
            path: tool["locations"][0]["path"].as_str().map(str::to_owned),
            command: None,
            cwd: None,
            offers_session: false,
            session_covers_kind: false,
            always_ask: true,
        }),
    )
}

fn emit_update(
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
            let Ok(entries) = serde_json::from_value(update["entries"].clone()) else {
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
            if is_launch(&update) {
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

fn tool_body(update: &Value, id: &str) -> ItemBody {
    if let Some(diff) = update["content"]
        .as_array()
        .and_then(|content| content.iter().find(|part| part["type"] == "diff"))
        && let Some(path) = diff["path"].as_str()
    {
        let summary = crate::diff::line_diff(
            diff["oldText"].as_str().unwrap_or_default(),
            diff["newText"].as_str().unwrap_or_default(),
        );
        return ItemBody::EditDiff {
            action: action(update),
            path: path.into(),
            new_path: None,
            added: summary.added,
            removed: summary.removed,
            hunks: summary.hunks,
        };
    }
    let tool = update["title"].as_str().unwrap_or(id);
    let mut target = update["locations"][0]["path"].as_str();
    if target.is_none() && s1_protocol::item::is_web_search_tool(tool) {
        target = update["rawInput"]["query"].as_str();
    }
    let viewed_image_path = target
        .filter(|path| {
            update["kind"] == "read"
                && s1_protocol::attachment::workspace_image_mime(path).is_some()
        })
        .map(str::to_owned);
    ItemBody::Generic {
        viewed_image_path,
        action: action(update),
        tool: tool.into(),
        target: target.map(str::to_owned),
        result: update.get("content").cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertised_compact_command_is_recognised() {
        let update = json!({"sessionUpdate": "available_commands_update", "availableCommands": [{"name": "goal"}, {"name": "compact", "description": "Compact the conversation now"}]});
        let names = command_names(&update);
        assert!(names.contains("compact") && names.contains("goal"));
        assert!(command_names(&json!({})).is_empty());
        assert!(is_compact_command(" /Compact "));
        assert!(!is_compact_command("/compact now"));
        assert!(matches!(
            compaction_row("s", 7),
            DriverEvent::Tool { key, status: ItemStatus::Completed, body: ItemBody::Generic { tool, .. }, .. }
                if key == "compact:s:7" && tool == "context_compaction"
        ));
    }

    #[test]
    fn web_search_uses_search_and_keeps_fetch_and_local_search_distinct() {
        let search = tool_body(
            &json!({"kind": "fetch", "title": "Web Search", "rawInput": {"query": "rust tokio"}}),
            "search",
        );
        assert!(matches!(
            search,
            ItemBody::Generic { action: ActionCode::Search, target: Some(query), .. } if query == "rust tokio"
        ));
        for (kind, title, expected) in [
            ("fetch", "Web Fetch", ActionCode::Fetch),
            ("search", "Find in files", ActionCode::Search),
        ] {
            assert_eq!(
                tool_body(&json!({"kind":kind, "title":title}), "tool").action(),
                Some(expected)
            );
        }
    }

    #[test]
    fn replays_standard_plan_updates() {
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::default();
        for status in ["pending", "in_progress", "completed"] {
            let entries =
                json!([{"content": "Inspect the parser", "status": status, "priority": "medium"}]);
            emit_update(
                &json!({"sessionUpdate": "plan", "entries": entries}),
                &tx,
                &mut tools,
                &mut subagents,
            );
            assert_eq!(
                events.try_recv().unwrap(),
                DriverEvent::Plan {
                    entries: serde_json::from_value(entries).unwrap()
                }
            );
        }
    }

    #[test]
    fn acp_read_uses_only_image_locations() {
        for (kind, path, expected) in [
            ("read", "/workspace/mockup.PNG", true),
            ("read", "note.txt", false),
            ("edit", "mockup.png", false),
        ] {
            let body = tool_body(
                &json!({"kind": kind, "locations": [{"path": path}]}),
                "tool",
            );
            assert_eq!(
                serde_json::to_value(body).unwrap()["viewed_image_path"].as_str(),
                expected.then_some(path)
            );
        }
    }

    #[test]
    fn usage_updates_and_turn_usage_build_one_context_report() {
        let mut meter = Meter::default();
        assert_eq!(meter.gauge(&json!({"used": 0, "size": 1048576})), None);
        let gauge = meter
            .gauge(&json!({"used": 9655, "size": 1048576}))
            .unwrap();
        assert!(gauge.slices.is_empty());
        let usage = meter.turn(&json!({"inputTokens": 9632, "outputTokens": 23, "cachedReadTokens": 0, "thoughtTokens": 21, "totalTokens": 9655}));
        assert_eq!(usage.context_tokens, Some(9655));
        assert_eq!(usage.context_window, Some(1048576));
        assert_eq!(usage.input_tokens, Some(9632));
        let report = meter.report().unwrap();
        assert_eq!(report.used, 9655);
        assert!(!report.slices.is_empty());
    }

    #[test]
    fn recorded_subagent_mirrors_its_gated_tool_and_approval_into_the_child() {
        let frames: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/agy-subagent.json")).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::default();
        for frame in &frames {
            match frame["method"].as_str() {
                Some("session/request_permission") => {
                    let event = permission_event(
                        frame["id"].to_string(),
                        &frame["params"]["toolCall"],
                        &mut subagents,
                    );
                    let _ = tx.send(event);
                }
                _ => emit_update(&frame["params"]["update"], &tx, &mut tools, &mut subagents),
            }
        }
        subagents.finish(StopReason::EndTurn, &tools, &tx);
        let launch = "call_1943731596960905078";
        let mut seen = Vec::new();
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let wrapped: Vec<&DriverEvent> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => Some(inner.as_ref()),
                _ => None,
            })
            .collect();
        assert!(seen.iter().any(|event| matches!(
            event,
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), .. } }
                if key == launch && title == "Command Runner"
        )));
        assert_eq!(
            seen.iter()
                .filter(|event| matches!(
                    event,
                    DriverEvent::Subagent { update: SubagentUpdate::Prompt(text), .. }
                        if text.starts_with("Run the shell command")
                ))
                .count(),
            1
        );
        assert!(wrapped.iter().any(|event| matches!(
            event,
            DriverEvent::Approval(request) if request.tool_key.as_deref().is_some_and(|k| k.ends_with("call_11080732965158502681"))
        )));
        assert!(wrapped.iter().any(|event| matches!(
            event,
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body: ItemBody::Generic { .. },
                ..
            }
        )));
        assert!(matches!(
            wrapped.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ));
        let rows: Vec<(ItemStatus, &ItemBody)> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Tool {
                    key, status, body, ..
                } if key == launch => Some((*status, body)),
                _ => None,
            })
            .collect();
        assert!(
            rows[..rows.len() - 1]
                .iter()
                .all(|(status, _)| *status == ItemStatus::Running)
        );
        assert!(matches!(
            rows.last(),
            Some((ItemStatus::Completed, ItemBody::Generic { action: ActionCode::Delegate, target: Some(target), .. }))
                if target == "Command Runner"
        ));
        assert!(!seen.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { key, .. } | DriverEvent::Approval(ApprovalRequest { tool_key: Some(key), .. })
                if key.contains(':')
        )));
    }

    #[test]
    fn transcript_follows_a_child_into_its_own_chat_and_settles_it_on_report() {
        let parent = "1b00ccbe-cc3c-4829-8eb6-3b3be8a47ec5";
        let child = "e07f031c-b513-44a4-ab3b-ca9bc53a349d";
        let base = tempfile::tempdir().unwrap();
        let brain = base.path().join("antigravity-cli/brain");
        let system = |id: &str| brain.join(id).join(".system_generated");
        std::fs::create_dir_all(system(parent).join("messages")).unwrap();
        std::fs::create_dir_all(system(parent).join("subagents")).unwrap();
        std::fs::create_dir_all(system(child).join("logs")).unwrap();
        let mut subagents = Subagents::new(parent, Profile::at(vec![base.path().to_path_buf()]));
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let launch = "call_launch";
        let prompt = "Run ls, create sub-gemini.txt and report back.";
        emit_update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": launch, "name": "invoke_subagent", "status": "in_progress", "kind": "other", "title": "Run invoke_subagent", "rawInput": {"Prompt": prompt, "Role": "Workspace Command Runner", "TypeName": "self"}}),
            &tx,
            &mut tools,
            &mut subagents,
        );
        std::fs::write(
            system(parent).join(format!("subagents/{child}.json")),
            json!({"conversationId": child, "subagentDescriptor": {"typeName": "self", "role": "Workspace Command Runner"}, "state": "SUBAGENT_STATE_ALIVE", "spawnStepIndex": 2}).to_string(),
        )
        .unwrap();
        let command = "ls && printf 'hello' > sub-gemini.txt";
        let gated = format!("{child}:call_9");
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": gated, "name": "run_command", "args": {"CommandLine": command, "WaitMsBeforeAsync": 5000}, "status": "pending", "kind": "execute", "title": command, "rawInput": {"CommandLine": command, "WaitMsBeforeAsync": 5000}});
        emit_update(&call, &tx, &mut tools, &mut subagents);
        let approval = permission_event("7".into(), &call, &mut subagents);
        let transcript = system(child).join("logs/transcript.jsonl");
        let lines = [
            json!({"step_index": 0, "type": "SYSTEM_MESSAGE", "status": "DONE", "content": format!("<SYSTEM_MESSAGE>\n[Message] sender={parent} content={prompt}\n</SYSTEM_MESSAGE>")}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "thinking": "List first, then write the file.", "tool_calls": [{"name": "run_command", "args": {"CommandLine": serde_json::to_string(command).unwrap(), "WaitMsBeforeAsync": "5000"}}]}),
        ];
        let write = |lines: &[Value]| {
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(&transcript, text).unwrap();
        };
        write(&lines);
        subagents.poll(&tools, &tx);
        let report = "Created sub-gemini.txt; ls showed fixture.";
        let mut lines = lines.to_vec();
        lines.extend([
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": "Created At: 2026-12-04T09:04:03+08:00\nCompleted At: 2026-12-04T09:04:51+08:00\nCommand exited with code 0.\n\nCommand output:\nfixture\n"}),
            json!({"step_index": 3, "type": "PLANNER_RESPONSE", "status": "DONE", "tool_calls": [{"name": "send_message", "args": {"Message": serde_json::to_string(report).unwrap(), "Recipient": serde_json::to_string(parent).unwrap()}}]}),
            json!({"step_index": 4, "type": "GENERIC", "status": "DONE", "content": "Message sent"}),
            json!({"step_index": 5, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Done. Reported to parent."}),
        ]);
        write(&lines);
        subagents.requests.remove("7");
        let mut done = call.clone();
        done["status"] = json!("completed");
        emit_update(&done, &tx, &mut tools, &mut subagents);
        subagents.poll(&tools, &tx);
        let mut seen = vec![approval];
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        assert!(seen.iter().all(|event| !matches!(event, DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. } if matches!(&**inner, DriverEvent::TurnEnded { .. }))));
        std::fs::write(
            system(parent).join("messages/m1.json"),
            json!({"id": "m1", "recipient": parent, "sender": child, "content": report})
                .to_string(),
        )
        .unwrap();
        subagents.poll(&tools, &tx);
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        assert!(!subagents.active());
        let child_events: Vec<&DriverEvent> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => Some(&**inner),
                _ => None,
            })
            .collect();
        let tool_keys: HashSet<&str> = child_events
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Tool { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(tool_keys, HashSet::from([gated.as_str()]));
        assert!(matches!(
            child_events
                .iter()
                .find(|event| matches!(event, DriverEvent::Tool { .. })),
            Some(DriverEvent::Tool {
                status: ItemStatus::Pending,
                ..
            })
        ));
        assert!(
            matches!(&seen[0], DriverEvent::Subagent { key, update: SubagentUpdate::Event(inner) } if key == launch && matches!(&**inner, DriverEvent::Approval(request) if request.tool_key.as_deref() == Some(gated.as_str())))
        );
        let texts: Vec<(DeltaChannel, &str)> = child_events
            .iter()
            .filter_map(|event| match event {
                DriverEvent::TextDone {
                    channel,
                    text: Some(text),
                    ..
                } => Some((*channel, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                (DeltaChannel::Thought, "List first, then write the file."),
                (DeltaChannel::Message, report),
            ]
        );
        assert!(matches!(
            child_events.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ));
        assert!(matches!(
            seen.last(),
            Some(DriverEvent::Tool { key, status: ItemStatus::Completed, body: ItemBody::Generic { action: ActionCode::Delegate, result: Some(Value::String(result)), .. }, .. })
                if key == launch && result == report
        ));
        assert_eq!(
            seen.iter()
                .filter(|event| matches!(
                    event,
                    DriverEvent::Subagent {
                        update: SubagentUpdate::Prompt(_),
                        ..
                    }
                ))
                .count(),
            1
        );
    }

    #[test]
    fn a_gated_call_seen_in_the_transcript_first_keeps_one_row() {
        let parent = "p-2";
        let child = "c-2";
        let base = tempfile::tempdir().unwrap();
        let brain = base.path().join("antigravity-cli/brain");
        std::fs::create_dir_all(brain.join(parent).join(".system_generated/subagents")).unwrap();
        std::fs::create_dir_all(brain.join(child).join(".system_generated/logs")).unwrap();
        let mut subagents = Subagents::new(parent, Profile::at(vec![base.path().to_path_buf()]));
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        emit_update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": "launch", "name": "invoke_subagent", "kind": "other", "status": "in_progress", "rawInput": {"Prompt": "x", "Role": "Runner"}}),
            &tx,
            &mut tools,
            &mut subagents,
        );
        std::fs::write(
            brain.join(parent).join(format!(".system_generated/subagents/{child}.json")),
            json!({"conversationId": child, "subagentDescriptor": {"role": "Runner"}, "spawnStepIndex": 2}).to_string(),
        )
        .unwrap();
        std::fs::write(
            brain.join(child).join(".system_generated/logs/transcript.jsonl"),
            format!("{}\n", json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "tool_calls": [{"name": "run_command", "args": {"CommandLine": "\"rm a\""}}]})),
        )
        .unwrap();
        subagents.poll(&tools, &tx);
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": format!("{child}:call_1"), "name": "run_command", "status": "pending", "kind": "execute", "title": "rm a", "rawInput": {"CommandLine": "rm a"}});
        emit_update(&call, &tx, &mut tools, &mut subagents);
        let approval = permission_event("9".into(), &call, &mut subagents);
        let mut keys = HashSet::new();
        while let Ok(event) = events.try_recv() {
            if let DriverEvent::Subagent {
                update: SubagentUpdate::Event(inner),
                ..
            } = event
                && let DriverEvent::Tool { key, .. } = *inner
            {
                keys.insert(key);
            }
        }
        let row = format!("{child}:step:1:tool:0");
        assert_eq!(keys, HashSet::from([row.clone()]));
        assert!(
            matches!(approval, DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. } if matches!(&*inner, DriverEvent::Approval(request) if request.tool_key.as_deref() == Some(row.as_str())))
        );
    }

    #[test]
    fn children_from_earlier_turns_are_never_claimed_again() {
        let parent = "p-1";
        let base = tempfile::tempdir().unwrap();
        let records = base
            .path()
            .join("antigravity-cli/brain/p-1/.system_generated/subagents");
        std::fs::create_dir_all(&records).unwrap();
        std::fs::write(records.join("old.json"), json!({"conversationId": "old", "subagentDescriptor": {"role": "Runner"}, "spawnStepIndex": 1}).to_string()).unwrap();
        let mut subagents = Subagents::new(parent, Profile::at(vec![base.path().to_path_buf()]));
        let (tx, _events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        emit_update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": "c", "name": "invoke_subagent", "kind": "other", "status": "in_progress", "rawInput": {"Prompt": "x", "Role": "Runner"}}),
            &tx,
            &mut tools,
            &mut subagents,
        );
        subagents.poll(&tools, &tx);
        assert_eq!(subagents.launches[0].child, None);
        assert_eq!(subagents.owner("p-1:call_2"), None);
    }

    #[test]
    fn recorded_edit_finishes_with_the_same_id_and_diff() {
        let updates: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/agy-edit.json")).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::default();
        for update in &updates {
            emit_update(update, &tx, &mut tools, &mut subagents);
            let DriverEvent::Tool {
                key, status, body, ..
            } = events.try_recv().unwrap()
            else {
                panic!("expected tool")
            };
            assert_eq!(key, updates[0]["toolCallId"].as_str().unwrap());
            if update["status"] == "completed" {
                assert_eq!(status, ItemStatus::Completed);
                assert!(matches!(
                    body,
                    ItemBody::EditDiff {
                        added: 2,
                        removed: 2,
                        ..
                    }
                ));
            }
        }
    }
}
