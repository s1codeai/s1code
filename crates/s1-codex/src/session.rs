use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{Question, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::shell::is_compact_command;
use s1_protocol::task::InteractionMode;
use s1_provider::json::str_of;
use s1_provider::{DriverCommand, DriverEvent, EventSink, Prompt, SessionConfig};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::approval::{self, ActiveTurn, Context, Pending, Plan};
use crate::ask;
use crate::normalize::{Approval, Items};
use crate::pool::{Activity, Pool};
use crate::rpc::{AppServer, Route};
use crate::usage;
use crate::usage::TurnUsage;
use crate::wire;

mod background;
mod children;
mod launch;
mod retry;

use children::Child;
use launch::{Launch, LaunchTask};
use retry::Failure;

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

#[derive(Clone, Copy, Debug)]
pub enum Timer {
    QueuedStart,
    StopConfirm,
    RetryBudget(u64),
    CapacityRetry,
}

pub struct Parts {
    pub id: u64,
    pub pool: Arc<Pool>,
    pub config: SessionConfig,
    pub server: Arc<AppServer>,
    pub native_id: String,
    pub model: Option<String>,
    pub input_tx: Route,
    pub input_rx: mpsc::UnboundedReceiver<Input>,
    pub commands: mpsc::UnboundedReceiver<DriverCommand>,
    pub events: EventSink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Policy {
    mode: PermissionMode,
    interaction: InteractionMode,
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
    steer: Vec<Steer>,
}

struct Steer {
    prompt: Prompt,
    input: Vec<Value>,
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
    pool: Arc<Pool>,
    config: SessionConfig,
    cwd: String,
    server: Arc<AppServer>,
    native_id: String,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    policy: Policy,
    input_tx: Route,
    events: EventSink,
    items: Items,
    published: Vec<s1_provider::BackgroundTask>,
    usage: TurnUsage,
    approvals: HashMap<String, Pending>,
    questions: HashMap<String, Value>,
    asked: HashMap<String, Vec<Question>>,
    turn: Option<Turn>,
    finished: HashSet<String>,
    children: HashMap<String, Child>,
    child_requests: HashMap<String, String>,
    generation: u64,
    activity: Activity,
    done: bool,
}

pub fn spawn(parts: Parts) {
    let Parts {
        id,
        pool,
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
        pool,
        cwd: config.cwd.to_string_lossy().into_owned(),
        items: Items::new(config.cwd.clone()),
        published: Vec::new(),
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
        asked: HashMap::new(),
        turn: None,
        finished: HashSet::new(),
        children: HashMap::new(),
        child_requests: HashMap::new(),
        generation: 0,
        activity: Activity::default(),
        done: false,
    };
    tokio::spawn(session.run(input_rx, commands));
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
                    Some(input) => self.handle(input).await,
                    None => break,
                },
                command = commands.recv(), if commands_open => match command {
                    Some(command) => self.on_command(command).await,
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
        let activity = Activity {
            busy: self.turn.is_some() || !self.approvals.is_empty() || !self.questions.is_empty(),
            pinned: self.items.has_running() || self.children.values().any(Child::active),
        };
        if activity != self.activity {
            self.activity = activity;
            self.pool.set_activity(self.id, activity);
        }
    }

    fn emit_all(&self, events: Vec<DriverEvent>) {
        for event in events {
            self.events.emit(event);
        }
    }

    async fn handle(&mut self, input: Input) {
        match input {
            Input::Notification { method, params } => self.on_notification(&method, &params).await,
            Input::Request { id, method, params } => self.on_request(id, &method, &params),
            Input::Exited { detail } => self.on_exited(detail),
            Input::Released => self.release_items(),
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

    async fn on_command(&mut self, command: DriverCommand) {
        match command {
            DriverCommand::Prompt(prompt) => self.on_prompt(prompt),
            DriverCommand::Interrupt => {
                self.interrupt_children();
                if self.turn.is_none() && !self.published.is_empty() {
                    self.stop_terminals().await;
                } else {
                    self.on_interrupt();
                }
            }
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

    fn on_prompt(&mut self, prompt: Prompt) {
        let input = wire::user_input(&prompt);
        if let Some(turn) = self.turn.as_mut() {
            if turn.interrupting || is_compact_command(&prompt.text) {
                return self.events.steer_rejected(prompt);
            }
            match input {
                Ok(input) if !input.is_empty() => {
                    turn.steer.push(Steer { prompt, input });
                    self.flush_steer();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!("codex steer rejected: {error}");
                    self.events.steer_rejected(prompt);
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
        let attached = self.pool.begin_turn(self.id);
        self.activity.busy = true;
        self.turn = Some(Turn::new(
            self.generation,
            self.policy,
            self.model.clone(),
            prompt.text,
        ));
        self.launch(input, attached);
    }

    fn fail_turn(&self, detail: String) {
        self.events.emit(DriverEvent::TurnEnded {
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
            pool: self.pool.clone(),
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
            for steer in inputs {
                let params = wire::turn_steer_params(&thread_id, &turn_id, &steer.input);
                if let Err(error) = server.request("turn/steer", params).await {
                    tracing::warn!(%error, "codex turn/steer failed");
                    events.steer_rejected(steer.prompt);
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
                self.events.emit(DriverEvent::TurnCursor {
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
                let Some(turn_id) = wire::id_in(&result, "turn") else {
                    self.end_turn(
                        StopReason::Failed,
                        Some((
                            SystemCode::AgentError,
                            "Codex returned a turn/start response without a turn id.".into(),
                        )),
                    );
                    return;
                };
                let started = result
                    .get("turn")
                    .and_then(|turn| turn.get("startedAt"))
                    .is_some_and(|s| !s.is_null());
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
        for process_id in self.items.running_processes(Some(&turn_id)) {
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
                let attached = self.pool.is_attached(self.id);
                self.launch(Vec::new(), attached);
            }
        }
    }

    async fn on_notification(&mut self, method: &str, params: &Value) {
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
        if matches!(method, "item/started" | "item/completed")
            && let Some((key, questions)) = ask::async_questions(&params["item"])
        {
            if method == "item/completed" && self.turn.is_some() && !self.asked.contains_key(&key) {
                self.asked.insert(key.clone(), questions.clone());
                self.events.emit(DriverEvent::Question {
                    request_key: key,
                    tool_key: None,
                    questions,
                });
            }
            return;
        }
        let mut out = Vec::new();
        self.items.on_notification(method, params, &mut out);
        for spawn in Items::spawned(method, params) {
            self.adopt(spawn, &mut out);
        }
        self.emit_all(out);
        if method == "item/completed" {
            self.settle_pending_child(&params["item"]);
        }
        match method {
            "turn/started" => {
                if let Some(turn_id) = wire::id_in(params, "turn") {
                    self.register_native(turn_id, true);
                    self.flush_steer();
                    self.maybe_send_interrupt();
                }
            }
            "turn/completed" => self.on_turn_completed(params).await,
            "item/started" | "item/completed"
                if str_of(params, "turnId").is_some_and(|id| self.finished.contains(id)) =>
            {
                self.publish_background()
            }
            "error" => self.on_error(params),
            "thread/tokenUsage/updated" => {
                if let (Some(turn_id), Some(token_usage)) = (
                    params.get("turnId").and_then(Value::as_str),
                    params.get("tokenUsage"),
                ) {
                    self.usage.update(turn_id, token_usage);
                    if let Some(report) = crate::usage::context_report(token_usage) {
                        self.events.emit(DriverEvent::Context(report));
                    }
                }
            }
            wire::RATE_LIMITS_UPDATED => {
                if let Some(limits) = params.get("rateLimits").and_then(|snapshot| {
                    usage::usage_limits(snapshot, s1_protocol::model::now_ms())
                }) {
                    self.events.emit(DriverEvent::Limits(limits));
                }
            }
            "serverRequest/resolved" => {
                if let Some(id) = params.get("requestId") {
                    self.on_resolved(&approval::id_key(id));
                }
            }
            "thread/closed" => {
                self.pool.detach(self.id);
                self.release_items();
            }
            _ => {}
        }
    }

    fn items_of(&mut self, child: Option<&str>) -> Option<&mut Items> {
        match child {
            Some(thread) => self.children.get_mut(thread).map(|child| &mut child.items),
            None => Some(&mut self.items),
        }
    }

    fn emit_for(&self, child: Option<&str>, events: Vec<DriverEvent>) {
        let key = child
            .and_then(|thread| self.children.get(thread))
            .map(|child| child.key.as_str());
        for event in events {
            self.events.emit(match key {
                Some(key) => DriverEvent::subagent(key, event),
                None => event,
            });
        }
    }

    fn apply_plan(&mut self, plan: Plan, id: Value, params: &Value, child: Option<&str>) {
        let mut out = Vec::new();
        match plan {
            Plan::Reply(result) => self.server.respond(&id, result),
            Plan::Error { code, message } => self.server.respond_error(&id, code, &message),
            Plan::Ask(ask) => {
                let approval::Ask { pending, request } = *ask;
                if let (Some(item_id), Some(items)) = (&pending.item_id, self.items_of(child)) {
                    items.set_approval(item_id, Approval::Awaited, &mut out);
                }
                self.claim_request(&request.request_key, child);
                self.approvals.insert(request.request_key.clone(), pending);
                out.push(DriverEvent::Approval(request));
            }
            Plan::Question {
                request_key,
                questions,
            } => {
                self.questions.insert(request_key.clone(), id);
                self.claim_request(&request_key, child);
                out.push(DriverEvent::Question {
                    request_key,
                    tool_key: str_of(params, "itemId").map(str::to_owned),
                    questions,
                });
            }
        }
        self.emit_for(child, out);
    }

    fn claim_request(&mut self, request_key: &str, child: Option<&str>) {
        if let Some(thread) = child {
            self.child_requests
                .insert(request_key.to_owned(), thread.to_owned());
        }
    }

    fn settle_pending(&mut self, request_key: &str, item_id: Option<&str>, approved: bool) {
        let thread = self.child_requests.get(request_key).cloned();
        let mut out = Vec::new();
        if let (Some(item_id), Some(items)) = (item_id, self.items_of(thread.as_deref())) {
            let approval = if approved {
                Approval::Granted
            } else {
                Approval::Dropped
            };
            items.set_approval(item_id, approval, &mut out);
        }
        self.emit_for(thread.as_deref(), out);
    }

    fn withdrawn(&mut self, request_key: &str, event: DriverEvent) {
        let thread = self.child_requests.get(request_key).cloned();
        self.emit_for(thread.as_deref(), vec![event]);
    }

    async fn on_turn_completed(&mut self, params: &Value) {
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
            Some("completed") if !turn.interrupting => {
                if self.items.has_running() {
                    self.reconcile_terminals().await;
                }
                self.end_turn(StopReason::EndTurn, None);
            }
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

    fn withdraw_approvals(&mut self, child: Option<&str>, out: &mut Vec<DriverEvent>) {
        let mut keys: Vec<_> = self
            .questions
            .keys()
            .chain(self.approvals.keys())
            .filter(|key| self.child_requests.get(*key).map(String::as_str) == child)
            .cloned()
            .collect();
        keys.sort();
        for key in keys {
            self.child_requests.remove(&key);
            if self.questions.remove(&key).is_some() {
                out.push(DriverEvent::QuestionWithdrawn { request_key: key });
            } else if let Some(pending) = self.approvals.remove(&key) {
                if let (Some(item_id), Some(items)) = (&pending.item_id, self.items_of(child)) {
                    items.set_approval(item_id, Approval::Dropped, out);
                }
                out.push(DriverEvent::ApprovalWithdrawn { request_key: key });
            }
        }
    }

    fn close_turn(
        &mut self,
        turn: Turn,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        out: &mut Vec<DriverEvent>,
    ) {
        out.extend(
            turn.steer
                .into_iter()
                .map(|steer| DriverEvent::SteerRejected(steer.prompt)),
        );
        out.push(DriverEvent::TurnEnded {
            stop,
            failure,
            usage: Usage {
                model_id: turn.model,
                ..self.usage.complete()
            },
        });
    }

    fn end_turn(&mut self, stop: StopReason, failure: Option<(SystemCode, String)>) {
        let Some(turn) = self.turn.take() else {
            return;
        };
        self.asked.clear();
        if let Some(turn_id) = &turn.native_id {
            self.finished.insert(turn_id.clone());
        }
        let mut out = Vec::new();
        if matches!(stop, StopReason::Cancelled | StopReason::Failed)
            && let Some(turn_id) = turn.native_id.as_deref()
        {
            self.items.cancel_running(Some(turn_id), &mut out);
        }
        self.withdraw_approvals(None, &mut out);
        self.publish_background();
        self.close_turn(turn, stop, failure, &mut out);
        self.items.prune();
        self.emit_all(out);
    }

    fn on_request(&mut self, id: Value, method: &str, params: &Value) {
        if let Some(thread) = str_of(params, "threadId")
            .filter(|thread| self.children.contains_key(*thread))
            .map(str::to_owned)
        {
            return self.on_child_request(&thread, id, method, params);
        }
        let turn = self.turn.as_ref().map(|t| ActiveTurn {
            mode: t.policy.mode,
            native_id: t.native_id.as_deref(),
        });
        let ctx = Context {
            turn,
            cwd: &self.config.cwd,
            items: &self.items,
        };
        let plan = approval::plan(&id, method, params, &ctx);
        self.apply_plan(plan, id, params, None);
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
        if let Some(questions) = self.asked.remove(request_key)
            && let Some(text) = ask::reply(&questions, answers)
            && self.turn.is_some()
        {
            self.on_prompt(Prompt {
                text,
                ..Prompt::default()
            });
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
        self.withdraw_approvals(None, &mut out);
        self.asked.clear();
        if let Some(turn) = self.turn.take() {
            let failure = Some((SystemCode::AgentExited, detail.clone()));
            self.close_turn(turn, StopReason::Failed, failure, &mut out);
        }
        out.push(DriverEvent::Exited { detail });
        self.emit_all(out);
        self.pool.remove(self.id);
        self.done = true;
    }

    fn shutdown(&mut self) {
        if self.done {
            return;
        }
        self.release_items();
        if self.pool.is_attached(self.id) {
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
        self.pool.remove(self.id);
        self.done = true;
    }
}
