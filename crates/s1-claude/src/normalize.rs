use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemBody, ItemStatus, SystemCode};
use s1_protocol::message::MessagePhase;
use s1_provider::DriverEvent;
use s1_provider::json::str_of;
use s1_provider::{HeadTail, OutputPace};
use serde_json::Value;

use crate::attachments::Content;
use crate::result::{
    TerminalStatus, USAGE_LIMIT_TEXT, api_error_status, context_window, failure_message,
    is_error_flag, is_success, request_context, terminal_status, usage_from_result,
};
use crate::tasks::TaskState;
use crate::tasks::{TASK_TOOL_NAMES, apply_task_tool, read_task_store, task_entries, todo_entries};
use crate::tools::{
    ToolOutcome, ToolView, normalized_tool_name, tool_result_text, write_creates_file,
};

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

pub struct Ctx<'a> {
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

impl ToolTrack {
    pub fn event(
        &self,
        key: &str,
        cwd: &Path,
        status: ItemStatus,
        outcome: Option<&ToolOutcome>,
        urgent: bool,
    ) -> DriverEvent {
        let body = ToolView {
            name: &self.name,
            input: &self.input,
            cwd,
            creates: self.creates,
            outcome,
            live: self.live.as_ref(),
            duration_ms: Some(self.started.elapsed().as_millis() as u64),
        }
        .body();
        DriverEvent::Tool {
            key: key.to_owned(),
            status,
            body,
            urgent,
        }
    }

    pub fn append(&mut self, chunk: &str) {
        self.live
            .get_or_insert_with(HeadTail::default)
            .push_str(chunk);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TailRequest {
    pub tool_key: String,
    pub session_id: String,
    pub task_id: String,
}

#[derive(Debug)]
pub struct Steer {
    pub uuid: String,
    pub prompt: s1_provider::Prompt,
}

#[derive(Debug, Default)]
pub struct Turn {
    pub prompt: Content,
    cwd: PathBuf,
    last_assistant: Option<String>,
    pub interrupted: bool,
    pub steered: bool,
    pub pending_steers: Vec<Steer>,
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
    pace: OutputPace,
    compaction: Option<String>,
    compacted: bool,
    sidechain: bool,
}

pub fn is_top_level(frame: &Value) -> bool {
    frame.get("parent_tool_use_id").is_none_or(Value::is_null)
}

fn compaction_key(frame: &Value) -> String {
    str_of(frame, "uuid").map_or_else(|| "compact".to_owned(), |uuid| format!("compact:{uuid}"))
}

fn compaction_row(key: String, status: ItemStatus, reason: Option<&str>) -> DriverEvent {
    let body = if status == ItemStatus::Failed {
        ItemBody::compaction_failed(reason)
    } else {
        ItemBody::compaction()
    };
    DriverEvent::tool(key, status, body)
}

fn non_execution_kind<'a>(frame: &'a Value, id: &str) -> Option<&'a str> {
    frame
        .get("tool_result_meta")
        .and_then(Value::as_array)
        .and_then(|meta| meta.iter().find(|m| str_of(m, "id") == Some(id)))
        .and_then(|m| str_of(m, "non_execution_kind"))
}

pub fn tool_result_status(frame: &Value, result: &Value, interrupted: bool) -> ItemStatus {
    let id = str_of(result, "tool_use_id").unwrap_or_default();
    let is_error = result.get("is_error").and_then(Value::as_bool) == Some(true);
    match non_execution_kind(frame, id) {
        Some("cancelled" | "interrupted") => ItemStatus::Cancelled,
        Some("user-rejected") if is_error && interrupted => ItemStatus::Cancelled,
        _ if is_error => ItemStatus::Failed,
        _ => ItemStatus::Completed,
    }
}

pub fn echoed_prompt_uuids(frame: &Value) -> Vec<String> {
    if let Some(uuids) = frame.get("user_message_uuids").and_then(Value::as_array) {
        return uuids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    str_of(frame, "user_message_uuid")
        .map(|u| vec![u.to_owned()])
        .unwrap_or_default()
}

impl Turn {
    pub fn new(prompt: Content, cwd: &Path) -> Self {
        Self {
            prompt,
            cwd: cwd.to_path_buf(),
            ..Self::default()
        }
    }

    pub fn sidechain(cwd: &Path) -> Self {
        Self {
            sidechain: true,
            cwd: cwd.to_path_buf(),
            ..Self::default()
        }
    }

    fn accepts(&self, frame: &Value) -> bool {
        self.sidechain || is_top_level(frame)
    }

    pub fn has_tool(&self, key: &str) -> bool {
        self.tools.contains_key(key) || self.plan_tools.contains(key)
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

    fn answer_phases(&self) -> Vec<DriverEvent> {
        let Some(message) = &self.stream_message else {
            return Vec::new();
        };
        let texts = self.stream_counters.get(&(message.clone(), false));
        (0..texts.copied().unwrap_or_default())
            .map(|index| DriverEvent::Phase {
                key: format!("{message}:text:{index}"),
                phase: MessagePhase::Answer,
            })
            .collect()
    }

    pub fn on_stream_event(&mut self, frame: &Value, out: &mut Vec<DriverEvent>) {
        if !self.accepts(frame) {
            return;
        }
        let Some(event) = frame.get("event") else {
            return;
        };
        let index = event.get("index").and_then(Value::as_u64);
        match str_of(event, "type") {
            Some("message_start") => {
                let message = event.get("message");
                if let Some(tokens) = request_context(message.and_then(|m| m.get("usage"))) {
                    self.context_tokens = Some(tokens);
                }
                self.stream_message = message.and_then(|m| str_of(m, "id")).map(str::to_owned);
                self.stream_blocks.clear();
                self.pace.reset();
                self.pace.touch(Instant::now());
            }
            Some("message_delta") => {
                let tokens = event
                    .pointer("/usage/output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                self.pace.touch(Instant::now());
                out.extend(
                    self.pace
                        .finish(self.model.clone(), tokens)
                        .map(DriverEvent::Generated),
                );
                if event.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("end_turn") {
                    out.extend(self.answer_phases());
                }
            }
            Some("content_block_start") => {
                let (Some(index), Some(message), Some(block)) = (
                    index,
                    self.stream_message.clone(),
                    event.get("content_block"),
                ) else {
                    return;
                };
                let (thinking, channel, field) = match str_of(block, "type") {
                    Some("thinking") => (true, DeltaChannel::Thought, "thinking"),
                    Some("text") => (false, DeltaChannel::Message, "text"),
                    _ => return,
                };
                let n = Self::next_index(&mut self.stream_counters, &message, thinking);
                let kind = if thinking { "thinking" } else { "text" };
                let key = format!("{message}:{kind}:{n}");
                self.stream_blocks.insert(index, key.clone());
                self.block_mut(&key, channel);
                let initial = str_of(block, field).unwrap_or_default().to_owned();
                self.append(&key, channel, &initial, out);
            }
            Some("content_block_delta") => {
                let (Some(index), Some(delta)) = (index, event.get("delta")) else {
                    return;
                };
                let (channel, field) = match str_of(delta, "type") {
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
                let text = str_of(delta, field).unwrap_or_default().to_owned();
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
        let message_id = str_of(message, "id").unwrap_or_default().to_owned();
        let model = str_of(message, "model").unwrap_or_default().to_owned();
        if !model.is_empty() && model != "<synthetic>" {
            self.model = Some(model.clone());
        }
        if let Some(tokens) = request_context(message.get("usage")) {
            self.context_tokens = Some(tokens);
        }
        let uuid = str_of(frame, "uuid").unwrap_or_default().to_owned();
        if !uuid.is_empty() && !self.sidechain {
            self.last_assistant = Some(uuid.clone());
        }
        let content: &[Value] = message
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();

        self.assistant_rate_limited = str_of(frame, "error") == Some("rate_limit");
        if str_of(frame, "error") == Some("authentication_failed") {
            self.auth_failure = Some(ctx.signed_out.to_owned());
        }

        let first_sight = uuid.is_empty() || self.snapshots.insert(uuid.clone());
        let (unstreamed, streamed_reply) = if first_sight {
            self.snapshot_blocks(content, &message_id, &model, out)
        } else {
            (Vec::new(), false)
        };
        if first_sight && streamed_reply && unstreamed.concat().is_empty() && !uuid.is_empty() {
            self.emitted_items.insert(uuid.clone());
        }
        self.emit_assistant_text(content, &uuid, streamed_reply, &unstreamed, out);
        self.start_assistant_tools(content, out);
    }

    fn snapshot_blocks(
        &mut self,
        content: &[Value],
        message_id: &str,
        model: &str,
        out: &mut Vec<DriverEvent>,
    ) -> (Vec<String>, bool) {
        let mut unstreamed: Vec<String> = Vec::new();
        let mut streamed_reply = false;
        for block in content {
            let kind = str_of(block, "type");
            if kind == Some("text") {
                let n = Self::next_index(&mut self.snapshot_counters, message_id, false);
                let key = format!("{message_id}:text:{n}");
                let text = str_of(block, "text").unwrap_or_default();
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
                    && writes_updates_as_thinking(model)
                {
                    let key = format!("{}:text", update.key);
                    self.emit_whole(&key, &update.text, out);
                }
                continue;
            }
            let n = Self::next_index(&mut self.snapshot_counters, message_id, true);
            let key = format!("{message_id}:thinking:{n}");
            self.block_mut(&key, DeltaChannel::Thought);
            let thinking = str_of(block, "thinking").unwrap_or_default().to_owned();
            let completed = self.complete(&key, Some(&thinking), out);
            let previous = self.last_thinking.take();
            self.last_thinking = Some(LastThinking {
                message_id: message_id.to_owned(),
                key,
                text: completed,
                follows_thinking: previous.is_some_and(|p| p.message_id == message_id),
            });
        }
        (unstreamed, streamed_reply)
    }

    fn emit_assistant_text(
        &mut self,
        content: &[Value],
        uuid: &str,
        streamed_reply: bool,
        unstreamed: &[String],
        out: &mut Vec<DriverEvent>,
    ) {
        let all_text: String = content
            .iter()
            .filter(|b| str_of(b, "type") == Some("text"))
            .filter_map(|b| str_of(b, "text"))
            .collect();
        if !all_text.is_empty() && !uuid.is_empty() {
            let text = if streamed_reply {
                unstreamed.concat()
            } else {
                all_text
            };
            self.emit_whole(uuid, &text, out);
        }
    }

    fn start_assistant_tools(&mut self, content: &[Value], out: &mut Vec<DriverEvent>) {
        for block in content {
            if str_of(block, "type") != Some("tool_use") {
                continue;
            }
            let (Some(id), Some(name)) = (str_of(block, "id"), str_of(block, "name")) else {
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
            self.ensure_tool(id, name, input, ItemStatus::Running, out);
        }
    }

    pub fn ensure_tool(
        &mut self,
        key: &str,
        name: &str,
        input: Value,
        status: ItemStatus,
        out: &mut Vec<DriverEvent>,
    ) {
        if self.plan_tools.contains(key) {
            return;
        }
        if self.tools.contains_key(key) {
            if status == ItemStatus::Pending {
                self.set_tool_status(key, status, out);
            }
            return;
        }
        let creates = write_creates_file(name, &input, &self.cwd);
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
        self.emit_tool(key, status, None, true, out);
    }

    pub fn set_tool_status(&mut self, key: &str, status: ItemStatus, out: &mut Vec<DriverEvent>) {
        let Some(track) = self.tools.get_mut(key) else {
            return;
        };
        if track.status == status {
            return;
        }
        track.status = status;
        self.emit_tool(key, status, None, true, out);
    }

    fn emit_tool(
        &self,
        key: &str,
        status: ItemStatus,
        outcome: Option<&ToolOutcome>,
        urgent: bool,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(track) = self.tools.get(key) else {
            return;
        };
        out.push(track.event(key, &self.cwd, status, outcome, urgent));
    }

    pub fn detach_bash(&mut self, key: &str, confirmed: bool) -> Option<ToolTrack> {
        let track = self.tools.get(key)?;
        if normalized_tool_name(&track.name) != "bash"
            || (!confirmed && track.input["run_in_background"] != true)
        {
            return None;
        }
        self.tool_order.retain(|id| id != key);
        self.tools.remove(key)
    }

    pub fn on_tail_chunk(&mut self, key: &str, chunk: &str, out: &mut Vec<DriverEvent>) {
        let Some(track) = self.tools.get_mut(key) else {
            return;
        };
        track.append(chunk);
        let status = track.status;
        let mut events = Vec::new();
        self.emit_tool(key, status, None, false, &mut events);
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
        if str_of(frame, "task_type") != Some("local_bash")
            || frame.get("is_backgrounded").and_then(Value::as_bool) == Some(true)
        {
            return None;
        }
        let tool_key = str_of(frame, "tool_use_id")?;
        let track = self.tools.get(tool_key)?;
        if normalized_tool_name(&track.name) != "bash" {
            return None;
        }
        Some(TailRequest {
            tool_key: tool_key.to_owned(),
            session_id: str_of(frame, "session_id")?.to_owned(),
            task_id: str_of(frame, "task_id")?.to_owned(),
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
            .filter(|b| str_of(b, "type") == Some("tool_result"))
            .collect();
        let structured = (results.len() == 1)
            .then(|| frame.get("tool_use_result").cloned())
            .flatten();
        let parent = str_of(frame, "parent_tool_use_id");
        for result in results {
            let Some(id) = str_of(result, "tool_use_id") else {
                continue;
            };
            if parent == Some(id) || self.plan_tools.contains(id) {
                continue;
            }
            if !self.tools.contains_key(id) {
                continue;
            }
            let content = result.get("content");
            let blocks = content.and_then(Value::as_array);
            let image_result =
                blocks.is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "image"));
            let typed = blocks.is_some_and(|blocks| {
                s1_protocol::tool_result::mcp_name(&self.tools[id].name).is_some()
                    || blocks.iter().any(|block| block["type"] == "tool_reference")
            });
            let outcome = ToolOutcome {
                image_result,
                is_error: result.get("is_error").and_then(Value::as_bool) == Some(true),
                text: tool_result_text(result.get("content")),
                structured: structured
                    .clone()
                    .or_else(|| typed.then(|| content.cloned()).flatten()),
            };
            let executed = non_execution_kind(frame, id).is_none();
            let status = tool_result_status(frame, result, self.interrupted);
            stopped.push(id.to_owned());
            if let Some(track) = self.tools.get_mut(id) {
                track.status = status;
            }
            self.emit_tool(id, status, Some(&outcome), true, out);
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

    pub fn on_status(&mut self, frame: &Value, out: &mut Vec<DriverEvent>) {
        if !is_top_level(frame) {
            return;
        }
        if str_of(frame, "status") == Some("compacting") {
            if self.compaction.is_none() {
                let key = compaction_key(frame);
                self.compaction = Some(key.clone());
                self.compacted = false;
                out.push(compaction_row(key, ItemStatus::Running, None));
            }
            return;
        }
        let (status, reason) = match str_of(frame, "compact_result") {
            Some("success") => (ItemStatus::Completed, None),
            Some("failed") if !self.interrupted => {
                (ItemStatus::Failed, str_of(frame, "compact_error"))
            }
            Some(_) => (ItemStatus::Cancelled, None),
            None if frame["status"].is_null() && frame["permissionMode"].is_null() => {
                (ItemStatus::Cancelled, None)
            }
            None => return,
        };
        if let Some(key) = self.compaction.take() {
            self.compacted = status == ItemStatus::Completed;
            out.push(compaction_row(key, status, reason));
        }
    }

    pub fn on_compact_boundary(&mut self, frame: &Value, out: &mut Vec<DriverEvent>) {
        if !is_top_level(frame) || std::mem::take(&mut self.compacted) {
            return;
        }
        let key = self
            .compaction
            .take()
            .unwrap_or_else(|| compaction_key(frame));
        out.push(compaction_row(key, ItemStatus::Completed, None));
    }

    pub fn on_rate_limit(&mut self, frame: &Value) {
        if frame
            .get("rate_limit_info")
            .and_then(|i| str_of(i, "status"))
            == Some("rejected")
        {
            self.rejected_rate_limit = true;
        }
    }

    pub fn accept_steers(&mut self, frame: &Value) {
        if self.pending_steers.is_empty() {
            return;
        }
        if str_of(frame, "type") == Some("command_lifecycle") {
            let Some(uuid) = str_of(frame, "command_uuid") else {
                return;
            };
            if matches!(
                str_of(frame, "state"),
                Some("started" | "cancelled" | "discarded" | "refused")
            ) {
                self.pending_steers.retain(|steer| steer.uuid != uuid);
            }
            return;
        }
        for uuid in echoed_prompt_uuids(frame) {
            self.pending_steers.retain(|steer| steer.uuid != uuid);
        }
    }

    pub fn on_result(&mut self, frame: &Value, out: &mut Vec<DriverEvent>) -> bool {
        let reason = str_of(frame, "terminal_reason");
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
            str_of(frame, "result").map(str::to_owned)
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
            str_of(frame, "result")
        };
        if !self.emitted_text
            && let Some(text) = result_text.filter(|t| !t.is_empty())
        {
            let key = str_of(frame, "uuid")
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
                    .or_else(|| str_of(frame, "subtype").map(str::to_owned))
                    .unwrap_or_default();
                (StopReason::Failed, Some((code, detail)))
            }
        };
        let mut usage = usage_from_result(frame);
        usage.context_window = context_window(frame, self.model.as_deref());
        if self.model.is_some() {
            usage.model_id.clone_from(&self.model);
        }
        self.finish(stop, failure, usage, out);
        true
    }

    pub fn finish(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        usage: Usage,
        out: &mut Vec<DriverEvent>,
    ) {
        for key in std::mem::take(&mut self.tool_order) {
            if let Some(track) = self.tools.get_mut(&key) {
                track.status = ItemStatus::Cancelled;
            }
            self.emit_tool(&key, ItemStatus::Cancelled, None, true, out);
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
        if let Some(key) = self.compaction.take() {
            out.push(compaction_row(key, ItemStatus::Cancelled, None));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subagent::Subagents;
    use s1_protocol::item::ActionCode;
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
                turn: Turn::new(Content::Text("prompt".into()), Path::new(CWD)),
                tasks: TaskState::default(),
                subagents: Subagents::new(Path::new(CWD), &Default::default()),
                out: Vec::new(),
            }
        }

        fn feed(&mut self, frame: Value) -> bool {
            let mut ctx = Ctx {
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
                Some("system") if frame["subtype"] == "status" => {
                    self.turn.on_status(&frame, &mut out)
                }
                Some("result") => ended = self.turn.on_result(&frame, &mut out),
                _ => {}
            }
            self.subagents.observe(&frame, Some(&self.turn), &mut out);
            let out = self.subagents.close_before_turn_end(out);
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
        f.turn
            .finish(StopReason::Cancelled, None, Usage::default(), &mut f.out);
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
        assert_eq!(f.turn.tool_order, vec!["toolu_agent".to_owned()]);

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
            vec![DriverEvent::tool(
                "compact:cb1",
                ItemStatus::Completed,
                ItemBody::compaction()
            )]
        );
    }

    fn compactions(f: &mut Fixture) -> Vec<(String, ItemStatus, ItemBody)> {
        f.take()
            .into_iter()
            .filter_map(|event| match event {
                DriverEvent::Tool {
                    key, status, body, ..
                } => Some((key, status, body)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_compaction_runs_on_one_row_until_its_result() {
        let compacting = json!({"type": "system", "subtype": "status", "status": "compacting", "uuid": "st1", "session_id": "s"});
        let row = |status, body: ItemBody| ("compact:st1".to_owned(), status, body);
        let running = row(ItemStatus::Running, ItemBody::compaction());

        let mut f = Fixture::new();
        f.feed(
            json!({"type": "system", "subtype": "status", "status": "requesting", "uuid": "st0"}),
        );
        f.feed(compacting.clone());
        f.feed(compacting.clone());
        f.feed(json!({"type": "system", "subtype": "status", "status": null, "compact_result": "success", "uuid": "st2"}));
        f.feed(json!({"type": "system", "subtype": "compact_boundary", "uuid": "cb1", "compact_metadata": {"trigger": "auto"}}));
        assert_eq!(
            compactions(&mut f),
            [
                running.clone(),
                row(ItemStatus::Completed, ItemBody::compaction())
            ]
        );
        f.feed(json!({"type": "system", "subtype": "compact_boundary", "uuid": "cb2"}));
        assert_eq!(compactions(&mut f)[0].0, "compact:cb2");

        let failed = json!({"type": "system", "subtype": "status", "status": null, "compact_result": "failed", "compact_error": "API error", "uuid": "st3"});
        f.feed(compacting.clone());
        f.feed(failed.clone());
        assert_eq!(
            compactions(&mut f),
            [
                running.clone(),
                row(
                    ItemStatus::Failed,
                    ItemBody::compaction_failed(Some("API error"))
                )
            ]
        );

        f.feed(compacting.clone());
        f.turn.interrupted = true;
        f.feed(failed);
        assert_eq!(compactions(&mut f)[1].1, ItemStatus::Cancelled);

        f.feed(compacting);
        f.turn
            .finish(StopReason::Cancelled, None, Usage::default(), &mut f.out);
        assert_eq!(
            compactions(&mut f),
            [running, row(ItemStatus::Cancelled, ItemBody::compaction())]
        );
    }

    #[test]
    fn only_a_message_that_ends_the_turn_is_an_answer() {
        let mut f = Fixture::new();
        let mut phases = |message: &str, stop: &str| {
            f.feed(stream(
                json!({"type": "message_start", "message": {"id": message}}),
            ));
            for index in 0..2 {
                f.feed(stream(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": "Done."}})));
                f.feed(stream(
                    json!({"type": "content_block_stop", "index": index}),
                ));
            }
            f.feed(stream(
                json!({"type": "message_delta", "delta": {"stop_reason": stop}}),
            ));
            let events = f.take();
            events
                .into_iter()
                .filter(|event| matches!(event, DriverEvent::Phase { .. }))
                .collect::<Vec<_>>()
        };
        assert_eq!(phases("note", "tool_use"), []);
        let answer = |index| DriverEvent::Phase {
            key: format!("last:text:{index}"),
            phase: MessagePhase::Answer,
        };
        assert_eq!(phases("last", "end_turn"), [answer(0), answer(1)]);
    }

    #[test]
    fn each_request_reports_its_own_output_pace() {
        let mut f = Fixture::new();
        let mut request = |tokens: u64, ms: u64| {
            f.feed(stream(
                json!({"type": "message_start", "message": {"id": "m", "usage": {"input_tokens": 5}}}),
            ));
            f.feed(json!({"type": "assistant", "message": {"model": "claude-opus-5-5", "id": "m", "content": []}, "parent_tool_use_id": null}));
            f.turn.pace.reset();
            f.turn
                .pace
                .touch(Instant::now() - std::time::Duration::from_millis(ms));
            f.feed(stream(
                json!({"type": "message_delta", "delta": {}, "usage": {"output_tokens": tokens}}),
            ));
            f.take()
        };
        for tokens in [120, 40] {
            let events = request(tokens, 2_000);
            assert!(
                matches!(
                    events.as_slice(),
                    [DriverEvent::Generated(generated)]
                        if generated.tokens == tokens
                            && generated.ms >= 2_000
                            && generated.model.as_deref() == Some("claude-opus-5-5")
                ),
                "{events:?}"
            );
        }
        assert_eq!(request(0, 2_000), Vec::new());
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

        let mut subagents = Subagents::new(Path::new(CWD), &Default::default());
        let mut turn = Turn::new(Content::Text("p".into()), Path::new(CWD));
        let mut tasks = TaskState::default();
        let mut out = Vec::new();
        let mut ctx = Ctx {
            tasks: &mut tasks,
            signed_out: "",
        };
        turn.on_assistant(&explore_call(), &mut ctx, &mut out);
        subagents.observe(&explore_call(), Some(&turn), &mut out);
        out.clear();
        subagents.cancel_all(&mut out);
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
    fn parallel_calls_keep_the_tools_a_search_found_and_typed_mcp_blocks() {
        let mut f = Fixture::new();
        f.feed(json!({"type": "assistant", "message": {"id": "m", "role": "assistant", "content": [
            {"type": "tool_use", "id": "search", "name": "ToolSearch", "input": {"query": "issue"}},
            {"type": "tool_use", "id": "call", "name": "mcp__tracker__read_issue", "input": {"id": 48}}
        ]}, "parent_tool_use_id": null, "uuid": "u1"}));
        let found = json!([{"type": "tool_reference", "tool_name": "mcp__tracker__read_issue"}]);
        let issue = json!([{"type": "text", "text": "Issue 48"}]);
        f.take();
        f.feed(
            json!({"type": "user", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "search", "content": found},
            {"type": "tool_result", "tool_use_id": "call", "content": issue}
        ]}, "parent_tool_use_id": null, "uuid": "u2"}),
        );
        let bodies: Vec<_> = f
            .take()
            .into_iter()
            .filter_map(|event| match event {
                DriverEvent::Tool { body, .. } => Some(body),
                _ => None,
            })
            .collect();
        assert_eq!(
            bodies,
            [
                ItemBody::generic(
                    ActionCode::Call,
                    "ToolSearch",
                    Some("issue".into()),
                    Some(found)
                )
                .with_input(&json!({"query": "issue"})),
                ItemBody::mcp("tracker", "read_issue", &json!({"id": 48}), Some(issue)),
            ]
        );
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
    fn an_auth_failure_result_asks_to_sign_in() {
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
}
