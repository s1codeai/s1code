use std::collections::{HashMap, HashSet, VecDeque};

use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, Question, SystemCode};
use s1_protocol::permission::Decision;
use s1_protocol::shell::is_compact_command;
use s1_protocol::task::InteractionMode;
use s1_provider::json::{owned_text_of, str_of, text_of};
use s1_provider::{ApprovalRequest, DriverEvent};
use serde_json::{Value, json};

use super::children::Children;
use super::cloud::files;
use super::cloud::history::{self, History};
use super::question::{self, Asks};
use super::tool::{self, Role};
use crate::protocol::{self, error_message};

pub(crate) const API_KEY: &str = "xai.api_key";
pub(crate) const CACHED_TOKEN: &str = "cached_token";
const AUTH_METHODS: [&str; 2] = [API_KEY, CACHED_TOKEN];
const SESSION_EDITS: &str = "allow-edits-session";
const UNAUTHORIZED: u64 = 401;
const TICKS_PER_NANO: u64 = 10;
const PLAN_CAPTURED: &str = "The client captured your proposed plan. Stop here and wait for the user's feedback or implementation request in a later turn.";

pub(crate) enum Signal {
    Frame(Value),
    Update(Value),
    Event(DriverEvent),
    Reply(Value),
    Permission {
        frame: Value,
        owner: Option<String>,
    },
    Question {
        id: Value,
        tool: Option<String>,
        owner: Option<String>,
        asks: Asks,
        questions: Vec<Question>,
    },
    Woken,
    Running,
    Settled(Value),
    Compaction(ItemStatus),
}

pub(crate) struct Extension {
    session: String,
    prompt: Option<String>,
    wake: Option<String>,
    hidden: HashSet<String>,
    background: HashMap<String, String>,
    children: Children,
    following: bool,
    history: Option<History>,
}

pub(crate) fn initialize_meta() -> Value {
    json!({"clientType": "extension"})
}

pub(crate) fn cancel_meta() -> Value {
    json!({"cancelTrigger": "ctrl_c"})
}

pub(crate) fn auth_method(hello: &Value) -> Option<&'static str> {
    let offered = hello["authMethods"].as_array()?;
    AUTH_METHODS
        .into_iter()
        .find(|id| offered.iter().any(|method| method["id"] == **id))
}

pub(crate) fn authenticate(method: &str) -> Value {
    json!({"methodId": method, "_meta": {"headless": true}})
}

pub(crate) fn interject(session: &str, text: &str, images: Vec<Value>) -> (&'static str, Value) {
    let mut params = json!({"sessionId": session, "text": text});
    if !images.is_empty() {
        params["content"] = Value::Array(images);
    }
    ("_x.ai/interject", params)
}

pub(crate) fn mode_request(session: &str, mode: InteractionMode) -> (&'static str, Value) {
    let id = match mode {
        InteractionMode::Default => "default",
        InteractionMode::Plan => "plan",
    };
    (
        "session/set_mode",
        json!({"sessionId": session, "modeId": id}),
    )
}

pub(crate) fn compacts(text: &str) -> bool {
    text.split_whitespace()
        .next()
        .is_some_and(is_compact_command)
}

pub(crate) fn interjected(reply: &Value) -> bool {
    reply["result"]["result"]["status"] == "queued"
}

pub(crate) fn failure(error: &Value) -> (SystemCode, String) {
    let data = &error["data"];
    let detail = text_of(data, "message")
        .or_else(|| data.as_str())
        .or_else(|| error_message(error))
        .unwrap_or("ACP request failed");
    let code = if data["http_status"].as_u64() == Some(UNAUTHORIZED) {
        SystemCode::AgentAuthRequired
    } else {
        SystemCode::AgentError
    };
    (code, detail.to_owned())
}

fn grants_session_edits(options: &Value) -> bool {
    options
        .as_array()
        .is_some_and(|options| options.iter().any(|it| it["optionId"] == SESSION_EDITS))
}

pub(crate) fn outcome(options: &Value, decision: Decision) -> Value {
    match decision {
        Decision::AllowSession if grants_session_edits(options) => {
            json!({"outcome": "selected", "optionId": SESSION_EDITS})
        }
        Decision::AllowSession | Decision::AllowOnce => {
            protocol::outcome(options, Decision::AllowOnce)
        }
        Decision::Deny => protocol::outcome(options, Decision::Deny),
    }
}

pub(crate) fn describe_approval(request: &mut ApprovalRequest, tool: &Value, options: &Value) {
    let covers_edits = grants_session_edits(options);
    request.offers_session = covers_edits;
    request.session_covers_kind = covers_edits;
    if request.action == ActionCode::Execute {
        request.command = owned_text_of(&tool["rawInput"], "command");
    }
}

fn approval(id: &Value, params: &Value) -> Value {
    let mut tool = tool::normalize(params["toolCall"].clone());
    tool["title"] = params["toolCall"]["title"].clone();
    json!({"id": id, "params": {"toolCall": tool, "options": params["options"]}})
}

fn usage(usage: &Value) -> Value {
    json!({
        "inputTokens": usage["inputTokens"],
        "outputTokens": usage["outputTokens"],
        "cachedReadTokens": usage["cachedReadTokens"],
        "cachedWriteTokens": usage["cacheCreationTokens"],
        "thoughtTokens": usage["reasoningTokens"],
        "costNanos": usage["costUsdTicks"].as_u64().map(|ticks| ticks / TICKS_PER_NANO),
    })
}

fn gauge(used: &Value, window: Option<u64>) -> Option<Signal> {
    let used = used.as_u64().filter(|used| *used > 0)?;
    Some(Signal::Update(json!({
        "sessionUpdate": "usage_update",
        "used": used,
        "size": window?,
    })))
}

fn unwrap_params(params: &Value) -> &Value {
    if params["method"].is_string() && params["params"].is_object() {
        &params["params"]
    } else {
        params
    }
}

fn plan_text(params: &Value) -> Option<String> {
    let text = text_of(params, "planContent")?.trim();
    let body = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---"))
        .map_or(text, |(_, body)| body.trim());
    (!body.is_empty()).then(|| body.to_owned())
}

fn opens_turn(update: &Value) -> bool {
    matches!(
        str_of(update, "sessionUpdate"),
        Some(
            "user_message_chunk"
                | "agent_message_chunk"
                | "agent_thought_chunk"
                | "tool_call"
                | "plan"
        )
    )
}

fn streams_text(update: &Value) -> bool {
    str_of(update, "sessionUpdate").is_some_and(|kind| kind.ends_with("_chunk"))
}

impl Extension {
    pub(crate) fn new(session: &str) -> Self {
        Self {
            session: session.to_owned(),
            prompt: None,
            wake: None,
            hidden: HashSet::new(),
            background: HashMap::new(),
            children: Children::default(),
            following: false,
            history: None,
        }
    }

    pub(super) fn of_cloud_agent(session: &str, history: History) -> Self {
        Self {
            history: Some(history),
            ..Self::new(session)
        }
    }

    pub(crate) fn in_cloud(&self) -> bool {
        self.history.is_some()
    }

    pub(super) fn begin_replay(&mut self) {
        if let Some(history) = &mut self.history {
            history.rewind();
        }
    }

    pub(crate) fn catch_up(&mut self, frames: &VecDeque<Value>) {
        if let Some(history) = &mut self.history {
            history.catch_up(frames);
        }
    }

    pub(crate) fn end_replay(&mut self) -> Option<Value> {
        self.history.as_mut()?.settle()
    }

    pub(crate) fn end_turn(&mut self) {
        if let Some(history) = &mut self.history {
            history.end_turn();
        }
    }

    pub(crate) fn moved(&mut self) -> Option<String> {
        self.history.as_mut()?.moved()
    }

    pub(crate) fn follow(&mut self) {
        self.following = true;
    }

    pub(crate) fn active(&self) -> bool {
        self.children.active()
    }

    pub(crate) fn backgrounded(&self, tool: &str) -> bool {
        self.background.values().any(|id| id == tool)
    }

    pub(crate) fn ends_with_turn(&self, tool: &str) -> bool {
        !self.backgrounded(tool) && !self.hidden.contains(tool)
    }

    pub(crate) fn cancel_children(&mut self) -> Vec<DriverEvent> {
        self.children.cancel()
    }

    pub(crate) fn read(&mut self, frame: Value, in_turn: bool, window: Option<u64>) -> Vec<Signal> {
        let Some(method) = str_of(&frame, "method") else {
            return self.response(frame, window);
        };
        let params = unwrap_params(&frame["params"]);
        match method.strip_prefix('_').unwrap_or(method) {
            "session/update" => self.update(params, in_turn, window),
            "session/request_permission" => {
                let owner = self.owner(params);
                vec![Signal::Permission {
                    frame: approval(&frame["id"], params),
                    owner,
                }]
            }
            "x.ai/ask_user_question" => self.ask(&frame["id"], params),
            "x.ai/exit_plan_mode" => self.plan(&frame["id"], params),
            "x.ai/session_notification"
            | "x.ai/session/update"
            | "x.ai/task_backgrounded"
            | "x.ai/task_completed" => self.notice(params, window),
            "x.ai/queue/changed" if self.in_cloud() => {
                let running = params["sessionId"] == self.session
                    && text_of(params, "runningPromptId").is_some();
                running.then_some(Signal::Running).into_iter().collect()
            }
            _ => vec![Signal::Frame(frame)],
        }
    }

    fn owner(&self, params: &Value) -> Option<String> {
        let session = str_of(&params["toolCall"]["_meta"], "x.ai/requestingSessionId")
            .or_else(|| str_of(params, "sessionId"))?;
        self.children.owner(session).map(str::to_owned)
    }

    fn response(&mut self, mut frame: Value, window: Option<u64>) -> Vec<Signal> {
        let meta = frame["result"]["_meta"].clone();
        let Some(prompt) = owned_text_of(&meta, "promptId") else {
            return vec![Signal::Frame(frame)];
        };
        self.prompt = Some(prompt);
        frame["result"]["usage"] = usage(&meta["usage"]);
        gauge(&meta["totalTokens"], window)
            .into_iter()
            .chain([Signal::Frame(frame)])
            .collect()
    }

    fn update(&mut self, params: &Value, in_turn: bool, window: Option<u64>) -> Vec<Signal> {
        let session = str_of(params, "sessionId").unwrap_or_default();
        let admitted;
        let mut signals = Vec::new();
        let update = match &mut self.history {
            Some(history) => {
                let Some(update) = history.admit(params) else {
                    return Vec::new();
                };
                signals.extend(files::returned(&update).into_iter().map(Signal::Event));
                admitted = update;
                &admitted
            }
            None => &params["update"],
        };
        if session != self.session {
            if !(history::replayed(params) && self.children.ended(session)) {
                let events = self.children.update(session, update.clone());
                signals.extend(events.into_iter().map(Signal::Event));
            }
            return signals;
        }
        if let Some(prompt) = str_of(&params["_meta"], "promptId")
            && self.prompt.as_deref() != Some(prompt)
            && (in_turn || opens_turn(update))
        {
            self.prompt = Some(prompt.to_owned());
            if !in_turn {
                self.wake = Some(prompt.to_owned());
                signals.push(Signal::Woken);
            }
        }
        if !streams_text(update) {
            signals.extend(gauge(&params["_meta"]["totalTokens"], window));
        }
        signals.extend(self.tool(update));
        signals
    }

    fn tool(&mut self, update: &Value) -> Option<Signal> {
        let Some(id) = str_of(update, "toolCallId") else {
            return Some(Signal::Update(update.clone()));
        };
        match tool::role(update) {
            Role::Hidden => {
                self.hidden.insert(id.to_owned());
            }
            Role::Subagent => return Some(Signal::Event(self.children.call(id, update))),
            Role::Plain if self.children.launches(id) => {
                return Some(Signal::Event(self.children.call(id, update)));
            }
            Role::Plain => {}
        }
        if self.hidden.contains(id) {
            return None;
        }
        let mut update = update.clone();
        if tool::starts_background_task(&update) {
            if self.in_cloud() {
                update["rawOutput"].take();
            } else if let Some(task) = str_of(&update["rawOutput"], "task_id") {
                self.background.insert(task.to_owned(), id.to_owned());
            }
        }
        Some(Signal::Update(tool::normalize(update)))
    }

    fn ask(&self, id: &Value, params: &Value) -> Vec<Signal> {
        let Some((asks, questions)) = question::parse(params) else {
            return vec![Signal::Reply(
                json!({"id": id, "result": question::cancelled()}),
            )];
        };
        vec![Signal::Question {
            id: id.clone(),
            tool: owned_text_of(params, "toolCallId"),
            owner: self.owner(params),
            asks,
            questions,
        }]
    }

    fn plan(&mut self, id: &Value, params: &Value) -> Vec<Signal> {
        let owner = self.owner(params);
        let key = text_of(params, "toolCallId").unwrap_or("plan");
        self.hidden.insert(key.to_owned());
        let shown = plan_text(params).map(|text| {
            let row =
                DriverEvent::tool(key, ItemStatus::Completed, ItemBody::ProposedPlan { text });
            Signal::Event(match &owner {
                Some(owner) => DriverEvent::subagent(owner, row),
                None => row,
            })
        });
        let reply = json!({
            "id": id,
            "result": {"outcome": "cancelled", "feedback": PLAN_CAPTURED},
        });
        shown.into_iter().chain([Signal::Reply(reply)]).collect()
    }

    fn notice(&mut self, params: &Value, window: Option<u64>) -> Vec<Signal> {
        let update = &params["update"];
        let ours = params["sessionId"] == self.session;
        let events = |events: Vec<DriverEvent>| events.into_iter().map(Signal::Event).collect();
        match str_of(update, "sessionUpdate") {
            Some("subagent_spawned") if self.already_shown(params) => Vec::new(),
            Some("subagent_spawned") => events(self.children.spawned(update)),
            Some("subagent_finished") => {
                events(self.children.finished(update).into_iter().collect())
            }
            Some("turn_completed") if ours => self.settled(update).into_iter().collect(),
            Some("auto_compact_started") if ours => {
                vec![Signal::Compaction(ItemStatus::Running)]
            }
            Some("auto_compact_failed") if ours => vec![Signal::Compaction(ItemStatus::Failed)],
            Some("auto_compact_cancelled") if ours => {
                vec![Signal::Compaction(ItemStatus::Cancelled)]
            }
            Some("auto_compact_completed") if ours => {
                std::iter::once(Signal::Compaction(ItemStatus::Completed))
                    .chain(gauge(&update["tokens_after"], window))
                    .collect()
            }
            Some("task_backgrounded") if ours && !self.in_cloud() => {
                if let Some(task) = owned_text_of(update, "task_id")
                    && let Some(tool) = owned_text_of(update, "tool_call_id")
                {
                    self.background.insert(task, tool);
                }
                Vec::new()
            }
            Some("task_completed") if ours => self
                .task_completed(&update["task_snapshot"])
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    fn already_shown(&self, params: &Value) -> bool {
        let known = || {
            text_of(&params["update"], "child_session_id")
                .is_some_and(|child| self.children.owner(child).is_some())
        };
        history::replayed(params)
            && self
                .history
                .as_ref()
                .is_some_and(|history| !history.caught_up() || known())
    }

    fn settled(&mut self, update: &Value) -> Option<Signal> {
        let prompt = str_of(update, "prompt_id")?;
        if !self.following && self.wake.as_deref() != Some(prompt) {
            return None;
        }
        self.following = false;
        self.wake = None;
        let mut result = json!({
            "stopReason": update["stop_reason"],
            "usage": usage(&update["usage"]),
        });
        if update["error"].is_object() {
            result["error"] = update["error"].clone();
        }
        Some(Signal::Settled(result))
    }

    fn task_completed(&mut self, task: &Value) -> Option<Signal> {
        let tool = self.background.remove(str_of(task, "task_id")?)?;
        let stopped = task["explicitly_killed"] == true || task["exit_code"].is_null();
        Some(Signal::Update(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": tool,
            "status": if stopped { "cancelled" } else { "completed" },
            "rawOutput": {"output": tool::text(&task["output"]), "exitCode": task["exit_code"]},
        })))
    }
}
