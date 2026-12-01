use std::collections::{HashMap, HashSet, VecDeque};

use s1_protocol::task::BackgroundKind;
use s1_provider::BackgroundTask;
use serde_json::Value;

const REMEMBERED: usize = 64;
const OPAQUE_TASK_TYPE: &str = "local_bash";

#[derive(Debug, Default)]
pub struct Roster {
    tasks: Vec<BackgroundTask>,
    commands: HashMap<String, String>,
    monitors: HashSet<String>,
    task_tools: HashMap<String, String>,
    order: VecDeque<String>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

impl Roster {
    pub fn tasks(&self) -> &[BackgroundTask] {
        &self.tasks
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.tasks.is_empty();
        *self = Self::default();
        changed
    }

    fn remember(&mut self, tool_use_id: String) {
        self.order.push_back(tool_use_id);
        while self.order.len() > REMEMBERED {
            if let Some(oldest) = self.order.pop_front() {
                self.commands.remove(&oldest);
                self.monitors.remove(&oldest);
            }
        }
    }

    pub fn on_assistant(&mut self, frame: &Value) {
        let Some(content) = frame
            .get("message")
            .and_then(|message| message.get("content"))
            .and_then(Value::as_array)
        else {
            return;
        };
        for block in content {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let (Some(id), Some(name)) = (text(block, "id"), text(block, "name")) else {
                continue;
            };
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            if name == "Monitor" {
                self.monitors.insert(id.clone());
            }
            if let Some(command) = text(&input, "command") {
                self.commands.insert(id.clone(), command);
            }
            self.remember(id);
        }
    }

    fn kind_of(&self, task_id: &str, tool_use_id: Option<&str>) -> BackgroundKind {
        let tool = tool_use_id.or_else(|| self.task_tools.get(task_id).map(String::as_str));
        if tool.is_some_and(|tool| self.monitors.contains(tool)) {
            BackgroundKind::Monitor
        } else {
            BackgroundKind::Command
        }
    }

    pub fn on_system(&mut self, frame: &Value) -> bool {
        match frame.get("subtype").and_then(Value::as_str) {
            Some("background_tasks_changed") => self.replace(frame),
            Some("task_started") => self.started(frame),
            Some("task_notification") => self.finished(frame),
            _ => false,
        }
    }

    fn replace(&mut self, frame: &Value) -> bool {
        let Some(entries) = frame.get("tasks").and_then(Value::as_array) else {
            return false;
        };
        let previous = std::mem::take(&mut self.tasks);
        self.tasks = entries
            .iter()
            .filter(|entry| {
                entry.get("task_type").and_then(Value::as_str) == Some(OPAQUE_TASK_TYPE)
            })
            .filter_map(|entry| {
                let task_id = text(entry, "task_id")?;
                let earlier = previous.iter().find(|task| task.task_id == task_id);
                let tool = self.task_tools.get(&task_id).cloned();
                Some(BackgroundTask {
                    kind: self.kind_of(&task_id, tool.as_deref()),
                    description: text(entry, "description")
                        .or_else(|| earlier.and_then(|task| task.description.clone())),
                    command: earlier
                        .and_then(|task| task.command.clone())
                        .or_else(|| tool.and_then(|tool| self.commands.get(&tool).cloned())),
                    auto_awaited: earlier.is_some_and(|task| task.auto_awaited),
                    task_id,
                })
            })
            .collect();
        previous != self.tasks
    }

    fn started(&mut self, frame: &Value) -> bool {
        if frame.get("task_type").and_then(Value::as_str) != Some(OPAQUE_TASK_TYPE) {
            return false;
        }
        let Some(task_id) = text(frame, "task_id") else {
            return false;
        };
        let tool = text(frame, "tool_use_id");
        if let Some(tool) = &tool {
            self.task_tools.insert(task_id.clone(), tool.clone());
        }
        if frame.get("is_backgrounded").and_then(Value::as_bool) == Some(false) {
            return false;
        }
        let kind = self.kind_of(&task_id, tool.as_deref());
        let command = tool
            .as_ref()
            .and_then(|tool| self.commands.get(tool).cloned());
        let earlier = self.tasks.iter().position(|task| task.task_id == task_id);
        let auto_awaited = match earlier.map(|index| &self.tasks[index]) {
            Some(task) => {
                task.auto_awaited
                    || (kind == BackgroundKind::Monitor && task.kind != BackgroundKind::Monitor)
            }
            None => {
                kind == BackgroundKind::Monitor || command.as_deref().is_some_and(is_sleep_timer)
            }
        };
        let task = BackgroundTask {
            task_id,
            kind,
            description: text(frame, "description"),
            command,
            auto_awaited,
        };
        match earlier {
            Some(index) => self.tasks[index] = task,
            None => self.tasks.push(task),
        }
        true
    }

    fn finished(&mut self, frame: &Value) -> bool {
        let Some(task_id) = text(frame, "task_id") else {
            return false;
        };
        self.task_tools.remove(&task_id);
        let before = self.tasks.len();
        self.tasks.retain(|task| task.task_id != task_id);
        before != self.tasks.len()
    }
}

fn sleep_duration(word: &str) -> bool {
    let unquoted = word
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            word.strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })
        .unwrap_or(word);
    let literal = |text: &str| {
        let text = text.strip_prefix('.').unwrap_or(text);
        text.chars().next().is_some_and(|c| c.is_ascii_digit())
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    };
    literal(unquoted)
        || unquoted
            .strip_prefix("$((")
            .and_then(|rest| rest.strip_suffix("))"))
            .is_some_and(|math| {
                math.chars()
                    .all(|c| c.is_ascii_digit() || " +*/%-".contains(c))
            })
        || unquoted
            .strip_prefix("${")
            .and_then(|rest| rest.strip_suffix('}'))
            .is_some_and(|name| !name.is_empty())
        || unquoted.strip_prefix('$').is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn split_steps(tail: &str) -> Option<Vec<String>> {
    const UNSAFE: [&str; 9] = ["|", "(", ")", "<<", "$(", "`", "${", "$'", "#"];
    if UNSAFE.iter().any(|token| tail.contains(token)) {
        return None;
    }
    if tail.matches('"').count() % 2 == 1
        || tail.matches('\'').count() % 2 == 1
        || tail.contains('\\')
    {
        return None;
    }
    let normalized = tail.replace("&&", ";").replace('\n', ";");
    if normalized.contains('&') {
        return None;
    }
    Some(normalized.split(';').map(str::to_owned).collect())
}

pub fn is_sleep_timer(command: &str) -> bool {
    let trimmed = command.trim_start_matches([' ', '\t', '\n']);
    let Some(rest) = trimmed.strip_prefix("sleep") else {
        return false;
    };
    if !rest.starts_with([' ', '\t']) {
        return false;
    }
    let rest = rest.trim_start_matches([' ', '\t']);
    let end = rest.find([' ', '\t', ';', '&', '\n']).unwrap_or(rest.len());
    let (duration, tail) = rest.split_at(end);
    if !sleep_duration(duration) {
        return false;
    }
    let tail = tail.trim_start_matches([' ', '\t']);
    let tail = tail
        .strip_prefix("&&")
        .or_else(|| tail.strip_prefix(';'))
        .or_else(|| tail.strip_prefix('\n'))
        .unwrap_or(tail);
    if !tail.is_empty() && !tail.starts_with([' ', '\t']) && end == rest.len() {
        return false;
    }
    let Some(steps) = split_steps(tail) else {
        return false;
    };
    steps.iter().all(|step| {
        let step = step.trim_start_matches([' ', '\t']);
        step.is_empty()
            || ["date", "echo", "printf", "true", ":"]
                .iter()
                .any(|report| {
                    step.strip_prefix(report)
                        .is_some_and(|after| after.is_empty() || after.starts_with([' ', '\t']))
                })
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sleep_timers_follow_t3() {
        assert!(is_sleep_timer("sleep 30"));
        assert!(is_sleep_timer("sleep 5m && date"));
        assert!(is_sleep_timer("sleep \"$((60*5))\"; echo done"));
        assert!(!is_sleep_timer("sleep 5 && npm run dev"));
        assert!(!is_sleep_timer("sleep 5 | cat"));
        assert!(!is_sleep_timer("npm test"));
    }

    #[test]
    fn roster_tracks_background_commands_and_monitors() {
        let mut roster = Roster::default();
        roster.on_assistant(&json!({ "message": { "content": [
            { "type": "tool_use", "id": "tu_bash", "name": "Bash", "input": { "command": "sleep 60", "run_in_background": true } },
            { "type": "tool_use", "id": "tu_mon", "name": "Monitor", "input": { "command": "tail -f log" } }
        ] } }));
        assert!(roster.on_system(&json!({ "subtype": "task_started", "task_id": "b1", "task_type": "local_bash", "tool_use_id": "tu_bash", "description": "Timer" })));
        assert!(roster.on_system(&json!({ "subtype": "task_started", "task_id": "m1", "task_type": "local_bash", "tool_use_id": "tu_mon" })));
        assert!(!roster.on_system(&json!({ "subtype": "task_started", "task_id": "f1", "task_type": "local_bash", "is_backgrounded": false })));
        assert!(!roster.on_system(
            &json!({ "subtype": "task_started", "task_id": "a1", "task_type": "local_agent" })
        ));
        let tasks = roster.tasks();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].kind, BackgroundKind::Command);
        assert!(tasks[0].auto_awaited);
        assert_eq!(tasks[1].kind, BackgroundKind::Monitor);
        assert!(tasks[1].auto_awaited);
        assert!(roster.on_system(
            &json!({ "subtype": "task_notification", "task_id": "b1", "status": "completed" })
        ));
        assert_eq!(roster.tasks().len(), 1);
        assert!(
            roster.on_system(&json!({ "subtype": "background_tasks_changed", "tasks": [
            { "task_id": "m1", "task_type": "local_bash" },
            { "task_id": "x1", "task_type": "local_bash", "description": "Build" },
            { "task_id": "s1", "task_type": "local_agent" }
        ] }))
        );
        assert_eq!(
            roster
                .tasks()
                .iter()
                .map(|task| task.task_id.as_str())
                .collect::<Vec<_>>(),
            ["m1", "x1"]
        );
        assert!(roster.tasks()[0].auto_awaited);
        assert!(!roster.tasks()[1].auto_awaited);
    }
}
