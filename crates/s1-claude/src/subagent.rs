use std::collections::HashMap;
use std::path::{Path, PathBuf};

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::ItemStatus;
use s1_provider::json::{owned_text_of, str_of, text_of};
use s1_provider::{DriverEvent, Env, SubagentUpdate};
use serde_json::Value;

use crate::normalize::{Ctx, Turn, tool_result_status};
use crate::tasks::TaskState;
use crate::tools::{input_str, normalized_tool_name};

struct Child {
    launch_key: String,
    turn: Turn,
    tasks: TaskState,
    detached: bool,
    stopping: bool,
    reply: Option<String>,
}

pub struct Subagents {
    cwd: PathBuf,
    projects: Option<PathBuf>,
    launches: HashMap<String, String>,
    messages: HashMap<String, String>,
    children: HashMap<String, Child>,
}

fn content_blocks<'a>(frame: &'a Value, kind: &str) -> Vec<&'a Value> {
    frame
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| str_of(b, "type") == Some(kind))
                .collect()
        })
        .unwrap_or_default()
}

fn launched_async(frame: &Value) -> bool {
    frame.get("tool_use_result").is_some_and(|result| {
        str_of(result, "status") == Some("async_launched")
            || result.get("isAsync").and_then(Value::as_bool) == Some(true)
    })
}

fn result_reply(frame: &Value) -> Option<String> {
    let text: Vec<&str> = frame
        .get("tool_use_result")?
        .get("content")?
        .as_array()?
        .iter()
        .filter(|block| str_of(block, "type") == Some("text"))
        .filter_map(|block| str_of(block, "text"))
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
    pub fn new(cwd: &Path, env: &Env) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            projects: crate::tasks::config_dir(env, cwd).map(|path| path.join("projects")),
            launches: HashMap::new(),
            messages: HashMap::new(),
            children: HashMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    fn active_key(&self, launch: &str) -> Option<&str> {
        self.children
            .iter()
            .find_map(|(key, child)| (child.launch_key == launch).then_some(key.as_str()))
    }

    pub fn request_stop(&mut self, key: &str) {
        if let Some(child) = self.children.get_mut(key) {
            child.stopping = true;
        }
    }

    pub fn take_stops(&mut self) -> Vec<String> {
        let launches = &self.launches;
        self.children
            .values_mut()
            .filter(|child| child.stopping)
            .filter_map(|child| {
                let (task, _) = launches
                    .iter()
                    .find(|(_, launch)| **launch == child.launch_key)?;
                child.stopping = false;
                Some(task.clone())
            })
            .collect()
    }

    fn stored_launch(&self, frame: &Value, task: &str) -> Option<String> {
        let path = crate::tasks::session_file(
            self.projects.as_deref()?,
            text_of(frame, "session_id")?,
            task,
            |dir| {
                dir.join("subagents")
                    .join(format!("agent-{task}.meta.json"))
            },
        )?;
        let file = std::fs::symlink_metadata(&path).ok()?;
        if !file.is_file() || file.len() > 256 * 1024 {
            return None;
        }
        let result = std::fs::read(&path).and_then(|bytes| {
            serde_json::from_slice::<Value>(&bytes).map_err(std::io::Error::other)
        });
        match result {
            Ok(metadata) => owned_text_of(&metadata, "toolUseId"),
            Err(error) => {
                tracing::warn!(%task, %error, "could not read Claude subagent metadata");
                None
            }
        }
    }

    fn remember(&mut self, key: &str, task: &str) {
        if let Some(child) = self.children.get(key) {
            self.launches
                .insert(task.to_owned(), child.launch_key.clone());
        }
    }

    fn resume(&mut self, frame: &Value, key: &str, task: &str, out: &mut Vec<DriverEvent>) {
        let Some(message) = self.messages.remove(key) else {
            return;
        };
        let launch_key = self
            .launches
            .get(task)
            .cloned()
            .or_else(|| self.stored_launch(frame, task))
            .unwrap_or_else(|| format!("agent:{task}"));
        if self.active_key(&launch_key).is_some() {
            return;
        }
        self.launches.insert(task.to_owned(), launch_key.clone());
        self.open(
            key,
            Some(launch_key),
            frame,
            text_of(frame, "prompt").or(Some(&message)),
            out,
        );
    }

    fn open(
        &mut self,
        key: &str,
        launch: Option<String>,
        input: &Value,
        prompt: Option<&str>,
        out: &mut Vec<DriverEvent>,
    ) {
        self.children.insert(
            key.to_owned(),
            Child {
                launch_key: launch.clone().unwrap_or_else(|| key.to_owned()),
                turn: Turn::sidechain(&self.cwd),
                tasks: TaskState::default(),
                detached: launch.is_some(),
                stopping: false,
                reply: None,
            },
        );
        let update = match launch {
            Some(launch_key) => SubagentUpdate::Resumed { launch_key },
            None => SubagentUpdate::Started {
                title: owned_text_of(input, "description")
                    .or_else(|| owned_text_of(input, "subagent_type")),
                model: owned_text_of(input, "model"),
            },
        };
        out.push(DriverEvent::Subagent {
            key: key.to_owned(),
            update,
        });
        if let Some(prompt) = prompt.filter(|text| !text.trim().is_empty()) {
            out.push(DriverEvent::Subagent {
                key: key.to_owned(),
                update: SubagentUpdate::Prompt(prompt.to_owned()),
            });
        }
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
        id: &str,
        name: &str,
        input: Value,
        status: ItemStatus,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let mut events = Vec::new();
        child.turn.ensure_tool(id, name, input, status, &mut events);
        wrap(key, events, out);
    }

    pub fn set_tool_status(
        &mut self,
        key: &str,
        tool: &str,
        status: ItemStatus,
        out: &mut Vec<DriverEvent>,
    ) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let mut events = Vec::new();
        child.turn.set_tool_status(tool, status, &mut events);
        wrap(key, events, out);
    }

    pub fn observe(&mut self, frame: &Value, parent: Option<&Turn>, out: &mut Vec<DriverEvent>) {
        let kind = str_of(frame, "type").unwrap_or_default();
        if let Some(key) = str_of(frame, "parent_tool_use_id") {
            if matches!(kind, "assistant" | "user" | "stream_event") {
                let owner = self
                    .active_key(key)
                    .or_else(|| self.active_key(self.launches.get(text_of(frame, "agent_id")?)?))
                    .unwrap_or(key)
                    .to_owned();
                self.forward(&owner, frame, out);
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
                self.on_results(frame, interrupted, out);
            }
            "system"
                if frame["subtype"] == "task_started" && frame["task_type"] == "local_agent" =>
            {
                if let (Some(key), Some(task)) =
                    (text_of(frame, "tool_use_id"), text_of(frame, "task_id"))
                {
                    self.remember(key, task);
                    self.resume(frame, key, task, out);
                }
            }
            "system" if str_of(frame, "subtype") == Some("task_notification") => {
                let task = text_of(frame, "task_id");
                let key = text_of(frame, "tool_use_id")
                    .or_else(|| self.active_key(self.launches.get(task?)?));
                if let Some(key) = key.map(str::to_owned) {
                    if let Some(task) = task {
                        self.remember(&key, task);
                    }
                    let stop = stop_for_notification(str_of(frame, "status"));
                    let reply = text_of(frame, "summary")
                        .filter(|_| {
                            frame.get("summary_is_report").and_then(Value::as_bool) != Some(false)
                        })
                        .map(str::to_owned);
                    self.end(&key, stop, reply, out);
                }
            }
            "result" => self.messages.clear(),
            _ => {}
        }
    }

    fn start(&mut self, frame: &Value, parent: &Turn, out: &mut Vec<DriverEvent>) {
        for block in content_blocks(frame, "tool_use") {
            let (Some(key), Some(name)) = (str_of(block, "id"), str_of(block, "name")) else {
                continue;
            };
            if self.children.contains_key(key) || !parent.has_tool(key) {
                continue;
            }
            let input = block.get("input").unwrap_or(&Value::Null);
            match normalized_tool_name(name).as_str() {
                "sendmessage" => {
                    if let Some(message) = input_str(input, &["message", "content"]) {
                        self.messages.insert(key.to_owned(), message.to_owned());
                    }
                }
                "agent" | "task" => self.open(key, None, input, text_of(input, "prompt"), out),
                _ => {}
            }
        }
    }

    fn forward(&mut self, key: &str, frame: &Value, out: &mut Vec<DriverEvent>) {
        let Some(child) = self.children.get_mut(key) else {
            return;
        };
        let mut events = Vec::new();
        let mut ctx = Ctx {
            tasks: &mut child.tasks,
            signed_out: "",
        };
        match str_of(frame, "type") {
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

    fn on_results(&mut self, frame: &Value, interrupted: bool, out: &mut Vec<DriverEvent>) {
        let results = content_blocks(frame, "tool_result");
        let single = results.len() == 1;
        for result in results {
            let Some(key) = str_of(result, "tool_use_id") else {
                continue;
            };
            let status = tool_result_status(frame, result, interrupted);
            let data = &frame["tool_use_result"];
            if single && status == ItemStatus::Completed {
                if let Some(task) = text_of(data, "agentId") {
                    self.remember(key, task);
                }
                if data["success"] == true {
                    if let Some(task) = text_of(data, "resumedAgentId") {
                        self.resume(frame, key, task, out);
                    } else if data["queuedForAgent"] == true
                        && let Some(prompt) = self.messages.remove(key)
                        && let Some(task) = text_of(&data["pin"], "id")
                        && let Some(launch) = self.launches.get(task)
                        && let Some(owner) = self.active_key(launch)
                    {
                        out.push(DriverEvent::Subagent {
                            key: owner.to_owned(),
                            update: SubagentUpdate::Prompt(prompt),
                        });
                    }
                }
            }
            self.messages.remove(key);
            let Some(child) = self.children.get_mut(key) else {
                continue;
            };
            if child.detached && status == ItemStatus::Completed {
                continue;
            }
            if single && status == ItemStatus::Completed && launched_async(frame) {
                child.detached = true;
                continue;
            }
            self.end(key, stop_for(status), result_reply(frame), out);
        }
    }

    fn end(
        &mut self,
        key: &str,
        stop: StopReason,
        reply: Option<String>,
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
        child.turn.finish(stop, None, Usage::default(), &mut events);
        wrap(key, events, out);
    }

    fn cancel_where(&mut self, out: &mut Vec<DriverEvent>, pick: fn(&Child) -> bool) {
        let mut keys: Vec<String> = self
            .children
            .iter()
            .filter(|(_, child)| pick(child))
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        for key in keys {
            self.end(&key, StopReason::Cancelled, None, out);
        }
    }

    pub fn cancel_attached(&mut self, out: &mut Vec<DriverEvent>) {
        self.cancel_where(out, |child| !child.detached);
    }

    pub fn cancel_all(&mut self, out: &mut Vec<DriverEvent>) {
        self.cancel_where(out, |_| true);
    }

    pub fn close_before_turn_end(&mut self, events: Vec<DriverEvent>) -> Vec<DriverEvent> {
        if self.is_empty() {
            return events;
        }
        let mut out = Vec::with_capacity(events.len());
        for event in events {
            if matches!(event, DriverEvent::TurnEnded { .. }) {
                self.cancel_attached(&mut out);
            }
            out.push(event);
        }
        out
    }
}
