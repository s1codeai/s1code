use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use s1_protocol::event::DeltaChannel;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus};
use s1_provider::DriverEvent;
use s1_provider::HeadTail;
use s1_provider::output::from_text;
use serde_json::{Value, json};

use crate::approval::{Lookup, display_command};
use crate::diff::change_body;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stream {
    Summary,
    Content,
}

impl Stream {
    fn field(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Content => "content",
        }
    }
}

pub fn reasoning_key(item_id: &str, stream: &str, index: u64) -> String {
    format!("{item_id}:{stream}:{index}")
}

struct Command {
    command: String,
    cwd: Option<String>,
    exit_code: Option<i32>,
    duration_ms: Option<u64>,
    output: HeadTail,
    final_output: Option<String>,
    process_id: Option<String>,
}

enum Kind {
    Command(Box<Command>),
    Files(Vec<Value>),
    Other(ItemBody),
}

struct Tool {
    turn_id: String,
    status: ItemStatus,
    pending: bool,
    kind: Kind,
    keys: Vec<String>,
}

pub struct Items {
    cwd: PathBuf,
    tools: HashMap<String, Tool>,
    reasoning: HashMap<String, BTreeSet<(Stream, u64)>>,
    pending: HashSet<String>,
}

pub struct Spawn {
    pub key: String,
    pub thread: String,
    pub title: Option<String>,
    pub model: Option<String>,
}

fn subagent_name(item: &Value) -> Option<String> {
    str_of(item, "agentPath")
        .and_then(|path| path.rsplit('/').next())
        .and_then(|name| trimmed(Some(name)))
        .map(|name| name.replace('_', " "))
}

pub fn user_text(item: &Value) -> Option<String> {
    let text: Vec<&str> = item
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|part| str_of(part, "type") == Some("text"))
        .filter_map(|part| str_of(part, "text"))
        .collect();
    trimmed(Some(&text.join("\n")))
}

pub fn item_status(status: Option<&str>) -> ItemStatus {
    match status {
        Some("completed") => ItemStatus::Completed,
        Some("failed") => ItemStatus::Failed,
        Some("declined" | "interrupted") => ItemStatus::Cancelled,
        _ => ItemStatus::Running,
    }
}

fn plan_status(status: Option<&str>) -> PlanEntryStatus {
    match status {
        Some("completed") => PlanEntryStatus::Completed,
        Some("inProgress") => PlanEntryStatus::InProgress,
        _ => PlanEntryStatus::Pending,
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn plan_entries(params: &Value) -> Vec<PlanEntry> {
    params
        .get("plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, step)| PlanEntry {
            content: trimmed(str_of(step, "step")).unwrap_or_else(|| format!("Step {}", index + 1)),
            status: plan_status(str_of(step, "status")),
        })
        .collect()
}

fn web_search_target(item: &Value) -> Option<String> {
    let action = item.get("action").filter(|a| !a.is_null());
    let query = str_of(item, "query");
    let candidates: Vec<Option<&str>> = match action.and_then(|a| str_of(a, "type")) {
        Some("search") => {
            let action = action.unwrap_or(&Value::Null);
            let mut values: Vec<Option<&str>> = action
                .get("queries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(Value::as_str)
                .collect();
            values.push(str_of(action, "query"));
            values.push(query);
            values
        }
        Some("openPage") => vec![action.and_then(|a| str_of(a, "url")), query],
        Some("findInPage") => vec![
            action.and_then(|a| str_of(a, "pattern")),
            action.and_then(|a| str_of(a, "url")),
            query,
        ],
        _ => vec![query],
    };
    candidates.into_iter().find_map(trimmed)
}

fn mcp_result(item: &Value) -> Option<Value> {
    let result = item.get("result").filter(|r| !r.is_null()).cloned();
    match item.get("error").and_then(|e| str_of(e, "message")) {
        None => result,
        Some(message) => Some(match result {
            Some(result) => json!({ "error": message, "result": result }),
            None => json!({ "error": message }),
        }),
    }
}

fn dynamic_result(item: &Value) -> Option<Value> {
    match item.get("contentItems").filter(|c| !c.is_null()) {
        Some(content) => Some(content.clone()),
        None => (item.get("success").and_then(Value::as_bool) == Some(false))
            .then(|| json!({ "success": false })),
    }
}

fn other_body(item: &Value) -> Option<(ItemBody, ItemStatus)> {
    let kind = str_of(item, "type")?;
    let status = item_status(str_of(item, "status"));
    let body = match kind {
        "mcpToolCall" | "dynamicToolCall" => {
            let (server, result) = if kind == "mcpToolCall" {
                (str_of(item, "server"), mcp_result(item))
            } else {
                (str_of(item, "namespace"), dynamic_result(item))
            };
            let tool = str_of(item, "tool").unwrap_or_default();
            s1_provider::delegation::delegation_body(
                server.unwrap_or_default(),
                tool,
                item.get("arguments").unwrap_or(&Value::Null),
                result.as_ref(),
            )
            .unwrap_or_else(|| ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Call,
                tool: tool.to_owned(),
                target: trimmed(server),
                result,
            })
        }
        "collabAgentToolCall" => {
            let tool = str_of(item, "tool")?;
            let states = item.get("agentsStates").and_then(Value::as_object);
            let (action, result) = if tool == "spawnAgent" {
                let message = states.and_then(|states| {
                    states
                        .values()
                        .find_map(|state| trimmed(str_of(state, "message")))
                });
                (ActionCode::Delegate, message.map(Value::String))
            } else {
                (
                    ActionCode::Call,
                    states
                        .filter(|states| !states.is_empty())
                        .cloned()
                        .map(Value::Object),
                )
            };
            ItemBody::Generic {
                viewed_image_path: None,
                action,
                tool: tool.to_owned(),
                target: trimmed(str_of(item, "prompt")),
                result,
            }
        }
        "plan" => ItemBody::ProposedPlan {
            text: str_of(item, "text").unwrap_or_default().to_owned(),
        },
        "webSearch" => ItemBody::Generic {
            viewed_image_path: None,
            action: ActionCode::Search,
            tool: "web_search".into(),
            target: web_search_target(item),
            result: {
                let results = s1_protocol::item::WebResult::from_array(&item["results"]);
                (!results.is_empty()).then(|| json!({"web_results": results}))
            },
        },
        "imageView" => ItemBody::Generic {
            viewed_image_path: trimmed(str_of(item, "path"))
                .filter(|path| s1_protocol::attachment::workspace_image_mime(path).is_some()),
            action: ActionCode::Read,
            tool: "view_image".into(),
            target: trimmed(str_of(item, "path")),
            result: None,
        },
        "imageGeneration" => {
            let image_status = match str_of(item, "status") {
                Some("completed") => ItemStatus::Completed,
                Some("failed") => ItemStatus::Failed,
                _ if item.get("failure").is_some_and(|f| !f.is_null()) => ItemStatus::Failed,
                _ => ItemStatus::Running,
            };
            return Some((
                ItemBody::Generic {
                    viewed_image_path: None,
                    action: ActionCode::Call,
                    tool: "image_generation".into(),
                    target: trimmed(str_of(item, "revisedPrompt")),
                    result: str_of(item, "savedPath").map(|p| json!(p)),
                },
                image_status,
            ));
        }
        "contextCompaction" => ItemBody::Generic {
            viewed_image_path: None,
            action: ActionCode::Call,
            tool: "context_compaction".into(),
            target: None,
            result: None,
        },
        _ => return None,
    };
    Some((body, status))
}

impl Lookup for Items {
    fn file_changes(&self, item_id: &str) -> Vec<(String, Value)> {
        match self.tools.get(item_id).map(|t| &t.kind) {
            Some(Kind::Files(changes)) => changes
                .iter()
                .filter_map(|c| {
                    Some((
                        str_of(c, "path")?.to_owned(),
                        c.get("kind").cloned().unwrap_or(Value::Null),
                    ))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn tool_key(&self, item_id: &str) -> Option<String> {
        self.tools.get(item_id)?.keys.first().cloned()
    }
}

impl Items {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            tools: HashMap::new(),
            reasoning: HashMap::new(),
            pending: HashSet::new(),
        }
    }

    pub fn has_running(&self) -> bool {
        self.tools
            .values()
            .any(|t| matches!(t.kind, Kind::Command(_)) && !t.status.is_terminal())
    }

    pub fn running_processes(&self, turn_id: &str) -> Vec<String> {
        let mut ids: Vec<String> = self
            .tools
            .values()
            .filter(|t| t.turn_id == turn_id && !t.status.is_terminal())
            .filter_map(|t| match &t.kind {
                Kind::Command(c) => c.process_id.clone(),
                _ => None,
            })
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn is_progress(method: &str, params: &Value) -> bool {
        match method {
            "item/agentMessage/delta" | "item/plan/delta" | "turn/plan/updated" => true,
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                str_of(params, "delta").is_some_and(|d| !d.is_empty())
            }
            "item/started" => !matches!(
                params.get("item").and_then(|i| str_of(i, "type")),
                Some("userMessage" | "contextCompaction" | "subAgentActivity")
            ),
            _ => false,
        }
    }

    pub fn on_notification(&mut self, method: &str, params: &Value, out: &mut Vec<DriverEvent>) {
        let turn_id = str_of(params, "turnId").unwrap_or_default();
        match method {
            "item/agentMessage/delta" => {
                if let (Some(item_id), Some(delta)) =
                    (str_of(params, "itemId"), str_of(params, "delta"))
                    && !delta.is_empty()
                {
                    out.push(DriverEvent::Text {
                        key: item_id.to_owned(),
                        channel: DeltaChannel::Message,
                        delta: delta.to_owned(),
                    });
                }
            }
            "item/reasoning/summaryTextDelta" => {
                self.reasoning_delta(params, Stream::Summary, "summaryIndex", out)
            }
            "item/reasoning/textDelta" => {
                self.reasoning_delta(params, Stream::Content, "contentIndex", out)
            }
            "item/commandExecution/outputDelta" => self.output_delta(turn_id, params, out),
            "turn/plan/updated" => out.push(DriverEvent::Plan {
                entries: plan_entries(params),
            }),
            "item/started" | "item/completed" => {
                if let Some(item) = params.get("item") {
                    self.on_item(turn_id, item, method == "item/completed", out);
                }
            }
            _ => {}
        }
    }

    fn reasoning_delta(
        &mut self,
        params: &Value,
        stream: Stream,
        index_key: &str,
        out: &mut Vec<DriverEvent>,
    ) {
        let (Some(item_id), Some(delta)) = (str_of(params, "itemId"), str_of(params, "delta"))
        else {
            return;
        };
        if delta.is_empty() {
            return;
        }
        let index = params.get(index_key).and_then(Value::as_u64).unwrap_or(0);
        self.reasoning
            .entry(item_id.to_owned())
            .or_default()
            .insert((stream, index));
        out.push(DriverEvent::Text {
            key: reasoning_key(item_id, stream.field(), index),
            channel: DeltaChannel::Thought,
            delta: delta.to_owned(),
        });
    }

    fn complete_reasoning(&mut self, item: &Value, out: &mut Vec<DriverEvent>) {
        let Some(item_id) = str_of(item, "id") else {
            return;
        };
        let mut parts = self.reasoning.remove(item_id).unwrap_or_default();
        let streamed = parts.clone();
        for stream in [Stream::Summary, Stream::Content] {
            let count = item
                .get(stream.field())
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            for index in 0..count as u64 {
                parts.insert((stream, index));
            }
        }
        for (stream, index) in parts {
            let final_text = item
                .get(stream.field())
                .and_then(Value::as_array)
                .and_then(|a| a.get(index as usize))
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty());
            let key = reasoning_key(item_id, stream.field(), index);
            match final_text {
                Some(text) => out.push(DriverEvent::TextDone {
                    key,
                    channel: DeltaChannel::Thought,
                    text: Some(text.to_owned()),
                }),
                None if streamed.contains(&(stream, index)) => out.push(DriverEvent::TextDone {
                    key,
                    channel: DeltaChannel::Thought,
                    text: None,
                }),
                None => {}
            }
        }
    }

    fn on_item(
        &mut self,
        turn_id: &str,
        item: &Value,
        completed: bool,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(item_id) = str_of(item, "id") else {
            return;
        };
        match str_of(item, "type") {
            Some("agentMessage") if completed => out.push(DriverEvent::TextDone {
                key: item_id.to_owned(),
                channel: DeltaChannel::Message,
                text: Some(str_of(item, "text").unwrap_or_default().to_owned()),
            }),
            Some("reasoning") if completed => self.complete_reasoning(item, out),
            Some("commandExecution") => self.command_item(turn_id, item_id, item, out),
            Some("fileChange") => self.file_item(turn_id, item_id, item, out),
            Some("imageView") if !completed => {}
            Some("subAgentActivity") => self.subagent_item(turn_id, item, out),
            Some(_) => {
                if let Some((body, status)) = other_body(item) {
                    let tool = self
                        .tools
                        .entry(item_id.to_owned())
                        .or_insert_with(|| Tool {
                            turn_id: turn_id.to_owned(),
                            status,
                            pending: false,
                            kind: Kind::Other(body.clone()),
                            keys: vec![item_id.to_owned()],
                        });
                    tool.status = if completed && status == ItemStatus::Running {
                        ItemStatus::Completed
                    } else {
                        status
                    };
                    tool.kind = Kind::Other(body);
                    self.emit(item_id, true, out);
                }
            }
            None => {}
        }
    }

    pub fn spawned(method: &str, params: &Value) -> Vec<Spawn> {
        let Some(item) = params
            .get("item")
            .filter(|_| matches!(method, "item/started" | "item/completed"))
        else {
            return Vec::new();
        };
        let model = trimmed(str_of(item, "model"));
        match str_of(item, "type") {
            Some("subAgentActivity") if str_of(item, "kind") == Some("started") => {
                trimmed(str_of(item, "agentThreadId"))
                    .map(|thread| Spawn {
                        key: format!("subagent:{thread}"),
                        thread,
                        title: subagent_name(item),
                        model,
                    })
                    .into_iter()
                    .collect()
            }
            Some("collabAgentToolCall") if str_of(item, "tool") == Some("spawnAgent") => {
                let id = str_of(item, "id").unwrap_or_default();
                item.get("receiverThreadIds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .enumerate()
                    .map(|(index, thread)| Spawn {
                        key: if index == 0 {
                            id.to_owned()
                        } else {
                            format!("{id}:{thread}")
                        },
                        thread: thread.to_owned(),
                        title: None,
                        model: model.clone(),
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn on_child(
        &mut self,
        thread: &str,
        method: &str,
        params: &Value,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(item) = params.get("item").filter(|_| method == "item/completed") else {
            return;
        };
        if str_of(item, "type") != Some("agentMessage")
            || !matches!(str_of(item, "phase"), None | Some("final_answer"))
        {
            return;
        }
        let Some(text) = trimmed(str_of(item, "text")) else {
            return;
        };
        let key = format!("subagent:{thread}");
        let Some(Tool {
            kind: Kind::Other(ItemBody::Generic { result, .. }),
            ..
        }) = self.tools.get_mut(&key)
        else {
            return;
        };
        *result = Some(Value::String(text));
        self.emit(&key, true, out);
    }

    fn subagent_item(&mut self, turn_id: &str, item: &Value, out: &mut Vec<DriverEvent>) {
        let Some(thread) = trimmed(str_of(item, "agentThreadId")) else {
            return;
        };
        let status = match str_of(item, "kind") {
            Some("completed") => ItemStatus::Completed,
            Some("interrupted") => ItemStatus::Cancelled,
            _ => ItemStatus::Running,
        };
        let name = subagent_name(item);
        let key = format!("subagent:{thread}");
        let tool = self.tools.entry(key.clone()).or_insert_with(|| Tool {
            turn_id: turn_id.to_owned(),
            status,
            pending: false,
            kind: Kind::Other(ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Delegate,
                tool: "subAgent".into(),
                target: None,
                result: None,
            }),
            keys: vec![key.clone()],
        });
        tool.status = status;
        if let Kind::Other(ItemBody::Generic { target, .. }) = &mut tool.kind
            && target.is_none()
        {
            *target = name;
        }
        self.emit(&key, true, out);
    }

    fn command_item(
        &mut self,
        turn_id: &str,
        item_id: &str,
        item: &Value,
        out: &mut Vec<DriverEvent>,
    ) {
        let pending = self.pending.contains(item_id);
        let tool = self
            .tools
            .entry(item_id.to_owned())
            .or_insert_with(|| Tool {
                turn_id: turn_id.to_owned(),
                status: ItemStatus::Running,
                pending,
                kind: Kind::Command(Box::new(Command {
                    command: String::new(),
                    cwd: None,
                    exit_code: None,
                    duration_ms: None,
                    output: HeadTail::default(),
                    final_output: None,
                    process_id: None,
                })),
                keys: vec![item_id.to_owned()],
            });
        tool.status = item_status(str_of(item, "status"));
        if !turn_id.is_empty() {
            tool.turn_id = turn_id.to_owned();
        }
        if let Kind::Command(command) = &mut tool.kind {
            if let Some(text) = str_of(item, "command") {
                command.command = text.to_owned();
            }
            if let Some(cwd) = trimmed(str_of(item, "cwd")) {
                command.cwd = Some(cwd);
            }
            command.exit_code = item
                .get("exitCode")
                .and_then(Value::as_i64)
                .map(|c| c as i32)
                .or(command.exit_code);
            command.duration_ms = item
                .get("durationMs")
                .and_then(Value::as_u64)
                .or(command.duration_ms);
            if let Some(pid) = str_of(item, "processId") {
                command.process_id = Some(pid.to_owned());
            }
            if let Some(output) = str_of(item, "aggregatedOutput") {
                command.final_output = Some(output.to_owned());
            }
        }
        self.emit(item_id, true, out);
    }

    fn output_delta(&mut self, turn_id: &str, params: &Value, out: &mut Vec<DriverEvent>) {
        let (Some(item_id), Some(delta)) = (str_of(params, "itemId"), str_of(params, "delta"))
        else {
            return;
        };
        let tool = self
            .tools
            .entry(item_id.to_owned())
            .or_insert_with(|| Tool {
                turn_id: turn_id.to_owned(),
                status: ItemStatus::Running,
                pending: false,
                kind: Kind::Command(Box::new(Command {
                    command: String::new(),
                    cwd: None,
                    exit_code: None,
                    duration_ms: None,
                    output: HeadTail::default(),
                    final_output: None,
                    process_id: None,
                })),
                keys: vec![item_id.to_owned()],
            });
        if let Kind::Command(command) = &mut tool.kind {
            command.output.push_str(delta);
            self.emit(item_id, false, out);
        }
    }

    fn file_item(
        &mut self,
        turn_id: &str,
        item_id: &str,
        item: &Value,
        out: &mut Vec<DriverEvent>,
    ) {
        let changes: Vec<Value> = item
            .get("changes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let pending = self.pending.contains(item_id);
        let tool = self
            .tools
            .entry(item_id.to_owned())
            .or_insert_with(|| Tool {
                turn_id: turn_id.to_owned(),
                status: ItemStatus::Running,
                pending,
                kind: Kind::Files(Vec::new()),
                keys: Vec::new(),
            });
        tool.status = item_status(str_of(item, "status"));
        let previous_keys = std::mem::take(&mut tool.keys);
        let previous_changes = match std::mem::replace(&mut tool.kind, Kind::Files(Vec::new())) {
            Kind::Files(old) => old,
            _ => Vec::new(),
        };
        tool.keys = file_keys(item_id, changes.len());
        tool.kind = Kind::Files(changes);
        let status = if tool.status.is_terminal() {
            tool.status
        } else {
            ItemStatus::Cancelled
        };
        let stale: Vec<(String, Value)> = previous_keys
            .into_iter()
            .zip(previous_changes)
            .filter(|(k, _)| !tool.keys.contains(k))
            .collect();
        self.emit(item_id, true, out);
        for (key, change) in stale {
            if let Some(body) = change_body(&change, &self.cwd) {
                out.push(DriverEvent::Tool {
                    key,
                    status,
                    body,
                    urgent: true,
                });
            }
        }
    }

    fn effective_status(tool: &Tool) -> ItemStatus {
        if tool.pending && tool.status == ItemStatus::Running {
            ItemStatus::Pending
        } else {
            tool.status
        }
    }

    fn emit(&self, item_id: &str, urgent: bool, out: &mut Vec<DriverEvent>) {
        let Some(tool) = self.tools.get(item_id) else {
            return;
        };
        let status = Self::effective_status(tool);
        match &tool.kind {
            Kind::Command(command) => out.push(DriverEvent::Tool {
                key: tool.keys[0].clone(),
                status,
                body: ItemBody::ExecCommand {
                    command: display_command(&command.command),
                    cwd: command.cwd.clone(),
                    exit_code: command.exit_code,
                    duration_ms: command.duration_ms,
                    output: match &command.final_output {
                        Some(text) => from_text(text),
                        None => command.output.to_output(),
                    },
                },
                urgent,
            }),
            Kind::Files(changes) => {
                for (key, change) in tool.keys.iter().zip(changes) {
                    if let Some(body) = change_body(change, &self.cwd) {
                        out.push(DriverEvent::Tool {
                            key: key.clone(),
                            status,
                            body,
                            urgent,
                        });
                    }
                }
            }
            Kind::Other(body) => out.push(DriverEvent::Tool {
                key: tool.keys[0].clone(),
                status,
                body: body.clone(),
                urgent,
            }),
        }
    }

    pub fn set_pending(
        &mut self,
        item_id: &str,
        pending: bool,
        announce: bool,
        out: &mut Vec<DriverEvent>,
    ) {
        if pending {
            self.pending.insert(item_id.to_owned());
        } else {
            self.pending.remove(item_id);
        }
        let Some(tool) = self.tools.get_mut(item_id) else {
            return;
        };
        if tool.pending == pending {
            return;
        }
        tool.pending = pending;
        if announce && tool.status == ItemStatus::Running {
            self.emit(item_id, true, out);
        }
    }

    pub fn cancel_running(&mut self, turn_id: Option<&str>, out: &mut Vec<DriverEvent>) {
        let ids: Vec<String> = self
            .tools
            .iter()
            .filter(|(_, t)| !t.status.is_terminal() && turn_id.is_none_or(|id| t.turn_id == id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(tool) = self.tools.get_mut(&id) {
                tool.status = ItemStatus::Cancelled;
                tool.pending = false;
            }
            self.pending.remove(&id);
            self.emit(&id, true, out);
        }
    }

    pub fn prune(&mut self) {
        self.tools.retain(|_, t| !t.status.is_terminal());
        self.reasoning.clear();
    }
}

fn file_keys(item_id: &str, count: usize) -> Vec<String> {
    if count == 1 {
        vec![item_id.to_owned()]
    } else {
        (0..count).map(|i| format!("{item_id}_{i}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::item::CommandOutput;

    fn run(items: &mut Items, method: &str, params: Value) -> Vec<DriverEvent> {
        let mut out = Vec::new();
        items.on_notification(method, &params, &mut out);
        out
    }

    #[test]
    fn native_and_dynamic_delegation_calls_are_visible() {
        let spawn = json!({
            "type": "collabAgentToolCall", "id": "spawn", "tool": "spawnAgent",
            "prompt": "Review the parser", "status": "completed", "receiverThreadIds": ["c"],
            "agentsStates": {"c": {"status": "running", "message": null}}
        });
        assert!(matches!(other_body(&spawn), Some((ItemBody::Generic {
            action: ActionCode::Delegate, target: Some(title), result: None, ..
        }, ItemStatus::Completed)) if title == "Review the parser"));
        let wait = json!({"type":"collabAgentToolCall","tool":"wait","status":"interrupted"});
        assert!(matches!(
            other_body(&wait),
            Some((
                ItemBody::Generic {
                    action: ActionCode::Call,
                    ..
                },
                ItemStatus::Cancelled
            ))
        ));
        let dynamic = json!({"type":"dynamicToolCall","namespace":"s1code-direct",
            "tool":"delegate_task","arguments":{"title":"Inspect"},"status":"inProgress"});
        assert!(
            matches!(other_body(&dynamic), Some((ItemBody::Delegation { task, .. },
            ItemStatus::Running)) if task == "Inspect")
        );
    }

    #[test]
    fn native_subagent_activity_is_one_delegation_row() {
        let mut items = Items::new(PathBuf::from("/w"));
        let started = run(
            &mut items,
            "item/completed",
            json!({ "threadId": "t", "turnId": "u", "item": {
                "type": "subAgentActivity", "id": "call_1", "kind": "started", "model": "gpt-6.2-sol",
                "agentThreadId": "child", "agentPath": "/root/codex_test" } }),
        );
        assert!(matches!(started.as_slice(), [DriverEvent::Tool {
            key, status: ItemStatus::Running,
            body: ItemBody::Generic { action: ActionCode::Delegate, target: Some(title), .. }, ..
        }] if key == "subagent:child" && title == "codex test"));
        let done = run(
            &mut items,
            "item/completed",
            json!({ "threadId": "t", "turnId": "u", "item": {
                "type": "subAgentActivity", "id": "subagent-completed-x", "kind": "completed",
                "agentThreadId": "child", "agentPath": "/root/codex_test" } }),
        );
        assert!(matches!(done.as_slice(), [DriverEvent::Tool {
            key, status: ItemStatus::Completed, ..
        }] if key == "subagent:child"));
    }

    #[test]
    fn plan_items_become_proposed_plans_like_t3() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "item/completed",
            json!({ "threadId": "t", "turnId": "u", "item": { "type": "plan", "id": "p1", "text": "1. Read" } }),
        );
        assert!(out.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { body: ItemBody::ProposedPlan { text }, status: ItemStatus::Completed, .. } if text == "1. Read"
        )));
    }

    #[test]
    fn agent_message_deltas_and_completion() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "item/agentMessage/delta",
            json!({ "threadId": "t", "turnId": "u", "itemId": "msg_1", "delta": "I’ll" }),
        );
        assert_eq!(
            out,
            vec![DriverEvent::Text {
                key: "msg_1".into(),
                channel: DeltaChannel::Message,
                delta: "I’ll".into()
            }]
        );
        let out = run(
            &mut items,
            "item/completed",
            json!({
                "item": { "type": "agentMessage", "id": "msg_1", "text": "I’ll write it.", "phase": "commentary",
                          "memoryCitation": null, "delivery": null, "questions": null },
                "threadId": "t", "turnId": "u", "completedAtMs": 1
            }),
        );
        assert_eq!(
            out,
            vec![DriverEvent::TextDone {
                key: "msg_1".into(),
                channel: DeltaChannel::Message,
                text: Some("I’ll write it.".into())
            }]
        );
    }

    #[test]
    fn reasoning_summary_parts_stream_and_complete() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "item/reasoning/summaryTextDelta",
            json!({ "threadId": "t", "turnId": "u", "itemId": "rs_1", "delta": "**Waiting**", "summaryIndex": 0 }),
        );
        assert_eq!(
            out,
            vec![DriverEvent::Text {
                key: "rs_1:summary:0".into(),
                channel: DeltaChannel::Thought,
                delta: "**Waiting**".into()
            }]
        );
        let out = run(
            &mut items,
            "item/completed",
            json!({
                "item": { "type": "reasoning", "id": "rs_1", "summary": ["**Waiting**", "**Editing**"], "content": [] },
                "threadId": "t", "turnId": "u", "completedAtMs": 2
            }),
        );
        assert_eq!(
            out,
            vec![
                DriverEvent::TextDone {
                    key: "rs_1:summary:0".into(),
                    channel: DeltaChannel::Thought,
                    text: Some("**Waiting**".into())
                },
                DriverEvent::TextDone {
                    key: "rs_1:summary:1".into(),
                    channel: DeltaChannel::Thought,
                    text: Some("**Editing**".into())
                },
            ]
        );
    }

    fn command_item(status: &str, output: Value, exit: Value) -> Value {
        json!({
            "type": "commandExecution", "id": "exec-1", "pluginId": null, "scriptPath": null,
            "command": "/bin/zsh -lc \"echo hi\"", "cwd": "/w", "processId": "44027",
            "source": "unifiedExecStartup", "status": status, "commandActions": [],
            "aggregatedOutput": output, "exitCode": exit, "durationMs": if status == "completed" { json!(3903) } else { Value::Null }
        })
    }

    #[test]
    fn command_lifecycle_with_output_and_pending() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "item/started",
            json!({ "item": command_item("inProgress", Value::Null, Value::Null), "threadId": "t", "turnId": "u", "startedAtMs": 1 }),
        );
        assert_eq!(
            out,
            vec![DriverEvent::Tool {
                key: "exec-1".into(),
                status: ItemStatus::Running,
                body: ItemBody::ExecCommand {
                    command: "echo hi".into(),
                    cwd: Some("/w".into()),
                    exit_code: None,
                    duration_ms: None,
                    output: CommandOutput::default(),
                },
                urgent: true,
            }]
        );
        assert_eq!(items.running_processes("u"), vec!["44027".to_owned()]);
        let mut out = Vec::new();
        items.set_pending("exec-1", true, true, &mut out);
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Pending,
                ..
            }]
        ));
        let mut out = Vec::new();
        items.set_pending("exec-1", false, true, &mut out);
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Running,
                ..
            }]
        ));
        let out = run(
            &mut items,
            "item/commandExecution/outputDelta",
            json!({ "threadId": "t", "turnId": "u", "itemId": "exec-1", "delta": "hi\n" }),
        );
        match out.as_slice() {
            [
                DriverEvent::Tool {
                    urgent: false,
                    status: ItemStatus::Running,
                    body: ItemBody::ExecCommand { output, .. },
                    ..
                },
            ] => {
                assert_eq!(output.head, "hi\n");
            }
            other => panic!("unexpected {other:?}"),
        }
        let out = run(
            &mut items,
            "item/completed",
            json!({ "item": command_item("completed", json!("hi\n"), json!(0)), "threadId": "t", "turnId": "u", "completedAtMs": 2 }),
        );
        match out.as_slice() {
            [
                DriverEvent::Tool {
                    status: ItemStatus::Completed,
                    urgent: true,
                    body:
                        ItemBody::ExecCommand {
                            exit_code,
                            duration_ms,
                            output,
                            ..
                        },
                    ..
                },
            ] => {
                assert_eq!(*exit_code, Some(0));
                assert_eq!(*duration_ms, Some(3903));
                assert_eq!(output.head, "hi\n");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(!items.has_running());
    }

    #[test]
    fn declined_command_is_cancelled() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "item/completed",
            json!({ "item": command_item("declined", Value::Null, Value::Null), "threadId": "t", "turnId": "u", "completedAtMs": 2 }),
        );
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Cancelled,
                ..
            }]
        ));
    }

    #[test]
    fn file_changes_use_item_key_or_indexed_keys() {
        let mut items = Items::new(PathBuf::from("/home/u/repo"));
        let single = json!({
            "item": { "type": "fileChange", "id": "exec-114e", "status": "inProgress",
                      "changes": [{ "path": "/home/u/repo/.probe.txt", "kind": { "type": "add" }, "diff": "fixture.\n" }] },
            "threadId": "t", "turnId": "u", "startedAtMs": 1
        });
        let out = run(&mut items, "item/started", single);
        match out.as_slice() {
            [
                DriverEvent::Tool {
                    key,
                    status: ItemStatus::Running,
                    body:
                        ItemBody::EditDiff {
                            action,
                            path,
                            added,
                            ..
                        },
                    ..
                },
            ] => {
                assert_eq!(key, "exec-114e");
                assert_eq!(*action, ActionCode::Create);
                assert_eq!(path, ".probe.txt");
                assert_eq!(*added, 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(items.tool_key("exec-114e").as_deref(), Some("exec-114e"));
        assert_eq!(
            items.file_changes("exec-114e"),
            vec![(
                "/home/u/repo/.probe.txt".to_owned(),
                json!({ "type": "add" })
            )]
        );
        let multi = json!({
            "item": { "type": "fileChange", "id": "fc2", "status": "completed",
                      "changes": [
                          { "path": "/home/u/repo/a", "kind": { "type": "update", "move_path": null }, "diff": "@@ -1 +1 @@\n-a\n+b\n" },
                          { "path": "/home/u/repo/b", "kind": { "type": "delete" }, "diff": "x\n" }
                      ] },
            "threadId": "t", "turnId": "u", "completedAtMs": 1
        });
        let out = run(&mut items, "item/completed", multi);
        let keys: Vec<(&str, ItemStatus)> = out
            .iter()
            .map(|e| match e {
                DriverEvent::Tool { key, status, .. } => (key.as_str(), *status),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(
            keys,
            vec![
                ("fc2_0", ItemStatus::Completed),
                ("fc2_1", ItemStatus::Completed)
            ]
        );
    }

    #[test]
    fn plan_updates_and_generic_tools() {
        let mut items = Items::new(PathBuf::from("/w"));
        let out = run(
            &mut items,
            "turn/plan/updated",
            json!({ "threadId": "t", "turnId": "u", "explanation": null, "plan": [
                { "step": "Inspect package.json", "status": "inProgress" },
                { "step": " ", "status": "pending" },
                { "step": "Report", "status": "completed" }
            ]}),
        );
        assert_eq!(
            out,
            vec![DriverEvent::Plan {
                entries: vec![
                    PlanEntry {
                        content: "Inspect package.json".into(),
                        status: PlanEntryStatus::InProgress
                    },
                    PlanEntry {
                        content: "Step 2".into(),
                        status: PlanEntryStatus::Pending
                    },
                    PlanEntry {
                        content: "Report".into(),
                        status: PlanEntryStatus::Completed
                    },
                ]
            }]
        );
        let out = run(
            &mut items,
            "item/completed",
            json!({ "item": { "type": "mcpToolCall", "id": "m1", "server": "linear", "tool": "list_issues",
                              "status": "failed", "arguments": {}, "result": null, "error": { "message": "denied" } },
                    "threadId": "t", "turnId": "u", "completedAtMs": 1 }),
        );
        assert_eq!(
            out,
            vec![DriverEvent::Tool {
                key: "m1".into(),
                status: ItemStatus::Failed,
                body: ItemBody::Generic {
                    viewed_image_path: None,
                    action: ActionCode::Call,
                    tool: "list_issues".into(),
                    target: Some("linear".into()),
                    result: Some(json!({ "error": "denied" })),
                },
                urgent: true,
            }]
        );
        let out = run(
            &mut items,
            "item/started",
            json!({ "item": { "type": "webSearch", "id": "ws", "query": "", "action": { "type": "search", "query": "rust tokio", "queries": null }, "results": null },
                    "threadId": "t", "turnId": "u", "startedAtMs": 1 }),
        );
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool { status: ItemStatus::Running, body: ItemBody::Generic { action: ActionCode::Search, target: Some(t), .. }, .. }] if t == "rust tokio"
        ));
        let out = run(
            &mut items,
            "item/completed",
            json!({ "item": { "type": "webSearch", "id": "ws", "query": "rust tokio", "action": null, "results": null },
                    "threadId": "t", "turnId": "u", "completedAtMs": 2 }),
        );
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Completed,
                ..
            }]
        ));
    }

    #[test]
    fn completed_tool_items_keep_workspace_images_and_search_results() {
        let mut items = Items::new(PathBuf::from("/w"));
        for (item, field, expected) in [
            (
                json!({"type":"imageView","id":"im","path":"/w/mockup.png"}),
                "viewed_image_path",
                json!("/w/mockup.png"),
            ),
            (
                json!({"type":"webSearch","id":"ws","query":"parser","results":[{"title":"Parser docs","url":"https://example.com/","snippet":"API reference"}]}),
                "result",
                json!({"web_results":[{"title":"Parser docs","url":"https://example.com/","snippet":"API reference"}]}),
            ),
        ] {
            let events = run(
                &mut items,
                "item/completed",
                json!({"item":item,"threadId":"t","turnId":"u"}),
            );
            assert!(
                matches!(events.as_slice(), [DriverEvent::Tool { body, status: ItemStatus::Completed, .. }]
                if serde_json::to_value(body).unwrap()[field] == expected)
            );
        }
    }

    #[test]
    fn recorded_web_search_keeps_result_title_url_and_snippet() {
        let frame: Value =
            serde_json::from_str(include_str!("../tests/fixtures/web-search-completed.json"))
                .unwrap();
        let mut items = Items::new(PathBuf::from("/w"));
        let events = run(
            &mut items,
            frame["method"].as_str().unwrap(),
            frame["params"].clone(),
        );
        let native = &frame["params"]["item"]["results"][0];
        assert!(matches!(
            events.as_slice(),
            [DriverEvent::Tool { status: ItemStatus::Completed, body: ItemBody::Generic { result: Some(result), .. }, .. }]
                if result["web_results"] == json!([{"title": native["title"], "url": native["url"], "snippet": native["snippet"]}])
        ));
    }

    #[test]
    fn cancel_running_terminalizes_open_tools() {
        let mut items = Items::new(PathBuf::from("/w"));
        run(
            &mut items,
            "item/started",
            json!({ "item": command_item("inProgress", Value::Null, Value::Null), "threadId": "t", "turnId": "u", "startedAtMs": 1 }),
        );
        let mut out = Vec::new();
        items.cancel_running(Some("u"), &mut out);
        assert!(matches!(
            out.as_slice(),
            [DriverEvent::Tool {
                status: ItemStatus::Cancelled,
                ..
            }]
        ));
        assert!(Items::is_progress("item/agentMessage/delta", &json!({})));
        assert!(!Items::is_progress(
            "item/started",
            &json!({ "item": { "type": "userMessage" } })
        ));
    }
}
