use std::time::Instant;

use s1_protocol::event::DeltaChannel;
use s1_protocol::item::ItemStatus;
use s1_provider::{ApprovalRequest, DriverEvent, EventSink};
use serde_json::Value;

use crate::agy::mirror::{Subagents, ToolCalls, is_launch, launch_body};
use crate::normalize::{Meter, action, item_status, plan_entries, tool_body};
use crate::protocol::{SessionMeta, command_names, parse_session_meta};

const MESSAGE_CHUNK: &str = "agent_message_chunk";
const THOUGHT_CHUNK: &str = "agent_thought_chunk";

pub(crate) fn project_update(
    update: &Value,
    meta: &mut SessionMeta,
    meter: &mut Meter,
    tools: &mut ToolCalls,
    subagents: &mut Subagents,
    events: &EventSink,
) {
    meter.observe(update, Instant::now());
    match update["sessionUpdate"].as_str() {
        Some("usage_update") => {
            if let Some(report) = meter.gauge(update) {
                events.emit(DriverEvent::Context(report));
            }
        }
        Some("available_commands_update") => meta.commands = command_names(update),
        Some("config_option_update") if update["configOptions"].is_array() => {
            let refreshed = parse_session_meta(update);
            meta.model_config_id = refreshed.model_config_id;
            meta.effort_config_id = refreshed.effort_config_id;
            meta.mode_config_id = refreshed.mode_config_id;
        }
        _ => emit_update(update, events, tools, subagents),
    }
}

pub(crate) fn permission_event(
    key: String,
    tool: &Value,
    tools: &ToolCalls,
    subagents: &mut Subagents,
    refine: impl FnOnce(&mut ApprovalRequest, &Value),
) -> DriverEvent {
    let id = tool["toolCallId"].as_str();
    let merged = id
        .and_then(|id| tools.get(id))
        .map(|stored| {
            let mut map = stored.clone();
            if let Some(obj) = tool.as_object() {
                map.extend(obj.clone());
            }
            Value::Object(map)
        })
        .unwrap_or_else(|| tool.clone());
    if let Some(owner) = id.and_then(|id| subagents.owner(id)) {
        subagents.requests.insert(key.clone(), owner);
    }
    let mut request = ApprovalRequest {
        tool_key: id.map(|id| subagents.tool_key(id)),
        title: merged["title"].as_str().map(str::to_owned),
        path: merged["locations"][0]["path"].as_str().map(str::to_owned),
        always_ask: true,
        ..ApprovalRequest::new(key.clone(), action(&merged))
    };
    refine(&mut request, &merged);
    subagents.request_event(&key, DriverEvent::Approval(request))
}

pub(crate) fn end_text(events: &EventSink) {
    events.text_done(MESSAGE_CHUNK, DeltaChannel::Message, None);
    events.text_done(THOUGHT_CHUNK, DeltaChannel::Thought, None);
}

pub(crate) fn emit_update(
    update: &Value,
    events: &EventSink,
    tools: &mut ToolCalls,
    subagents: &mut Subagents,
) {
    match update["sessionUpdate"].as_str() {
        Some(kind @ (MESSAGE_CHUNK | THOUGHT_CHUNK)) => {
            let Some(text) = update["content"]["text"].as_str() else {
                return;
            };
            let channel = if kind == MESSAGE_CHUNK {
                DeltaChannel::Message
            } else {
                DeltaChannel::Thought
            };
            events.text(kind, channel, text);
        }
        Some("plan") => {
            if let Some(entries) = plan_entries(update) {
                events.emit(DriverEvent::Plan { entries });
            }
        }
        Some("tool_call" | "tool_call_update") => emit_tool(update, events, tools, subagents),
        _ => {}
    }
}

fn emit_tool(update: &Value, events: &EventSink, tools: &mut ToolCalls, subagents: &mut Subagents) {
    let Some(id) = update["toolCallId"].as_str() else {
        return;
    };
    let Some(fields) = update.as_object() else {
        return;
    };
    let stored = tools.entry(id.into()).or_default();
    let completed = stored.get("status").is_some_and(|s| s == "completed");
    stored.extend(fields.clone());
    let update = Value::Object(stored.clone());
    if subagents.mirrors() && !completed {
        subagents.follow_up(id, &update, events);
    }
    if subagents.mirrors() && is_launch(&update) {
        subagents.launch(id, &update, events);
        let status = if update["status"] == "failed" {
            ItemStatus::Failed
        } else {
            ItemStatus::Running
        };
        events.tool(id, status, launch_body(&update, None));
        return;
    }
    let status = item_status(&update);
    let body = tool_body(&update, id);
    match subagents.owner(id) {
        Some(owner) => subagents.child_tool(&owner, id, &update, (status, body), events),
        None if status == ItemStatus::Running
            && update["sessionUpdate"] == "tool_call_update"
            && matches!(body, s1_protocol::item::ItemBody::ExecCommand { .. }) =>
        {
            events.tool_progress(id, body)
        }
        None => events.tool(id, status, body),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use s1_protocol::item::ItemBody;
    use serde_json::json;

    use super::*;
    use crate::agy::transcript::Profile;

    #[test]
    fn replays_standard_plan_updates() {
        let (events, mut inbox) = EventSink::channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for status in ["pending", "in_progress", "completed"] {
            let entries =
                json!([{"content": "Inspect the parser", "status": status, "priority": "medium"}]);
            emit_update(
                &json!({"sessionUpdate": "plan", "entries": entries}),
                &events,
                &mut tools,
                &mut subagents,
            );
            assert_eq!(
                inbox.try_recv().unwrap(),
                DriverEvent::Plan {
                    entries: serde_json::from_value(entries).unwrap()
                }
            );
        }
    }

    #[test]
    fn recorded_edit_finishes_with_the_same_id_and_diff() {
        let updates: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/agy-edit.json")).unwrap();
        let (events, mut inbox) = EventSink::channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for update in &updates {
            emit_update(update, &events, &mut tools, &mut subagents);
            let DriverEvent::Tool {
                key, status, body, ..
            } = inbox.try_recv().unwrap()
            else {
                panic!("expected tool")
            };
            assert_eq!(key, updates[0]["toolCallId"].as_str().unwrap());
            if update["status"] == "completed" {
                assert_eq!(status, ItemStatus::Completed);
                assert!(matches!(
                    body,
                    ItemBody::EditDiff {
                        added: 2,
                        removed: 2,
                        ..
                    }
                ));
            }
        }
    }
}
