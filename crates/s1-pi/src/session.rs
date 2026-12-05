use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::permission::Decision;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, SavedAttachment, SessionConfig, StartError,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::extension::{APPROVAL_PREFIX, mode_token, update_mode, write_bridge};
use crate::normalize::{encode_images, parse_approval, split_model_ref, tool_body};

pub async fn start(config: SessionConfig) -> Result<DriverHandle, StartError> {
    let bridge_dir = tempfile::tempdir().map_err(|e| StartError::Failed(e.to_string()))?;
    let (ext_path, mode_path) = write_bridge(bridge_dir.path(), config.mode)
        .map_err(|e| StartError::Failed(e.to_string()))?;

    let mut env = config.env.clone();
    env.insert(
        "S1_PI_MODE_FILE".into(),
        mode_path.to_string_lossy().into_owned(),
    );
    env.insert("S1_PI_MODE".into(), mode_token(config.mode).into());
    if let Some(mcp) = &config.mcp {
        env.insert("S1_PI_MCP_URL".into(), mcp.url.clone());
        env.insert("S1_PI_MCP_NAME".into(), mcp.name.clone());
        env.insert("S1_PI_MCP_AUTH".into(), mcp.authorization.clone());
        if !mcp.direct_tools.is_empty() {
            env.insert("S1_PI_MCP_DIRECT".into(), mcp.direct_tools.join(","));
        }
    }

    let mut cmd = Command::new(&config.program);
    cmd.args(["--mode", "rpc"])
        .arg("--extension")
        .arg(&ext_path);
    if let Some(resume) = &config.resume {
        cmd.arg("--session").arg(resume);
    }
    if let Some(model) = &config.model {
        cmd.arg("--model").arg(model);
    }
    if let Some(effort) = &config.effort {
        cmd.arg("--thinking").arg(effort);
    }
    for instruction in &config.instructions {
        if !instruction.text.trim().is_empty() {
            cmd.arg("--append-system-prompt").arg(&instruction.text);
        }
    }
    cmd.args(&config.args)
        .env_clear()
        .envs(&env)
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
        .ok_or_else(|| StartError::Failed("Missing pi stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| StartError::Failed("Missing pi stdout".into()))?;

    start_io(
        config,
        stdin,
        BufReader::new(stdout),
        Some(child),
        Some((bridge_dir, mode_path)),
    )
    .await
}

pub async fn start_io<W, R>(
    config: SessionConfig,
    writer: W,
    reader: R,
    child: Option<Child>,
    bridge: Option<(TempDir, PathBuf)>,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let mut peer = Peer::new(writer, reader, child, bridge);
    let (tx, events) = mpsc::unbounded_channel();
    let native_id = tokio::time::timeout(Duration::from_secs(30), peer.init_state(&config))
        .await
        .map_err(|_| StartError::Failed("pi RPC startup timed out".into()))?
        .map_err(|e| StartError::Failed(e.to_string()))?;
    let (commands, rx) = mpsc::unbounded_channel();
    let _ = tx.send(DriverEvent::Ready { native_id });
    tokio::spawn(async move {
        if let Err(err) = peer.run(rx, &tx).await {
            let _ = tx.send(DriverEvent::Exited {
                detail: err.to_string(),
            });
        }
    });
    Ok(DriverHandle { commands, events })
}

struct Peer<W, R> {
    child: Option<Child>,
    _bridge_dir: Option<TempDir>,
    mode_path: Option<PathBuf>,
    input: W,
    lines: Lines<R>,
    serial: u64,
}

impl<W, R> Peer<W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    fn new(input: W, reader: R, child: Option<Child>, bridge: Option<(TempDir, PathBuf)>) -> Self {
        let (bridge_dir, mode_path) = match bridge {
            Some((dir, path)) => (Some(dir), Some(path)),
            None => (None, None),
        };
        Self {
            child,
            _bridge_dir: bridge_dir,
            mode_path,
            input,
            lines: reader.lines(),
            serial: 0,
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}-{}", self.serial)
    }

    async fn send(&mut self, payload: Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&payload)?;
        bytes.push(b'\n');
        self.input.write_all(&bytes).await?;
        self.input.flush().await
    }

    async fn receive(&mut self) -> io::Result<Value> {
        loop {
            let line = self
                .lines
                .next_line()
                .await?
                .ok_or_else(|| io::Error::other("pi RPC connection closed"))?;
            if let Ok(frame) = serde_json::from_str::<Value>(&line) {
                return Ok(frame);
            }
        }
    }

    async fn init_state(&mut self, config: &SessionConfig) -> io::Result<String> {
        let id = self.next_id("state");
        self.send(json!({"id": id, "type": "get_state"})).await?;
        loop {
            let frame = self.receive().await?;
            if frame["type"] == "response" && frame["id"].as_str() == Some(id.as_str()) {
                if frame["success"] != true {
                    let msg = frame["error"].as_str().unwrap_or("get_state failed");
                    return Err(io::Error::other(msg));
                }
                let data = &frame["data"];
                let native = data["sessionFile"]
                    .as_str()
                    .or_else(|| data["sessionId"].as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| config.thread_key.clone());
                return Ok(native);
            }
        }
    }

    async fn run(
        &mut self,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) -> io::Result<()> {
        let mut busy = false;
        let mut turn_serial: u64 = 0;
        let mut pending_steers: HashMap<String, (String, Vec<SavedAttachment>)> = HashMap::new();
        let mut pending_prompts: HashSet<String> = HashSet::new();
        let mut approvals: HashSet<String> = HashSet::new();
        let mut last_error: Option<String> = None;
        let mut usage = Usage::default();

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
                Input::Command(command) => match command {
                    None | Some(DriverCommand::Shutdown) => {
                        let _ = self.input.shutdown().await;
                        if let Some(child) = &mut self.child {
                            let _ =
                                tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                            let _ = child.kill().await;
                        }
                        return Ok(());
                    }
                    Some(DriverCommand::Prompt {
                        text, attachments, ..
                    }) => {
                        let images = encode_images(&attachments);
                        if busy {
                            let id = self.next_id("steer");
                            let mut payload = json!({
                                "id": id,
                                "type": "steer",
                                "message": text,
                            });
                            if !images.is_empty() {
                                payload["images"] = Value::Array(images);
                            }
                            pending_steers.insert(id, (text, attachments));
                            self.send(payload).await?;
                        } else {
                            let id = self.next_id("prompt");
                            let mut payload = json!({
                                "id": id,
                                "type": "prompt",
                                "message": text,
                            });
                            if !images.is_empty() {
                                payload["images"] = Value::Array(images);
                            }
                            busy = true;
                            turn_serial += 1;
                            last_error = None;
                            usage = Usage::default();
                            pending_prompts.insert(id);
                            self.send(payload).await?;
                        }
                    }
                    Some(DriverCommand::SetMode(next)) => {
                        if let Some(path) = &self.mode_path {
                            let _ = update_mode(path, next);
                        }
                    }
                    Some(DriverCommand::Configure(options)) => {
                        if let Some(model) = options.model
                            && let Some((provider, model_id)) = split_model_ref(&model)
                        {
                            let id = self.next_id("model");
                            self.send(json!({
                                "id": id,
                                "type": "set_model",
                                "provider": provider,
                                "modelId": model_id,
                            }))
                            .await?;
                        }
                        if let Some(level) = options.effort {
                            let id = self.next_id("think");
                            self.send(json!({
                                "id": id,
                                "type": "set_thinking_level",
                                "level": level,
                            }))
                            .await?;
                        }
                    }
                    Some(DriverCommand::Interrupt) => {
                        let clear_id = self.next_id("clear");
                        self.send(json!({"id": clear_id, "type": "clear_queue"}))
                            .await?;
                        for req_id in approvals.drain() {
                            self.send(json!({
                                "type": "extension_ui_response",
                                "id": req_id,
                                "cancelled": true,
                            }))
                            .await?;
                            let _ = tx.send(DriverEvent::ApprovalWithdrawn {
                                request_key: req_id,
                            });
                        }
                        let abort_id = self.next_id("abort");
                        self.send(json!({"id": abort_id, "type": "abort"})).await?;
                    }
                    Some(DriverCommand::Answer {
                        request_key,
                        decision,
                    }) => {
                        if approvals.remove(&request_key) {
                            let choice = match decision {
                                Decision::AllowOnce => "allow_once",
                                Decision::AllowSession => "allow_session",
                                Decision::Deny => "deny",
                            };
                            self.send(json!({
                                "type": "extension_ui_response",
                                "id": request_key,
                                "value": choice,
                            }))
                            .await?;
                        }
                    }
                    Some(_) => {}
                },
                Input::Frame(frame) => match frame["type"].as_str() {
                    Some("response") => {
                        let id = frame["id"].as_str().unwrap_or_default();
                        let ok = frame["success"] == true;
                        if let Some((text, attachments)) = pending_steers.remove(id)
                            && !ok
                        {
                            let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                        } else if pending_prompts.remove(id) {
                            if !ok {
                                busy = false;
                                let msg = frame["error"]
                                    .as_str()
                                    .unwrap_or("pi rejected prompt")
                                    .to_owned();
                                let _ = tx.send(DriverEvent::TurnEnded {
                                    stop: StopReason::Failed,
                                    failure: Some((SystemCode::AgentError, msg)),
                                    usage: Usage::default(),
                                });
                            } else if frame["data"]["disposition"].as_str() == Some("handled") {
                                busy = false;
                                let _ = tx.send(DriverEvent::TurnEnded {
                                    stop: StopReason::EndTurn,
                                    failure: None,
                                    usage: Usage::default(),
                                });
                            }
                        }
                    }
                    Some("message_update") => {
                        accumulate_usage(&mut usage, &frame["usage"]);
                        let ev = &frame["assistantMessageEvent"];
                        let idx = ev["contentIndex"].as_u64().unwrap_or(0);
                        match ev["type"].as_str() {
                            Some("text_delta") => {
                                if let Some(delta) = ev["delta"].as_str() {
                                    let _ = tx.send(DriverEvent::Text {
                                        key: format!("t{turn_serial}:text:{idx}"),
                                        channel: DeltaChannel::Message,
                                        delta: delta.to_owned(),
                                    });
                                }
                            }
                            Some("text_end") => {
                                let _ = tx.send(DriverEvent::TextDone {
                                    key: format!("t{turn_serial}:text:{idx}"),
                                    channel: DeltaChannel::Message,
                                    text: ev["content"].as_str().map(str::to_owned),
                                });
                            }
                            Some("thinking_delta") => {
                                if let Some(delta) = ev["delta"].as_str() {
                                    let _ = tx.send(DriverEvent::Text {
                                        key: format!("t{turn_serial}:think:{idx}"),
                                        channel: DeltaChannel::Thought,
                                        delta: delta.to_owned(),
                                    });
                                }
                            }
                            Some("thinking_end") => {
                                let _ = tx.send(DriverEvent::TextDone {
                                    key: format!("t{turn_serial}:think:{idx}"),
                                    channel: DeltaChannel::Thought,
                                    text: ev["content"].as_str().map(str::to_owned),
                                });
                            }
                            Some("error") => {
                                last_error = ev["error"]
                                    .as_str()
                                    .or_else(|| ev["reason"].as_str())
                                    .map(str::to_owned);
                            }
                            _ => {}
                        }
                    }
                    Some("message_end") => {
                        let msg = &frame["message"];
                        if msg["role"] == "assistant" {
                            accumulate_usage(&mut usage, &msg["usage"]);
                            if msg["stopReason"].as_str() == Some("error") {
                                last_error = msg["errorMessage"]
                                    .as_str()
                                    .map(str::to_owned)
                                    .or(last_error);
                            }
                        }
                    }
                    Some("tool_execution_start") => {
                        if let Some(id) = frame["toolCallId"].as_str() {
                            let name = frame["toolName"].as_str().unwrap_or("tool");
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Running,
                                body: tool_body(name, &frame["args"], None, false),
                                urgent: true,
                            });
                        }
                    }
                    Some("tool_execution_update") => {
                        if let Some(id) = frame["toolCallId"].as_str() {
                            let name = frame["toolName"].as_str().unwrap_or("tool");
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Running,
                                body: tool_body(
                                    name,
                                    &frame["args"],
                                    Some(&frame["partialResult"]),
                                    false,
                                ),
                                urgent: false,
                            });
                        }
                    }
                    Some("tool_execution_end") => {
                        if let Some(id) = frame["toolCallId"].as_str() {
                            let name = frame["toolName"].as_str().unwrap_or("tool");
                            let is_error = frame["isError"].as_bool().unwrap_or(false);
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: if is_error {
                                    ItemStatus::Failed
                                } else {
                                    ItemStatus::Completed
                                },
                                body: tool_body(
                                    name,
                                    &frame["args"],
                                    Some(&frame["result"]),
                                    is_error,
                                ),
                                urgent: true,
                            });
                        }
                    }
                    Some("extension_ui_request") => {
                        let Some(id) = frame["id"].as_str().map(str::to_owned) else {
                            continue;
                        };
                        let method = frame["method"].as_str().unwrap_or_default();
                        if method == "select"
                            && let Some(title) = frame["title"].as_str()
                            && let Some(payload) = title.strip_prefix(APPROVAL_PREFIX)
                            && let Some(req) = parse_approval(id.clone(), payload)
                        {
                            approvals.insert(id);
                            let _ = tx.send(DriverEvent::Approval(req));
                        } else if matches!(method, "select" | "confirm" | "input" | "editor") {
                            self.send(json!({
                                "type": "extension_ui_response",
                                "id": id,
                                "cancelled": true,
                            }))
                            .await?;
                        }
                    }
                    Some("agent_settled") => {
                        busy = false;
                        let aborted = frame["aborted"].as_bool().unwrap_or(false);
                        let (stop, failure) = if aborted {
                            (StopReason::Cancelled, None)
                        } else if let Some(msg) = last_error.take() {
                            (StopReason::Failed, Some((SystemCode::AgentError, msg)))
                        } else {
                            (StopReason::EndTurn, None)
                        };
                        let _ = tx.send(DriverEvent::TurnEnded {
                            stop,
                            failure,
                            usage: std::mem::take(&mut usage),
                        });
                        approvals.clear();
                    }
                    _ => {}
                },
            }
        }
    }
}

fn accumulate_usage(target: &mut Usage, value: &Value) {
    if let Some(input) = value["input"].as_u64()
        && input > 0
    {
        target.input_tokens = Some(input);
    }
    if let Some(output) = value["output"].as_u64()
        && output > 0
    {
        target.output_tokens = Some(output);
    }
    if let Some(total) = value["totalTokens"].as_u64()
        && total > 0
    {
        target.context_tokens = Some(total);
    }
}
