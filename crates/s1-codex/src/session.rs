use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::SystemCode;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use s1_provider::{
    DriverCommand, DriverEvent, SavedAttachment, SessionConfig, StartError, SubagentUpdate,
};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::approval::{self, ActiveTurn, Context, Pending, Plan};
use crate::items::Items;
use crate::provider::{Inner, ModelChoice};
use crate::rpc::{AppServer, Route, RpcError};
use crate::usage::TurnUsage;
use crate::wire;

pub const STOP_CONFIRM_TIMEOUT: Duration = Duration::from_secs(10);
pub const QUEUED_START_TIMEOUT: Duration = Duration::from_secs(10);
pub const PROVIDER_RETRY_BUDGET: Duration = Duration::from_secs(10 * 60);
pub const CAPACITY_MAX_RETRIES: u32 = 5;
pub const STALLED_INTERRUPT_TIMEOUT: Duration = Duration::from_secs(10);

pub enum Input {
    Notification {
        method: String,
        params: Value,
    },
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Exited {
        detail: String,
    },
    Released,
    Attached {
        server: Arc<AppServer>,
        native_id: String,
        events: Vec<DriverEvent>,
    },
    Launched {
        generation: u64,
        outcome: Launch,
    },
    InterruptFailed {
        generation: u64,
    },
    Timer {
        generation: u64,
        timer: Timer,
    },
}

pub enum Launch {
    Started(Value),
    Compacting,
    Failed(String),
    Lost,
}

#[derive(Clone, Copy, Debug)]
pub enum Timer {
    QueuedStart,
    StopConfirm,
    RetryBudget(u64),
    CapacityRetry,
}

pub struct Parts {
    pub id: u64,
    pub inner: Arc<Inner>,
    pub config: SessionConfig,
    pub server: Arc<AppServer>,
    pub native_id: String,
    pub model: Option<String>,
    pub input_tx: Route,
    pub input_rx: mpsc::UnboundedReceiver<Input>,
    pub commands: mpsc::UnboundedReceiver<DriverCommand>,
    pub events: mpsc::UnboundedSender<DriverEvent>,
}

struct Failure {
    native_message: String,
    native_code: Option<String>,
    message: String,
    auth: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Policy {
    mode: PermissionMode,
    interaction: InteractionMode,
}

struct Child {
    key: String,
    items: Items,
    turn: Option<String>,
}

struct Turn {
    generation: u64,
    policy: Policy,
    model: Option<String>,
    text: String,
    native_id: Option<String>,
    started: bool,
    launched: bool,
    continuation: bool,
    interrupting: bool,
    interrupt_sent: bool,
    latest_failure: Option<Failure>,
    retry: Option<String>,
    retry_gen: u64,
    capacity_attempt: u32,
    capacity_waiting: bool,
    steer: Vec<(String, Vec<SavedAttachment>, Vec<Value>)>,
}

impl Turn {
    fn new(generation: u64, policy: Policy, model: Option<String>, text: String) -> Self {
        Self {
            generation,
            policy,
            model,
            text,
            native_id: None,
            started: false,
            launched: false,
            continuation: false,
            interrupting: false,
            interrupt_sent: false,
            latest_failure: None,
            retry: None,
            retry_gen: 0,
            capacity_attempt: 0,
            capacity_waiting: false,
            steer: Vec::new(),
        }
    }
}

struct Session {
    id: u64,
    inner: Arc<Inner>,
    config: SessionConfig,
    cwd: String,
    server: Arc<AppServer>,
    native_id: String,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    policy: Policy,
    input_tx: Route,
    events: mpsc::UnboundedSender<DriverEvent>,
    items: Items,
    usage: TurnUsage,
    approvals: HashMap<String, Pending>,
    questions: HashMap<String, Value>,
    turn: Option<Turn>,
    finished: HashSet<String>,
    children: HashMap<String, Child>,
    child_requests: HashMap<String, String>,
    generation: u64,
    activity: (bool, bool),
    done: bool,
}

pub fn spawn(parts: Parts) {
    let Parts {
        id,
        inner,
        config,
        server,
        native_id,
        model,
        input_tx,
        input_rx,
        commands,
        events,
    } = parts;
    let session = Session {
        id,
        inner,
        cwd: config.cwd.to_string_lossy().into_owned(),
        items: Items::new(config.cwd.clone()),
        policy: Policy {
            mode: config.mode,
            interaction: config.interaction_mode,
        },
        effort: config.effort.clone(),
        service_tier: config.service_tier.clone(),
        config,
        server,
        native_id,
        model,
        input_tx,
        events,
        usage: TurnUsage::default(),
        approvals: HashMap::new(),
        questions: HashMap::new(),
        turn: None,
        finished: HashSet::new(),
        children: HashMap::new(),
        child_requests: HashMap::new(),
        generation: 0,
        activity: (false, false),
        done: false,
    };
    tokio::spawn(session.run(input_rx, commands));
}

fn start_error_detail(error: StartError) -> String {
    match error {
        StartError::NotInstalled(detail)
        | StartError::AuthRequired(detail)
        | StartError::Failed(detail) => detail,
    }
}

struct LaunchTask {
    inner: Arc<Inner>,
    id: u64,
    config: SessionConfig,
    cwd: String,
    server: Arc<AppServer>,
    native_id: String,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    policy: Policy,
    route: Route,
    attached: bool,
    generation: u64,
    input: Vec<Value>,
    compact: bool,
}

pub fn is_compact_command(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/compact")
}

impl LaunchTask {
    async fn run(self) {
        let outcome = self.start().await;
        let _ = self.route.send(Input::Launched {
            generation: self.generation,
            outcome,
        });
    }

    async fn start(&self) -> Launch {
        let (server, thread_id) = if self.attached {
            (self.server.clone(), self.native_id.clone())
        } else {
            match self
                .inner
                .open_thread(
                    &self.config,
                    &self.route,
                    Some(&self.native_id),
                    ModelChoice::Known(self.model.clone()),
                )
                .await
            {
                Ok(opened) => {
                    self.inner
                        .attach(self.id, opened.server.id(), &opened.native_id);
                    let _ = self.route.send(Input::Attached {
                        server: opened.server.clone(),
                        native_id: opened.native_id.clone(),
                        events: opened.events,
                    });
                    (opened.server, opened.native_id)
                }
                Err(error) => return Launch::Failed(start_error_detail(error)),
            }
        };
        if self.compact {
            return match server
                .request_deadline(
                    "thread/compact/start",
                    wire::thread_id_params(&thread_id),
                    None,
                )
                .await
            {
                Ok(_) => Launch::Compacting,
                Err(RpcError::Remote { code, message })
                    if wire::is_active_writer_error(code, &message) =>
                {
                    Launch::Failed(wire::THREAD_IN_USE_MESSAGE.to_owned())
                }
                Err(RpcError::Remote { message, .. }) => Launch::Failed(message),
                Err(_) => Launch::Lost,
            };
        }
        let summary = match server
            .request_deadline("config/read", wire::config_read_params(&self.cwd), None)
            .await
        {
            Ok(result) => wire::configured_reasoning_summary(&result).unwrap_or("auto"),
            Err(RpcError::Unresponsive(_)) => return Launch::Lost,
            Err(_) => "auto",
        };
        let params = wire::turn_start_params(wire::TurnStart {
            thread_id: &thread_id,
            input: self.input.clone(),
            cwd: &self.cwd,
            model: self.model.as_deref(),
            effort: self.effort.as_deref(),
            service_tier: self.service_tier.as_deref(),
            summary,
            mode: self.policy.mode,
            interaction_mode: self.policy.interaction,
            additional_context: wire::additional_context(&self.config.instructions),
        });
        match server.request_deadline("turn/start", params, None).await {
            Ok(result) => Launch::Started(result),
            Err(RpcError::Remote { code, message })
                if wire::is_active_writer_error(code, &message) =>
            {
                Launch::Failed(wire::THREAD_IN_USE_MESSAGE.to_owned())
            }
            Err(RpcError::Remote { message, .. }) => Launch::Failed(message),
            Err(_) => Launch::Lost,
        }
    }
}

impl Session {
    async fn run(
        mut self,
        mut inputs: mpsc::UnboundedReceiver<Input>,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
    ) {
        let mut commands_open = true;
        while !self.done {
            tokio::select! {
                biased;
                input = inputs.recv() => match input {
                    Some(input) => self.handle(input),
                    None => break,
                },
                command = commands.recv(), if commands_open => match command {
                    Some(command) => self.on_command(command),
                    None => {
                        commands_open = false;
                        self.shutdown();
                    }
                },
            }
            if !self.done && self.events.is_closed() {
                self.shutdown();
            }
            self.report_activity();
        }
    }

    fn report_activity(&mut self) {
        if self.done {
            return;
        }
        let activity = (
            self.turn.is_some() || !self.approvals.is_empty() || !self.questions.is_empty(),
            self.items.has_running(),
        );
        if activity != self.activity {
            self.activity = activity;
            self.inner.set_activity(self.id, activity.0, activity.1);
        }
    }

    fn emit(&self, event: DriverEvent) {
        let _ = self.events.send(event);
    }

    fn emit_all(&self, events: Vec<DriverEvent>) {
        for event in events {
            self.emit(event);
        }
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Notification { method, params } => self.on_notification(&method, &params),
            Input::Request { id, method, params } => self.on_request(id, &method, &params),
            Input::Exited { detail } => self.on_exited(detail),
            Input::Released => {}
            Input::Attached {
                server,
                native_id,
                events,
            } => {
                let previous = std::mem::replace(&mut self.native_id, native_id);
                self.server = server;
                let events = events
                    .into_iter()
                    .filter(|e| !matches!(e, DriverEvent::Ready { native_id } if *native_id == previous))
                    .collect();
                self.emit_all(events);
            }
            Input::Launched {
                generation,
                outcome,
            } => self.on_launched(generation, outcome),
            Input::InterruptFailed { generation } => {
                if self.turn_is(generation) {
                    self.end_turn(StopReason::Cancelled, None);
                }
            }
            Input::Timer { generation, timer } => self.on_timer(generation, timer),
        }
    }

    fn turn_is(&self, generation: u64) -> bool {
        self.turn
            .as_ref()
            .is_some_and(|t| t.generation == generation)
    }

    fn on_command(&mut self, command: DriverCommand) {
        match command {
            DriverCommand::Prompt {
                text, attachments, ..
            } => self.on_prompt(text, &attachments),
            DriverCommand::Interrupt => self.on_interrupt(),
            DriverCommand::SetMode(mode) => self.policy.mode = mode,
            DriverCommand::SetInteractionMode(mode) => self.policy.interaction = mode,
            DriverCommand::Configure(options) => {
                if options.model.is_some() {
                    self.model = options.model;
                }
                self.effort = options.effort;
                self.service_tier = options.service_tier;
            }
            DriverCommand::Answer {
                request_key,
                decision,
            } => self.on_answer(&request_key, decision),
            DriverCommand::AnswerQuestion {
                request_key,
                answers,
            } => self.on_answer_question(&request_key, &answers),
            DriverCommand::Shutdown => self.shutdown(),
        }
    }

    fn arm(&self, generation: u64, timer: Timer, after: Duration) {
        let tx = self.input_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = tx.send(Input::Timer { generation, timer });
        });
    }

    fn on_prompt(&mut self, text: String, attachments: &[SavedAttachment]) {
        let input = wire::user_input(&text, attachments);
        if let Some(turn) = self.turn.as_mut() {
            if turn.interrupting || is_compact_command(&text) {
                self.emit(DriverEvent::SteerRejected {
                    text,
                    attachments: attachments.to_vec(),
                });
                return;
            }
            match input {
                Ok(input) if !input.is_empty() => {
                    turn.steer.push((text, attachments.to_vec(), input));
                    self.flush_steer();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!("codex steer rejected: {error}");
                    self.emit(DriverEvent::SteerRejected {
                        text,
                        attachments: attachments.to_vec(),
                    });
                }
            }
            return;
        }
        let input = match input {
            Ok(input) if !input.is_empty() => input,
            Ok(_) => return self.fail_turn(wire::EMPTY_TURN_MESSAGE.to_owned()),
            Err(error) => return self.fail_turn(error.to_string()),
        };
        self.generation += 1;
        let attached = self.inner.begin_turn(self.id);
        self.activity.0 = true;
        self.turn = Some(Turn::new(
            self.generation,
            self.policy,
            self.model.clone(),
            text,
        ));
        self.launch(input, attached);
    }

    fn fail_turn(&self, detail: String) {
        self.emit(DriverEvent::TurnEnded {
            stop: StopReason::Failed,
            failure: Some((SystemCode::AgentError, detail)),
            usage: Default::default(),
        });
    }

    fn launch(&self, input: Vec<Value>, attached: bool) {
        let Some(turn) = self.turn.as_ref() else {
            return;
        };
        let task = LaunchTask {
            inner: self.inner.clone(),
            id: self.id,
            config: self.config.clone(),
            cwd: self.cwd.clone(),
            server: self.server.clone(),
            native_id: self.native_id.clone(),
            model: turn.model.clone(),
            effort: self.effort.clone(),
            service_tier: self.service_tier.clone(),
            policy: turn.policy,
            route: self.input_tx.clone(),
            attached,
            generation: turn.generation,
            compact: is_compact_command(&turn.text),
            input,
        };
        tokio::spawn(task.run());
    }

    fn flush_steer(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        let Some(turn_id) = turn.native_id.clone() else {
            return;
        };
        if !turn.launched || turn.capacity_waiting || turn.steer.is_empty() {
            return;
        }
        let inputs = std::mem::take(&mut turn.steer);
        let server = self.server.clone();
        let thread_id = self.native_id.clone();
        let events = self.events.clone();
        tokio::spawn(async move {
            for (text, attachments, input) in inputs {
                let params = wire::turn_steer_params(&thread_id, &turn_id, &input);
                if let Err(error) = server.request("turn/steer", params).await {
                    tracing::warn!(%error, "codex turn/steer failed");
                    let _ = events.send(DriverEvent::SteerRejected { text, attachments });
                }
            }
        });
    }

    fn register_native(&mut self, turn_id: &str, started: bool) {
        if self.finished.contains(turn_id) {
            return;
        }
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        match &turn.native_id {
            Some(existing) if existing == turn_id => turn.started |= started,
            Some(_) => {}
            None => {
                turn.native_id = Some(turn_id.to_owned());
                turn.started |= started;
                self.usage.begin(turn_id, !turn.continuation);
                self.emit(DriverEvent::TurnCursor {
                    native_id: turn_id.to_owned(),
                });
            }
        }
    }

    fn on_launched(&mut self, generation: u64, outcome: Launch) {
        if !self.turn_is(generation) {
            return;
        }
        match outcome {
            Launch::Lost => {}
            Launch::Compacting => {
                if let Some(turn) = self.turn.as_mut() {
                    turn.launched = true;
                }
                self.maybe_send_interrupt();
            }
            Launch::Failed(detail) => {
                self.end_turn(StopReason::Failed, Some((SystemCode::AgentError, detail)))
            }
            Launch::Started(result) => {
                let turn_value = result.get("turn").cloned().unwrap_or(Value::Null);
                let Some(turn_id) = turn_value.get("id").and_then(Value::as_str) else {
                    self.end_turn(
                        StopReason::Failed,
                        Some((
                            SystemCode::AgentError,
                            "Codex returned a turn/start response without a turn id.".into(),
                        )),
                    );
                    return;
                };
                let started = turn_value.get("startedAt").is_some_and(|s| !s.is_null());
                if let Some(turn) = self.turn.as_mut() {
                    turn.launched = true;
                }
                self.register_native(turn_id, started);
                self.flush_steer();
                self.maybe_send_interrupt();
            }
        }
    }

    fn on_interrupt(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        if turn.interrupting {
            return;
        }
        turn.interrupting = true;
        if turn.capacity_waiting {
            self.end_turn(StopReason::Cancelled, None);
            return;
        }
        let generation = turn.generation;
        if turn.started && turn.native_id.is_some() {
            self.send_interrupt();
        } else {
            self.arm(generation, Timer::QueuedStart, QUEUED_START_TIMEOUT);
        }
    }

    fn maybe_send_interrupt(&mut self) {
        let ready = self.turn.as_ref().is_some_and(|t| {
            t.interrupting && !t.interrupt_sent && t.started && t.native_id.is_some()
        });
        if ready {
            self.send_interrupt();
        }
    }

    fn send_interrupt(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        let Some(turn_id) = turn.native_id.clone() else {
            return;
        };
        turn.interrupt_sent = true;
        let generation = turn.generation;
        let server = self.server.clone();
        let thread_id = self.native_id.clone();
        let tx = self.input_tx.clone();
        let params = wire::turn_interrupt_params(&thread_id, &turn_id);
        tokio::spawn(async move {
            if server.request("turn/interrupt", params).await.is_err() {
                let _ = tx.send(Input::InterruptFailed { generation });
            }
        });
        for process_id in self.items.running_processes(&turn_id) {
            let server = self.server.clone();
            let params = wire::terminate_terminal_params(&self.native_id, &process_id);
            tokio::spawn(async move {
                let _ = server
                    .request("thread/backgroundTerminals/terminate", params)
                    .await;
            });
        }
        self.arm(generation, Timer::StopConfirm, STOP_CONFIRM_TIMEOUT);
    }

    fn on_timer(&mut self, generation: u64, timer: Timer) {
        if !self.turn_is(generation) {
            return;
        }
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        match timer {
            Timer::QueuedStart => {
                if turn.interrupting && !turn.interrupt_sent {
                    self.end_turn(StopReason::Cancelled, None);
                }
            }
            Timer::StopConfirm => {
                if turn.interrupting {
                    self.end_turn(StopReason::Cancelled, None);
                }
            }
            Timer::RetryBudget(retry_gen) => {
                if turn.retry_gen != retry_gen {
                    return;
                }
                let Some(message) = turn.retry.clone() else {
                    return;
                };
                let turn_id = turn.native_id.clone();
                self.end_turn(StopReason::Failed, Some((SystemCode::AgentError, message)));
                if let Some(turn_id) = turn_id {
                    let server = self.server.clone();
                    let params = wire::turn_interrupt_params(&self.native_id, &turn_id);
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(
                            STALLED_INTERRUPT_TIMEOUT,
                            server.request("turn/interrupt", params),
                        )
                        .await;
                    });
                }
            }
            Timer::CapacityRetry => {
                if !turn.capacity_waiting || turn.interrupting {
                    return;
                }
                turn.capacity_waiting = false;
                turn.native_id = None;
                turn.started = false;
                turn.launched = false;
                turn.continuation = true;
                turn.interrupt_sent = false;
                turn.latest_failure = None;
                turn.retry = None;
                turn.retry_gen += 1;
                let attached = self.inner.is_attached(self.id);
                self.launch(Vec::new(), attached);
            }
        }
    }

    fn complete_retry(&mut self) {
        if let Some(turn) = self.turn.as_mut()
            && turn.retry.take().is_some()
        {
            turn.retry_gen += 1;
        }
    }

    fn on_notification(&mut self, method: &str, params: &Value) {
        if let Some(child) = params.get("threadId").and_then(Value::as_str)
            && self.children.contains_key(child)
        {
            let child = child.to_owned();
            self.on_child(&child, method, params);
            return;
        }
        if Items::is_progress(method, params) {
            self.complete_retry();
        }
        let mut out = Vec::new();
        self.items.on_notification(method, params, &mut out);
        for spawn in Items::spawned(method, params) {
            self.adopt(spawn, &mut out);
        }
        self.emit_all(out);
        match method {
            "turn/started" => {
                if let Some(turn_id) = params
                    .get("turn")
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str)
                {
                    self.register_native(turn_id, true);
                    self.flush_steer();
                    self.maybe_send_interrupt();
                }
            }
            "turn/completed" => self.on_turn_completed(params),
            "error" => self.on_error(params),
            "thread/tokenUsage/updated" => {
                if let (Some(turn_id), Some(token_usage)) = (
                    params.get("turnId").and_then(Value::as_str),
                    params.get("tokenUsage"),
                ) {
                    self.usage.update(turn_id, token_usage);
                    if let Some(report) = crate::usage::context_report(token_usage) {
                        self.emit(DriverEvent::Context(report));
                    }
                }
            }
            wire::RATE_LIMITS_UPDATED => {
                if let Some(limits) = params
                    .get("rateLimits")
                    .and_then(|snapshot| wire::usage_limits(snapshot, s1_protocol::model::now_ms()))
                {
                    self.emit(DriverEvent::Limits(limits));
                }
            }
            "serverRequest/resolved" => {
                if let Some(id) = params.get("requestId") {
                    self.on_resolved(&approval::id_key(id));
                }
            }
            "thread/closed" => {
                self.inner.detach(self.id);
                let mut out = Vec::new();
                self.items.cancel_running(None, &mut out);
                self.emit_all(out);
            }
            _ => {}
        }
    }

    fn adopt(&mut self, spawn: crate::items::Spawn, out: &mut Vec<DriverEvent>) {
        if spawn.thread == self.native_id || self.children.contains_key(&spawn.thread) {
            return;
        }
        self.server.adopt(&spawn.thread, &self.native_id);
        out.push(DriverEvent::Subagent {
            key: spawn.key.clone(),
            update: SubagentUpdate::Started {
                title: spawn.title,
                model: spawn.model,
            },
        });
        self.children.insert(
            spawn.thread,
            Child {
                key: spawn.key,
                items: Items::new(self.config.cwd.clone()),
                turn: None,
            },
        );
    }

    fn on_child(&mut self, thread: &str, method: &str, params: &Value) {
        let mut out = Vec::new();
        self.items.on_child(thread, method, params, &mut out);
        let Some(child) = self.children.get_mut(thread) else {
            return;
        };
        let key = child.key.clone();
        let mut inner = Vec::new();
        let item = params.get("item");
        match method {
            "turn/started" => {
                child.turn = params
                    .get("turn")
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            "turn/completed" => {
                child.turn = None;
                let stop = match params
                    .get("turn")
                    .and_then(|t| t.get("status"))
                    .and_then(Value::as_str)
                {
                    Some("interrupted") => StopReason::Cancelled,
                    Some("failed") => StopReason::Failed,
                    _ => StopReason::EndTurn,
                };
                let mut cancelled = Vec::new();
                child.items.cancel_running(None, &mut cancelled);
                inner.extend(cancelled);
                inner.push(DriverEvent::TurnEnded {
                    stop,
                    failure: None,
                    usage: Usage::default(),
                });
            }
            "item/started" | "item/completed"
                if item.and_then(|i| i.get("type")).and_then(Value::as_str)
                    == Some("userMessage") =>
            {
                if let Some(text) = item
                    .filter(|_| method == "item/completed")
                    .and_then(crate::items::user_text)
                {
                    out.push(DriverEvent::Subagent {
                        key: key.clone(),
                        update: SubagentUpdate::Prompt(text),
                    });
                }
            }
            _ => child.items.on_notification(method, params, &mut inner),
        }
        out.extend(inner.into_iter().map(|e| DriverEvent::subagent(&key, e)));
        self.emit_all(out);
    }

    fn on_child_request(&mut self, thread: &str, id: Value, method: &str, params: &Value) {
        let mode = self
            .turn
            .as_ref()
            .map_or(self.policy.mode, |t| t.policy.mode);
        let Some(child) = self.children.get_mut(thread) else {
            return;
        };
        let plan = {
            let ctx = Context {
                turn: Some(ActiveTurn {
                    mode,
                    native_id: child.turn.as_deref(),
                }),
                cwd: &self.config.cwd,
                items: &child.items,
            };
            approval::plan(&id, method, params, &ctx)
        };
        let key = child.key.clone();
        let mut inner = Vec::new();
        match plan {
            Plan::Reply(result) => self.server.respond(&id, result),
            Plan::Error { code, message } => self.server.respond_error(&id, code, &message),
            Plan::Ask(ask) => {
                let approval::Ask { pending, request } = *ask;
                if let Some(item_id) = &pending.item_id {
                    child.items.set_pending(item_id, true, true, &mut inner);
                }
                self.child_requests
                    .insert(request.request_key.clone(), thread.to_owned());
                self.approvals.insert(request.request_key.clone(), pending);
                inner.push(DriverEvent::Approval(request));
            }
            Plan::Question {
                request_key,
                questions,
            } => {
                self.questions.insert(request_key.clone(), id);
                self.child_requests
                    .insert(request_key.clone(), thread.to_owned());
                inner.push(DriverEvent::Question {
                    request_key,
                    tool_key: params
                        .get("itemId")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    questions,
                });
            }
        }
        let wrapped = inner
            .into_iter()
            .map(|e| DriverEvent::subagent(&key, e))
            .collect();
        self.emit_all(wrapped);
    }

    fn settle_pending(&mut self, request_key: &str, item_id: Option<&str>, approved: bool) {
        let mut out = Vec::new();
        match self.child_requests.get(request_key).cloned() {
            Some(thread) => {
                if let (Some(child), Some(item_id)) = (self.children.get_mut(&thread), item_id) {
                    let mut inner = Vec::new();
                    child
                        .items
                        .set_pending(item_id, false, approved, &mut inner);
                    out.extend(
                        inner
                            .into_iter()
                            .map(|e| DriverEvent::subagent(&child.key, e)),
                    );
                }
            }
            None => {
                if let Some(item_id) = item_id {
                    self.items.set_pending(item_id, false, approved, &mut out);
                }
            }
        }
        self.emit_all(out);
    }

    fn withdrawn(&mut self, request_key: &str, event: DriverEvent) {
        let thread = self.child_requests.get(request_key).cloned();
        match thread.and_then(|t| self.children.get(&t)) {
            Some(child) => self.emit(DriverEvent::subagent(&child.key, event)),
            None => self.emit(event),
        }
    }

    fn on_error(&mut self, params: &Value) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        if let (Some(native), Some(turn_id)) = (
            turn.native_id.as_deref(),
            params.get("turnId").and_then(Value::as_str),
        ) && native != turn_id
        {
            return;
        }
        let error = params.get("error").cloned().unwrap_or(Value::Null);
        let native_message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let details = error
            .get("additionalDetails")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_owned);
        let info = error.get("codexErrorInfo").cloned().unwrap_or(Value::Null);
        let message = details
            .or_else(|| (!native_message.is_empty()).then(|| native_message.clone()))
            .unwrap_or_else(|| wire::DEFAULT_FAILURE_MESSAGE.to_owned());
        if params.get("willRetry").and_then(Value::as_bool) == Some(true) {
            let fresh = turn.retry.is_none();
            turn.retry = Some(message);
            if fresh {
                turn.retry_gen += 1;
                let (generation, retry_gen) = (turn.generation, turn.retry_gen);
                self.arm(
                    generation,
                    Timer::RetryBudget(retry_gen),
                    PROVIDER_RETRY_BUDGET,
                );
            }
        } else {
            turn.latest_failure = Some(Failure {
                native_code: wire::error_info_code(&info),
                auth: wire::error_info_is_auth(&info),
                native_message,
                message,
            });
        }
    }

    fn on_turn_completed(&mut self, params: &Value) {
        let Some(turn_value) = params.get("turn") else {
            return;
        };
        let Some(turn_id) = turn_value.get("id").and_then(Value::as_str) else {
            return;
        };
        let Some(turn) = self.turn.as_ref() else {
            return;
        };
        if turn.native_id.as_deref() != Some(turn_id) {
            return;
        }
        let error = turn_value.get("error").filter(|e| !e.is_null());
        match turn_value.get("status").and_then(Value::as_str) {
            Some("completed") if !turn.interrupting => self.end_turn(StopReason::EndTurn, None),
            Some("completed") | Some("interrupted") => self.end_turn(StopReason::Cancelled, None),
            _ => {
                if self.capacity_retry(error) {
                    return;
                }
                let failure = self.failure(error);
                self.end_turn(StopReason::Failed, Some(failure));
            }
        }
    }

    fn capacity_retry(&mut self, error: Option<&Value>) -> bool {
        let Some(turn) = self.turn.as_mut() else {
            return false;
        };
        let code = match error
            .and_then(|e| e.get("codexErrorInfo"))
            .filter(|i| !i.is_null())
        {
            Some(info) => wire::error_info_code(info),
            None => turn
                .latest_failure
                .as_ref()
                .and_then(|f| f.native_code.clone()),
        };
        if code.as_deref() != Some("serverOverloaded")
            || turn.text.trim().to_lowercase() == "/compact"
            || turn.capacity_attempt >= CAPACITY_MAX_RETRIES
            || turn.interrupting
        {
            return false;
        }
        turn.capacity_attempt += 1;
        turn.capacity_waiting = true;
        if let Some(turn_id) = turn.native_id.take() {
            self.finished.insert(turn_id);
        }
        let delay = (2_000u64 << (turn.capacity_attempt - 1)).min(30_000);
        let generation = turn.generation;
        self.arm(
            generation,
            Timer::CapacityRetry,
            Duration::from_millis(delay),
        );
        true
    }

    fn failure(&self, error: Option<&Value>) -> (SystemCode, String) {
        let turn = self.turn.as_ref();
        let latest = turn.and_then(|t| t.latest_failure.as_ref());
        let message = error
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty());
        let detail = match (latest, message) {
            (Some(latest), None) => latest.message.clone(),
            (Some(latest), Some(m)) if m == latest.native_message => latest.message.clone(),
            (_, Some(m)) => m.to_owned(),
            (None, None) => turn
                .and_then(|t| t.retry.clone())
                .unwrap_or_else(|| wire::DEFAULT_FAILURE_MESSAGE.to_owned()),
        };
        let auth = error
            .and_then(|e| e.get("codexErrorInfo"))
            .is_some_and(wire::error_info_is_auth)
            || latest.is_some_and(|l| l.auth);
        let code = if auth {
            SystemCode::AgentAuthRequired
        } else {
            SystemCode::AgentError
        };
        (code, detail)
    }

    fn withdraw_approvals(&mut self, out: &mut Vec<DriverEvent>) {
        let mut questions: Vec<String> = self.questions.drain().map(|(key, _)| key).collect();
        questions.sort();
        out.extend(
            questions
                .into_iter()
                .map(|request_key| DriverEvent::QuestionWithdrawn { request_key }),
        );
        let mut keys: Vec<String> = self.approvals.keys().cloned().collect();
        keys.sort();
        for key in keys {
            if let Some(pending) = self.approvals.remove(&key) {
                if let Some(item_id) = &pending.item_id {
                    self.items.set_pending(item_id, false, false, out);
                }
                out.push(DriverEvent::ApprovalWithdrawn { request_key: key });
            }
        }
    }

    fn end_turn(&mut self, stop: StopReason, failure: Option<(SystemCode, String)>) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        if let Some(turn_id) = &turn.native_id {
            self.finished.insert(turn_id.clone());
        }
        let mut out = Vec::new();
        if stop == StopReason::Cancelled
            && let Some(turn_id) = turn.native_id.as_deref()
        {
            self.items.cancel_running(Some(turn_id), &mut out);
        }
        self.withdraw_approvals(&mut out);
        out.extend(
            turn.steer
                .into_iter()
                .map(|(text, attachments, _)| DriverEvent::SteerRejected { text, attachments }),
        );
        out.push(DriverEvent::TurnEnded {
            stop,
            failure,
            usage: Usage {
                model_id: turn.model,
                ..self.usage.complete()
            },
        });
        self.items.prune();
        self.emit_all(out);
    }

    fn on_request(&mut self, id: Value, method: &str, params: &Value) {
        if let Some(thread) = params
            .get("threadId")
            .and_then(Value::as_str)
            .filter(|thread| self.children.contains_key(*thread))
        {
            let thread = thread.to_owned();
            self.on_child_request(&thread, id, method, params);
            return;
        }
        let plan = {
            let turn = self.turn.as_ref().map(|t| ActiveTurn {
                mode: t.policy.mode,
                native_id: t.native_id.as_deref(),
            });
            let ctx = Context {
                turn,
                cwd: &self.config.cwd,
                items: &self.items,
            };
            approval::plan(&id, method, params, &ctx)
        };
        match plan {
            Plan::Reply(result) => self.server.respond(&id, result),
            Plan::Error { code, message } => self.server.respond_error(&id, code, &message),
            Plan::Ask(ask) => {
                let approval::Ask { pending, request } = *ask;
                let mut out = Vec::new();
                if let Some(item_id) = &pending.item_id {
                    self.items.set_pending(item_id, true, true, &mut out);
                }
                self.approvals.insert(request.request_key.clone(), pending);
                out.push(DriverEvent::Approval(request));
                self.emit_all(out);
            }
            Plan::Question {
                request_key,
                questions,
            } => {
                self.questions.insert(request_key.clone(), id);
                self.emit(DriverEvent::Question {
                    request_key,
                    tool_key: params
                        .get("itemId")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    questions,
                });
            }
        }
    }

    fn on_answer_question(
        &mut self,
        request_key: &str,
        answers: &std::collections::BTreeMap<String, Vec<String>>,
    ) {
        if let Some(id) = self.questions.remove(request_key) {
            self.child_requests.remove(request_key);
            self.server
                .respond(&id, approval::question_response(answers));
        }
    }

    fn on_answer(&mut self, request_key: &str, decision: Decision) {
        let Some(pending) = self.approvals.remove(request_key) else {
            return;
        };
        self.server
            .respond(&pending.id, approval::response(&pending, decision));
        self.settle_pending(
            request_key,
            pending.item_id.as_deref(),
            decision != Decision::Deny,
        );
        self.child_requests.remove(request_key);
    }

    fn on_resolved(&mut self, request_key: &str) {
        if self.questions.remove(request_key).is_some() {
            self.withdrawn(
                request_key,
                DriverEvent::QuestionWithdrawn {
                    request_key: request_key.to_owned(),
                },
            );
            self.child_requests.remove(request_key);
            return;
        }
        let Some(pending) = self.approvals.remove(request_key) else {
            return;
        };
        self.settle_pending(request_key, pending.item_id.as_deref(), true);
        self.withdrawn(
            request_key,
            DriverEvent::ApprovalWithdrawn {
                request_key: request_key.to_owned(),
            },
        );
        self.child_requests.remove(request_key);
    }

    fn on_exited(&mut self, detail: String) {
        let mut out = Vec::new();
        self.items.cancel_running(None, &mut out);
        self.withdraw_approvals(&mut out);
        if let Some(turn) = self.turn.take() {
            out.extend(
                turn.steer
                    .into_iter()
                    .map(|(text, attachments, _)| DriverEvent::SteerRejected { text, attachments }),
            );
            out.push(DriverEvent::TurnEnded {
                stop: StopReason::Failed,
                failure: Some((SystemCode::AgentExited, detail.clone())),
                usage: Usage {
                    model_id: turn.model,
                    ..self.usage.complete()
                },
            });
        }
        out.push(DriverEvent::Exited { detail });
        self.emit_all(out);
        self.inner.remove(self.id);
        self.done = true;
    }

    fn shutdown(&mut self) {
        if self.done {
            return;
        }
        if self.inner.is_attached(self.id) {
            let server = self.server.clone();
            let thread_id = self.native_id.clone();
            let interrupt = self
                .turn
                .as_ref()
                .and_then(|t| t.native_id.clone())
                .map(|turn_id| wire::turn_interrupt_params(&thread_id, &turn_id));
            server.unroute(&thread_id);
            server.mark_closing(&thread_id);
            tokio::spawn(async move {
                if let Some(params) = interrupt {
                    let _ = server.request("turn/interrupt", params).await;
                }
                let _ = server
                    .request("thread/unsubscribe", wire::thread_id_params(&thread_id))
                    .await;
            });
        }
        self.inner.remove(self.id);
        self.done = true;
    }
}
