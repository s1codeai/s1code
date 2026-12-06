use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, LaunchCommand, SavedAttachment, SessionConfig,
    StartError, cli_version,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;

use crate::extension::{APPROVAL_PREFIX, mode_token, write_bridge};
use crate::normalize::{approval_request, encode_images, split_model_ref, tool_body};

type ProcessPeer = Peer<ChildStdin, BufReader<ChildStdout>>;

pub async fn start(mut config: SessionConfig) -> Result<DriverHandle, StartError> {
    let launch = LaunchCommand {
        program: config.program.clone(),
        env: config.env.clone(),
        ..LaunchCommand::default()
    };
    let legacy = cli_version(&launch)
        .await
        .as_deref()
        .is_some_and(crate::probe::is_legacy);
    let (mut peer, native_id, resume_failure) = open(&config, legacy).await?;
    config.resume = Some(native_id.clone());
    let (tx, events) = mpsc::unbounded_channel();
    let (commands, mut rx) = mpsc::unbounded_channel();
    publish_ready(&tx, &native_id, resume_failure);
    tokio::spawn(async move {
        loop {
            let next_mode = match peer.run(&mut config, &mut rx, &tx).await {
                Ok(Some(mode)) => mode,
                Ok(None) => return,
                Err(error) => {
                    let _ = tx.send(DriverEvent::Exited {
                        detail: error.to_string(),
                    });
                    return;
                }
            };
            let serial = peer.serial;
            peer.stop().await;
            config.mode = next_mode;
            config.resume = config
                .resume
                .take()
                .filter(|id| config.cwd.join(id).is_file());
            match open(&config, legacy).await {
                Ok((mut next, id, failure)) => {
                    next.serial = serial;
                    config.resume = Some(id.clone());
                    publish_ready(&tx, &id, failure);
                    peer = next;
                }
                Err(error) => {
                    let _ = tx.send(DriverEvent::Exited {
                        detail: error.to_string(),
                    });
                    return;
                }
            }
        }
    });
    Ok(DriverHandle { commands, events })
}

fn publish_ready(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    native_id: &str,
    failure: Option<String>,
) {
    if let Some(detail) = failure {
        let _ = tx.send(DriverEvent::ResumeFailed { detail });
    }
    let _ = tx.send(DriverEvent::Ready {
        native_id: native_id.to_owned(),
    });
}

fn matches_cwd(path: &Path, cwd: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = String::new();
    let session_cwd = std::io::BufReader::new(file)
        .read_line(&mut header)
        .ok()
        .and_then(|_| serde_json::from_str::<Value>(&header).ok());
    let Some(session_cwd) = session_cwd.as_ref().and_then(|value| value["cwd"].as_str()) else {
        return true;
    };
    let session_cwd = Path::new(session_cwd);
    session_cwd == cwd || cwd.canonicalize().is_ok_and(|real| real == session_cwd)
}

async fn open(
    config: &SessionConfig,
    legacy: bool,
) -> Result<(ProcessPeer, String, Option<String>), StartError> {
    let failure = if let Some(resume) = &config.resume {
        let path = config.cwd.join(resume);
        if matches_cwd(&path, &config.cwd) {
            let mut peer = spawn(config, Some(&path), legacy)?;
            match peer.ready(config).await {
                Ok(id)
                    if config.cwd.join(&id) == path
                        || path.canonicalize().is_ok_and(|real| real == Path::new(&id)) =>
                {
                    return Ok((peer, id, None));
                }
                Ok(_) | Err(StartError::Failed(_)) => {
                    peer.stop().await;
                    Some("pi could not open the requested session".into())
                }
                Err(error) => return Err(error),
            }
        } else {
            match fork_into_cwd(config, &path).await {
                Some(forked) => {
                    let mut peer = spawn(config, Some(&forked), legacy)?;
                    match peer.ready(config).await {
                        Ok(id) => return Ok((peer, id, None)),
                        Err(StartError::Failed(_)) => {
                            peer.stop().await;
                            Some("pi could not open the forked session".into())
                        }
                        Err(error) => return Err(error),
                    }
                }
                None => Some("pi session is unavailable in the current workspace".into()),
            }
        }
    } else {
        None
    };
    let mut peer = spawn(config, None, legacy)?;
    let id = peer.ready(config).await?;
    Ok((peer, id, failure))
}

async fn fork_into_cwd(config: &SessionConfig, source: &Path) -> Option<std::path::PathBuf> {
    let args = crate::launch::args(&config.args, false).ok()?;
    let mut child = Command::new(&config.program)
        .args(["--mode", "rpc"])
        .args(args)
        .args(["--no-extensions", "--no-tools", "--fork"])
        .arg(source)
        .env_clear()
        .envs(&config.env)
        .current_dir(&config.cwd)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let state = tokio::time::timeout(
        Duration::from_secs(30),
        crate::probe::rpc(&mut stdin, &mut lines, "fork-state", "get_state"),
    )
    .await;
    drop(stdin);
    let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    let _ = child.kill().await;
    let file = std::path::PathBuf::from(state.ok()?.ok()?["sessionFile"].as_str()?);
    (file != source && file.is_file()).then_some(file)
}

fn spawn(
    config: &SessionConfig,
    resume: Option<&Path>,
    legacy: bool,
) -> Result<ProcessPeer, StartError> {
    let bridge_dir = tempfile::tempdir().map_err(|e| StartError::Failed(e.to_string()))?;
    let ext_path =
        write_bridge(bridge_dir.path()).map_err(|e| StartError::Failed(e.to_string()))?;

    let mut env = config.env.clone();
    for name in [
        "S1_PI_MCP_URL",
        "S1_PI_MCP_NAME",
        "S1_PI_MCP_AUTH",
        "S1_PI_MCP_DIRECT",
    ] {
        env.remove(name);
    }
    env.insert("S1_PI_MODE".into(), mode_token(config.mode).into());
    env.insert(
        "S1_PI_EXTENSION".into(),
        ext_path.to_string_lossy().into_owned(),
    );
    if let Some(mcp) = &config.mcp {
        env.insert("S1_PI_MCP_URL".into(), mcp.url.clone());
        env.insert("S1_PI_MCP_NAME".into(), mcp.name.clone());
        env.insert("S1_PI_MCP_AUTH".into(), mcp.authorization.clone());
        env.insert("S1_PI_MCP_DIRECT".into(), mcp.direct_tools.join(","));
    }

    let args = crate::launch::args(&config.args, false)
        .map_err(|error| StartError::Failed(error.into()))?;
    let mut cmd = Command::new(&config.program);
    cmd.args(["--mode", "rpc"])
        .args(args)
        .arg("--extension")
        .arg(&ext_path);
    if let Some(resume) = resume {
        cmd.arg("--session").arg(resume);
    }
    if let Some(model) = &config.model {
        if let Some((provider, id)) = split_model_ref(model) {
            cmd.args(["--provider", provider, "--model", id]);
        } else {
            cmd.arg("--model").arg(model);
        }
    }
    if let Some(effort) = &config.effort {
        cmd.arg("--thinking").arg(effort);
    }
    for instruction in &config.instructions {
        if !instruction.text.trim().is_empty() {
            cmd.arg("--append-system-prompt").arg(&instruction.text);
        }
    }
    cmd.env_clear()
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

    let mut peer = Peer::new(stdin, BufReader::new(stdout));
    peer.child = Some(child);
    peer._bridge_dir = Some(bridge_dir);
    peer.legacy = legacy;
    Ok(peer)
}

pub async fn start_io<W, R>(
    mut config: SessionConfig,
    writer: W,
    reader: R,
    legacy: bool,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let mut peer = Peer::new(writer, reader);
    peer.legacy = legacy;
    let (tx, events) = mpsc::unbounded_channel();
    let native_id = peer.ready(&config).await?;
    let (commands, mut rx) = mpsc::unbounded_channel();
    publish_ready(&tx, &native_id, None);
    tokio::spawn(async move {
        if let Err(err) = peer.run(&mut config, &mut rx, &tx).await {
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
    legacy: bool,
    input: Option<W>,
    lines: Lines<R>,
    serial: u64,
}

impl<W, R> Peer<W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    fn new(input: W, reader: R) -> Self {
        Self {
            child: None,
            _bridge_dir: None,
            legacy: false,
            input: Some(input),
            lines: reader.lines(),
            serial: 0,
        }
    }

    async fn ready(&mut self, config: &SessionConfig) -> Result<String, StartError> {
        tokio::time::timeout(Duration::from_secs(30), self.init_state(config))
            .await
            .map_err(|_| StartError::Failed("pi RPC startup timed out".into()))?
            .map_err(|e| StartError::Failed(e.to_string()))
    }

    async fn stop(&mut self) {
        if let Some(mut input) = self.input.take() {
            let _ = input.shutdown().await;
        }
        if let Some(child) = &mut self.child
            && tokio::time::timeout(Duration::from_secs(3), child.wait())
                .await
                .is_err()
        {
            let _ = child.kill().await;
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}-{}", self.serial)
    }

    async fn send(&mut self, payload: Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&payload)?;
        bytes.push(b'\n');
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing pi stdin"))?;
        input.write_all(&bytes).await?;
        input.flush().await
    }

    async fn receive(&mut self) -> io::Result<Value> {
        loop {
            let line = self.lines.next_line().await?.ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "pi RPC connection closed")
            })?;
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
            if crate::probe::answers(&frame, &id, "get_state") {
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

    async fn set_service_tier(&mut self, tier: Option<&str>) -> io::Result<()> {
        let id = self.next_id("tier");
        let message = match tier {
            Some(tier) => format!("/s1-service-tier {tier}"),
            None => "/s1-service-tier".to_owned(),
        };
        self.send(json!({"id": id, "type": "prompt", "message": message}))
            .await?;
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let frame = self.receive().await?;
                if crate::probe::answers(&frame, &id, "prompt") {
                    let disposition = frame["data"]["disposition"].as_str();
                    return if frame["success"] == true
                        && matches!(disposition, None | Some("handled"))
                    {
                        Ok(())
                    } else {
                        Err(io::Error::other("pi service tier setup failed"))
                    };
                }
            }
        })
        .await
        .map_err(|_| io::Error::other("pi service tier setup timed out"))?
    }

    async fn confirm(&mut self, id: &str, confirmed: bool) -> io::Result<()> {
        self.send(json!({"type": "extension_ui_response", "id": id, "confirmed": confirmed}))
            .await
    }

    async fn run(
        &mut self,
        config: &mut SessionConfig,
        commands: &mut mpsc::UnboundedReceiver<DriverCommand>,
        tx: &mpsc::UnboundedSender<DriverEvent>,
    ) -> io::Result<Option<PermissionMode>> {
        let mut busy = false;
        let mut turn_serial: u64 = 0;
        let mut pending_steers: HashMap<String, (String, Vec<SavedAttachment>)> = HashMap::new();
        let mut pending_prompt: Option<(String, bool)> = None;
        let mut idle_probe: Option<String> = None;
        let mut saw_activity = false;
        let mut interrupted = false;
        let mut approvals = HashMap::new();
        let mut tool_args = HashMap::new();
        let mut session_allows = HashSet::new();
        let mut last_error: Option<String> = None;
        let mut usage = Usage::default();
        let mut applied_tier = None;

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
                        self.stop().await;
                        return Ok(None);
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
                            let tier = config
                                .service_tier
                                .as_deref()
                                .filter(|tier| *tier != "default");
                            if applied_tier.as_deref() != tier {
                                if let Err(error) = self.set_service_tier(tier).await {
                                    end_turn(
                                        tx,
                                        StopReason::Failed,
                                        Some(error.to_string()),
                                        Usage::default(),
                                    );
                                    continue;
                                }
                                applied_tier = tier.map(str::to_owned);
                            }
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
                            turn_serial = self.serial;
                            saw_activity = false;
                            interrupted = false;
                            last_error = None;
                            usage = Usage::default();
                            pending_prompt = Some((id, text.trim_start().starts_with('/')));
                            self.send(payload).await?;
                        }
                    }
                    Some(DriverCommand::SetMode(next)) if config.mode != next => {
                        for (request_key, _) in approvals.drain() {
                            let _ = tx.send(DriverEvent::ApprovalWithdrawn { request_key });
                        }
                        for (_, (text, attachments)) in pending_steers.drain() {
                            let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                        }
                        if busy {
                            end_turn(tx, StopReason::Cancelled, None, usage);
                        }
                        return Ok(Some(next));
                    }
                    Some(DriverCommand::Configure(options)) => {
                        config.service_tier = options.service_tier;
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
                            config.model = Some(model);
                        }
                        if let Some(level) = options.effort {
                            let id = self.next_id("think");
                            self.send(json!({
                                "id": id,
                                "type": "set_thinking_level",
                                "level": level,
                            }))
                            .await?;
                            config.effort = Some(level);
                        }
                    }
                    Some(DriverCommand::Interrupt) => {
                        interrupted = busy;
                        let clear_id = self.next_id("clear");
                        self.send(json!({"id": clear_id, "type": "clear_queue"}))
                            .await?;
                        for (req_id, _) in approvals.drain() {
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
                        if let Some(scope) = approvals.remove(&request_key) {
                            if decision == Decision::AllowSession
                                && let Some(scope) = scope
                            {
                                session_allows.insert(scope);
                            }
                            self.confirm(&request_key, decision != Decision::Deny)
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
                        } else if pending_prompt
                            .as_ref()
                            .is_some_and(|(id, _)| crate::probe::answers(&frame, id, "prompt"))
                        {
                            let (_, slash_command) = pending_prompt.take().unwrap();
                            let disposition = frame["data"]["disposition"].as_str();
                            if !ok {
                                busy = false;
                                let msg = frame["error"]
                                    .as_str()
                                    .unwrap_or("pi rejected prompt")
                                    .to_owned();
                                end_turn(tx, StopReason::Failed, Some(msg), Usage::default());
                            } else if disposition == Some("handled")
                                || (disposition.is_none() && slash_command && !saw_activity)
                            {
                                let id = self.next_id("idle");
                                self.send(json!({"id": id, "type": "get_state"})).await?;
                                idle_probe = Some(id);
                            }
                        } else if idle_probe
                            .as_ref()
                            .is_some_and(|id| crate::probe::answers(&frame, id, "get_state"))
                        {
                            idle_probe = None;
                            let data = &frame["data"];
                            if busy
                                && !saw_activity
                                && data["isStreaming"] != true
                                && data["isCompacting"] != true
                                && data["pendingMessageCount"].as_u64().unwrap_or(0) == 0
                            {
                                busy = false;
                                if let Some(file) = data["sessionFile"].as_str()
                                    && config.resume.as_deref() != Some(file)
                                {
                                    config.resume = Some(file.to_owned());
                                    publish_ready(tx, file, None);
                                }
                                end_turn(tx, StopReason::EndTurn, None, Usage::default());
                            }
                        }
                    }
                    Some("agent_start") => saw_activity = true,
                    Some("message_update") => {
                        saw_activity = true;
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
                            tool_args.insert(id.to_owned(), frame["args"].clone());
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
                                    frame
                                        .get("args")
                                        .or_else(|| tool_args.get(id))
                                        .unwrap_or(&Value::Null),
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
                            let args = tool_args.remove(id);
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: if is_error {
                                    ItemStatus::Failed
                                } else {
                                    ItemStatus::Completed
                                },
                                body: tool_body(
                                    name,
                                    frame.get("args").or(args.as_ref()).unwrap_or(&Value::Null),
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
                        if method == "confirm"
                            && let Some(message) = frame["message"].as_str()
                            && let Some(payload) = message.strip_prefix(APPROVAL_PREFIX)
                            && let Ok(payload) = serde_json::from_str::<Value>(payload)
                        {
                            let req = approval_request(id.clone(), &payload);
                            let scope = req
                                .offers_session
                                .then(|| (req.title.clone(), payload["input"].to_string()));
                            if scope
                                .as_ref()
                                .is_some_and(|scope| session_allows.contains(scope))
                            {
                                self.confirm(&id, true).await?;
                            } else {
                                approvals.insert(id, scope);
                                let _ = tx.send(DriverEvent::Approval(req));
                            }
                        } else if matches!(method, "select" | "confirm" | "input" | "editor") {
                            self.send(json!({
                                "type": "extension_ui_response",
                                "id": id,
                                "cancelled": true,
                            }))
                            .await?;
                        }
                    }
                    Some(kind)
                        if busy
                            && (kind == "agent_settled"
                                || (self.legacy && kind == "agent_end")) =>
                    {
                        busy = false;
                        pending_prompt = None;
                        idle_probe = None;
                        tool_args.clear();
                        let (stop, failure) = if interrupted || frame["aborted"] == true {
                            (StopReason::Cancelled, None)
                        } else if let Some(msg) = last_error.take() {
                            (StopReason::Failed, Some(msg))
                        } else {
                            (StopReason::EndTurn, None)
                        };
                        for (request_key, _) in approvals.drain() {
                            let _ = tx.send(DriverEvent::ApprovalWithdrawn { request_key });
                        }
                        end_turn(tx, stop, failure, std::mem::take(&mut usage));
                    }
                    _ => {}
                },
            }
        }
    }
}

fn end_turn(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    stop: StopReason,
    failure: Option<String>,
    usage: Usage,
) {
    let _ = tx.send(DriverEvent::TurnEnded {
        stop,
        failure: failure.map(|detail| (SystemCode::AgentError, detail)),
        usage,
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_header_recognizes_only_the_launch_workspace() {
        let project = tempfile::tempdir().unwrap();
        let other_project = tempfile::tempdir().unwrap();
        let session = project.path().join("session.jsonl");
        let cwd = project.path().canonicalize().unwrap();
        let header = json!({"type": "session", "cwd": cwd});
        std::fs::write(&session, format!("{header}\n")).unwrap();
        assert!(matches_cwd(&session, project.path()));
        assert!(!matches_cwd(&session, other_project.path()));
        assert!(!matches_cwd(
            &session.with_extension("missing"),
            project.path()
        ));
    }
}
