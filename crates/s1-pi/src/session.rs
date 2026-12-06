use std::collections::{HashMap, HashSet};
use std::io;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::ItemStatus;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::tool::ToolOutput;
use s1_provider::{
    DriverCommand, DriverHandle, EventSink, LaunchCommand, SavedAttachment, SessionConfig,
    StartError, TurnOptions, cli_version,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::sync::mpsc;

use crate::launch::APPROVAL_PREFIX;
use crate::normalize::{approval_request, encode_images, split_model_ref, tool_body};
use crate::process::open;
use crate::rpc::{Dialect, Peer, answers};

pub async fn start(mut config: SessionConfig) -> Result<DriverHandle, StartError> {
    let launch = LaunchCommand {
        program: config.program.clone(),
        env: config.env.clone(),
        ..LaunchCommand::default()
    };
    let dialect = cli_version(&launch)
        .await
        .as_deref()
        .map_or(Dialect::Current, Dialect::of);
    let (mut peer, native_id, resume_failure) = open(&config, dialect).await?;
    config.resume = Some(native_id.clone());
    let (handle, events, mut commands) = DriverHandle::channel();
    publish_ready(&events, &native_id, resume_failure);
    tokio::spawn(async move {
        loop {
            let next_mode = match run(&mut peer, &mut config, &mut commands, &events).await {
                Ok(Exit::Reopen(mode)) => mode,
                Ok(Exit::Shutdown) => return,
                Err(error) => return events.exited(error.to_string()),
            };
            let serial = peer.serial;
            peer.stop().await;
            config.mode = next_mode;
            config.resume = config
                .resume
                .take()
                .filter(|id| config.cwd.join(id).is_file());
            match open(&config, dialect).await {
                Ok((mut next, id, failure)) => {
                    next.serial = serial;
                    config.resume = Some(id.clone());
                    publish_ready(&events, &id, failure);
                    peer = next;
                }
                Err(error) => return events.exited(error.to_string()),
            }
        }
    });
    Ok(handle)
}

pub async fn start_io<W, R>(
    mut config: SessionConfig,
    writer: W,
    reader: R,
    dialect: Dialect,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let mut peer = Peer::new(writer, reader, dialect);
    let (handle, events, mut commands) = DriverHandle::channel();
    let native_id = peer.ready(&config).await?;
    publish_ready(&events, &native_id, None);
    tokio::spawn(async move {
        if let Err(error) = run(&mut peer, &mut config, &mut commands, &events).await {
            events.exited(error.to_string());
        }
    });
    Ok(handle)
}

fn publish_ready(events: &EventSink, native_id: &str, failure: Option<String>) {
    if let Some(detail) = failure {
        events.resume_failed(detail);
    }
    events.ready(native_id);
}

enum Exit {
    Shutdown,
    Reopen(PermissionMode),
}

enum Input {
    Command(Option<DriverCommand>),
    Frame(Value),
}

async fn run<W, R>(
    peer: &mut Peer<W, R>,
    config: &mut SessionConfig,
    commands: &mut mpsc::UnboundedReceiver<DriverCommand>,
    events: &EventSink,
) -> io::Result<Exit>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let mut session = Session::new(peer, config, events);
    loop {
        let input = tokio::select! {
            command = commands.recv() => Input::Command(command),
            frame = session.peer.receive() => Input::Frame(frame?),
        };
        match input {
            Input::Command(command) => {
                if let Some(exit) = session.on_command(command).await? {
                    return Ok(exit);
                }
            }
            Input::Frame(frame) => session.on_frame(&frame).await?,
        }
    }
}

#[derive(Default)]
struct Turn {
    prompt: Option<PendingPrompt>,
    idle_probe: Option<String>,
    saw_activity: bool,
    interrupted: bool,
    last_error: Option<String>,
    usage: Usage,
}

struct PendingPrompt {
    id: String,
    slash_command: bool,
}

type SessionScope = (Option<String>, String);

struct Session<'a, W, R> {
    peer: &'a mut Peer<W, R>,
    config: &'a mut SessionConfig,
    events: &'a EventSink,
    turn: Option<Turn>,
    turn_serial: u64,
    steers: HashMap<String, (String, Vec<SavedAttachment>)>,
    approvals: HashMap<String, Option<SessionScope>>,
    tool_args: HashMap<String, Value>,
    session_allows: HashSet<SessionScope>,
    applied_tier: Option<String>,
}

impl<'a, W, R> Session<'a, W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    fn new(peer: &'a mut Peer<W, R>, config: &'a mut SessionConfig, events: &'a EventSink) -> Self {
        Self {
            peer,
            config,
            events,
            turn: None,
            turn_serial: 0,
            steers: HashMap::new(),
            approvals: HashMap::new(),
            tool_args: HashMap::new(),
            session_allows: HashSet::new(),
            applied_tier: None,
        }
    }

    async fn on_command(&mut self, command: Option<DriverCommand>) -> io::Result<Option<Exit>> {
        match command {
            None | Some(DriverCommand::Shutdown) => {
                self.peer.stop().await;
                return Ok(Some(Exit::Shutdown));
            }
            Some(DriverCommand::Prompt {
                text, attachments, ..
            }) => self.prompt(text, attachments).await?,
            Some(DriverCommand::SetMode(next)) if self.config.mode != next => {
                self.abandon();
                return Ok(Some(Exit::Reopen(next)));
            }
            Some(DriverCommand::Configure(options)) => self.configure(options).await?,
            Some(DriverCommand::Interrupt) => self.interrupt().await?,
            Some(DriverCommand::Answer {
                request_key,
                decision,
            }) => self.answer(&request_key, decision).await?,
            Some(_) => {}
        }
        Ok(None)
    }

    async fn prompt(&mut self, text: String, attachments: Vec<SavedAttachment>) -> io::Result<()> {
        let images = encode_images(&attachments);
        if self.turn.is_some() {
            let id = self.peer.next_id("steer");
            let payload = message("steer", &id, &text, images);
            self.steers.insert(id, (text, attachments));
            return self.peer.send(payload).await;
        }
        let tier = self
            .config
            .service_tier
            .clone()
            .filter(|tier| tier != "default");
        if self.applied_tier != tier {
            if let Err(error) = self.peer.set_service_tier(tier.as_deref()).await {
                self.events.turn_ended(
                    StopReason::Failed,
                    Some(error.to_string()),
                    Usage::default(),
                );
                return Ok(());
            }
            self.applied_tier = tier;
        }
        let id = self.peer.next_id("prompt");
        let payload = message("prompt", &id, &text, images);
        let slash_command = text.trim_start().starts_with('/');
        self.turn_serial = self.peer.serial;
        self.turn = Some(Turn {
            prompt: Some(PendingPrompt { id, slash_command }),
            ..Turn::default()
        });
        self.peer.send(payload).await
    }

    fn abandon(&mut self) {
        self.withdraw_approvals();
        for (_, (text, attachments)) in self.steers.drain() {
            self.events.steer_rejected(text, attachments);
        }
        if let Some(turn) = self.turn.take() {
            self.events
                .turn_ended(StopReason::Cancelled, None, turn.usage);
        }
    }

    fn withdraw_approvals(&mut self) {
        for (request_key, _) in self.approvals.drain() {
            self.events.approval_withdrawn(request_key);
        }
    }

    async fn configure(&mut self, options: TurnOptions) -> io::Result<()> {
        self.config.service_tier = options.service_tier;
        if let Some(model) = options.model
            && let Some((provider, model_id)) = split_model_ref(&model)
        {
            let id = self.peer.next_id("model");
            self.peer
                .send(json!({
                    "id": id,
                    "type": "set_model",
                    "provider": provider,
                    "modelId": model_id,
                }))
                .await?;
            self.config.model = Some(model);
        }
        if let Some(level) = options.effort {
            let id = self.peer.next_id("think");
            self.peer
                .send(json!({"id": id, "type": "set_thinking_level", "level": level}))
                .await?;
            self.config.effort = Some(level);
        }
        Ok(())
    }

    async fn interrupt(&mut self) -> io::Result<()> {
        if let Some(turn) = &mut self.turn {
            turn.interrupted = true;
        }
        let clear_id = self.peer.next_id("clear");
        self.peer
            .send(json!({"id": clear_id, "type": "clear_queue"}))
            .await?;
        for (request_key, _) in std::mem::take(&mut self.approvals) {
            self.peer.cancel_request(&request_key).await?;
            self.events.approval_withdrawn(request_key);
        }
        let abort_id = self.peer.next_id("abort");
        self.peer
            .send(json!({"id": abort_id, "type": "abort"}))
            .await
    }

    async fn answer(&mut self, request_key: &str, decision: Decision) -> io::Result<()> {
        let Some(scope) = self.approvals.remove(request_key) else {
            return Ok(());
        };
        if decision == Decision::AllowSession
            && let Some(scope) = scope
        {
            self.session_allows.insert(scope);
        }
        self.peer
            .confirm(request_key, decision != Decision::Deny)
            .await
    }

    async fn on_frame(&mut self, frame: &Value) -> io::Result<()> {
        match frame["type"].as_str() {
            Some("response") => self.on_response(frame).await?,
            Some("agent_start") => {
                if let Some(turn) = &mut self.turn {
                    turn.saw_activity = true;
                }
            }
            Some("message_update") => self.on_message_update(frame),
            Some("message_end") => self.on_message_end(&frame["message"]),
            Some(
                kind @ ("tool_execution_start" | "tool_execution_update" | "tool_execution_end"),
            ) => self.on_tool(kind, frame),
            Some("extension_ui_request") => self.on_ui_request(frame).await?,
            Some(kind) if self.settles(kind) => self.settle(frame),
            _ => {}
        }
        Ok(())
    }

    async fn on_response(&mut self, frame: &Value) -> io::Result<()> {
        let id = frame["id"].as_str().unwrap_or_default();
        if let Some((text, attachments)) = self.steers.remove(id)
            && frame["success"] != true
        {
            self.events.steer_rejected(text, attachments);
        } else if let Some(prompt) = self.take_prompt(frame) {
            self.on_prompt_response(frame, prompt).await?;
        } else if self.take_idle_probe(frame) {
            self.on_idle_state(&frame["data"]);
        }
        Ok(())
    }

    fn take_prompt(&mut self, frame: &Value) -> Option<PendingPrompt> {
        self.turn
            .as_mut()?
            .prompt
            .take_if(|prompt| answers(frame, &prompt.id, "prompt"))
    }

    fn take_idle_probe(&mut self, frame: &Value) -> bool {
        self.turn.as_mut().is_some_and(|turn| {
            turn.idle_probe
                .take_if(|id| answers(frame, id, "get_state"))
                .is_some()
        })
    }

    async fn on_prompt_response(&mut self, frame: &Value, prompt: PendingPrompt) -> io::Result<()> {
        let disposition = frame["data"]["disposition"].as_str();
        if frame["success"] != true {
            self.turn = None;
            let detail = frame["error"].as_str().unwrap_or("pi rejected prompt");
            self.events.turn_ended(
                StopReason::Failed,
                Some(detail.to_owned()),
                Usage::default(),
            );
            return Ok(());
        }
        let saw_activity = self.turn.as_ref().is_some_and(|turn| turn.saw_activity);
        let handled_inline = disposition == Some("handled")
            || (disposition.is_none() && prompt.slash_command && !saw_activity);
        if handled_inline {
            let id = self.peer.next_id("idle");
            self.peer
                .send(json!({"id": id, "type": "get_state"}))
                .await?;
            if let Some(turn) = &mut self.turn {
                turn.idle_probe = Some(id);
            }
        }
        Ok(())
    }

    fn on_idle_state(&mut self, state: &Value) {
        let idle = self.turn.as_ref().is_some_and(|turn| !turn.saw_activity)
            && state["isStreaming"] != true
            && state["isCompacting"] != true
            && state["pendingMessageCount"].as_u64().unwrap_or(0) == 0;
        if !idle {
            return;
        }
        self.turn = None;
        if let Some(file) = state["sessionFile"].as_str()
            && self.config.resume.as_deref() != Some(file)
        {
            self.config.resume = Some(file.to_owned());
            publish_ready(self.events, file, None);
        }
        self.events
            .turn_ended(StopReason::EndTurn, None, Usage::default());
    }

    fn on_message_update(&mut self, frame: &Value) {
        if let Some(turn) = &mut self.turn {
            turn.saw_activity = true;
            accumulate_usage(&mut turn.usage, &frame["usage"]);
        }
        let event = &frame["assistantMessageEvent"];
        let index = event["contentIndex"].as_u64().unwrap_or(0);
        match event["type"].as_str() {
            Some(kind @ ("text_delta" | "text_end" | "thinking_delta" | "thinking_end")) => {
                let (stream, channel) = if kind.starts_with("text") {
                    ("text", DeltaChannel::Message)
                } else {
                    ("think", DeltaChannel::Thought)
                };
                let key = format!("t{}:{stream}:{index}", self.turn_serial);
                if kind.ends_with("_end") {
                    let text = event["content"].as_str().map(str::to_owned);
                    self.events.text_done(key, channel, text);
                } else if let Some(delta) = event["delta"].as_str() {
                    self.events.text(key, channel, delta);
                }
            }
            Some("error") => {
                if let Some(turn) = &mut self.turn {
                    turn.last_error = event["error"]
                        .as_str()
                        .or_else(|| event["reason"].as_str())
                        .map(str::to_owned);
                }
            }
            _ => {}
        }
    }

    fn on_message_end(&mut self, message: &Value) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        if message["role"] != "assistant" {
            return;
        }
        accumulate_usage(&mut turn.usage, &message["usage"]);
        if message["stopReason"].as_str() == Some("error") {
            turn.last_error = message["errorMessage"]
                .as_str()
                .map(str::to_owned)
                .or(turn.last_error.take());
        }
    }

    fn on_tool(&mut self, kind: &str, frame: &Value) {
        let Some(id) = frame["toolCallId"].as_str() else {
            return;
        };
        let name = frame["toolName"].as_str().unwrap_or("tool");
        match kind {
            "tool_execution_start" => {
                self.tool_args.insert(id.to_owned(), frame["args"].clone());
                let body = tool_body(name, &frame["args"], ToolOutput::Pending);
                self.events.tool(id, ItemStatus::Running, body);
            }
            "tool_execution_update" => {
                let args = frame
                    .get("args")
                    .or_else(|| self.tool_args.get(id))
                    .unwrap_or(&Value::Null);
                let output = ToolOutput::Succeeded(&frame["partialResult"]);
                self.events.tool_progress(id, tool_body(name, args, output));
            }
            _ => {
                let stored = self.tool_args.remove(id);
                let args = frame
                    .get("args")
                    .or(stored.as_ref())
                    .unwrap_or(&Value::Null);
                let (status, output) = if frame["isError"].as_bool().unwrap_or(false) {
                    (ItemStatus::Failed, ToolOutput::Failed(&frame["result"]))
                } else {
                    (
                        ItemStatus::Completed,
                        ToolOutput::Succeeded(&frame["result"]),
                    )
                };
                self.events.tool(id, status, tool_body(name, args, output));
            }
        }
    }

    async fn on_ui_request(&mut self, frame: &Value) -> io::Result<()> {
        let Some(id) = frame["id"].as_str() else {
            return Ok(());
        };
        let method = frame["method"].as_str().unwrap_or_default();
        if method == "confirm"
            && let Some(message) = frame["message"].as_str()
            && let Some(payload) = message.strip_prefix(APPROVAL_PREFIX)
            && let Ok(payload) = serde_json::from_str::<Value>(payload)
        {
            let request = approval_request(id.to_owned(), &payload);
            let scope = request
                .offers_session
                .then(|| (request.title.clone(), payload["input"].to_string()));
            if scope
                .as_ref()
                .is_some_and(|scope| self.session_allows.contains(scope))
            {
                self.peer.confirm(id, true).await?;
            } else {
                self.approvals.insert(id.to_owned(), scope);
                self.events.approval(request);
            }
        } else if matches!(method, "select" | "confirm" | "input" | "editor") {
            self.peer.cancel_request(id).await?;
        }
        Ok(())
    }

    fn settles(&self, kind: &str) -> bool {
        self.turn.is_some()
            && (kind == "agent_settled"
                || (self.peer.dialect == Dialect::Legacy && kind == "agent_end"))
    }

    fn settle(&mut self, frame: &Value) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.tool_args.clear();
        let (stop, failure) = if turn.interrupted || frame["aborted"] == true {
            (StopReason::Cancelled, None)
        } else if let Some(detail) = turn.last_error {
            (StopReason::Failed, Some(detail))
        } else {
            (StopReason::EndTurn, None)
        };
        self.withdraw_approvals();
        self.events.turn_ended(stop, failure, turn.usage);
    }
}

fn message(kind: &str, id: &str, text: &str, images: Vec<Value>) -> Value {
    let mut payload = json!({"id": id, "type": kind, "message": text});
    if !images.is_empty() {
        payload["images"] = Value::Array(images);
    }
    payload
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
