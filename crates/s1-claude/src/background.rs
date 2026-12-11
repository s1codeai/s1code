use std::collections::{HashMap, HashSet, VecDeque};

use s1_protocol::task::BackgroundKind;
use s1_provider::BackgroundTask;
use s1_provider::json::{owned_text_of, text_of};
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
    schedule_calls: HashSet<String>,
    scheduled_for: Option<i64>,
    early_start: bool,
    pub session_crons: bool,
}

impl Roster {
    #[cfg(test)]
    pub fn tasks(&self) -> &[BackgroundTask] {
        &self.tasks
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.tasks.is_empty() || self.scheduled_for.is_some();
        *self = Self::default();
        changed
    }

    fn remember(&mut self, tool_use_id: String) {
        self.order.push_back(tool_use_id);
        while self.order.len() > REMEMBERED {
            if let Some(oldest) = self.order.pop_front() {
                self.schedule_calls.remove(&oldest);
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
            let (Some(id), Some(name)) = (owned_text_of(block, "id"), text_of(block, "name"))
            else {
                continue;
            };
            let input = block.get("input").unwrap_or(&Value::Null);
            if name == "ScheduleWakeup" {
                self.schedule_calls.insert(id.clone());
            }
            if name == "Monitor" {
                self.monitors.insert(id.clone());
            }
            if let Some(command) = owned_text_of(input, "command") {
                self.commands.insert(id.clone(), command);
            }
            self.remember(id);
        }
    }

    pub fn holds(&self) -> bool {
        self.session_crons || self.scheduled_for.is_some() || !self.tasks.is_empty()
    }

    pub fn published(&self) -> Vec<BackgroundTask> {
        let mut tasks = self.tasks.clone();
        if self.scheduled_for.is_some() {
            tasks.push(BackgroundTask {
                task_id: "claude-scheduled-wakeup".into(),
                kind: BackgroundKind::BackgroundTask,
                description: None,
                command: None,
                auto_awaited: false,
                scheduled_at: self.scheduled_for,
            });
        }
        tasks
    }

    pub fn observe(&mut self, kind: &str, frame: &Value, idle: bool, now: i64) -> bool {
        let scheduled = self.scheduled_for.is_some();
        match kind {
            "assistant" => self.on_assistant(frame),
            "user" => self.schedule_result(frame),
            "system" if text_of(frame, "subtype") == Some("init") => {
                if let Some(at) = self.scheduled_for {
                    if now >= at {
                        self.scheduled_for = None;
                    } else {
                        self.early_start = idle && now >= at.saturating_sub(120_000);
                    }
                }
            }
            "system" => return self.on_system(frame),
            "result"
                if std::mem::take(&mut self.early_start)
                    && frame.pointer("/origin/kind").and_then(Value::as_str)
                        != Some("task-notification") =>
            {
                self.scheduled_for = None;
            }
            _ => {}
        }
        scheduled != self.scheduled_for.is_some()
    }

    fn schedule_result(&mut self, frame: &Value) {
        let Some(content) = frame.pointer("/message/content").and_then(Value::as_array) else {
            return;
        };
        let returned = content
            .iter()
            .filter(|block| text_of(block, "type") == Some("tool_result"))
            .filter_map(|block| text_of(block, "tool_use_id"))
            .filter(|id| self.schedule_calls.remove(*id))
            .count();
        if returned > 0 {
            self.early_start = false;
            self.scheduled_for = frame
                .pointer("/tool_use_result/scheduledFor")
                .and_then(Value::as_i64)
                .filter(|at| returned == 1 && *at > 0);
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
                let task_id = owned_text_of(entry, "task_id")?;
                let earlier = previous.iter().find(|task| task.task_id == task_id);
                let tool = self.task_tools.get(&task_id).cloned();
                Some(BackgroundTask {
                    kind: self.kind_of(&task_id, tool.as_deref()),
                    description: owned_text_of(entry, "description")
                        .or_else(|| earlier.and_then(|task| task.description.clone())),
                    command: earlier
                        .and_then(|task| task.command.clone())
                        .or_else(|| tool.and_then(|tool| self.commands.get(&tool).cloned())),
                    auto_awaited: earlier.is_some_and(|task| task.auto_awaited),
                    scheduled_at: None,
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
        let Some(task_id) = owned_text_of(frame, "task_id") else {
            return false;
        };
        let tool = owned_text_of(frame, "tool_use_id");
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
            description: owned_text_of(frame, "description"),
            command,
            auto_awaited,
            scheduled_at: None,
        };
        match earlier {
            Some(index) => self.tasks[index] = task,
            None => self.tasks.push(task),
        }
        true
    }

    fn finished(&mut self, frame: &Value) -> bool {
        let Some(task_id) = owned_text_of(frame, "task_id") else {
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
    fn only_a_due_wakeup_or_an_early_self_started_turn_consumes_the_timer() {
        let mut roster = Roster {
            scheduled_for: Some(300_000),
            ..Roster::default()
        };
        let init = json!({"subtype":"init"});
        roster.observe("system", &init, true, 10);
        roster.observe("result", &json!({}), true, 10);
        assert!(roster.holds());
        roster.observe("system", &init, false, 240_000);
        roster.observe("result", &json!({}), false, 240_000);
        assert!(roster.holds());
        roster.observe("system", &init, true, 240_000);
        roster.observe(
            "result",
            &json!({"origin":{"kind":"task-notification"}}),
            false,
            240_000,
        );
        assert!(roster.holds());
        roster.observe("system", &init, true, 240_000);
        assert!(roster.observe("result", &json!({}), false, 240_000));
        assert!(!roster.holds());
    }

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
