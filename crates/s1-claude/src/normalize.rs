use crate::attachments::Content;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, SystemCode};
use s1_provider::DriverEvent;
use s1_provider::HeadTail;
use serde_json::Value;

use crate::tools::{
    TASK_TOOL_NAMES, TaskList, ToolOutcome, ToolView, apply_task_tool, normalized_tool_name,
    read_task_store, task_entries, todo_entries, tool_result_text, write_creates_file,
};
use crate::wire::CONVERSATION_NOT_FOUND;

pub const USAGE_LIMIT_TEXT: &str =
    "Claude usage limit reached. Send the message again once the limit resets.";
const CONTEXT_WINDOW_FULL_ERROR: &str = "Claude stopped: the prompt exceeds the model's context window. Run /compact or start a new thread.";

pub fn signed_out_message(config_dir: Option<&str>, cwd: &Path) -> String {
    let configuration = match config_dir {
        Some(dir) => format!(
            " from {}, with CLAUDE_CONFIG_DIR set to {}",
            quote_path(&cwd.display().to_string()),
            quote_path(dir)
        ),
        None => String::new(),
    };
    format!(
        "Claude could not authenticate. For subscription login, run `claude auth login` on this environment's machine{configuration}, then start a new thread. For API-key authentication, check this instance's configured credentials."
    )
}

fn quote_path(path: &str) -> String {
    serde_json::to_string(path).unwrap_or_else(|_| path.to_owned())
}

pub fn writes_updates_as_thinking(model: &str) -> bool {
    let mut rest = model;
    while let Some(start) = rest.find("claude-") {
        let after = &rest[start + "claude-".len()..];
        let family_len = after.chars().take_while(|c| c.is_ascii_lowercase()).count();
        if family_len > 0 && after[family_len..].starts_with('-') {
            let tail = &after[family_len + 1..];
            let major: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !major.is_empty() {
                let minor: String = tail[major.len()..]
                    .strip_prefix('-')
                    .map(|m| m.chars().take_while(|c| c.is_ascii_digit()).collect())
                    .unwrap_or_default();
                let major: u64 = major.parse().unwrap_or(0);
                let minor: u64 = if (1..=2).contains(&minor.len()) {
                    minor.parse().unwrap_or(0)
                } else {
                    0
                };
                return major > 5 || (major == 5 && minor >= 1);
            }
        }
        rest = after;
    }
    false
}

#[derive(Debug, Default)]
pub struct TaskState {
    pub known: bool,
    pub list: Option<TaskList>,
    pub store: Option<PathBuf>,
}

pub struct Ctx<'a> {
    pub cwd: &'a Path,
    pub tasks: &'a mut TaskState,
    pub signed_out: &'a str,
}

#[derive(Debug)]
struct Block {
    channel: DeltaChannel,
    text: String,
    done: bool,
}

#[derive(Debug, Clone)]
struct LastThinking {
    message_id: String,
    key: String,
    text: String,
    follows_thinking: bool,
}

#[derive(Debug)]
pub struct ToolTrack {
    pub name: String,
    pub input: Value,
    pub status: ItemStatus,
    pub creates: bool,
    pub started: Instant,
    pub live: Option<HeadTail>,
}

#[derive(Debug, Default)]
pub struct FrameEffects {
    pub start_tail: Option<TailRequest>,
    pub stop_tails: Vec<String>,
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TailRequest {
    pub tool_key: String,
    pub session_id: String,
    pub task_id: String,
}

#[derive(Debug, Default)]
pub struct Turn {
    pub prompt: Content,
    last_assistant: Option<String>,
    pub interrupted: bool,
    pub steered: bool,
    pub pending_steers: HashSet<String>,
    emitted_text: bool,
    auth_failure: Option<String>,
    rejected_rate_limit: bool,
    assistant_rate_limited: bool,
    stream_blocks: HashMap<u64, String>,
    stream_message: Option<String>,
    stream_counters: HashMap<(String, bool), usize>,
    snapshot_counters: HashMap<(String, bool), usize>,
    blocks: HashMap<String, Block>,
    snapshots: HashSet<String>,
    emitted_items: HashSet<String>,
    last_thinking: Option<LastThinking>,
    tools: HashMap<String, ToolTrack>,
    tool_order: Vec<String>,
    plan_tools: HashSet<String>,
    context_tokens: Option<u64>,
    model: Option<String>,
    sidechain: bool,
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn is_top_level(frame: &Value) -> bool {
    frame.get("parent_tool_use_id").is_none_or(Value::is_null)
}

fn non_execution_kind<'a>(frame: &'a Value, id: &str) -> Option<&'a str> {
    frame
        .get("tool_result_meta")
        .and_then(Value::as_array)
        .and_then(|meta| meta.iter().find(|m| str_field(m, "id") == Some(id)))
        .and_then(|m| str_field(m, "non_execution_kind"))
}

pub fn tool_result_status(frame: &Value, result: &Value, interrupted: bool) -> ItemStatus {
    let id = str_field(result, "tool_use_id").unwrap_or_default();
    let is_error = result.get("is_error").and_then(Value::as_bool) == Some(true);
    match non_execution_kind(frame, id) {
        Some("cancelled" | "interrupted") => ItemStatus::Cancelled,
        Some("user-rejected") if is_error && interrupted => ItemStatus::Cancelled,
        _ if is_error => ItemStatus::Failed,
        _ => ItemStatus::Completed,
    }
}

pub fn conversation_missing(frame: &Value) -> Option<String> {
    if str_field(frame, "type") != Some("result") || str_field(frame, "subtype") == Some("success")
    {
        return None;
    }
    frame
        .get("errors")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|e| e.starts_with(CONVERSATION_NOT_FOUND))
        .map(str::to_owned)
}

pub fn usage_from_result(frame: &Value) -> Usage {
    let usage = frame.get("usage");
    let field = |key: &str| usage.and_then(|u| u.get(key)).and_then(Value::as_u64);
    let input = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .filter_map(|k| field(k))
    .reduce(|a, b| a + b);
    let models = frame.get("modelUsage").and_then(Value::as_object);
    let single_model = models.is_none_or(|models| models.len() <= 1);
    Usage {
        input_tokens: input,
        output_tokens: field("output_tokens"),
        model_id: models
            .filter(|models| models.len() == 1)
            .and_then(|models| models.keys().next().cloned()),
        cache_read_tokens: input
            .filter(|_| single_model)
            .map(|_| field("cache_read_input_tokens").unwrap_or(0)),
        cache_write_tokens: input
            .filter(|_| single_model)
            .map(|_| field("cache_creation_input_tokens").unwrap_or(0)),
        cache_write_1h_tokens: usage
            .and_then(|u| u.pointer("/cache_creation/ephemeral_1h_input_tokens"))
            .and_then(Value::as_u64),
        reported_cost_nanos: frame
            .get("total_cost_usd")
            .and_then(Value::as_f64)
            .filter(|usd| usd.is_finite() && (0.0..=(i64::MAX as f64 / 1e9)).contains(usd))
            .map(|usd| (usd * 1e9).round() as u64),
        ..Usage::default()
    }
}

fn request_context(usage: Option<&Value>) -> Option<u64> {
    let usage = usage?;
    let total: u64 = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .filter_map(|k| usage.get(*k).and_then(Value::as_u64))
    .sum();
    (total > 0).then_some(total)
}

fn context_window(frame: &Value, model: Option<&str>) -> Option<u64> {
    let entries = frame.get("modelUsage")?.as_object()?;
    let window = |v: &Value| {
        v.get("contextWindow")
            .and_then(Value::as_u64)
            .filter(|w| *w > 0)
    };
    if let Some(model) = model.filter(|m| !m.is_empty()) {
        if let Some(w) = entries.get(model).and_then(window) {
            return Some(w);
        }
        if let Some(w) = entries
            .iter()
            .filter(|(k, _)| k.starts_with(model) || model.starts_with(k.as_str()))
            .find_map(|(_, v)| window(v))
        {
            return Some(w);
        }
    }
    entries.values().filter_map(window).max()
}

fn terminal_result_error(reason: Option<&str>, hint: Option<&str>) -> Option<String> {
    let text = match reason? {
        "api_error" => {
            return Some(
                hint.unwrap_or("Claude gave up after repeated API errors.")
                    .to_owned(),
            );
        }
        "malformed_tool_use_exhausted" => "Claude gave up after repeated malformed tool calls.",
        "budget_exhausted" => "Claude stopped: the turn's token budget was exhausted.",
        "structured_output_retry_exhausted" => {
            "Claude could not produce the requested structured output."
        }
        "tool_deferred_unavailable" => {
            "Claude could not resume a deferred tool call: the tool is no longer available."
        }
        "turn_setup_failed" => "Claude could not start the turn.",
        "blocking_limit" => return Some(hint.unwrap_or(CONTEXT_WINDOW_FULL_ERROR).to_owned()),
        "rapid_refill_breaker" => {
            "Claude stopped: the context refilled too quickly after compaction."
        }
        "prompt_too_long" => CONTEXT_WINDOW_FULL_ERROR,
        "image_error" => "Claude stopped: an image in the conversation could not be processed.",
        "model_error" => "Claude stopped: the model returned an error.",
        _ => return None,
    };
    Some(text.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalStatus {
    Completed,
    Interrupted,
    Cancelled,
    Failed,
}

fn api_error_status(frame: &Value) -> Option<u64> {
    frame.get("api_error_status").and_then(Value::as_u64)
}

fn is_success(frame: &Value) -> bool {
    str_field(frame, "subtype") == Some("success")
}

fn is_error_flag(frame: &Value) -> bool {
    frame.get("is_error").and_then(Value::as_bool) == Some(true)
}

fn result_errors(frame: &Value) -> Vec<&str> {
    frame
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| errors.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

pub fn terminal_status(frame: &Value, hint: Option<&str>) -> TerminalStatus {
    let reason = str_field(frame, "terminal_reason");
    if matches!(reason, Some("aborted_tools" | "aborted_streaming")) {
        return TerminalStatus::Interrupted;
    }
    if is_success(frame) {
        let status = api_error_status(frame);
        return if status == Some(529)
            || status == Some(429)
            || terminal_result_error(reason, hint).is_some()
            || (is_error_flag(frame) && hint.is_some())
        {
            TerminalStatus::Failed
        } else {
            TerminalStatus::Completed
        };
    }
    let text = result_errors(frame).join("\n").to_lowercase();
    if text.contains("interrupt") {
        TerminalStatus::Interrupted
    } else if text.contains("cancel") {
        TerminalStatus::Cancelled
    } else {
        TerminalStatus::Failed
    }
}

pub fn failure_message(frame: &Value, hint: Option<&str>) -> Option<String> {
    let success = is_success(frame);
    let is_error = is_error_flag(frame);
    let errors = result_errors(frame);
    let listed = if success && !is_error {
        None
    } else {
        errors
            .iter()
            .find(|e| !e.starts_with("[ede_diagnostic]"))
            .map(|e| (*e).to_owned())
    };
    let result_text = str_field(frame, "result").unwrap_or_default();
    let reason = str_field(frame, "terminal_reason");
    let api_error_message =
        (success && reason == Some("api_error") && result_text.trim().starts_with("API Error:"))
            .then(|| result_text.chars().take(500).collect::<String>());
    let status = api_error_status(frame);
    let structured = if success && status == Some(529) {
        Some("Claude API is overloaded (529). Try again shortly.".to_owned())
    } else if success && status == Some(429) {
        Some("Claude API rate limit reached. Try again later.".to_owned())
    } else {
        terminal_result_error(reason, hint.or(api_error_message.as_deref()))
    };
    if !success {
        return Some(listed.or(structured).unwrap_or_else(|| errors.join("\n")));
    }
    if !is_error && structured.is_none() {
        return None;
    }
    Some(
        listed
            .or(structured)
            .or_else(|| hint.map(str::to_owned))
            .unwrap_or_else(|| result_text.to_owned()),
    )
}

pub fn echoed_prompt_uuids(frame: &Value) -> Vec<String> {
    if let Some(uuids) = frame.get("user_message_uuids").and_then(Value::as_array) {
        return uuids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    str_field(frame, "user_message_uuid")
        .map(|u| vec![u.to_owned()])
        .unwrap_or_default()
}

impl Turn {
    pub fn new(prompt: Content) -> Self {
        Self {
            prompt,
            ..Self::default()
        }
    }

    pub fn sidechain() -> Self {
        Self {
            sidechain: true,
            ..Self::default()
        }
    }

    fn accepts(&self, frame: &Value) -> bool {
        self.sidechain || is_top_level(frame)
    }

    pub fn emitted_text(&self) -> bool {
        self.emitted_text
    }

    pub fn has_tool(&self, key: &str) -> bool {
        self.tools.contains_key(key) || self.plan_tools.contains(key)
    }

    pub fn tool_status(&self, key: &str) -> Option<ItemStatus> {
        self.tools.get(key).map(|t| t.status)
    }

    fn block_mut(&mut self, key: &str, channel: DeltaChannel) -> &mut Block {
        self.blocks.entry(key.to_owned()).or_insert(Block {
            channel,
            text: String::new(),
            done: false,
        })
    }

    fn append(
        &mut self,
        key: &str,
        channel: DeltaChannel,
        delta: &str,
        out: &mut Vec<DriverEvent>,
    ) {
        if delta.is_empty() {
            return;
        }
        let block = self.block_mut(key, channel);
        if block.done {
            return;
        }
        block.text.push_str(delta);
        out.push(DriverEvent::Text {
            key: key.to_owned(),
            channel,
            delta: delta.to_owned(),
        });
    }

    fn complete(
        &mut self,
        key: &str,
        final_text: Option<&str>,
        out: &mut Vec<DriverEvent>,
    ) -> String {
        let Some(block) = self.blocks.get_mut(key) else {
            return String::new();
        };
        if block.done {
            return block.text.clone();
        }
        if let Some(text) = final_text.filter(|t| !t.is_empty()) {
            block.text = text.to_owned();
        }
        block.done = true;
        let text = block.text.clone();
        let channel = block.channel;
        if !text.is_empty() {
            if channel == DeltaChannel::Message {
                self.emitted_text = true;
            }
            out.push(DriverEvent::TextDone {
                key: key.to_owned(),
                channel,
                text: Some(text.clone()),
            });
        }
        text
    }

    pub(crate) fn emit_whole(&mut self, key: &str, text: &str, out: &mut Vec<DriverEvent>) {
        if text.is_empty() || !self.emitted_items.insert(key.to_owned()) {
            return;
        }
        self.emitted_text = true;
        out.push(DriverEvent::Text {
            key: key.to_owned(),
            channel: DeltaChannel::Message,
            delta: text.to_owned(),
        });
        out.push(DriverEvent::TextDone {
            key: key.to_owned(),
            channel: DeltaChannel::Message,
            text: Some(text.to_owned()),
        });
    }

    fn next_index(
        counters: &mut HashMap<(String, bool), usize>,
        message: &str,
        thinking: bool,
    ) -> usize {
        let slot = counters.entry((message.to_owned(), thinking)).or_insert(0);
        let index = *slot;
        *slot += 1;
        index
    }

    pub fn on_stream_event(&mut self, frame: &Value, out: &mut Vec<DriverEvent>) {
        if !self.accepts(frame) {
            return;
        }
        let Some(event) = frame.get("event") else {
            return;
        };
        let index = event.get("index").and_then(Value::as_u64);
        match str_field(event, "type") {
            Some("message_start") => {
                let message = event.get("message");
                if let Some(tokens) = request_context(message.and_then(|m| m.get("usage"))) {
                    self.context_tokens = Some(tokens);
                }
                self.stream_message = message.and_then(|m| str_field(m, "id")).map(str::to_owned);
                self.stream_blocks.clear();
            }
            Some("content_block_start") => {
                let (Some(index), Some(message), Some(block)) = (
                    index,
                    self.stream_message.clone(),
                    event.get("content_block"),
                ) else {
                    return;
                };
                let (thinking, channel, field) = match str_field(block, "type") {
                    Some("thinking") => (true, DeltaChannel::Thought, "thinking"),
                    Some("text") => (false, DeltaChannel::Message, "text"),
                    _ => return,
                };
                let n = Self::next_index(&mut self.stream_counters, &message, thinking);
                let kind = if thinking { "thinking" } else { "text" };
                let key = format!("{message}:{kind}:{n}");
                self.stream_blocks.insert(index, key.clone());
                self.block_mut(&key, channel);
                let initial = str_field(block, field).unwrap_or_default().to_owned();
                self.append(&key, channel, &initial, out);
            }
            Some("content_block_delta") => {
                let (Some(index), Some(delta)) = (index, event.get("delta")) else {
                    return;
                };
                let (channel, field) = match str_field(delta, "type") {
                    Some("thinking_delta") => (DeltaChannel::Thought, "thinking"),
                    Some("text_delta") => (DeltaChannel::Message, "text"),
                    _ => return,
                };
                let Some(key) = self.stream_blocks.get(&index).cloned() else {
                    return;
                };
                if self.blocks.get(&key).map(|b| b.channel) != Some(channel) {
                    return;
                }
                let text = str_field(delta, field).unwrap_or_default().to_owned();
                self.append(&key, channel, &text, out);
            }
            Some("content_block_stop") => {
                if let Some(key) = index.and_then(|i| self.stream_blocks.remove(&i)) {
                    self.complete(&key, None, out);
                }
            }
            _ => {}
        }
    }

    pub fn on_assistant(&mut self, frame: &Value, ctx: &mut Ctx, out: &mut Vec<DriverEvent>) {
        if !self.accepts(frame) {
            return;
        }
        let Some(message) = frame.get("message") else {
            return;
        };
        let message_id = str_field(message, "id").unwrap_or_default().to_owned();
        let model = str_field(message, "model").unwrap_or_default().to_owned();
        if !model.is_empty() && model != "<synthetic>" {
            self.model = Some(model.clone());
        }
        if let Some(tokens) = request_context(message.get("usage")) {
            self.context_tokens = Some(tokens);
        }
        let uuid = str_field(frame, "uuid").unwrap_or_default().to_owned();
        if !uuid.is_empty() && !self.sidechain {
            self.last_assistant = Some(uuid.clone());
        }
        let content: Vec<Value> = message
            .get("content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        self.assistant_rate_limited = str_field(frame, "error") == Some("rate_limit");
        if str_field(frame, "error") == Some("authentication_failed") {
            self.auth_failure = Some(ctx.signed_out.to_owned());
        }

        let first_sight = uuid.is_empty() || self.snapshots.insert(uuid.clone());
        let mut unstreamed: Vec<String> = Vec::new();
        let mut streamed_reply = false;
        if first_sight {
            for block in &content {
                let kind = str_field(block, "type");
                if kind == Some("text") {
                    let n = Self::next_index(&mut self.snapshot_counters, &message_id, false);
                    let key = format!("{message_id}:text:{n}");
                    let text = str_field(block, "text").unwrap_or_default();
                    if self.blocks.contains_key(&key) {
                        let final_text = self.complete(&key, Some(text), out);
                        if !final_text.is_empty() {
                            streamed_reply = true;
                        }
                    } else {
                        unstreamed.push(text.to_owned());
                    }
                }
                if kind != Some("thinking") {
                    let update = self.last_thinking.take();
                    if kind == Some("tool_use")
                        && let Some(update) = update
                        && !update.text.trim().is_empty()
                        && update.message_id == message_id
                        && update.follows_thinking
                        && writes_updates_as_thinking(&model)
                    {
                        let key = format!("{}:text", update.key);
                        self.emit_whole(&key, &update.text, out);
                    }
                    continue;
                }
                let n = Self::next_index(&mut self.snapshot_counters, &message_id, true);
                let key = format!("{message_id}:thinking:{n}");
                self.block_mut(&key, DeltaChannel::Thought);
                let thinking = str_field(block, "thinking").unwrap_or_default().to_owned();
                let completed = self.complete(&key, Some(&thinking), out);
                let previous = self.last_thinking.take();
                self.last_thinking = Some(LastThinking {
                    message_id: message_id.clone(),
                    key,
                    text: completed,
                    follows_thinking: previous.is_some_and(|p| p.message_id == message_id),
                });
            }
            if streamed_reply && unstreamed.concat().is_empty() && !uuid.is_empty() {
                self.emitted_items.insert(uuid.clone());
            }
        }

        let all_text: String = content
            .iter()
            .filter(|b| str_field(b, "type") == Some("text"))
            .filter_map(|b| str_field(b, "text"))
            .collect();
        if !all_text.is_empty() && !uuid.is_empty() {
            let text = if streamed_reply {
                unstreamed.concat()
            } else {
                all_text
            };
            self.emit_whole(&uuid, &text, out);
        }

        for block in &content {
            if str_field(block, "type") != Some("tool_use") {
                continue;
            }
            let (Some(id), Some(name)) = (str_field(block, "id"), str_field(block, "name")) else {
                continue;
            };
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            if name == "TodoWrite" {
                if self.plan_tools.insert(id.to_owned()) {
                    out.push(DriverEvent::Plan {
                        entries: todo_entries(&input),
                    });
                }
                continue;
            }
            self.ensure_tool(id, name, input, ItemStatus::Running, ctx.cwd, out);
        }
    }

    pub fn ensure_tool(
        &mut self,
        key: &str,
        name: &str,
        input: Value,
        status: ItemStatus,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        if self.plan_tools.contains(key) {
            return;
        }
        if self.tools.contains_key(key) {
            if status == ItemStatus::Pending {
                self.set_tool_status(key, status, cwd, out);
            }
            return;
        }
        let creates = write_creates_file(name, &input, cwd);
        self.tools.insert(
            key.to_owned(),
            ToolTrack {
                name: name.to_owned(),
                input,
                status,
                creates,
                started: Instant::now(),
                live: None,
            },
        );
        self.tool_order.push(key.to_owned());
        self.emit_tool(key, status, None, cwd, true, out);
    }

    pub fn set_tool_status(
        &mut self,
        key: &str,
        status: ItemStatus,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(track) = self.tools.get_mut(key) else {
            return;
        };
        if track.status == status {
            return;
        }
        track.status = status;
        self.emit_tool(key, status, None, cwd, true, out);
    }

    fn emit_tool(
        &self,
        key: &str,
        status: ItemStatus,
        outcome: Option<&ToolOutcome>,
        cwd: &Path,
        urgent: bool,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(track) = self.tools.get(key) else {
            return;
        };
        let body = ToolView {
            name: &track.name,
            input: &track.input,
            cwd,
            creates: track.creates,
            outcome,
            live: track.live.as_ref(),
            duration_ms: Some(track.started.elapsed().as_millis() as u64),
        }
        .body();
        out.push(DriverEvent::Tool {
            key: key.to_owned(),
            status,
            body,
            urgent,
        });
    }

    pub fn on_tail_chunk(
        &mut self,
        key: &str,
        chunk: &str,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(track) = self.tools.get_mut(key) else {
            return;
        };
        track
            .live
            .get_or_insert_with(HeadTail::default)
            .push_str(chunk);
        let status = track.status;
        let mut events = Vec::new();
        self.emit_tool(key, status, None, cwd, false, &mut events);
        if matches!(
            events.first(),
            Some(DriverEvent::Tool {
                body: ItemBody::ExecCommand { .. },
                ..
            })
        ) {
            out.extend(events);
        }
    }

    pub fn tail_target(&self, frame: &Value) -> Option<TailRequest> {
        if str_field(frame, "task_type") != Some("local_bash")
            || frame.get("is_backgrounded").and_then(Value::as_bool) == Some(true)
        {
            return None;
        }
        let tool_key = str_field(frame, "tool_use_id")?;
        let track = self.tools.get(tool_key)?;
        if normalized_tool_name(&track.name) != "bash" {
            return None;
        }
        Some(TailRequest {
            tool_key: tool_key.to_owned(),
            session_id: str_field(frame, "session_id")?.to_owned(),
            task_id: str_field(frame, "task_id")?.to_owned(),
        })
    }

    pub fn on_user(
        &mut self,
        frame: &Value,
        ctx: &mut Ctx,
        out: &mut Vec<DriverEvent>,
    ) -> Vec<String> {
        let mut stopped = Vec::new();
        let Some(blocks) = frame
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_array)
        else {
            return stopped;
        };
        let results: Vec<&Value> = blocks
            .iter()
            .filter(|b| str_field(b, "type") == Some("tool_result"))
            .collect();
        let structured = (results.len() == 1)
            .then(|| frame.get("tool_use_result").cloned())
            .flatten();
        let parent = str_field(frame, "parent_tool_use_id");
        for result in results {
            let Some(id) = str_field(result, "tool_use_id") else {
                continue;
            };
            if parent == Some(id) || self.plan_tools.contains(id) {
                continue;
            }
            if !self.tools.contains_key(id) {
                continue;
            }
            let content = result.get("content");
            let image_result = content
                .and_then(Value::as_array)
                .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "image"));
            let outcome = ToolOutcome {
                image_result,
                is_error: result.get("is_error").and_then(Value::as_bool) == Some(true),
                text: tool_result_text(result.get("content")),
                structured: structured.clone().or_else(|| {
                    (image_result && crate::tools::is_mcp_tool(&self.tools[id].name).is_some())
                        .then(|| content.cloned())
                        .flatten()
                }),
            };
            let executed = non_execution_kind(frame, id).is_none();
            let status = tool_result_status(frame, result, self.interrupted);
            stopped.push(id.to_owned());
            if let Some(track) = self.tools.get_mut(id) {
                track.status = status;
            }
            self.emit_tool(id, status, Some(&outcome), ctx.cwd, true, out);
            let Some(track) = self.tools.remove(id) else {
                continue;
            };
            self.tool_order.retain(|k| k != id);
            if executed && !outcome.is_error && TASK_TOOL_NAMES.contains(&track.name.as_str()) {
                let value = outcome
                    .structured
                    .clone()
                    .unwrap_or_else(|| Value::String(outcome.text.clone()));
                self.apply_task_result(&track, &value, ctx, out);
            }
        }
        stopped
    }

    fn apply_task_result(
        &mut self,
        track: &ToolTrack,
        value: &Value,
        ctx: &mut Ctx,
        out: &mut Vec<DriverEvent>,
    ) {
        let known = ctx.tasks.list.clone();
        let structured_list =
            track.name == "TaskList" && value.get("tasks").is_some_and(Value::is_array);
        let stored = if !ctx.tasks.known && !structured_list {
            ctx.tasks.store.as_deref().and_then(read_task_store)
        } else {
            None
        };
        let base = known.clone().or_else(|| stored.clone()).unwrap_or_default();
        let list = apply_task_tool(&base, &track.name, &track.input, value).or(stored);
        ctx.tasks.known = true;
        ctx.tasks.list = list.clone().or(known);
        if let Some(list) = list {
            out.push(DriverEvent::Plan {
                entries: task_entries(&list),
            });
        }
    }

    pub fn on_compact_boundary(&self, frame: &Value, out: &mut Vec<DriverEvent>) {
        if frame
            .get("parent_tool_use_id")
            .is_some_and(|parent| !parent.is_null())
        {
            return;
        }
        let key = str_field(frame, "uuid")
            .map_or_else(|| "compact".to_owned(), |uuid| format!("compact:{uuid}"));
        out.push(DriverEvent::Tool {
            key,
            status: ItemStatus::Completed,
            body: ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Call,
                tool: "context_compaction".into(),
                target: None,
                result: None,
            },
            urgent: false,
        });
    }

    pub fn on_rate_limit(&mut self, frame: &Value) {
        if frame
            .get("rate_limit_info")
            .and_then(|i| str_field(i, "status"))
            == Some("rejected")
        {
            self.rejected_rate_limit = true;
        }
    }

    pub fn accept_steers(&mut self, frame: &Value) {
        if self.pending_steers.is_empty() {
            return;
        }
        if str_field(frame, "type") == Some("command_lifecycle") {
            let Some(uuid) = str_field(frame, "command_uuid") else {
                return;
            };
            if matches!(
                str_field(frame, "state"),
                Some("started" | "cancelled" | "discarded" | "refused")
            ) {
                self.pending_steers.remove(uuid);
            }
            return;
        }
        for uuid in echoed_prompt_uuids(frame) {
            self.pending_steers.remove(&uuid);
        }
    }

    pub fn on_result(&mut self, frame: &Value, cwd: &Path, out: &mut Vec<DriverEvent>) -> bool {
        let reason = str_field(frame, "terminal_reason");
        let steering_abort = matches!(reason, Some("aborted_streaming" | "aborted_tools"));
        if !self.interrupted && self.steered && steering_abort {
            self.steered = false;
            return false;
        }
        self.steered = false;
        let usage_limited = self.auth_failure.is_none()
            && (self.rejected_rate_limit || self.assistant_rate_limited)
            && (!is_success(frame)
                || api_error_status(frame).is_none()
                || api_error_status(frame) == Some(429))
            && matches!(reason, None | Some("api_error" | "blocking_limit"));
        let permission_denied = is_success(frame) && api_error_status(frame) == Some(403);
        let hint: Option<String> = if permission_denied {
            str_field(frame, "result").map(str::to_owned)
        } else {
            self.auth_failure
                .clone()
                .or_else(|| usage_limited.then(|| USAGE_LIMIT_TEXT.to_owned()))
        };
        let status = if self.interrupted {
            TerminalStatus::Interrupted
        } else {
            terminal_status(frame, hint.as_deref())
        };
        let failure = if self.interrupted {
            None
        } else {
            failure_message(frame, hint.as_deref())
        };
        if status == TerminalStatus::Completed
            && failure.is_none()
            && !self.pending_steers.is_empty()
            && !echoed_prompt_uuids(frame).is_empty()
        {
            return false;
        }
        let result_text = if (is_success(frame) && is_error_flag(frame))
            || terminal_status(frame, None) == TerminalStatus::Failed
            || !is_success(frame)
        {
            None
        } else {
            str_field(frame, "result")
        };
        if !self.emitted_text
            && let Some(text) = result_text.filter(|t| !t.is_empty())
        {
            let key = str_field(frame, "uuid")
                .map(str::to_owned)
                .unwrap_or_else(|| "result".to_owned());
            self.emit_whole(&key, text, out);
        }
        let (stop, failure) = match status {
            TerminalStatus::Interrupted | TerminalStatus::Cancelled => {
                (StopReason::Cancelled, None)
            }
            TerminalStatus::Completed => (StopReason::EndTurn, None),
            TerminalStatus::Failed => {
                let code = if self.auth_failure.is_some() {
                    SystemCode::AgentAuthRequired
                } else {
                    SystemCode::AgentError
                };
                let detail = failure
                    .filter(|f| !f.is_empty())
                    .or_else(|| str_field(frame, "subtype").map(str::to_owned))
                    .unwrap_or_default();
                (StopReason::Failed, Some((code, detail)))
            }
        };
        let mut usage = usage_from_result(frame);
        usage.context_window = context_window(frame, self.model.as_deref());
        if self.model.is_some() {
            usage.model_id.clone_from(&self.model);
        }
        self.finish(stop, failure, usage, cwd, out);
        true
    }

    pub fn open_tool_keys(&self) -> Vec<String> {
        self.tool_order.clone()
    }

    pub fn finish(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        usage: Usage,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        for key in std::mem::take(&mut self.tool_order) {
            if let Some(track) = self.tools.get_mut(&key) {
                track.status = ItemStatus::Cancelled;
            }
            self.emit_tool(&key, ItemStatus::Cancelled, None, cwd, true, out);
            self.tools.remove(&key);
        }
        let keys: Vec<String> = self
            .blocks
            .iter()
            .filter(|(_, b)| !b.done)
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            self.complete(&key, None, out);
        }
        let mut usage = usage;
        if usage.context_tokens.is_none() {
            usage.context_tokens = self.context_tokens;
        }
        if let Some(native_id) = self.last_assistant.take() {
            out.push(DriverEvent::TurnCursor { native_id });
        }
        out.push(DriverEvent::TurnEnded {
            stop,
            failure,
            usage,
        });
    }
}

fn claude_window(
    kind: s1_protocol::model::LimitWindowKind,
    window: &Value,
) -> Option<s1_protocol::model::LimitWindow> {
    let utilization = window.get("utilization")?.as_f64()?;
    let resets_at = window
        .get("resetsAt")
        .and_then(Value::as_i64)
        .map(|at| if at < 100_000_000_000 { at * 1000 } else { at });
    Some(s1_protocol::model::LimitWindow {
        kind,
        used_percent: (utilization * 100.0).round().clamp(0.0, 100.0) as u8,
        resets_at,
    })
}

fn claude_window_kind(name: &str) -> Option<s1_protocol::model::LimitWindowKind> {
    match name {
        "five_hour" => Some(s1_protocol::model::LimitWindowKind::FiveHour),
        "seven_day" => Some(s1_protocol::model::LimitWindowKind::Weekly),
        _ => None,
    }
}

pub fn usage_limits(
    frame: &Value,
    now: s1_protocol::model::Timestamp,
) -> Option<s1_protocol::model::UsageLimits> {
    let info = frame.get("rate_limit_info")?;
    let mut windows: Vec<_> = info
        .get("unifiedWindows")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, window)| claude_window(claude_window_kind(name)?, window))
        .collect();
    if windows.is_empty()
        && let Some(kind) = str_field(info, "rateLimitType").and_then(claude_window_kind)
        && let Some(window) = claude_window(kind, info)
    {
        windows.push(window);
    }
    if windows.is_empty() {
        return None;
    }
    let mut limits = s1_protocol::model::UsageLimits {
        plan: None,
        windows: Vec::new(),
        updated_at: now,
    };
    limits.merge(s1_protocol::model::UsageLimits {
        plan: None,
        windows,
        updated_at: now,
    });
    Some(limits)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rate_limit_event_reports_unified_windows() {
        use s1_protocol::model::{LimitWindow, LimitWindowKind};
        let frame = json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1796490000,"rateLimitType":"seven_day","utilization":0.93,"unifiedWindows":{"seven_day":{"utilization":0.93,"resetsAt":1796490000,"status":"allowed_warning"},"five_hour":{"utilization":0.341,"resetsAt":1796400000},"seven_day_opus":{"utilization":0.5}}}});
        let limits = usage_limits(&frame, 7).unwrap();
        assert_eq!(
            limits.windows,
            vec![
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    used_percent: 34,
                    resets_at: Some(1_796_400_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    used_percent: 93,
                    resets_at: Some(1_796_490_000_000)
                },
            ]
        );
        let flat = json!({"rate_limit_info":{"rateLimitType":"five_hour","utilization":0.2,"resetsAt":10}});
        assert_eq!(usage_limits(&flat, 7).unwrap().windows[0].used_percent, 20);
        assert!(usage_limits(&json!({"rate_limit_info":{"status":"rejected"}}), 7).is_none());
    }

    use super::*;
    use crate::subagent::Subagents;
    use s1_provider::SubagentUpdate;
    use serde_json::json;

    const CWD: &str = "/tmp/claude-replay";

    struct Fixture {
        turn: Turn,
        tasks: TaskState,
        subagents: Subagents,
        out: Vec<DriverEvent>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                turn: Turn::new(Content::Text("prompt".into())),
                tasks: TaskState::default(),
                subagents: Subagents::default(),
                out: Vec::new(),
            }
        }

        fn feed(&mut self, frame: Value) -> bool {
            let cwd = Path::new(CWD);
            let mut ctx = Ctx {
                cwd,
                tasks: &mut self.tasks,
                signed_out: "signed out",
            };
            let mut out = Vec::new();
            let mut ended = false;
            match frame["type"].as_str() {
                Some("stream_event") => self.turn.on_stream_event(&frame, &mut out),
                Some("assistant") => self.turn.on_assistant(&frame, &mut ctx, &mut out),
                Some("user") => {
                    self.turn.on_user(&frame, &mut ctx, &mut out);
                }
                Some("rate_limit_event") => self.turn.on_rate_limit(&frame),
                Some("system") if frame["subtype"] == "compact_boundary" => {
                    self.turn.on_compact_boundary(&frame, &mut out)
                }
                Some("result") => ended = self.turn.on_result(&frame, cwd, &mut out),
                _ => {}
            }
            self.subagents
                .observe(&frame, Some(&self.turn), cwd, &mut out);
            let out = self.subagents.close_before_turn_end(out, cwd);
            self.out.extend(out);
            ended
        }

        fn take(&mut self) -> Vec<DriverEvent> {
            std::mem::take(&mut self.out)
        }
    }

    fn stream(event: Value) -> Value {
        json!({"type": "stream_event", "event": event, "parent_tool_use_id": null, "session_id": "s"})
    }

    #[test]
    fn streams_thinking_and_text_then_completes_from_snapshot() {
        let mut f = Fixture::new();
        f.feed(stream(
            json!({"type": "message_start", "message": {"id": "msg_1", "usage": {"input_tokens": 3, "cache_creation_input_tokens": 1200, "cache_read_input_tokens": 18000, "output_tokens": 1}}}),
        ));
        f.feed(stream(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})));
        f.feed(stream(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "The"}})));
        f.feed(stream(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "x"}})));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-sonnet-4-6", "id": "msg_1", "content": [{"type": "thinking", "thinking": "The user", "signature": "x"}]}, "parent_tool_use_id": null, "uuid": "u1"}));
        f.feed(stream(json!({"type": "content_block_stop", "index": 0})));
        f.feed(stream(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})));
        f.feed(stream(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "auto"}})));
        f.feed(stream(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": " mode"}})));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-sonnet-4-6", "id": "msg_1", "content": [{"type": "text", "text": "auto mode"}]}, "parent_tool_use_id": null, "uuid": "u2"}));
        f.feed(stream(json!({"type": "content_block_stop", "index": 1})));
        assert_eq!(
            f.take(),
            vec![
                DriverEvent::Text {
                    key: "msg_1:thinking:0".into(),
                    channel: DeltaChannel::Thought,
                    delta: "The".into()
                },
                DriverEvent::TextDone {
                    key: "msg_1:thinking:0".into(),
                    channel: DeltaChannel::Thought,
                    text: Some("The user".into())
                },
                DriverEvent::Text {
                    key: "msg_1:text:0".into(),
                    channel: DeltaChannel::Message,
                    delta: "auto".into()
                },
                DriverEvent::Text {
                    key: "msg_1:text:0".into(),
                    channel: DeltaChannel::Message,
                    delta: " mode".into()
                },
                DriverEvent::TextDone {
                    key: "msg_1:text:0".into(),
                    channel: DeltaChannel::Message,
                    text: Some("auto mode".into())
                },
            ]
        );
        let ended = f.feed(json!({"type": "result", "subtype": "success", "is_error": false, "result": "auto mode", "uuid": "r1", "total_cost_usd": 0.012345, "usage": {"input_tokens": 4, "cache_creation_input_tokens": 10, "cache_read_input_tokens": 6, "output_tokens": 185}, "modelUsage": {"claude-haiku-4-5": {"contextWindow": 100000}, "claude-sonnet-4-6": {"inputTokens": 4, "contextWindow": 1000000}}}));
        assert!(ended);
        assert_eq!(
            f.take(),
            vec![
                DriverEvent::TurnCursor {
                    native_id: "u2".into()
                },
                DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    failure: None,
                    usage: Usage {
                        input_tokens: Some(20),
                        output_tokens: Some(185),
                        context_tokens: Some(19203),
                        context_window: Some(1_000_000),
                        model_id: Some("claude-sonnet-4-6".into()),
                        reported_cost_nanos: Some(12_345_000),
                        ..Usage::default()
                    }
                }
            ]
        );
    }

    #[test]
    fn context_follows_the_latest_top_level_request() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "assistant", "message": {"model": "claude-opus-4-7", "id": "a", "usage": {"input_tokens": 2, "cache_read_input_tokens": 10000}, "content": []}, "parent_tool_use_id": null, "uuid": "a1"}));
        f.feed(json!({"type": "stream_event", "event": {"type": "message_start", "message": {"id": "c", "usage": {"input_tokens": 90000}}}, "parent_tool_use_id": "toolu_agent"}));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-haiku-4-5", "id": "c", "usage": {"input_tokens": 90000}, "content": []}, "parent_tool_use_id": "toolu_agent", "uuid": "c1"}));
        f.feed(stream(json!({"type": "message_start", "message": {"id": "b", "usage": {"input_tokens": 5, "cache_creation_input_tokens": 300, "cache_read_input_tokens": 10002}}})));
        f.feed(json!({"type": "result", "subtype": "success", "is_error": false, "result": "", "uuid": "r", "usage": {"input_tokens": 7}, "modelUsage": {"claude-opus-4-7[1m]": {"contextWindow": 1000000}, "claude-haiku-4-5": {"contextWindow": 200000}}}));
        match f.take().last() {
            Some(DriverEvent::TurnEnded { usage, .. }) => {
                assert_eq!(usage.context_tokens, Some(10307));
                assert_eq!(usage.context_window, Some(1_000_000));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn cancelled_turn_keeps_context_without_window() {
        let mut f = Fixture::new();
        f.feed(stream(
            json!({"type": "message_start", "message": {"id": "b", "usage": {"input_tokens": 40}}}),
        ));
        f.turn.finish(
            StopReason::Cancelled,
            None,
            Usage::default(),
            Path::new("/tmp"),
            &mut f.out,
        );
        match f.take().last() {
            Some(DriverEvent::TurnEnded { usage, .. }) => {
                assert_eq!(usage.context_tokens, Some(40));
                assert_eq!(usage.context_window, None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn unstreamed_snapshot_text_is_emitted_once_under_frame_uuid() {
        let mut f = Fixture::new();
        let frame = json!({"type": "assistant", "message": {"model": "claude-sonnet-4-6", "id": "msg_2", "content": [{"type": "text", "text": "Done."}]}, "parent_tool_use_id": null, "uuid": "u9"});
        f.feed(frame.clone());
        f.feed(frame);
        assert_eq!(
            f.take(),
            vec![
                DriverEvent::Text {
                    key: "u9".into(),
                    channel: DeltaChannel::Message,
                    delta: "Done.".into()
                },
                DriverEvent::TextDone {
                    key: "u9".into(),
                    channel: DeltaChannel::Message,
                    text: Some("Done.".into())
                },
            ]
        );
    }

    #[test]
    fn sidechain_frames_without_a_known_agent_are_dropped() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "stream_event", "event": {"type": "message_start", "message": {"id": "m"}}, "parent_tool_use_id": "toolu_agent"}));
        f.feed(json!({"type": "assistant", "message": {"id": "m", "content": [{"type": "text", "text": "child"}]}, "parent_tool_use_id": "toolu_agent", "uuid": "c1"}));
        assert!(f.take().is_empty());
    }

    fn agent_call(id: &str, input: Value) -> Value {
        json!({"type": "assistant", "message": {"model": "claude-opus-4-7", "id": format!("msg_{id}"), "content": [{"type": "tool_use", "id": id, "name": "Agent", "input": input, "caller": {"type": "direct"}}]}, "parent_tool_use_id": null, "uuid": format!("u_{id}")})
    }

    fn explore_call() -> Value {
        agent_call(
            "toolu_agent",
            json!({"description": "Explore repo", "subagent_type": "Explore", "model": "haiku", "prompt": "List the crates."}),
        )
    }

    fn agent_result(id: &str, is_error: bool, tool_use_result: Value) -> Value {
        json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": id, "type": "tool_result", "content": [{"type": "text", "text": "done"}], "is_error": is_error}]}, "parent_tool_use_id": null, "uuid": format!("r_{id}"), "tool_use_result": tool_use_result})
    }

    fn split(events: Vec<DriverEvent>) -> (Vec<DriverEvent>, Vec<(String, SubagentUpdate)>) {
        let mut parent = Vec::new();
        let mut child = Vec::new();
        for event in events {
            match event {
                DriverEvent::Subagent { key, update } => child.push((key, update)),
                other => parent.push(other),
            }
        }
        (parent, child)
    }

    fn child_event(update: &SubagentUpdate) -> &DriverEvent {
        match update {
            SubagentUpdate::Event(event) => event,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn agent_call_starts_a_subagent_once_with_its_prompt() {
        let mut f = Fixture::new();
        f.feed(stream(
            json!({"type": "message_start", "message": {"id": "msg_toolu_agent"}}),
        ));
        f.feed(stream(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_agent", "name": "Agent", "input": {}}})));
        f.feed(stream(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"description\": \"Expl"}})));
        f.feed(explore_call());
        f.feed(explore_call());
        f.feed(stream(json!({"type": "content_block_stop", "index": 0})));
        let (parent, child) = split(f.take());
        assert!(matches!(
            parent.as_slice(),
            [DriverEvent::Tool { key, status: ItemStatus::Running, body: ItemBody::Generic { action: ActionCode::Delegate, .. }, .. }] if key == "toolu_agent"
        ));
        assert_eq!(
            child,
            vec![
                (
                    "toolu_agent".to_owned(),
                    SubagentUpdate::Started {
                        title: Some("Explore repo".into()),
                        model: Some("haiku".into()),
                    }
                ),
                (
                    "toolu_agent".to_owned(),
                    SubagentUpdate::Prompt("List the crates.".into())
                ),
            ]
        );

        let mut f = Fixture::new();
        f.feed(agent_call(
            "toolu_plain",
            json!({"subagent_type": "general-purpose"}),
        ));
        let (_, child) = split(f.take());
        assert_eq!(
            child,
            vec![(
                "toolu_plain".to_owned(),
                SubagentUpdate::Started {
                    title: Some("general-purpose".into()),
                    model: None,
                }
            )]
        );
    }

    #[test]
    fn subagent_frames_stream_into_the_child_and_end_with_the_agent_result() {
        let mut f = Fixture::new();
        f.feed(explore_call());
        f.take();
        f.feed(json!({"type": "stream_event", "event": {"type": "message_start", "message": {"id": "child_1", "usage": {"input_tokens": 90000}}}, "parent_tool_use_id": "toolu_agent", "session_id": "s"}));
        f.feed(json!({"type": "stream_event", "event": {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}, "parent_tool_use_id": "toolu_agent", "session_id": "s"}));
        f.feed(json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Looking"}}, "parent_tool_use_id": "toolu_agent", "session_id": "s"}));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-haiku-4-5", "id": "child_1", "content": [{"type": "text", "text": "Looking."}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a1", "uuid": "c1"}));
        f.feed(json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}, "parent_tool_use_id": "toolu_agent", "session_id": "s"}));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-haiku-4-5", "id": "child_1", "content": [{"type": "tool_use", "id": "toolu_ls", "name": "Bash", "input": {"command": "ls crates"}}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a1", "uuid": "c2"}));
        f.feed(json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_ls", "type": "tool_result", "content": "s1-claude", "is_error": false}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a1", "uuid": "c3", "tool_use_result": {"stdout": "s1-claude", "stderr": "", "interrupted": false}}));
        f.feed(json!({"type": "assistant", "message": {"model": "claude-haiku-4-5", "id": "child_2", "content": [{"type": "tool_use", "id": "toolu_todo", "name": "TodoWrite", "input": {"todos": [{"content": "scan", "status": "completed", "activeForm": "Scanning"}]}}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a1", "uuid": "c4"}));
        let (parent, child) = split(f.take());
        assert!(parent.is_empty(), "{parent:?}");
        assert!(child.iter().all(|(key, _)| key == "toolu_agent"));
        let events: Vec<&DriverEvent> = child.iter().map(|(_, u)| child_event(u)).collect();
        assert!(
            matches!(events[0], DriverEvent::Text { key, delta, .. } if key == "child_1:text:0" && delta == "Looking")
        );
        assert!(
            matches!(events[1], DriverEvent::TextDone { text: Some(t), .. } if t == "Looking.")
        );
        assert!(
            matches!(events[2], DriverEvent::Tool { key, status: ItemStatus::Running, body: ItemBody::ReadSearch { action: ActionCode::List, .. }, .. } if key == "toolu_ls")
        );
        assert!(
            matches!(events[3], DriverEvent::Tool { key, status: ItemStatus::Completed, .. } if key == "toolu_ls")
        );
        assert!(matches!(events[4], DriverEvent::Plan { entries } if entries.len() == 1));
        assert_eq!(events.len(), 5);
        assert!(f.turn.has_tool("toolu_agent"));
        assert!(!f.turn.has_tool("toolu_ls"));
        assert_eq!(f.turn.open_tool_keys(), vec!["toolu_agent".to_owned()]);

        f.feed(agent_result("toolu_agent", false, json!({"status": "completed", "prompt": "List the crates.", "content": [{"type": "text", "text": "done"}]})));
        let (parent, child) = split(f.take());
        assert!(
            matches!(parent.as_slice(), [DriverEvent::Tool { key, status: ItemStatus::Completed, .. }] if key == "toolu_agent")
        );
        let events: Vec<&DriverEvent> = child.iter().map(|(_, u)| child_event(u)).collect();
        assert!(matches!(
            events.as_slice(),
            [
                DriverEvent::Text { key, .. },
                DriverEvent::TextDone { text: Some(reply), .. },
                DriverEvent::TurnEnded { stop: StopReason::EndTurn, failure: None, usage },
            ] if key == "toolu_agent:reply" && reply == "done" && usage.context_tokens == Some(90000)
        ));

        f.feed(json!({"type": "assistant", "message": {"id": "child_3", "content": [{"type": "text", "text": "late"}]}, "parent_tool_use_id": "toolu_agent", "uuid": "c5"}));
        assert!(f.take().is_empty());
    }

    #[test]
    fn a_synchronous_agent_reply_already_streamed_is_not_repeated() {
        let mut f = Fixture::new();
        f.feed(explore_call());
        f.feed(json!({"type": "assistant", "message": {"id": "child_1", "content": [{"type": "text", "text": "All crates listed."}]}, "parent_tool_use_id": "toolu_agent", "uuid": "c1"}));
        f.take();
        f.feed(agent_result("toolu_agent", false, json!({"status": "completed", "content": [{"type": "text", "text": "All crates listed.\n"}]})));
        let (_, child) = split(f.take());
        let events: Vec<&DriverEvent> = child.iter().map(|(_, u)| child_event(u)).collect();
        assert!(
            matches!(
                events.as_slice(),
                [DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    ..
                }]
            ),
            "{events:?}"
        );
    }

    #[test]
    fn agent_result_errors_fail_or_cancel_the_child() {
        let mut f = Fixture::new();
        f.feed(explore_call());
        f.feed(json!({"type": "assistant", "message": {"id": "child_1", "content": [{"type": "tool_use", "id": "toolu_read", "name": "Read", "input": {"file_path": "/tmp/claude-replay/a.rs"}}]}, "parent_tool_use_id": "toolu_agent", "uuid": "c1"}));
        f.take();
        f.feed(agent_result(
            "toolu_agent",
            true,
            json!("Error: agent crashed"),
        ));
        let (_, child) = split(f.take());
        let events: Vec<&DriverEvent> = child.iter().map(|(_, u)| child_event(u)).collect();
        assert!(
            matches!(events[0], DriverEvent::Tool { key, status: ItemStatus::Cancelled, .. } if key == "toolu_read")
        );
        assert!(matches!(
            events[1],
            DriverEvent::TurnEnded {
                stop: StopReason::Failed,
                failure: None,
                ..
            }
        ));

        let mut f = Fixture::new();
        f.feed(explore_call());
        f.take();
        let mut result = agent_result("toolu_agent", true, json!("Interrupted"));
        result["tool_result_meta"] =
            json!([{"id": "toolu_agent", "non_execution_kind": "interrupted"}]);
        f.feed(result);
        let (_, child) = split(f.take());
        assert!(matches!(
            child_event(&child[0].1),
            DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                ..
            }
        ));
    }

    #[test]
    fn compact_boundary_becomes_a_completed_compaction_row() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "system", "subtype": "compact_boundary", "uuid": "cb1", "session_id": "s", "compact_metadata": {"trigger": "manual", "pre_tokens": 120000}}));
        f.feed(json!({"type": "system", "subtype": "compact_boundary", "uuid": "cb2", "parent_tool_use_id": "toolu_agent", "compact_metadata": {"trigger": "auto", "pre_tokens": 9000}}));
        assert_eq!(
            f.out,
            vec![DriverEvent::Tool {
                key: "compact:cb1".into(),
                status: ItemStatus::Completed,
                body: ItemBody::Generic {
                    viewed_image_path: None,
                    action: ActionCode::Call,
                    tool: "context_compaction".into(),
                    target: None,
                    result: None,
                },
                urgent: false,
            }]
        );
    }

    #[test]
    fn async_agent_stays_open_until_its_task_notification() {
        let mut f = Fixture::new();
        f.feed(agent_call(
            "toolu_bg",
            json!({"description": "Say pong", "prompt": "Reply with pong.", "subagent_type": "general-purpose"}),
        ));
        f.feed(json!({"type": "system", "subtype": "task_started", "task_id": "a97", "tool_use_id": "toolu_bg", "task_type": "local_agent", "description": "Say pong"}));
        f.take();
        f.feed(agent_result("toolu_bg", false, json!({"isAsync": true, "status": "async_launched", "agentId": "a97", "description": "Say pong", "prompt": "Reply with pong."})));
        let (parent, child) = split(f.take());
        assert!(matches!(
            parent.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Completed,
                ..
            }]
        ));
        assert!(child.is_empty());
        f.feed(json!({"type": "assistant", "message": {"model": "claude-haiku-5-5", "id": "child_1", "content": [{"type": "text", "text": "pong"}]}, "parent_tool_use_id": "toolu_bg", "agent_id": "a97", "uuid": "c1"}));
        let (parent, child) = split(f.take());
        assert!(parent.is_empty());
        assert!(
            matches!(child_event(&child[1].1), DriverEvent::TextDone { text: Some(t), .. } if t == "pong")
        );
        f.feed(json!({"type": "result", "subtype": "success", "is_error": false, "result": "Waiting on the subagent.", "uuid": "r"}));
        let (parent, child) = split(f.take());
        assert!(matches!(parent.last(), Some(DriverEvent::TurnEnded { .. })));
        assert!(child.is_empty());

        f.feed(json!({"type": "system", "subtype": "task_notification", "task_id": "a97", "tool_use_id": "toolu_bg", "status": "completed", "output_file": "", "summary": "pong"}));
        let (_, child) = split(f.take());
        assert_eq!(child.len(), 1);
        assert!(matches!(
            child_event(&child[0].1),
            DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            }
        ));
        assert!(f.subagents.is_empty());
    }

    #[test]
    fn parent_interrupt_cancels_open_children_before_the_turn_ends() {
        let mut f = Fixture::new();
        f.feed(explore_call());
        f.feed(json!({"type": "assistant", "message": {"id": "child_1", "content": [{"type": "text", "text": "working"}]}, "parent_tool_use_id": "toolu_agent", "uuid": "c1"}));
        f.take();
        f.turn.interrupted = true;
        f.feed(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["Request interrupted by user"]}));
        let events = f.take();
        let child_end = events.iter().position(|e| {
            matches!(e, DriverEvent::Subagent { key, update: SubagentUpdate::Event(inner) } if key == "toolu_agent" && matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::Cancelled, .. }))
        });
        let parent_end = events.iter().position(|e| {
            matches!(
                e,
                DriverEvent::TurnEnded {
                    stop: StopReason::Cancelled,
                    ..
                }
            )
        });
        assert!(
            child_end.is_some() && parent_end.is_some() && child_end < parent_end,
            "{events:?}"
        );
        assert!(f.subagents.is_empty());

        let mut subagents = Subagents::default();
        let mut turn = Turn::new(Content::Text("p".into()));
        let mut tasks = TaskState::default();
        let mut out = Vec::new();
        let mut ctx = Ctx {
            cwd: Path::new(CWD),
            tasks: &mut tasks,
            signed_out: "",
        };
        turn.on_assistant(&explore_call(), &mut ctx, &mut out);
        subagents.observe(&explore_call(), Some(&turn), Path::new(CWD), &mut out);
        out.clear();
        subagents.cancel_all(Path::new(CWD), &mut out);
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }] if matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::Cancelled, .. })
        ));
    }

    #[test]
    fn read_image_result_keeps_the_workspace_path() {
        let mut f = Fixture::new();
        f.feed(json!({"type":"assistant","message":{"id":"read","content":[{"type":"tool_use","id":"read_image","name":"Read","input":{"file_path":"mockup.png"}}]}}));
        f.feed(json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"read_image","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]}]}}));
        assert!(f.take().iter().any(
            |event| matches!(event, DriverEvent::Tool { status: ItemStatus::Completed, body, .. }
            if serde_json::to_value(body).unwrap()["viewed_image_path"] == "mockup.png")
        ));
    }

    #[test]
    fn bash_tool_runs_and_completes_with_structured_output() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "assistant", "message": {"model": "claude-sonnet-4-6", "id": "msg_3", "content": [{"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "printf hi", "description": "say hi"}}]}, "parent_tool_use_id": null, "uuid": "u3"}));
        f.feed(json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_1", "type": "tool_result", "content": "hi", "is_error": false}]}, "parent_tool_use_id": null, "uuid": "u4", "tool_use_result": {"stdout": "hi", "stderr": "", "interrupted": false, "isImage": false, "noOutputExpected": false}}));
        let events = f.take();
        assert_eq!(events.len(), 2);
        match &events[0] {
            DriverEvent::Tool {
                key,
                status,
                body: ItemBody::ExecCommand { command, .. },
                urgent,
            } => {
                assert_eq!(key, "toolu_1");
                assert_eq!(*status, ItemStatus::Running);
                assert_eq!(command, "printf hi");
                assert!(urgent);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &events[1] {
            DriverEvent::Tool {
                status,
                body:
                    ItemBody::ExecCommand {
                        exit_code, output, ..
                    },
                ..
            } => {
                assert_eq!(*status, ItemStatus::Completed);
                assert_eq!(*exit_code, Some(0));
                assert_eq!(output.head, "hi");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn denied_write_fails_and_todo_write_becomes_plan() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "assistant", "message": {"id": "m4", "content": [
            {"type": "tool_use", "id": "toolu_w", "name": "Write", "input": {"file_path": "/tmp/claude-replay/.claude-denied-write.txt", "content": "approval fixture"}},
            {"type": "tool_use", "id": "toolu_t", "name": "TodoWrite", "input": {"todos": [{"content": "write file", "status": "in_progress", "activeForm": "Writing"}]}}
        ]}, "parent_tool_use_id": null, "uuid": "u5"}));
        f.feed(json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "User declined tool execution.", "is_error": true, "tool_use_id": "toolu_w"}]}, "parent_tool_use_id": null, "tool_use_result": "Error: User declined tool execution.", "tool_result_meta": [{"id": "toolu_w", "non_execution_kind": "permission-rule"}]}));
        let events = f.take();
        assert!(matches!(
            &events[0],
            DriverEvent::Tool { status: ItemStatus::Running, body: ItemBody::EditDiff { action: ActionCode::Create, path, .. }, .. } if path == ".claude-denied-write.txt"
        ));
        assert!(matches!(&events[1], DriverEvent::Plan { entries } if entries.len() == 1));
        assert!(matches!(
            &events[2],
            DriverEvent::Tool {
                status: ItemStatus::Failed,
                ..
            }
        ));
    }

    #[test]
    fn auth_failure_result_matches_t3_fixture() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "assistant", "message": {"id": "7f28", "model": "<synthetic>", "role": "assistant", "content": [{"type": "text", "text": "Failed to authenticate. API Error: 401 Invalid authentication credentials"}]}, "parent_tool_use_id": null, "error": "authentication_failed", "uuid": "aa401aa4-0000-4000-8000-000000000002"}));
        f.feed(json!({"type": "result", "subtype": "success", "is_error": true, "api_error_status": 401, "result": "Failed to authenticate. API Error: 401 Invalid authentication credentials", "stop_reason": "stop_sequence", "uuid": "r", "usage": {"input_tokens": 0, "output_tokens": 0}}));
        let events = f.take();
        assert!(
            matches!(&events[1], DriverEvent::TextDone { text: Some(t), .. } if t.starts_with("Failed to authenticate"))
        );
        assert_eq!(
            events.last(),
            Some(&DriverEvent::TurnEnded {
                stop: StopReason::Failed,
                failure: Some((SystemCode::AgentAuthRequired, "signed out".into())),
                usage: Usage {
                    input_tokens: Some(0),
                    output_tokens: Some(0),
                    cache_read_tokens: Some(0),
                    cache_write_tokens: Some(0),
                    ..Usage::default()
                }
            })
        );
    }

    #[test]
    fn result_fallback_and_interrupt_and_error_results() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "result", "subtype": "success", "is_error": false, "result": "only in result", "uuid": "r2"}));
        let events = f.take();
        assert!(matches!(&events[0], DriverEvent::Text { key, .. } if key == "r2"));
        assert!(matches!(
            events.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ));

        let mut f = Fixture::new();
        f.turn.interrupted = true;
        f.feed(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["Request interrupted by user"]}));
        assert!(matches!(
            f.take().last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                failure: None,
                ..
            })
        ));

        let mut f = Fixture::new();
        f.feed(json!({"type": "result", "subtype": "error_max_turns", "is_error": true, "errors": ["[ede_diagnostic] x", "Reached maximum number of turns"]}));
        assert!(matches!(
            f.take().last(),
            Some(DriverEvent::TurnEnded { stop: StopReason::Failed, failure: Some((SystemCode::AgentError, detail)), .. }) if detail == "Reached maximum number of turns"
        ));

        let mut f = Fixture::new();
        f.feed(json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected"}}));
        f.feed(json!({"type": "result", "subtype": "success", "is_error": true, "api_error_status": 429, "result": "API Error: 429"}));
        assert!(matches!(
            f.take().last(),
            Some(DriverEvent::TurnEnded { stop: StopReason::Failed, failure: Some((SystemCode::AgentError, detail)), .. }) if detail == "Claude API rate limit reached. Try again later."
        ));
    }

    #[test]
    fn thinking_update_before_tool_use_is_shown_as_text_on_new_models() {
        let mut f = Fixture::new();
        let model = "claude-opus-5-5";
        f.feed(json!({"type": "assistant", "message": {"id": "m", "model": model, "content": [{"type": "thinking", "thinking": ""}]}, "parent_tool_use_id": null, "uuid": "a"}));
        f.feed(json!({"type": "assistant", "message": {"id": "m", "model": model, "content": [{"type": "thinking", "thinking": "Checking the build."}]}, "parent_tool_use_id": null, "uuid": "b"}));
        f.feed(json!({"type": "assistant", "message": {"id": "m", "model": model, "content": [{"type": "tool_use", "id": "toolu_x", "name": "Read", "input": {"file_path": "/tmp/claude-replay/a.rs"}}]}, "parent_tool_use_id": null, "uuid": "c"}));
        let events = f.take();
        assert!(events.iter().any(|e| matches!(e, DriverEvent::TextDone { key, channel: DeltaChannel::Message, text: Some(t) } if key == "m:thinking:1:text" && t == "Checking the build.")));
        assert!(writes_updates_as_thinking("claude-opus-5-5"));
        assert!(writes_updates_as_thinking("claude-sonnet-5-1-20260101"));
        assert!(!writes_updates_as_thinking("claude-sonnet-4-6"));
        assert!(!writes_updates_as_thinking("claude-opus-5"));
        assert!(writes_updates_as_thinking("claude-fable-6"));
    }

    #[test]
    fn steering_abort_does_not_end_the_turn() {
        let mut f = Fixture::new();
        f.turn.steered = true;
        assert!(!f.feed(json!({"type": "result", "subtype": "success", "is_error": false, "terminal_reason": "aborted_streaming", "result": ""})));
        assert!(f.feed(
            json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"})
        ));
    }

    #[test]
    fn conversation_missing_is_detected() {
        let frame = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["No conversation found with session ID: 7c1d"]});
        assert_eq!(
            conversation_missing(&frame).as_deref(),
            Some("No conversation found with session ID: 7c1d")
        );
        assert!(conversation_missing(&json!({"type": "result", "subtype": "success"})).is_none());
    }
}
