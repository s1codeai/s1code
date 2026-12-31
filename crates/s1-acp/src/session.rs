use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ItemStatus, Question, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::shell::is_compact_command;
use s1_protocol::task::{BackgroundKind, InteractionMode};
use s1_provider::BackgroundTask;
use s1_provider::attachment::prompt_text;
use s1_provider::json::non_blank;
use s1_provider::process::AgentChild;
use s1_provider::process::agent_command;
use s1_provider::{
    AcpInstructionState, ChildLines, DriverCommand, DriverEvent, DriverHandle, EventSink,
    JsonLines, Prompt, SessionConfig, StartError, acp_prompt_with_instructions, spawn_piped,
    start_error,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::sync::mpsc;

use crate::agy::mirror::{CHILD_POLL, Subagents, ToolCalls};
use crate::agy::transcript::Profile as ChildProfile;
use crate::client_policy::{ChangedPaths, Disposition, disposition, mcp_call, permission_tool};
use crate::elicitation::{self, Form};
use crate::grok::cloud::history::{in_live_order, tells_history};
use crate::grok::cloud::{Verdict, Watch};
use crate::grok::extension::{self, Extension, Signal};
use crate::grok::question::{self, Asks};
use crate::grok::rewind;
use crate::mcp::{AcpBridge, session_server};
use crate::media::Media;
use crate::normalize::{Meter, compaction_row};
use crate::peer::{Framing, Incoming, Peer};
use crate::profile::{AcpProfile, ClientPolicy, Launch, Vendor};
use crate::protocol::{
    SessionMeta, auto_outcome, error_message, initialize, is_v2, outcome, parse_session_meta,
    session_capability,
};
use crate::updates::{end_text, permission_event, project_update};

pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

pub type Launched<W, R> = Result<(JsonLines<W, R>, Option<AgentChild>), StartError>;

pub async fn start(profile: AcpProfile, config: SessionConfig) -> Result<DriverHandle, StartError> {
    let agent = profile.clone();
    start_with(profile, config, move |config| launch(&agent, config)).await
}

pub(crate) fn launch(
    profile: &AcpProfile,
    config: &SessionConfig,
) -> Result<(ChildLines, Option<AgentChild>), StartError> {
    let launch = profile.launch(config.mode);
    let mut command = agent_command(&config.program, &config.env);
    command
        .args(&launch.args)
        .args(&config.args)
        .env_clear()
        .envs(&config.env);
    if let Some((variable, value)) = launch.env {
        command.env(variable, value);
    }
    command.current_dir(&config.cwd);
    s1_provider::process::configure_background_group(&mut command);
    let (child, io) =
        spawn_piped(&mut command).map_err(|error| start_error(&config.program, error))?;
    Ok((io, Some(child)))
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
    let mut io = Some(JsonLines::new(writer, reader));
    start_with(profile, config, move |_| {
        let io = io
            .take()
            .ok_or_else(|| StartError::Failed("ACP connection closed".into()))?;
        Ok((io, None))
    })
    .await
}

pub async fn start_with<W, R>(
    profile: AcpProfile,
    mut config: SessionConfig,
    mut launch: impl FnMut(&SessionConfig) -> Launched<W, R> + Send + 'static,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let (handle, events, mut commands) = DriverHandle::channel();
    let (mut peer, mut opened) = connect(&profile, &config, launch(&config), &events).await?;
    tokio::spawn(async move {
        loop {
            let mut session = Session::new(&mut peer, &events, profile.clone(), opened, config);
            let exit = session.run(&mut commands).await;
            if let Err(error) = &exit {
                events.exited(error.to_string());
            }
            session.end_background().await;
            let Ok(Exit::Relaunch(next)) = exit else {
                return;
            };
            peer.stop_process(CLOSE_TIMEOUT).await;
            config = *next;
            match connect(&profile, &config, launch(&config), &events).await {
                Ok(next) => (peer, opened) = next,
                Err(error) => return events.exited(error.to_string()),
            }
        }
    });
    Ok(handle)
}

async fn connect<W, R>(
    profile: &AcpProfile,
    config: &SessionConfig,
    launched: Launched<W, R>,
    events: &EventSink,
) -> Result<(Peer<W, R>, Opened), StartError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let (io, child) = launched?;
    let mut peer = Peer::new(io, child, Framing::Strict);
    let opened = tokio::time::timeout(HANDSHAKE_TIMEOUT, open(&mut peer, config, profile, events))
        .await
        .map_err(|_| StartError::Failed("ACP handshake timed out".into()))??;
    events.ready(opened.session_id.clone());
    Ok((peer, opened))
}

pub(crate) struct Opened {
    session_id: String,
    meta: SessionMeta,
    can_close: bool,
    v2: bool,
    has_history: bool,
    media: Media,
}

impl Opened {
    fn new(hello: &Value, session_id: String, result: &Value, has_history: bool) -> Self {
        Self {
            session_id,
            meta: parse_session_meta(result),
            can_close: session_capability(hello, "close"),
            v2: is_v2(hello),
            has_history,
            media: Media::of(hello),
        }
    }

    pub(crate) fn of_history(hello: &Value, session_id: &str, result: &Value) -> Self {
        Self::new(hello, session_id.to_owned(), result, true)
    }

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

pub(crate) async fn greet<W, R>(
    peer: &mut Peer<W, R>,
    config: &SessionConfig,
    profile: &AcpProfile,
) -> Result<Value, StartError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let mut greeting = initialize(&config.client_name, &config.client_version);
    if profile.vendor == Some(Vendor::Grok) {
        greeting["_meta"] = extension::initialize_meta();
    }
    let hello = peer.call("initialize", greeting).await?;
    if profile.vendor == Some(Vendor::Grok) {
        let method = extension::auth_method(&hello)
            .ok_or_else(|| StartError::AuthRequired(profile.harness.into()))?;
        peer.call("authenticate", extension::authenticate(method))
            .await?;
    }
    Ok(hello)
}

async fn open<W, R>(
    peer: &mut Peer<W, R>,
    config: &SessionConfig,
    profile: &AcpProfile,
    events: &EventSink,
) -> Result<Opened, StartError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let exposure = profile.mcp_exposure;
    let hello = greet(peer, config, profile).await?;
    let can_resume = session_capability(&hello, "resume");
    let can_load = hello["agentCapabilities"]["loadSession"] == true
        || hello["agentCapabilities"]["load_session"] == true
        || session_capability(&hello, "load");

    let mut servers = Vec::new();
    if let Some(server) = &config.mcp {
        let (wire, bridge) = session_server(&hello, server, exposure)?;
        if bridge {
            peer.mount_bridge(AcpBridge::new(server, exposure)?);
        }
        if !wire.is_null() {
            servers.push(wire);
        }
    }
    let mut params = json!({"cwd": config.cwd, "mcpServers": servers});
    if !config.extra_roots.is_empty() && session_capability(&hello, "additionalDirectories") {
        params["additionalDirectories"] = json!(config.extra_roots);
    }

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
        match resume(peer, profile, method, load, config.resume_at.as_deref()).await {
            Ok(result) => {
                return Ok(Opened::of_history(&hello, session, &result));
            }
            Err(error) => events.resume_failed(error.to_string()),
        }
    }

    let result = peer.call("session/new", params).await?;
    let session_id = result["sessionId"]
        .as_str()
        .ok_or_else(|| io::Error::other("Missing ACP session id"))?
        .to_owned();
    Ok(Opened::new(&hello, session_id, &result, false))
}

async fn resume<W, R>(
    peer: &mut Peer<W, R>,
    profile: &AcpProfile,
    method: &str,
    params: Value,
    kept: Option<&str>,
) -> io::Result<Value>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let session = params["sessionId"].clone();
    let result = peer.call(method, params).await?;
    if let (Some(Vendor::Grok), Some(kept)) = (profile.vendor, kept) {
        rewind::drop_after(peer, &session, kept).await?;
    }
    if method == "session/load" {
        peer.notifications.retain(|frame| {
            matches!(
                frame["params"]["update"]["sessionUpdate"].as_str(),
                Some("config_option_update" | "usage_update")
            )
        });
    }
    Ok(result)
}

async fn configure_turn<W, R>(
    peer: &mut Peer<W, R>,
    opened: &Opened,
    mode: Option<(&'static str, Value)>,
    model: Option<&str>,
    effort: Option<&str>,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let session = &opened.session_id;
    let meta = &opened.meta;
    if let Some((method, params)) = mode {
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

pub(crate) async fn close<W, R>(peer: &mut Peer<W, R>, session: &str)
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let close = peer.call("session/close", json!({"sessionId": session}));
    if let Ok(Err(error)) = tokio::time::timeout(CLOSE_TIMEOUT, close).await {
        tracing::warn!(session, %error, "ACP session close failed");
    }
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
}

struct PendingQuestion {
    id: Value,
    asked: Asked,
}

enum Asked {
    Form(Form),
    Grok(Asks),
}

impl Asked {
    fn response(&self, answers: &BTreeMap<String, Vec<String>>) -> Value {
        match self {
            Self::Form(form) => elicitation::response(form, answers),
            Self::Grok(asks) => asks.response(answers),
        }
    }

    fn cancelled(&self) -> Value {
        match self {
            Self::Form(_) => json!({"action": "cancel"}),
            Self::Grok(_) => question::cancelled(),
        }
    }
}

struct Turn {
    request: Option<u64>,
    model: Option<String>,
    compacting: bool,
    stopping: bool,
    instructions: Option<AcpInstructionState>,
    acknowledged: bool,
    completion: Option<Value>,
    mode_requests: HashSet<u64>,
    mode_failure: Option<String>,
}

enum Input {
    Command(Option<DriverCommand>),
    Peer(Incoming),
    Watched(Verdict),
    Tick,
}

pub(crate) enum Exit {
    Closed,
    Lost,
    HandOver,
    Relaunch(Box<SessionConfig>),
}

pub(crate) struct Session<'a, W, R> {
    peer: &'a mut Peer<W, R>,
    events: &'a EventSink,
    profile: AcpProfile,
    opened: Opened,
    config: SessionConfig,
    launch: Launch,
    relaunch: bool,
    starting: bool,
    mode: PermissionMode,
    model: Option<String>,
    effort: Option<String>,
    runtime: Option<String>,
    interaction_mode: InteractionMode,
    delivered: Option<AcpInstructionState>,
    turn: Option<Turn>,
    approvals: HashMap<String, PendingApproval>,
    questions: HashMap<String, PendingQuestion>,
    tools: ToolCalls,
    detached: Vec<BackgroundTask>,
    subagents: Subagents,
    extension: Option<Extension>,
    steers: HashMap<u64, Prompt>,
    compactions: u64,
    meter: Meter,
    watch: Option<Watch>,
    hands_over: bool,
}

async fn watched(watch: &mut Option<Watch>) -> Verdict {
    match watch {
        Some(watch) => watch.next().await,
        None => std::future::pending().await,
    }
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
        let extension = profile
            .vendor
            .map(|Vendor::Grok| Extension::new(&opened.session_id));
        Self {
            launch: profile.launch(config.mode),
            relaunch: false,
            starting: false,
            mode: config.mode,
            model: config.model.take(),
            effort: config.effort.take(),
            runtime: None,
            interaction_mode: config.interaction_mode,
            delivered: None,
            turn: None,
            approvals: HashMap::new(),
            questions: HashMap::new(),
            tools: HashMap::new(),
            detached: Vec::new(),
            subagents,
            extension,
            steers: HashMap::new(),
            compactions: 0,
            meter: Meter::default(),
            watch: None,
            hands_over: false,
            peer,
            events,
            profile,
            opened,
            config,
        }
    }

    pub(crate) fn of_cloud_agent(
        peer: &'a mut Peer<W, R>,
        events: &'a EventSink,
        profile: AcpProfile,
        opened: Opened,
        config: SessionConfig,
        (extension, watch): (Extension, Watch),
    ) -> Self {
        Self {
            extension: Some(extension),
            watch: Some(watch),
            ..Self::new(peer, events, profile, opened, config)
        }
    }

    pub(crate) async fn follow(&mut self, stopping: bool, held: Vec<Prompt>) -> io::Result<()> {
        let model = self.current_model().cloned();
        self.open_turn(None, model, false, None);
        if let Some(extension) = &mut self.extension {
            extension.follow();
        }
        for frame in in_live_order(std::mem::take(&mut self.peer.notifications)) {
            self.on_frame(frame).await?;
        }
        if let Some(plan) = self.extension.as_mut().and_then(Extension::end_replay) {
            self.on_update(&plan);
        }
        if let Some(watch) = &mut self.watch {
            watch.settle(Duration::ZERO);
        }
        if stopping {
            self.cancel_turn().await?;
        }
        for prompt in held {
            self.steer(prompt).await?;
        }
        Ok(())
    }

    pub(crate) async fn take_up(&mut self, prompt: Prompt) -> io::Result<()> {
        if let Some(extension) = &mut self.extension {
            extension.catch_up(&self.peer.notifications);
        }
        self.peer
            .notifications
            .retain(|frame| !tells_history(frame));
        self.begin_turn(prompt).await
    }

    pub(crate) fn stopping(&self) -> bool {
        self.turn.as_ref().is_some_and(|turn| turn.stopping)
    }

    pub(crate) fn working(&self) -> bool {
        self.turn.is_some()
    }

    pub(crate) fn release(mut self) -> (SessionConfig, Option<Extension>, Vec<Prompt>) {
        let unanswered = self.steers.drain().map(|(_, prompt)| prompt).collect();
        let settings = SessionConfig {
            mode: self.mode,
            interaction_mode: self.interaction_mode,
            model: self.model,
            effort: self.effort,
            ..self.config
        };
        (settings, self.extension, unanswered)
    }

    pub(crate) async fn run(
        &mut self,
        commands: &mut mpsc::UnboundedReceiver<DriverCommand>,
    ) -> io::Result<Exit> {
        let mut ticker = tokio::time::interval(CHILD_POLL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let input = if let Some(frame) = self.peer.notifications.pop_front() {
                Input::Peer(Incoming::Frame(frame))
            } else {
                tokio::select! {
                    command = commands.recv() => Input::Command(command),
                    incoming = self.peer.incoming() => Input::Peer(incoming?),
                    _ = ticker.tick(), if self.subagents.active() => Input::Tick,
                    verdict = watched(&mut self.watch), if self.turn.is_some() => {
                        Input::Watched(verdict)
                    }
                }
            };
            let flow = match input {
                Input::Watched(Verdict::Lost) => return Ok(Exit::Lost),
                Input::Watched(Verdict::Working) => ControlFlow::Continue(()),
                Input::Watched(Verdict::Over(result)) => {
                    self.settle_watched(result);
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
                Input::Peer(Incoming::Frame(frame)) => {
                    self.on_frame(frame).await?;
                    ControlFlow::Continue(())
                }
            };
            if flow.is_break() {
                return Ok(Exit::Closed);
            }
            if self.hands_over && self.turn.is_some() {
                return Ok(Exit::HandOver);
            }
            if self.relaunch && self.turn.is_none() {
                for (_, prompt) in self.steers.drain() {
                    self.events.steer_rejected(prompt);
                }
                self.close().await;
                return Ok(Exit::Relaunch(Box::new(self.next_launch())));
            }
        }
    }

    fn next_launch(&self) -> SessionConfig {
        let session = &self.opened.session_id;
        SessionConfig {
            mode: self.mode,
            interaction_mode: self.interaction_mode,
            model: self.model.clone(),
            effort: self.effort.clone(),
            resume: self.opened.has_history.then(|| session.clone()),
            resume_at: None,
            ..self.config.clone()
        }
    }

    async fn on_command(&mut self, command: Option<DriverCommand>) -> io::Result<ControlFlow<()>> {
        match command {
            None | Some(DriverCommand::Shutdown) => {
                self.close().await;
                return Ok(ControlFlow::Break(()));
            }
            Some(DriverCommand::Prompt(prompt)) if self.turn.is_some() => {
                self.steer(prompt).await?
            }
            Some(DriverCommand::Prompt(prompt)) => self.begin_turn(prompt).await?,
            Some(DriverCommand::StopSubagent { .. }) => {}
            Some(DriverCommand::SetMode(next)) => self.set_mode(next).await?,
            Some(DriverCommand::SetInteractionMode(mode)) => self.interaction_mode = mode,
            Some(DriverCommand::Configure(options)) => {
                self.model = options.model;
                self.effort = options.effort;
            }
            Some(DriverCommand::Interrupt) => {
                self.cancel_turn().await?;
                if self.turn.is_none() && self.has_background() {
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
            Some(DriverCommand::AnswerQuestion {
                request_key,
                answers,
            }) => {
                self.subagents.requests.remove(&request_key);
                if let Some(question) = self.questions.remove(&request_key) {
                    let response = question.asked.response(&answers);
                    self.peer
                        .send(json!({"id": question.id, "result": response}))
                        .await?;
                }
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    fn has_background(&self) -> bool {
        !self.detached.is_empty()
            || self.subagents.active()
            || self.extension.as_ref().is_some_and(Extension::active)
    }

    fn settle_watched(&mut self, mut result: Value) {
        if self.stopping() && result["stopReason"] == "end_turn" {
            result["stopReason"] = json!("cancelled");
        }
        self.finish_turn(&result);
    }

    pub(crate) async fn end_background(&mut self) {
        if let Some(extension) = &mut self.extension {
            for event in extension.cancel_children() {
                self.events.emit(event);
            }
        }
        if self.subagents.active() {
            self.subagents
                .finish(StopReason::Cancelled, &self.tools, self.events);
        }
        if !self.detached.is_empty() {
            self.peer.stop_process(CLOSE_TIMEOUT).await;
            self.publish(Vec::new());
        }
    }

    async fn close(&mut self) {
        let leaves_it_running = self.watch.is_some() && !self.stopping();
        if self.opened.can_close && !leaves_it_running {
            close(self.peer, &self.opened.session_id).await;
        }
    }

    fn turn_mode(&self) -> Option<(&'static str, Value)> {
        if self.in_cloud() {
            return None;
        }
        if self.extension.is_some() {
            let session = &self.opened.session_id;
            return Some(extension::mode_request(session, self.interaction_mode));
        }
        let id = self.profile.mode_id(self.mode)?;
        self.opened.mode_request(id)
    }

    fn names_command(&self, text: &str) -> bool {
        text.trim_start()
            .strip_prefix('/')
            .and_then(|rest| rest.split_whitespace().next())
            .is_some_and(|name| self.opened.meta.commands.contains(name))
    }

    fn compacts(&self, text: &str) -> bool {
        self.opened.meta.commands.contains("compact")
            && match &self.extension {
                Some(_) => self.opened.has_history && extension::compacts(text),
                None => is_compact_command(text),
            }
    }

    async fn begin_turn(&mut self, prompt: Prompt) -> io::Result<()> {
        let configured = configure_turn(
            self.peer,
            &self.opened,
            self.turn_mode(),
            self.model.as_deref(),
            self.effort.as_deref(),
        )
        .await;
        self.starting = true;
        for notification in std::mem::take(&mut self.peer.notifications) {
            self.on_frame(notification).await?;
        }
        self.starting = false;
        if let Err(error) = configured {
            self.events.turn_ended(
                StopReason::Failed,
                Some(error.to_string()),
                Usage::default(),
            );
            return Ok(());
        }
        let compacting = self.compacts(&prompt.text);
        let model = self.current_model().cloned();
        let (content, instructions) = match self.compose(&prompt, model.as_deref()) {
            Ok(composed) => composed,
            Err(refusal) => {
                self.events
                    .turn_ended(StopReason::Failed, Some(refusal), Usage::default());
                return Ok(());
            }
        };
        let request = self
            .peer
            .request(
                "session/prompt",
                json!({
                    "sessionId": self.opened.session_id,
                    "prompt": content
                }),
            )
            .await?;
        self.opened.has_history = true;
        self.hands_over = false;
        if let Some(watch) = &mut self.watch {
            watch.begin();
        }
        if compacting {
            self.on_compaction(ItemStatus::Running);
        }
        self.open_turn(Some(request), model, compacting, instructions);
        self.mark_kept();
        Ok(())
    }

    fn cloud_content(&self, prompt: &Prompt) -> Result<Vec<Value>, String> {
        if self.interaction_mode == InteractionMode::Plan {
            return Err("A cloud agent cannot work in plan mode.".into());
        }
        let images = self.opened.media.blocks(&prompt.attachments);
        if images.len() < prompt.attachments.len() {
            return Err(
                "A cloud agent can take images, but no other files from this computer.".into(),
            );
        }
        let text = json!({"type": "text", "text": prompt.text});
        Ok(std::iter::once(text).chain(images).collect())
    }

    fn compose(
        &mut self,
        prompt: &Prompt,
        model: Option<&str>,
    ) -> Result<(Vec<Value>, Option<AcpInstructionState>), String> {
        if self.in_cloud() {
            return self.cloud_content(prompt).map(|content| (content, None));
        }
        let command = prompt.text.trim_start().starts_with('/');
        let attached = self.opened.media.blocks(&prompt.attachments);
        let text = prompt_text(&prompt.text, &prompt.attachments);
        let state = AcpInstructionState {
            interaction_mode: self.interaction_mode,
            has_mcp: self.config.mcp.is_some(),
            exposure: self.profile.mcp_exposure,
        };
        let (content, instructions) = match acp_prompt_with_instructions(
            &text,
            state,
            self.delivered,
            &self.config.instructions,
        ) {
            Some(content) => (content, Some(state)),
            None => (text, None),
        };
        let mut prompt = vec![json!({"type": "text", "text": content})];
        prompt.extend(attached);
        if !command {
            let runtime = s1_provider::RuntimeInfo {
                harness: self.profile.harness,
                model,
                ..Default::default()
            }
            .text();
            if self.runtime.as_ref() != Some(&runtime) {
                prompt.push(json!({"type": "text", "text": runtime}));
                self.runtime = Some(runtime);
            }
        }
        Ok((prompt, instructions))
    }

    fn open_turn(
        &mut self,
        request: Option<u64>,
        model: Option<String>,
        compacting: bool,
        instructions: Option<AcpInstructionState>,
    ) {
        self.meter.begin_turn();
        self.turn = Some(Turn {
            request,
            model,
            compacting,
            stopping: false,
            instructions,
            acknowledged: false,
            completion: None,
            mode_requests: HashSet::new(),
            mode_failure: None,
        });
    }

    fn in_cloud(&self) -> bool {
        self.extension.as_ref().is_some_and(Extension::in_cloud)
    }

    fn mark_kept(&self) {
        if self.extension.is_some() && !self.in_cloud() {
            self.events.emit(DriverEvent::TurnCursor {
                native_id: rewind::cursor(),
            });
        }
    }

    fn current_model(&self) -> Option<&String> {
        self.model
            .as_ref()
            .or(self.opened.meta.current_model.as_ref())
    }

    async fn steer(&mut self, prompt: Prompt) -> io::Result<()> {
        let closed = self
            .turn
            .as_ref()
            .is_none_or(|turn| turn.compacting || turn.stopping);
        if self.extension.is_none() || self.relaunch || closed || self.names_command(&prompt.text) {
            self.events.steer_rejected(prompt);
            return Ok(());
        }
        let text = if self.in_cloud() {
            if self.cloud_content(&prompt).is_err() {
                self.events.steer_rejected(prompt);
                return Ok(());
            }
            prompt.text.clone()
        } else {
            prompt_text(&prompt.text, &prompt.attachments)
        };
        let (method, params) = extension::interject(
            &self.opened.session_id,
            &text,
            self.opened.media.blocks(&prompt.attachments),
        );
        let request = self.peer.request(method, params).await?;
        self.steers.insert(request, prompt);
        end_text(self.events);
        Ok(())
    }

    async fn set_mode(&mut self, next: PermissionMode) -> io::Result<()> {
        self.mode = next;
        self.relaunch = !self.in_cloud() && self.profile.launch(next) != self.launch;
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
        if let Some(turn) = &mut self.turn {
            turn.stopping = true;
        }
        if let Some(watch) = &mut self.watch {
            watch.settle_soon();
        }
        let mut params = json!({"sessionId": self.opened.session_id});
        if self.extension.is_some() {
            params["_meta"] = extension::cancel_meta();
        }
        self.peer
            .send(json!({"method": "session/cancel", "params": params}))
            .await?;
        for (key, approval) in std::mem::take(&mut self.approvals) {
            self.peer
                .send(json!({"id": approval.id, "result": {"outcome": {"outcome": "cancelled"}}}))
                .await?;
            let withdrawn = DriverEvent::ApprovalWithdrawn {
                request_key: key.clone(),
            };
            self.events
                .emit(self.subagents.request_event(&key, withdrawn));
        }
        for (key, question) in std::mem::take(&mut self.questions) {
            self.peer
                .send(json!({"id": question.id, "result": question.asked.cancelled()}))
                .await?;
            let withdrawn = DriverEvent::QuestionWithdrawn {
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
        let selected = if self.extension.is_some() {
            extension::outcome(&approval.options, decision)
        } else {
            outcome(&approval.options, decision)
        };
        self.peer
            .send(json!({"id": approval.id, "result": {"outcome": selected}}))
            .await
    }

    async fn on_frame(&mut self, frame: Value) -> io::Result<()> {
        if self.peer.dispatch_mcp(&frame) {
            return Ok(());
        }
        let window = self
            .current_model()
            .and_then(|model| self.opened.meta.windows.get(model))
            .copied();
        let in_turn = self.turn.is_some() || self.starting;
        let Some(extension) = &mut self.extension else {
            return self.on_standard_frame(&frame).await;
        };
        for signal in extension.read(frame, in_turn, window) {
            self.on_signal(signal).await?;
        }
        if let Some(native_id) = self.extension.as_mut().and_then(Extension::moved) {
            self.events.ready(native_id);
        }
        Ok(())
    }

    async fn on_signal(&mut self, signal: Signal) -> io::Result<()> {
        match signal {
            Signal::Frame(frame) => self.on_standard_frame(&frame).await?,
            Signal::Update(update) => {
                self.on_update(&update);
            }
            Signal::Event(event) => self.events.emit(event),
            Signal::Reply(reply) => self.peer.send(reply).await?,
            Signal::Permission { frame, owner } if owner.is_some() || self.turn.is_some() => {
                self.on_permission_request(&frame, owner).await?;
            }
            Signal::Permission { frame, .. } => self.peer.unsupported(&frame).await?,
            Signal::Question {
                id,
                tool,
                owner,
                asks,
                questions,
            } => {
                let question = PendingQuestion {
                    id,
                    asked: Asked::Grok(asks),
                };
                if owner.is_some() || self.turn.is_some() {
                    self.ask(question, tool.as_deref(), owner, questions);
                } else {
                    self.peer
                        .send(json!({"id": question.id, "result": question.asked.cancelled()}))
                        .await?;
                }
            }
            Signal::Running => {
                if let Some(watch) = &mut self.watch {
                    watch.begin();
                }
                self.hands_over = self
                    .turn
                    .as_ref()
                    .is_some_and(|turn| turn.request.is_some() && !turn.stopping);
            }
            Signal::Woken => {
                let model = self.current_model().cloned();
                self.open_turn(None, model, false, None);
                self.events.emit(DriverEvent::WakeStarted);
            }
            Signal::Settled(result) => {
                if self
                    .turn
                    .as_ref()
                    .is_some_and(|turn| turn.request.is_none())
                {
                    self.finish_turn(&result);
                }
            }
            Signal::Compaction(status) => self.on_compaction(status),
        }
        Ok(())
    }

    fn on_compaction(&mut self, status: ItemStatus) {
        let running = status == ItemStatus::Running;
        if running && self.turn.as_ref().is_some_and(|turn| turn.compacting) {
            return;
        }
        self.events.emit(compaction_row(
            &self.opened.session_id,
            self.compactions,
            status,
        ));
        if running {
            return;
        }
        self.compactions += 1;
        let completed = status == ItemStatus::Completed;
        if completed {
            self.delivered = None;
            self.runtime = None;
        }
        if let Some(turn) = &mut self.turn {
            turn.compacting = false;
            turn.instructions = turn.instructions.filter(|_| !completed);
        }
    }

    async fn on_standard_frame(&mut self, frame: &Value) -> io::Result<()> {
        let params = &frame["params"];
        let ours = params["sessionId"] == self.opened.session_id;
        let turn_result = match frame["method"].as_str() {
            Some("session/update") if ours => self.on_update(&params["update"]),
            Some("session/request_permission")
                if ours
                    && (self.turn.is_some()
                        || permission_tool(params, &frame["id"])["toolCallId"]
                            .as_str()
                            .is_some_and(|id| self.subagents.owns_tool(id))) =>
            {
                self.on_permission_request(frame, None).await?;
                None
            }
            Some("elicitation/create") if ours => {
                self.on_elicitation(frame).await?;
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
        Ok(())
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
        let detachable = self
            .extension
            .as_ref()
            .is_none_or(|extension| extension.backgrounded(id));
        if !detachable || !pending_call(tool) {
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

    fn cancel_foreground(&mut self) {
        let Some(extension) = &self.extension else {
            return;
        };
        let stopped: Vec<_> = self
            .tools
            .iter()
            .filter(|(id, tool)| pending_call(tool) && extension.ends_with_turn(id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in stopped {
            self.on_update(&json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": id,
                "status": "cancelled",
            }));
        }
    }

    fn publish(&mut self, tasks: Vec<BackgroundTask>) {
        if self.detached != tasks {
            self.detached.clone_from(&tasks);
            self.events.emit(DriverEvent::BackgroundTasks(tasks));
        }
    }

    fn runs_unasked(&self, tool: &Value) -> bool {
        let Some(mcp) = &self.config.mcp else {
            return false;
        };
        self.profile
            .mcp_call
            .and_then(|shape| mcp_call(shape, tool))
            .is_some_and(|call| call.server == mcp.name && mcp.runs_unasked(call.tool, call.input))
    }

    async fn on_permission_request(
        &mut self,
        frame: &Value,
        owner: Option<String>,
    ) -> io::Result<()> {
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
        let allowed = || {
            disposition(
                self.mode,
                &self.config.cwd,
                &self.config.extra_roots,
                kind,
                &changed,
            ) == Disposition::Allow
        };
        let auto_approve = match self.profile.client_policy {
            ClientPolicy::AllModes => allowed(),
            ClientPolicy::AutoAsks => self.mode != PermissionMode::Auto && allowed(),
            ClientPolicy::FullAccessOnly => self.mode == PermissionMode::FullAccess,
        };
        if auto_approve || self.runs_unasked(&tool) {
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
            },
        );
        if let Some(owner) = owner {
            self.subagents.requests.insert(key.clone(), owner);
        }
        let extended = self.extension.is_some();
        self.events.emit(permission_event(
            key,
            &tool,
            &self.tools,
            &mut self.subagents,
            |request, tool| {
                if extended {
                    extension::describe_approval(request, tool, &params["options"]);
                }
            },
        ));
        Ok(())
    }

    async fn on_elicitation(&mut self, frame: &Value) -> io::Result<()> {
        let params = &frame["params"];
        let tool = params["toolCallId"].as_str();
        if self.turn.is_none() && !tool.is_some_and(|id| self.subagents.owns_tool(id)) {
            return self
                .peer
                .send(json!({"id": frame["id"], "result": {"action": "cancel"}}))
                .await;
        }
        let parsed = (params["mode"] == "form")
            .then(|| {
                elicitation::parse(
                    &params["requestedSchema"],
                    params["message"].as_str().unwrap_or_default(),
                )
            })
            .flatten();
        let Some((form, questions)) = parsed else {
            return self
                .peer
                .send(json!({"id": frame["id"], "result": {"action": "decline"}}))
                .await;
        };
        let owner = tool.and_then(|id| self.subagents.owner(id));
        let question = PendingQuestion {
            id: frame["id"].clone(),
            asked: Asked::Form(form),
        };
        self.ask(question, tool, owner, questions);
        Ok(())
    }

    fn ask(
        &mut self,
        question: PendingQuestion,
        tool: Option<&str>,
        owner: Option<String>,
        questions: Vec<Question>,
    ) {
        let key = question.id.to_string();
        if let Some(owner) = owner {
            self.subagents.requests.insert(key.clone(), owner);
        }
        self.questions.insert(key.clone(), question);
        let event = DriverEvent::Question {
            request_key: key.clone(),
            tool_key: tool.map(|id| self.subagents.tool_key(id)),
            questions,
        };
        self.events.emit(self.subagents.request_event(&key, event));
    }

    async fn on_response(&mut self, frame: &Value) -> io::Result<Option<Value>> {
        let id = frame["id"].as_u64();
        if let Some(prompt) = id.and_then(|id| self.steers.remove(&id)) {
            if !extension::interjected(frame) {
                self.events.steer_rejected(prompt);
            }
            return Ok(None);
        }
        let Some(turn) = &mut self.turn else {
            return Ok(None);
        };
        if id.is_some_and(|id| turn.mode_requests.remove(&id)) {
            if let Some(error) = frame.get("error") {
                let detail = error_message(error).unwrap_or("ACP mode change failed");
                turn.mode_failure = Some(detail.to_owned());
                self.cancel_turn().await?;
            }
            return Ok(None);
        }
        if id.is_none() || id != turn.request {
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
                if self.extension.is_some() {
                    return extension::failure(error);
                }
                let detail = error_message(error).unwrap_or("ACP request failed");
                (SystemCode::AgentError, detail.to_owned())
            });
        let failure = turn
            .mode_failure
            .map(|detail| (SystemCode::AgentError, detail))
            .or(failure);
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
        self.events
            .generated(self.meter.generated(turn.model.clone(), &result["usage"]));
        let usage = Usage {
            model_id: turn.model,
            ..self.meter.turn(&result["usage"])
        };
        if let Some(report) = self.meter.report() {
            self.events.emit(DriverEvent::Context(report));
        }
        match stop {
            StopReason::EndTurn if turn.compacting => self.on_compaction(ItemStatus::Completed),
            StopReason::EndTurn | StopReason::MaxTokens | StopReason::MaxTurnRequests => {
                self.delivered = turn.instructions.or(self.delivered);
            }
            StopReason::Cancelled if turn.compacting => self.on_compaction(ItemStatus::Cancelled),
            StopReason::Failed | StopReason::Refusal if turn.compacting => {
                self.on_compaction(ItemStatus::Failed);
            }
            StopReason::Refusal | StopReason::Cancelled | StopReason::Failed => {}
        }
        self.cancel_foreground();
        if let Some(extension) = &mut self.extension {
            extension.end_turn();
        }
        let mut tasks: Vec<_> = self
            .tools
            .keys()
            .filter_map(|id| self.pending_tool(id))
            .collect();
        tasks.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        self.tools.retain(|_, tool| pending_call(tool));
        self.publish(tasks);
        self.mark_kept();
        self.events.emit(DriverEvent::TurnEnded {
            stop,
            failure,
            usage,
        });
        self.approvals
            .retain(|key, _| self.subagents.requests.contains_key(key));
        self.questions
            .retain(|key, _| self.subagents.requests.contains_key(key));
    }
}
