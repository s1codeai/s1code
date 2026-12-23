use std::collections::{HashMap, HashSet};
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::{Timestamp, parse_timestamp};
use s1_provider::json::owned_text_of;
use s1_provider::{DriverEvent, EventSink, SubagentUpdate};
use serde_json::Value;

use super::transcript::{self, Entry, Profile as ChildProfile};

pub(crate) const CHILD_POLL: Duration = Duration::from_secs(1);
const LAUNCH_TOOLS: [&str; 2] = ["invoke_subagent", "start_subagent"];

pub(crate) type ToolCalls = HashMap<String, serde_json::Map<String, Value>>;

pub(crate) fn is_launch(update: &Value) -> bool {
    let named = |name: &str| {
        LAUNCH_TOOLS
            .iter()
            .any(|tool| name.trim().trim_end_matches('?').ends_with(tool))
    };
    update["kind"].as_str().is_none_or(|kind| kind == "other")
        && update["_meta"]["is_mcp_tool_call"] != true
        && (update["name"].as_str().is_some_and(named)
            || update["title"].as_str().is_some_and(named))
}

fn role(input: &Value) -> Option<String> {
    owned_text_of(input, "Role").or_else(|| owned_text_of(input, "TypeName"))
}

pub(crate) fn launch_body(update: &Value, result: Option<Value>) -> ItemBody {
    ItemBody::generic(
        ActionCode::Delegate,
        update["name"].as_str().unwrap_or(LAUNCH_TOOLS[0]),
        role(&update["rawInput"]),
        result,
    )
}

struct AcpCall {
    key: String,
    update: Value,
    entry: Option<String>,
}

struct Shown {
    status: ItemStatus,
    body: ItemBody,
    name: String,
    args: serde_json::Map<String, Value>,
}

struct Launch {
    key: String,
    role: Option<String>,
    child: Option<String>,
    prompted: bool,
    calls: Vec<AcpCall>,
    shown: HashMap<String, Shown>,
    said: HashSet<String>,
    owned: HashSet<String>,
    report: Option<String>,
    resumed_at: Option<Timestamp>,
    instructed_at: Option<Timestamp>,
    sent: Vec<String>,
}

impl Launch {
    fn new(key: &str, role: Option<String>) -> Self {
        Self {
            key: key.to_owned(),
            role,
            child: None,
            prompted: false,
            calls: Vec::new(),
            shown: HashMap::new(),
            said: HashSet::new(),
            owned: HashSet::new(),
            report: None,
            resumed_at: None,
            instructed_at: None,
            sent: Vec::new(),
        }
    }

    fn send(&self, events: &EventSink, event: DriverEvent) {
        events.subagent(&self.key, event);
    }

    fn apply(&mut self, entries: Vec<Entry>, events: &EventSink) {
        for entry in entries {
            match entry {
                Entry::Prompt { key, text } => {
                    if self.said.insert(key) {
                        if let Some(index) = self.sent.iter().position(|p| p == &text) {
                            self.sent.remove(index);
                            continue;
                        }
                        events.emit(DriverEvent::Subagent {
                            key: self.key.clone(),
                            update: SubagentUpdate::Prompt(text),
                        });
                    }
                }
                Entry::Text { key, channel, text } => {
                    if self.said.insert(key.clone()) {
                        self.send(
                            events,
                            DriverEvent::Text {
                                key: key.clone(),
                                channel,
                                delta: text.clone(),
                            },
                        );
                        self.send(
                            events,
                            DriverEvent::TextDone {
                                key,
                                channel,
                                text: Some(text),
                            },
                        );
                    }
                }
                Entry::Tool {
                    key,
                    name,
                    args,
                    status,
                    body,
                } => {
                    if self.owned.contains(&key) {
                        continue;
                    }
                    if !self.shown.contains_key(&key)
                        && let Some(call) = self.calls.iter_mut().find(|call| {
                            call.entry.is_none()
                                && transcript::same_call(&name, &args, &call.update)
                        })
                    {
                        call.entry = Some(key.clone());
                        self.owned.insert(key);
                        continue;
                    }
                    if self
                        .shown
                        .get(&key)
                        .is_some_and(|shown| shown.status == status && shown.body == body)
                    {
                        continue;
                    }
                    self.send(events, DriverEvent::tool(key.clone(), status, body.clone()));
                    self.shown.insert(
                        key,
                        Shown {
                            status,
                            body,
                            name,
                            args,
                        },
                    );
                }
            }
        }
    }

    fn adopt(&mut self, id: &str, update: &Value) -> Option<String> {
        if let Some(call) = self.calls.iter_mut().find(|call| call.key == id) {
            call.update = update.clone();
            return None;
        }
        let entry = self
            .shown
            .iter()
            .find(|(key, shown)| {
                !self.owned.contains(*key)
                    && transcript::same_call(&shown.name, &shown.args, update)
            })
            .map(|(key, _)| key.clone());
        if let Some(entry) = &entry {
            self.owned.insert(entry.clone());
        }
        self.calls.push(AcpCall {
            key: id.to_owned(),
            update: update.clone(),
            entry: entry.clone(),
        });
        entry
    }
}

#[derive(Default)]
pub(crate) struct Subagents {
    parent: String,
    profile: Option<ChildProfile>,
    claimed: HashSet<String>,
    launches: Vec<Launch>,
    owners: HashMap<String, String>,
    pub(crate) requests: HashMap<String, String>,
    aliases: HashMap<String, String>,
}

impl Subagents {
    pub(crate) fn disabled() -> Self {
        Self::default()
    }

    pub(crate) fn mirrors(&self) -> bool {
        self.profile.is_some()
    }

    pub(crate) fn new(parent: &str, mut profile: ChildProfile) -> Self {
        let claimed = profile
            .brain(parent)
            .map(|brain| transcript::records(&brain, parent))
            .unwrap_or_default()
            .into_iter()
            .map(|record| record.conversation)
            .collect();
        Self {
            parent: parent.to_owned(),
            profile: Some(profile),
            claimed,
            ..Self::default()
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.launches.is_empty()
    }

    pub(crate) fn owns_tool(&self, id: &str) -> bool {
        id.split_once(':')
            .is_some_and(|(child, _)| self.owners.contains_key(child))
    }

    fn launch_mut(&mut self, key: &str) -> Option<&mut Launch> {
        self.launches.iter_mut().find(|launch| launch.key == key)
    }

    pub(crate) fn follow_up(&mut self, id: &str, update: &Value, events: &EventSink) {
        if update["status"] != "completed"
            || update["_meta"]["is_mcp_tool_call"] == true
            || !(update["name"] == "send_message"
                || matches!(
                    update["title"].as_str(),
                    Some("Run send_message" | "Running send_message" | "Run send_message?")
                ))
        {
            return;
        }
        let input = &update["rawInput"];
        let Some(child) = input["Recipient"]
            .as_str()
            .or_else(|| input["recipient"].as_str())
            .filter(|id| transcript::is_native_id(id) && self.claimed.contains(*id))
        else {
            return;
        };
        let Some(brain) = self.profile.as_mut().and_then(|p| p.brain(&self.parent)) else {
            return;
        };
        let Some(sent) = transcript::follow_up(&brain, &self.parent, child, id) else {
            return;
        };
        let launch = if let Some(active) = self
            .launches
            .iter_mut()
            .find(|l| l.child.as_deref() == Some(child))
        {
            active
        } else {
            let mut launch = Launch::new(id, None);
            launch.child = Some(child.to_owned());
            launch.resumed_at = Some(sent.at);
            self.owners.insert(child.to_owned(), id.to_owned());
            events.emit(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Resumed {
                    launch_key: sent.launch_key,
                },
            });
            self.launches.push_mut(launch)
        };
        if launch.instructed_at.is_some_and(|at| at >= sent.at) {
            return;
        }
        launch.instructed_at = Some(sent.at);
        launch.report = None;
        launch.sent.push(sent.text.clone());
        events.emit(DriverEvent::Subagent {
            key: launch.key.clone(),
            update: SubagentUpdate::Prompt(sent.text),
        });
    }

    pub(crate) fn launch(&mut self, id: &str, update: &Value, events: &EventSink) {
        let input = &update["rawInput"];
        let role = role(input);
        if self.launch_mut(id).is_none() {
            self.launches.push(Launch::new(id, role.clone()));
            events.emit(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Started {
                    title: role,
                    model: None,
                },
            });
        }
        if let Some(prompt) = owned_text_of(input, "Prompt")
            && let Some(launch) = self.launch_mut(id)
            && !launch.prompted
        {
            launch.prompted = true;
            events.emit(DriverEvent::Subagent {
                key: id.to_owned(),
                update: SubagentUpdate::Prompt(prompt),
            });
        }
    }

    fn claim(&mut self, child: &str, role: Option<&str>) -> Option<String> {
        if let Some(key) = self.owners.get(child) {
            return Some(key.clone());
        }
        if !transcript::is_native_id(child) || self.claimed.contains(child) {
            return None;
        }
        let open = |launch: &&mut Launch| launch.child.is_none();
        let launch = match role {
            Some(role) => self
                .launches
                .iter_mut()
                .filter(open)
                .find(|launch| launch.role.as_deref() == Some(role)),
            None => None,
        };
        let launch = match launch {
            Some(launch) => launch,
            None => self.launches.iter_mut().find(open)?,
        };
        launch.child = Some(child.to_owned());
        let key = launch.key.clone();
        self.claimed.insert(child.to_owned());
        self.owners.insert(child.to_owned(), key.clone());
        Some(key)
    }

    pub(crate) fn owner(&mut self, id: &str) -> Option<String> {
        let (prefix, _) = id.split_once(':')?;
        if prefix == self.parent || self.launches.is_empty() {
            return None;
        }
        self.claim(prefix, None)
            .or_else(|| self.launches.last().map(|launch| launch.key.clone()))
    }

    pub(crate) fn child_tool(
        &mut self,
        owner: &str,
        id: &str,
        update: &Value,
        event: (ItemStatus, ItemBody),
        events: &EventSink,
    ) {
        let key = match self.aliases.get(id) {
            Some(alias) => alias.clone(),
            None => match self
                .launch_mut(owner)
                .and_then(|launch| launch.adopt(id, update))
            {
                Some(entry) => {
                    self.aliases.insert(id.to_owned(), entry.clone());
                    entry
                }
                None => id.to_owned(),
            },
        };
        let (status, body) = event;
        events.subagent(owner, DriverEvent::tool(key, status, body));
    }

    pub(crate) fn tool_key(&self, id: &str) -> String {
        self.aliases
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    pub(crate) fn request_event(&self, request_key: &str, event: DriverEvent) -> DriverEvent {
        match self.requests.get(request_key) {
            Some(owner) => DriverEvent::subagent(owner, event),
            None => event,
        }
    }

    pub(crate) fn poll(&mut self, tools: &ToolCalls, events: &EventSink) {
        if self.launches.is_empty() {
            return;
        }
        let parent = self.parent.clone();
        let Some(brain) = self
            .profile
            .as_mut()
            .and_then(|profile| profile.brain(&parent))
        else {
            return;
        };
        if self.launches.iter().any(|launch| launch.child.is_none()) {
            for record in transcript::records(&brain, &parent) {
                self.claim(&record.conversation, record.role.as_deref());
            }
        }
        let mut settled = Vec::new();
        for launch in &mut self.launches {
            let Some(child) = launch.child.clone() else {
                continue;
            };
            if launch.instructed_at.is_some() && transcript::killed(&brain, &parent, &child) {
                settled.push((launch.key.clone(), StopReason::Cancelled));
                continue;
            }
            let mut steps = transcript::read_steps(&transcript::transcript_path(&brain, &child));
            if let Some(start) = launch.resumed_at {
                steps.retain(|step| {
                    step.created_at.as_deref().and_then(parse_timestamp) >= Some(start)
                });
            }
            let projection = transcript::project(&child, &parent, &steps);
            launch.apply(projection.entries, events);
            launch.report = projection.report;
            let asking = self.requests.values().any(|owner| *owner == launch.key);
            if (projection.settled || (steps.is_empty() && launch.resumed_at.is_some()))
                && !asking
                && let Some(content) =
                    transcript::reported(&brain, &parent, &child, launch.instructed_at)
            {
                if launch.report.is_none() || launch.instructed_at.is_some() && content.is_some() {
                    if steps.is_empty()
                        && let Some(text) = &content
                    {
                        launch.send(
                            events,
                            DriverEvent::TextDone {
                                key: format!("{}:report", launch.key),
                                channel: s1_protocol::event::DeltaChannel::Message,
                                text: Some(text.clone()),
                            },
                        );
                    }
                    launch.report = content;
                }
                settled.push((launch.key.clone(), StopReason::EndTurn));
            }
        }
        for (key, stop) in settled {
            self.complete(&key, stop, tools, events);
        }
    }

    fn complete(&mut self, key: &str, stop: StopReason, tools: &ToolCalls, events: &EventSink) {
        let Some(index) = self.launches.iter().position(|launch| launch.key == key) else {
            return;
        };
        let launch = self.launches.remove(index);
        self.requests.retain(|_, owner| owner != key);
        if let Some(child) = &launch.child {
            self.owners.remove(child);
        }
        let cancelled = stop == StopReason::Cancelled;
        let stop = if cancelled {
            StopReason::Cancelled
        } else {
            StopReason::EndTurn
        };
        launch.send(
            events,
            DriverEvent::turn_ended(stop, None, Usage::default()),
        );
        if let Some(update) = tools.get(key) {
            let update = Value::Object(update.clone());
            let status = if update["status"] == "failed" {
                ItemStatus::Failed
            } else if cancelled {
                ItemStatus::Cancelled
            } else {
                ItemStatus::Completed
            };
            let body = launch_body(&update, launch.report.map(Value::String));
            events.tool(key, status, body);
        }
    }

    pub(crate) fn finish(&mut self, stop: StopReason, tools: &ToolCalls, events: &EventSink) {
        self.poll(tools, events);
        let keys: Vec<String> = self
            .launches
            .iter()
            .filter(|launch| stop != StopReason::EndTurn || launch.instructed_at.is_none())
            .map(|launch| launch.key.clone())
            .collect();
        for key in keys {
            self.complete(&key, stop, tools, events);
        }
        if self.launches.is_empty() {
            self.owners.clear();
            self.requests.clear();
            self.aliases.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use s1_provider::ApprovalRequest;
    use serde_json::json;

    use super::*;
    use crate::agy::transcript::Profile;
    use crate::updates::{emit_update, permission_event};

    #[test]
    fn recorded_subagent_mirrors_its_gated_tool_and_approval_into_the_child() {
        let frames: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/agy-subagent.json")).unwrap();
        let (tx, mut events) = EventSink::channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for frame in &frames {
            match frame["method"].as_str() {
                Some("session/request_permission") => {
                    let event = permission_event(
                        frame["id"].to_string(),
                        &frame["params"]["toolCall"],
                        &tools,
                        &mut subagents,
                        |_, _| {},
                    );
                    tx.emit(event);
                }
                _ => emit_update(&frame["params"]["update"], &tx, &mut tools, &mut subagents),
            }
        }
        subagents.finish(StopReason::EndTurn, &tools, &tx);
        let launch = "call_1943731596960905078";
        let mut seen = Vec::new();
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let wrapped: Vec<&DriverEvent> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => Some(inner.as_ref()),
                _ => None,
            })
            .collect();
        assert!(seen.iter().any(|event| matches!(
            event,
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), .. } }
                if key == launch && title == "Command Runner"
        )));
        assert!(wrapped.iter().any(|event| matches!(
            event,
            DriverEvent::Approval(request) if request.tool_key.as_deref().is_some_and(|k| k.ends_with("call_11080732965158502681"))
        )));
        assert!(!seen.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { key, .. } | DriverEvent::Approval(ApprovalRequest { tool_key: Some(key), .. })
                if key.contains(':')
        )));
    }

    #[test]
    fn a_delivered_follow_up_reopens_the_child_until_a_new_report_arrives() {
        let base = tempfile::tempdir().unwrap();
        let brain = base.path().join("antigravity-acp/brain");
        let system = |id: &str| brain.join(id).join(".system_generated");
        for path in [
            "parent/.system_generated/subagents",
            "parent/.system_generated/messages",
            "child/.system_generated/messages",
            "child/.system_generated/logs",
        ] {
            std::fs::create_dir_all(brain.join(path)).unwrap();
        }
        std::fs::write(
            system("parent").join("subagents/child.json"),
            r#"{"conversationId":"child","state":"SUBAGENT_STATE_ALIVE"}"#,
        )
        .unwrap();
        for (key, name, content, at) in [
            ("start", "invoke_subagent", "Check", "10:00:00"),
            ("again", "send_message", "Retest", "10:04:00"),
        ] {
            let message = json!({"sender":"parent","recipient":"child","timestamp":format!("2026-12-06T{at}Z"),"content":content,
                "sourceMetadata":{"tool":{"conversationId":"parent","toolCall":{"id":key,"name":name}}}});
            std::fs::write(
                system("child").join(format!("messages/{key}.json")),
                message.to_string(),
            )
            .unwrap();
        }
        let report = |name: &str, at: &str| {
            std::fs::write(system("parent").join(format!("messages/{name}.json")),json!({
                "sender":"child","recipient":"parent","content":name,"timestamp":format!("2026-12-06T{at}Z")
            }).to_string()).unwrap();
        };
        report("old", "10:01:00");
        let log = system("child").join("logs/transcript.jsonl");
        let old = json!({"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2026-12-06T10:01:00Z","content":"old"});
        std::fs::write(&log, old.to_string()).unwrap();
        let mut agents = Subagents::new("parent", Profile::at(vec![base.path().into()]));
        let (tx, mut events) = EventSink::channel();
        let mut tools = HashMap::new();
        let send = json!({"sessionUpdate":"tool_call","toolCallId":"again","name":"send_message",
            "status":"completed","kind":"other","rawInput":{"Recipient":"child","Message":"Retest"}});
        emit_update(&send, &tx, &mut tools, &mut agents);
        agents.finish(StopReason::EndTurn, &tools, &tx);
        assert!(agents.active());
        let new = json!({"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2026-12-06T10:05:00Z","content":"new"});
        std::fs::write(&log, format!("{old}\n{new}\n")).unwrap();
        agents.poll(&tools, &tx);
        assert!(agents.active());
        report("new", "10:05:01");
        agents.poll(&tools, &tx);
        assert!(!agents.active());
        let updates: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                DriverEvent::Subagent { key, update } if key == "again" => Some(update),
                _ => None,
            })
            .collect();
        assert!(
            matches!(updates.first(),Some(SubagentUpdate::Resumed{launch_key}) if launch_key=="start")
        );
        assert!(updates.contains(&SubagentUpdate::Prompt("Retest".into())));
        let text: Vec<_> = updates
            .iter()
            .filter_map(|u| match u {
                SubagentUpdate::Event(e) => match &**e {
                    DriverEvent::TextDone { text, .. } => text.as_deref(),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(text, ["new"]);
    }

    #[test]
    fn transcript_follows_a_child_into_its_own_chat_and_settles_it_on_report() {
        let parent = "1b00ccbe-cc3c-4829-8eb6-3b3be8a47ec5";
        let child = "e07f031c-b513-44a4-ab3b-ca9bc53a349d";
        let base = tempfile::tempdir().unwrap();
        let brain = base.path().join("antigravity-cli/brain");
        let system = |id: &str| brain.join(id).join(".system_generated");
        std::fs::create_dir_all(system(parent).join("messages")).unwrap();
        std::fs::create_dir_all(system(parent).join("subagents")).unwrap();
        std::fs::create_dir_all(system(child).join("logs")).unwrap();
        let mut subagents = Subagents::new(parent, Profile::at(vec![base.path().to_path_buf()]));
        let (tx, mut events) = EventSink::channel();
        let mut tools = HashMap::new();
        let launch = "call_launch";
        let prompt = "Run ls, create sub-gemini.txt and report back.";
        emit_update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": launch, "name": "invoke_subagent", "status": "in_progress", "kind": "other", "title": "Run invoke_subagent", "rawInput": {"Prompt": prompt, "Role": "Workspace Command Runner", "TypeName": "self"}}),
            &tx,
            &mut tools,
            &mut subagents,
        );
        std::fs::write(
            system(parent).join(format!("subagents/{child}.json")),
            json!({"conversationId": child, "subagentDescriptor": {"typeName": "self", "role": "Workspace Command Runner"}, "state": "SUBAGENT_STATE_ALIVE", "spawnStepIndex": 2}).to_string(),
        )
        .unwrap();
        let command = "ls && printf 'hello' > sub-gemini.txt";
        let gated = format!("{child}:call_9");
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": gated, "name": "run_command", "args": {"CommandLine": command, "WaitMsBeforeAsync": 5000}, "status": "pending", "kind": "execute", "title": command, "rawInput": {"CommandLine": command, "WaitMsBeforeAsync": 5000}});
        emit_update(&call, &tx, &mut tools, &mut subagents);
        let approval = permission_event("7".into(), &call, &tools, &mut subagents, |_, _| {});
        let transcript = system(child).join("logs/transcript.jsonl");
        let report = "Created sub-gemini.txt; ls showed fixture.";
        let lines = [
            json!({"step_index": 0, "type": "SYSTEM_MESSAGE", "status": "DONE", "content": format!("<SYSTEM_MESSAGE>\n[Message] sender={parent} content={prompt}\n</SYSTEM_MESSAGE>")}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "thinking": "List first, then write the file.", "tool_calls": [{"name": "run_command", "args": {"CommandLine": serde_json::to_string(command).unwrap(), "WaitMsBeforeAsync": "5000"}}]}),
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": "Command exited with code 0.\n\nCommand output:\nfixture\n"}),
            json!({"step_index": 3, "type": "PLANNER_RESPONSE", "status": "DONE", "tool_calls": [{"name": "send_message", "args": {"Message": serde_json::to_string(report).unwrap(), "Recipient": serde_json::to_string(parent).unwrap()}}]}),
            json!({"step_index": 4, "type": "GENERIC", "status": "DONE", "content": "Message sent"}),
            json!({"step_index": 5, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Done. Reported to parent."}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(&transcript, text).unwrap();
        subagents.requests.remove("7");
        let mut done = call.clone();
        done["status"] = json!("completed");
        emit_update(&done, &tx, &mut tools, &mut subagents);
        std::fs::write(
            system(parent).join("messages/m1.json"),
            json!({"id": "m1", "recipient": parent, "sender": child, "content": report})
                .to_string(),
        )
        .unwrap();
        subagents.poll(&tools, &tx);
        let mut seen = vec![approval];
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let child_tools: HashSet<String> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => match inner.as_ref() {
                    DriverEvent::Tool { key, .. } => Some(key.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(child_tools, HashSet::from([gated]));
        assert!(seen.iter().any(|event| matches!(
            event,
            DriverEvent::Tool {
                key,
                status: ItemStatus::Completed,
                body: ItemBody::Generic { action: ActionCode::Delegate, result: Some(Value::String(text)), .. },
                ..
            } if key == launch && text == report
        )));
    }
}
