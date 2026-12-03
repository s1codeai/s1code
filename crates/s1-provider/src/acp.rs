use std::collections::{HashMap, HashSet, VecDeque};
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

use crate::driver::*;

pub struct AgyProvider;

impl Provider for AgyProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            permission_modes: vec![
                PermissionMode::ApprovalRequired,
                PermissionMode::AutoAcceptEdits,
                PermissionMode::Auto,
            ],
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
        let mut mode_changes = HashSet::new();
        let mut approvals: HashMap<String, (Value, Value)> = HashMap::new();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::default();
        let mut meter = Meter::default();
        enum Input {
            Command(Option<DriverCommand>),
            Frame(Value),
        }
        loop {
            let input = tokio::select! {
                command = commands.recv() => Input::Command(command),
                frame = self.receive() => Input::Frame(frame?),
            };
            match input {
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
                            if let Some(id) = model.as_ref().or(default_model.as_ref()) {
                                self.call(
                                    "session/set_model",
                                    json!({"sessionId":session,"modelId":id}),
                                )
                                .await?;
                            }
                            prompt = Some(self.request("session/prompt", json!({"sessionId":session,"prompt":[{"type":"text","text":text}]})).await?);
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
                        None if prompt.is_some() && frame["id"].as_u64() == prompt => {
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
    serde_json::from_value(tool["kind"].clone()).unwrap_or(ActionCode::Call)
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
        action: ActionCode::Delegate,
        tool: update["name"].as_str().unwrap_or(LAUNCH_TOOLS[0]).into(),
        target: text_field(input, "Role").or_else(|| text_field(input, "TypeName")),
        result: None,
    }
}

#[derive(Default)]
struct Subagents {
    open: Vec<String>,
    prompted: HashSet<String>,
    unassigned: VecDeque<String>,
    owners: HashMap<String, String>,
    requests: HashMap<String, String>,
}

impl Subagents {
    fn launch(&mut self, id: &str, update: &Value, tx: &mpsc::UnboundedSender<DriverEvent>) {
        let input = &update["rawInput"];
        if !self.open.iter().any(|key| key == id) {
            self.open.push(id.to_owned());
            self.unassigned.push_back(id.to_owned());
            let _ = tx.send(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Started {
                    title: text_field(input, "Role").or_else(|| text_field(input, "TypeName")),
                    model: None,
                    session: None,
                },
            });
        }
        if let Some(prompt) = text_field(input, "Prompt")
            && self.prompted.insert(id.to_owned())
        {
            let _ = tx.send(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Prompt(prompt),
            });
        }
    }

    fn owner(&mut self, id: &str) -> Option<String> {
        let (prefix, _) = id.split_once(':')?;
        if let Some(key) = self.owners.get(prefix) {
            return Some(key.clone());
        }
        let key = self
            .unassigned
            .pop_front()
            .or_else(|| self.open.last().cloned())?;
        self.owners.insert(prefix.to_owned(), key.clone());
        Some(key)
    }

    fn request_event(&self, request_key: &str, event: DriverEvent) -> DriverEvent {
        match self.requests.get(request_key) {
            Some(owner) => DriverEvent::subagent(owner, event),
            None => event,
        }
    }

    fn finish(
        &mut self,
        stop: StopReason,
        tools: &HashMap<String, serde_json::Map<String, Value>>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) {
        let cancelled = stop == StopReason::Cancelled;
        for key in self.open.drain(..) {
            if let Some(update) = tools.get(&key) {
                let update = Value::Object(update.clone());
                let _ = tx.send(DriverEvent::Tool {
                    key: key.clone(),
                    status: if update["status"] == "failed" {
                        ItemStatus::Failed
                    } else if cancelled {
                        ItemStatus::Cancelled
                    } else {
                        ItemStatus::Completed
                    },
                    urgent: true,
                    body: launch_body(&update),
                });
            }
            let _ = tx.send(DriverEvent::subagent(
                &key,
                DriverEvent::TurnEnded {
                    stop: if cancelled {
                        StopReason::Cancelled
                    } else {
                        StopReason::EndTurn
                    },
                    failure: None,
                    usage: Usage::default(),
                },
            ));
        }
        *self = Self::default();
    }
}

fn permission_event(key: String, tool: &Value, subagents: &mut Subagents) -> DriverEvent {
    let tool_key = tool["toolCallId"].as_str().map(str::to_owned);
    if let Some(owner) = tool_key.as_deref().and_then(|id| subagents.owner(id)) {
        subagents.requests.insert(key.clone(), owner);
    }
    subagents.request_event(
        &key,
        DriverEvent::Approval(ApprovalRequest {
            request_key: key.clone(),
            tool_key,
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
            let event = DriverEvent::Tool {
                key: id.into(),
                status,
                urgent: true,
                body: tool_body(&update, id),
            };
            match subagents.owner(id) {
                Some(owner) => DriverEvent::subagent(&owner, event),
                None => event,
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
    ItemBody::Generic {
        action: action(update),
        tool: update["title"].as_str().unwrap_or(id).into(),
        target: update["locations"][0]["path"].as_str().map(str::to_owned),
        result: update.get("content").cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), session: None, .. } }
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
