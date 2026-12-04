use std::collections::HashMap;
use std::path::Path;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::ItemStatus;
use s1_provider::{DriverEvent, SubagentUpdate};
use serde_json::Value;

use crate::normalize::{Ctx, TaskState, Turn, tool_result_status};
use crate::tools::normalized_tool_name;

struct Child {
    turn: Turn,
    tasks: TaskState,
    detached: bool,
    reply: Option<String>,
}

#[derive(Default)]
pub struct Subagents {
    children: HashMap<String, Child>,
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn non_empty<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    str_field(value, key)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn content_blocks<'a>(frame: &'a Value, kind: &str) -> Vec<&'a Value> {
    frame
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| str_field(b, "type") == Some(kind))
                .collect()
        })
        .unwrap_or_default()
}

fn is_delegation(name: &str) -> bool {
    matches!(normalized_tool_name(name).as_str(), "agent" | "task")
}

fn launched_async(frame: &Value) -> bool {
    frame.get("tool_use_result").is_some_and(|result| {
        str_field(result, "status") == Some("async_launched")
            || result.get("isAsync").and_then(Value::as_bool) == Some(true)
    })
}

fn result_reply(frame: &Value) -> Option<String> {
    let text: Vec<&str> = frame
        .get("tool_use_result")?
        .get("content")?
        .as_array()?
        .iter()
        .filter(|block| str_field(block, "type") == Some("text"))
        .filter_map(|block| str_field(block, "text"))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect();
    (!text.is_empty()).then(|| text.join("\n\n"))
}

fn last_reply(events: &[DriverEvent]) -> Option<String> {
    events.iter().rev().find_map(|event| match event {
        DriverEvent::TextDone {
            channel: DeltaChannel::Message,
            text: Some(text),
            ..
        } if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    })
}

fn stop_for(status: ItemStatus) -> StopReason {
    match status {
        ItemStatus::Failed => StopReason::Failed,
        ItemStatus::Cancelled => StopReason::Cancelled,
        _ => StopReason::EndTurn,
    }
}

fn stop_for_notification(status: Option<&str>) -> StopReason {
    match status {
        Some("completed") => StopReason::EndTurn,
        Some("failed") => StopReason::Failed,
        _ => StopReason::Cancelled,
    }
}

fn wrap(key: &str, events: Vec<DriverEvent>, out: &mut Vec<DriverEvent>) {
    out.extend(
        events
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    DriverEvent::Text { .. }
                        | DriverEvent::TextDone { .. }
                        | DriverEvent::Tool { .. }
                        | DriverEvent::Plan { .. }
                        | DriverEvent::TurnEnded { .. }
                )
            })
            .map(|event| DriverEvent::subagent(key, event)),
    );
}

impl Subagents {
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    pub fn owner_of(&self, tool: &str) -> Option<String> {
        self.children
            .iter()
            .find(|(_, child)| child.turn.has_tool(tool))
            .map(|(key, _)| key.clone())
    }

    pub fn ensure_tool(
        &mut self,
        key: &str,
        tool: (&str, &str, Value),
        status: ItemStatus,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let (id, name, input) = tool;
        let mut events = Vec::new();
        child
            .turn
            .ensure_tool(id, name, input, status, cwd, &mut events);
        wrap(key, events, out);
    }

    pub fn set_tool_status(
        &mut self,
        key: &str,
        tool: &str,
        status: ItemStatus,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let mut events = Vec::new();
        child.turn.set_tool_status(tool, status, cwd, &mut events);
        wrap(key, events, out);
    }

    pub fn observe(
        &mut self,
        frame: &Value,
        parent: Option<&Turn>,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let kind = str_field(frame, "type").unwrap_or_default();
        if let Some(key) = str_field(frame, "parent_tool_use_id") {
            if matches!(kind, "assistant" | "user" | "stream_event") {
                self.forward(key, frame, cwd, out);
            }
            return;
        }
        match kind {
            "assistant" => {
                if let Some(parent) = parent {
                    self.start(frame, parent, out);
                }
            }
            "user" => {
                let interrupted = parent.is_some_and(|turn| turn.interrupted);
                self.on_results(frame, interrupted, cwd, out);
            }
            "system" if str_field(frame, "subtype") == Some("task_notification") => {
                if let Some(key) = str_field(frame, "tool_use_id") {
                    let stop = stop_for_notification(str_field(frame, "status"));
                    let reply = non_empty(frame, "summary")
                        .filter(|_| {
                            frame.get("summary_is_report").and_then(Value::as_bool) != Some(false)
                        })
                        .map(str::to_owned);
                    self.end(key, stop, reply, cwd, out);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, frame: &Value, parent: &Turn, out: &mut Vec<DriverEvent>) {
        for block in content_blocks(frame, "tool_use") {
            let (Some(key), Some(name)) = (str_field(block, "id"), str_field(block, "name")) else {
                continue;
            };
            if !is_delegation(name) || self.children.contains_key(key) || !parent.has_tool(key) {
                continue;
            }
            let input = block.get("input").unwrap_or(&Value::Null);
            self.children.insert(
                key.to_owned(),
                Child {
                    turn: Turn::sidechain(),
                    tasks: TaskState::default(),
                    detached: false,
                    reply: None,
                },
            );
            out.push(DriverEvent::Subagent {
                key: key.to_owned(),
                update: SubagentUpdate::Started {
                    title: non_empty(input, "description")
                        .or_else(|| non_empty(input, "subagent_type"))
                        .map(str::to_owned),
                    model: non_empty(input, "model").map(str::to_owned),
                },
            });
            if let Some(prompt) = non_empty(input, "prompt") {
                out.push(DriverEvent::Subagent {
                    key: key.to_owned(),
                    update: SubagentUpdate::Prompt(prompt.to_owned()),
                });
            }
        }
    }

    fn forward(&mut self, key: &str, frame: &Value, cwd: &Path, out: &mut Vec<DriverEvent>) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let mut events = Vec::new();
        let mut ctx = Ctx {
            cwd,
            tasks: &mut child.tasks,
            signed_out: "",
        };
        match str_field(frame, "type") {
            Some("stream_event") => child.turn.on_stream_event(frame, &mut events),
            Some("assistant") => child.turn.on_assistant(frame, &mut ctx, &mut events),
            Some("user") => {
                child.turn.on_user(frame, &mut ctx, &mut events);
            }
            _ => {}
        }
        if let Some(reply) = last_reply(&events) {
            child.reply = Some(reply);
        }
        wrap(key, events, out);
    }

    fn on_results(
        &mut self,
        frame: &Value,
        interrupted: bool,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let results = content_blocks(frame, "tool_result");
        let single = results.len() == 1;
        for result in results {
            let Some(key) = str_field(result, "tool_use_id") else {
                continue;
            };
            let Some(child) = self.children.get_mut(key) else {
                continue;
            };
            if child.detached {
                continue;
            }
            let status = tool_result_status(frame, result, interrupted);
            if single && status == ItemStatus::Completed && launched_async(frame) {
                child.detached = true;
                continue;
            }
            self.end(key, stop_for(status), result_reply(frame), cwd, out);
        }
    }

    fn end(
        &mut self,
        key: &str,
        stop: StopReason,
        reply: Option<String>,
        cwd: &Path,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(mut child) = self.children.remove(key) else {
            return;
        };
        let mut events = Vec::new();
        if let Some(reply) = reply
            && stop == StopReason::EndTurn
            && child.reply.as_deref().map(str::trim) != Some(reply.trim())
        {
            child
                .turn
                .emit_whole(&format!("{key}:reply"), &reply, &mut events);
        }
        child
            .turn
            .finish(stop, None, Usage::default(), cwd, &mut events);
        wrap(key, events, out);
    }

    fn cancel_where(&mut self, cwd: &Path, out: &mut Vec<DriverEvent>, pick: fn(&Child) -> bool) {
        let mut keys: Vec<String> = self
            .children
            .iter()
            .filter(|(_, child)| pick(child))
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        for key in keys {
            self.end(&key, StopReason::Cancelled, None, cwd, out);
        }
    }

    pub fn cancel_attached(&mut self, cwd: &Path, out: &mut Vec<DriverEvent>) {
        self.cancel_where(cwd, out, |child| !child.detached);
    }

    pub fn cancel_all(&mut self, cwd: &Path, out: &mut Vec<DriverEvent>) {
        self.cancel_where(cwd, out, |_| true);
    }

    pub fn close_before_turn_end(
        &mut self,
        events: Vec<DriverEvent>,
        cwd: &Path,
    ) -> Vec<DriverEvent> {
        if self.is_empty() {
            return events;
        }
        let mut out = Vec::with_capacity(events.len());
        for event in events {
            if matches!(event, DriverEvent::TurnEnded { .. }) {
                self.cancel_attached(cwd, &mut out);
            }
            out.push(event);
        }
        out
    }
}
