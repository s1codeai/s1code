use std::collections::{HashMap, HashSet};
use std::io;
use std::time::Instant;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::shell::is_compact_command;
use s1_provider::attachment::prompt_text;
use s1_provider::tool::ToolOutput;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, EventSink, LaunchCommand, OutputPace, Prompt,
    SessionConfig, StartError, TurnOptions, cli_version,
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
    compact: Option<String>,
    compaction: Option<String>,
    compacted: bool,
    idle_probe: Option<String>,
    saw_activity: bool,
    interrupted: bool,
    last_error: Option<String>,
    usage: Usage,
    pace: OutputPace,
}

struct PendingPrompt {
    id: String,
    slash_command: bool,
}

struct Session<'a, W, R> {
    peer: &'a mut Peer<W, R>,
    config: &'a mut SessionConfig,
    events: &'a EventSink,
    turn: Option<Turn>,
    halted: bool,
    turn_serial: u64,
    steers: HashMap<String, Prompt>,
    approvals: HashMap<String, Option<String>>,
    tool_args: HashMap<String, Value>,
    session_allows: HashSet<String>,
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
            halted: false,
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
            Some(DriverCommand::Prompt(prompt)) => self.prompt(prompt).await?,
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

    async fn prompt(&mut self, prompt: Prompt) -> io::Result<()> {
        let images = encode_images(&prompt.attachments);
        let text = prompt_text(&prompt.text, &prompt.attachments);
        if self.turn.is_some() {
            let id = self.peer.next_id("steer");
            let payload = message("steer", &id, &text, images);
            self.steers.insert(id, prompt);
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
        self.halted = false;
        if prompt.attachments.is_empty() && is_compact_command(&prompt.text) {
            let id = self.peer.next_id("compact");
            self.turn_serial = self.peer.serial;
            self.turn = Some(Turn {
                compact: Some(id.clone()),
                ..Turn::default()
            });
            return self.peer.send(json!({"id": id, "type": "compact"})).await;
        }
        let id = self.peer.next_id("prompt");
        let payload = message("prompt", &id, &text, images);
        let slash_command = prompt.text.trim_start().starts_with('/');
        self.turn_serial = self.peer.serial;
        self.turn = Some(Turn {
            prompt: Some(PendingPrompt { id, slash_command }),
            ..Turn::default()
        });
        self.peer.send(payload).await
    }

    fn abandon(&mut self) {
        self.withdraw_approvals();
        for (_, prompt) in self.steers.drain() {
            self.events.steer_rejected(prompt);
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
        self.halted = true;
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
        self.abort().await
    }

    async fn abort(&mut self) -> io::Result<()> {
        let id = self.peer.next_id("abort");
        self.peer.send(json!({"id": id, "type": "abort"})).await
    }

    async fn on_agent_start(&mut self) -> io::Result<()> {
        if let Some(turn) = &mut self.turn {
            turn.saw_activity = true;
            return Ok(());
        }
        if self.halted {
            return self.abort().await;
        }
        self.peer.next_id("wake");
        self.turn_serial = self.peer.serial;
        self.turn = Some(Turn {
            saw_activity: true,
            ..Turn::default()
        });
        self.events.emit(DriverEvent::WakeStarted);
        Ok(())
    }

    async fn answer(&mut self, request_key: &str, decision: Decision) -> io::Result<()> {
        let Some(scope) = self.approvals.remove(request_key) else {
            return Ok(());
        };
        self.peer
            .confirm(request_key, decision != Decision::Deny)
            .await?;
        if decision == Decision::AllowSession
            && let Some(scope) = scope
        {
            let covered: Vec<String> = self
                .approvals
                .iter()
                .filter(|(_, waiting)| waiting.as_ref() == Some(&scope))
                .map(|(key, _)| key.clone())
                .collect();
            for key in covered {
                self.approvals.remove(&key);
                self.peer.confirm(&key, true).await?;
                self.events.approval_withdrawn(key);
            }
            self.session_allows.insert(scope);
        }
        Ok(())
    }

    async fn on_frame(&mut self, frame: &Value) -> io::Result<()> {
        match frame["type"].as_str() {
            Some("response") => self.on_response(frame).await?,
            Some("agent_start") => self.on_agent_start().await?,
            Some("message_start") if frame["message"]["role"] == "assistant" => {
                if let Some(turn) = &mut self.turn {
                    turn.pace.reset();
                    turn.pace.touch(Instant::now());
                }
            }
            Some("compaction_start") => self.on_compaction_start(),
            Some("compaction_end") => self.on_compaction_end(frame),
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
        if let Some(steer) = self.steers.remove(id)
            && frame["success"] != true
        {
            self.events.steer_rejected(steer);
        } else if let Some(prompt) = self.take_prompt(frame) {
            self.on_prompt_response(frame, prompt).await?;
        } else if self.take_compact(frame) {
            self.on_compact_response(frame);
        } else if self.take_idle_probe(frame) {
            self.on_idle_state(&frame["data"]);
        }
        Ok(())
    }

    fn take_compact(&mut self, frame: &Value) -> bool {
        self.turn.as_mut().is_some_and(|turn| {
            turn.compact
                .take_if(|id| answers(frame, id, "compact"))
                .is_some()
        })
    }

    fn on_compact_response(&mut self, frame: &Value) {
        if self.turn.as_ref().is_some_and(|turn| !turn.compacted) {
            self.on_compaction_start();
            self.end_compaction(&frame["data"], frame["error"].as_str(), false);
        }
        let Some(turn) = self.turn.take() else {
            return;
        };
        let stop = if turn.interrupted {
            StopReason::Cancelled
        } else {
            StopReason::EndTurn
        };
        self.events.turn_ended(stop, None, turn.usage);
    }

    fn on_compaction_start(&mut self) {
        let key = format!("compact:{}", self.peer.next_id("row"));
        let Some(turn) = &mut self.turn else {
            return;
        };
        if turn.compaction.is_some() {
            return;
        }
        turn.compaction = Some(key.clone());
        self.events
            .tool(key, ItemStatus::Running, ItemBody::compaction());
    }

    fn on_compaction_end(&mut self, frame: &Value) {
        if frame["willRetry"] == true
            && let Some(turn) = &mut self.turn
        {
            turn.last_error = None;
        }
        self.end_compaction(
            &frame["result"],
            frame["errorMessage"].as_str(),
            frame["aborted"] == true,
        );
    }

    fn end_compaction(&mut self, result: &Value, error: Option<&str>, aborted: bool) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        let Some(key) = turn.compaction.take() else {
            return;
        };
        turn.compacted = true;
        let (status, body) = if !result.is_null() {
            (ItemStatus::Completed, ItemBody::compaction())
        } else if aborted || turn.interrupted {
            (ItemStatus::Cancelled, ItemBody::compaction())
        } else {
            (ItemStatus::Failed, ItemBody::compaction_failed(error))
        };
        self.events.tool(key, status, body);
        if let Some(used) = result["estimatedTokensAfter"].as_u64()
            && let Some(report) =
                ContextReport::from_turn_tokens(used, self.peer.context_window, 0, 0, 0, 0)
        {
            self.events.emit(DriverEvent::Context(report));
        }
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
        let spent = Spent::of(&message["usage"]);
        spent.add_to(&mut turn.usage);
        turn.pace.touch(Instant::now());
        let model = message["provider"]
            .as_str()
            .zip(message["model"].as_str())
            .map(|(provider, model)| format!("{provider}/{model}"));
        self.events.generated(turn.pace.finish(model, spent.output));
        if let Some(report) = spent.context_report(self.peer.context_window) {
            self.events.emit(DriverEvent::Context(report));
        }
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
            let (request, scope) = approval_request(id.to_owned(), &payload);
            let scope = scope.map(|scope| scope.key);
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
        if let Some(key) = turn.compaction {
            self.events
                .tool(key, ItemStatus::Cancelled, ItemBody::compaction());
        }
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

struct Spent {
    input: u64,
    cache_read: u64,
    cache_write: u64,
    output: u64,
    context: u64,
}

impl Spent {
    fn of(usage: &Value) -> Self {
        let count = |key: &str| usage[key].as_u64().unwrap_or(0);
        let (cache_read, cache_write) = (count("cacheRead"), count("cacheWrite"));
        let input = count("input")
            .saturating_add(cache_read)
            .saturating_add(cache_write);
        let output = count("output");
        Self {
            input,
            cache_read,
            cache_write,
            output,
            context: match count("totalTokens") {
                0 => input.saturating_add(output),
                total => total,
            },
        }
    }

    fn add_to(&self, usage: &mut Usage) {
        if self.context == 0 {
            return;
        }
        let add = |total: &mut Option<u64>, count: u64| {
            *total = Some(total.unwrap_or(0).saturating_add(count));
        };
        add(&mut usage.input_tokens, self.input);
        add(&mut usage.output_tokens, self.output);
        add(&mut usage.cache_read_tokens, self.cache_read);
        add(&mut usage.cache_write_tokens, self.cache_write);
        usage.context_tokens = Some(self.context);
    }

    fn context_report(&self, window: u64) -> Option<ContextReport> {
        ContextReport::from_turn_tokens(
            self.context,
            window,
            self.cache_read,
            self.input,
            self.output,
            0,
        )
    }
}
