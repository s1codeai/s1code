use std::collections::HashMap;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_provider::json::{owned_text_of, str_of, text_of};
use s1_provider::{DriverEvent, EventSink, SubagentUpdate};
use serde_json::{Map, Value};

use super::tool;
use crate::agy::mirror::{Subagents, ToolCalls};
use crate::normalize::item_status;
use crate::updates::emit_update;

const LAUNCH_TOOL: &str = "spawn_subagent";

struct Child {
    key: String,
    prompted: bool,
    running: bool,
    tools: ToolCalls,
}

struct Call {
    id: String,
    fields: Map<String, Value>,
    claimed: bool,
}

#[derive(Default)]
pub(super) struct Children {
    calls: Vec<Call>,
    sessions: HashMap<String, Child>,
}

impl Children {
    pub(super) fn owner(&self, session: &str) -> Option<&str> {
        self.sessions.get(session).map(|child| child.key.as_str())
    }

    pub(super) fn active(&self) -> bool {
        self.sessions.values().any(|child| child.running)
    }

    pub(super) fn launches(&self, id: &str) -> bool {
        self.calls.iter().any(|call| call.id == id)
    }

    pub(super) fn call(&mut self, id: &str, update: &Value) -> DriverEvent {
        let index = self.calls.iter().position(|call| call.id == id);
        let call = match index {
            Some(index) => &mut self.calls[index],
            None => self.calls.push_mut(Call {
                id: id.to_owned(),
                fields: Map::new(),
                claimed: false,
            }),
        };
        if let Some(fields) = update.as_object() {
            call.fields.extend(fields.clone());
        }
        let merged = Value::Object(call.fields.clone());
        let status = item_status(&merged);
        let result = match status {
            ItemStatus::Completed => owned_text_of(&merged["rawOutput"], "output"),
            ItemStatus::Failed => owned_text_of(&merged["content"][0]["content"], "text"),
            ItemStatus::Pending | ItemStatus::Running | ItemStatus::Cancelled => None,
        };
        call.claimed |= status == ItemStatus::Failed;
        let body = ItemBody::generic(
            ActionCode::Delegate,
            LAUNCH_TOOL,
            owned_text_of(&merged["rawInput"], "description"),
            result.map(Value::String),
        );
        DriverEvent::tool(id, status, body)
    }

    pub(super) fn spawned(&mut self, update: &Value) -> Vec<DriverEvent> {
        let Some(session) = text_of(update, "child_session_id") else {
            return Vec::new();
        };
        let title = owned_text_of(update, "description");
        let call = self.claim(title.as_deref());
        let (key, prompt) = match call {
            Some(call) => (
                call.id.clone(),
                owned_text_of(&call.fields["rawInput"], "prompt"),
            ),
            None => (session.to_owned(), None),
        };
        let resumed = text_of(update, "resumed_from").unwrap_or(session);
        let start = match self.owner(resumed) {
            Some(launch_key) => SubagentUpdate::Resumed {
                launch_key: launch_key.to_owned(),
            },
            None => SubagentUpdate::Started {
                title,
                model: owned_text_of(update, "model"),
            },
        };
        self.sessions.insert(
            session.to_owned(),
            Child {
                key: key.clone(),
                prompted: prompt.is_some(),
                running: true,
                tools: ToolCalls::new(),
            },
        );
        std::iter::once(start)
            .chain(prompt.map(SubagentUpdate::Prompt))
            .map(|update| DriverEvent::Subagent {
                key: key.clone(),
                update,
            })
            .collect()
    }

    fn claim(&mut self, description: Option<&str>) -> Option<&Call> {
        let open = |call: &Call| !call.claimed;
        let index = self
            .calls
            .iter()
            .position(|call| {
                open(call) && text_of(&call.fields["rawInput"], "description") == description
            })
            .or_else(|| self.calls.iter().position(open))?;
        let call = &mut self.calls[index];
        call.claimed = true;
        Some(call)
    }

    pub(super) fn ended(&self, session: &str) -> bool {
        self.sessions
            .get(session)
            .is_none_or(|child| !child.running)
    }

    pub(super) fn update(&mut self, session: &str, update: Value) -> Vec<DriverEvent> {
        let Some(child) = self.sessions.get_mut(session) else {
            return Vec::new();
        };
        if update["sessionUpdate"] == "user_message_chunk" {
            let prompt = str_of(&update["content"], "text").filter(|_| !child.prompted);
            child.prompted = true;
            return prompt
                .map(|text| DriverEvent::Subagent {
                    key: child.key.clone(),
                    update: SubagentUpdate::Prompt(text.to_owned()),
                })
                .into_iter()
                .collect();
        }
        if tool::role(&update) == tool::Role::Hidden {
            return Vec::new();
        }
        let (sink, mut inbox) = EventSink::channel();
        emit_update(
            &tool::normalize(update),
            &sink,
            &mut child.tools,
            &mut Subagents::disabled(),
        );
        let mut events = Vec::new();
        while let Ok(event) = inbox.try_recv() {
            events.push(DriverEvent::subagent(&child.key, event));
        }
        events
    }

    pub(super) fn finished(&mut self, update: &Value) -> Option<DriverEvent> {
        let child = self
            .sessions
            .get_mut(text_of(update, "child_session_id")?)
            .filter(|child| child.running)?;
        child.running = false;
        child.tools.clear();
        let (stop, failure) = match str_of(update, "status") {
            Some("completed") => (StopReason::EndTurn, None),
            Some("cancelled") => (StopReason::Cancelled, None),
            _ => (StopReason::Failed, owned_text_of(update, "error")),
        };
        Some(ended(&child.key, stop, failure))
    }

    pub(super) fn cancel(&mut self) -> Vec<DriverEvent> {
        self.sessions
            .values_mut()
            .filter_map(|child| {
                std::mem::take(&mut child.running)
                    .then(|| ended(&child.key, StopReason::Cancelled, None))
            })
            .collect()
    }
}

fn ended(key: &str, stop: StopReason, failure: Option<String>) -> DriverEvent {
    DriverEvent::subagent(
        key,
        DriverEvent::turn_ended(stop, failure, Usage::default()),
    )
}
