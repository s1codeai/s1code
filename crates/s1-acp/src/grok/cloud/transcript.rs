use s1_protocol::event::DeltaChannel;
use s1_protocol::item::ItemStatus;
use s1_provider::DriverEvent;
use s1_provider::json::{non_blank, str_of, text_of};
use serde_json::{Value, json};

use crate::normalize::tool_body;

const TARGET_KEYS: [&str; 6] = [
    "target_file",
    "file_path",
    "path",
    "pattern",
    "query",
    "description",
];

struct Call {
    key: String,
    name: String,
    input: Value,
}

#[derive(Default)]
pub(super) struct Transcript {
    rows: usize,
    open: Vec<Call>,
    answered: bool,
}

impl Transcript {
    pub(super) fn rows(&self) -> usize {
        self.rows
    }

    pub(super) fn advance(&mut self, printed: &str, shown: usize) -> Vec<DriverEvent> {
        let mut events = Vec::new();
        for line in printed.lines().skip(self.rows) {
            let Ok(row) = serde_json::from_str::<Value>(line) else {
                break;
            };
            let added = self.row(&row);
            if self.rows >= shown {
                events.extend(added);
            }
            self.rows += 1;
        }
        events
    }

    pub(super) fn settle(&mut self) -> Vec<DriverEvent> {
        self.answered = false;
        self.open
            .drain(..)
            .map(|call| call.event(ItemStatus::Completed, None))
            .collect()
    }

    fn row(&mut self, row: &Value) -> Vec<DriverEvent> {
        let content = &row["message"]["content"];
        let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
        match str_of(row, "role") {
            Some("assistant") => {
                let mut events = if self.answered {
                    self.settle()
                } else {
                    Vec::new()
                };
                for (index, part) in parts.iter().enumerate() {
                    events.extend(self.assistant(part, index));
                }
                events
            }
            Some("tool") => {
                self.answered = true;
                parts
                    .iter()
                    .filter_map(|part| self.result(str_of(part, "text")?))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn assistant(&mut self, part: &Value, index: usize) -> Vec<DriverEvent> {
        let key = format!("row-{}-{index}", self.rows);
        if part["type"] == "text" {
            let Some(text) = str_of(part, "text").and_then(non_blank) else {
                return Vec::new();
            };
            let channel = DeltaChannel::Message;
            return vec![
                DriverEvent::Text {
                    key: key.clone(),
                    channel,
                    delta: text.to_owned(),
                },
                DriverEvent::TextDone {
                    key,
                    channel,
                    text: None,
                },
            ];
        }
        let Some(name) = str_of(part, "name").filter(|name| *name != "todo_write") else {
            return Vec::new();
        };
        let call = Call {
            key,
            name: name.to_owned(),
            input: part["input"].clone(),
        };
        let event = call.event(ItemStatus::Running, None);
        self.open.push(call);
        vec![event]
    }

    fn result(&mut self, text: &str) -> Option<DriverEvent> {
        let answer: Value = serde_json::from_str(text).ok()?;
        let name = str_of(&answer, "tool_name")?;
        let same = |call: &Call| call.name == name && call.input == answer["tool_args"];
        let index = self
            .open
            .iter()
            .position(same)
            .or_else(|| self.open.iter().position(|call| call.name == name))?;
        let value = &answer["tool_result"]["value"];
        let failed = value["exitCode"].as_i64().is_some_and(|code| code != 0);
        let status = if failed {
            ItemStatus::Failed
        } else {
            ItemStatus::Completed
        };
        Some(self.open.remove(index).event(status, Some(value)))
    }
}

impl Call {
    fn event(&self, status: ItemStatus, value: Option<&Value>) -> DriverEvent {
        let update = self.update(value.unwrap_or(&Value::Null));
        DriverEvent::tool(&self.key, status, tool_body(&update, &self.name))
    }

    fn update(&self, value: &Value) -> Value {
        let kind = match self.name.as_str() {
            "run_terminal_cmd" => "execute",
            "read_file" => "read",
            "grep" | "glob_file_search" | "web_search" => "search",
            "task_v2" => "delegate",
            _ => "call",
        };
        let title = text_of(value, "selectedTool").unwrap_or(&self.name);
        let mut update = json!({"kind": kind, "title": title, "rawInput": self.input});
        if kind == "execute" {
            update["rawOutput"] = json!({"output": value["output"], "exitCode": value["exitCode"]});
        } else if let Some(target) = TARGET_KEYS.iter().find_map(|key| text_of(&self.input, key)) {
            update["locations"] = json!([{"path": target}]);
        }
        update
    }
}
