use std::path::{Path, PathBuf};

use s1_protocol::item::{PlanEntry, PlanEntryStatus};
use s1_provider::json::text_of;
use s1_provider::{Env, SessionConfig};
use serde_json::Value;

pub fn todo_entries(input: &Value) -> Vec<PlanEntry> {
    let Some(todos) = input.get("todos").and_then(Value::as_array) else {
        return Vec::new();
    };
    todos
        .iter()
        .filter_map(|todo| {
            let content = todo.get("content").and_then(Value::as_str)?.trim();
            if content.is_empty() {
                return None;
            }
            let status = match todo.get("status").and_then(Value::as_str) {
                Some("completed") => PlanEntryStatus::Completed,
                Some("in_progress") => PlanEntryStatus::InProgress,
                _ => PlanEntryStatus::Pending,
            };
            Some(PlanEntry {
                content: content.to_owned(),
                status,
            })
        })
        .collect()
}

pub const TASK_TOOL_NAMES: &[&str] = &["TaskCreate", "TaskUpdate", "TaskList"];

pub type TaskList = Vec<(String, PlanEntry)>;

pub fn task_status(value: Option<&Value>) -> Option<PlanEntryStatus> {
    match value?.as_str()? {
        "pending" => Some(PlanEntryStatus::Pending),
        "in_progress" => Some(PlanEntryStatus::InProgress),
        "completed" => Some(PlanEntryStatus::Completed),
        _ => None,
    }
}

pub fn created_task_from_text(result: &Value) -> Option<(String, String)> {
    let text = result.as_str()?.strip_prefix("Task #")?;
    let (id, rest) = text.split_once(' ')?;
    let subject = rest.strip_prefix("created successfully: ")?.trim();
    (!id.is_empty() && !subject.is_empty()).then(|| (id.to_owned(), subject.to_owned()))
}

pub fn apply_task_tool(
    tasks: &TaskList,
    tool_name: &str,
    input: &Value,
    result: &Value,
) -> Option<TaskList> {
    match tool_name {
        "TaskList" => {
            let listed = result.get("tasks")?.as_array()?;
            let mut next = TaskList::new();
            for task in listed {
                let (Some(id), Some(text), Some(status)) = (
                    text_of(task, "id"),
                    text_of(task, "subject"),
                    task_status(task.get("status")),
                ) else {
                    continue;
                };
                upsert(
                    &mut next,
                    id,
                    PlanEntry {
                        content: text.to_owned(),
                        status,
                    },
                );
            }
            (!(next.is_empty() && tasks.is_empty())).then_some(next)
        }
        "TaskCreate" => {
            let created = result.get("task");
            let from_text = created_task_from_text(result);
            let id = created
                .and_then(|task| text_of(task, "id"))
                .map(str::to_owned)
                .or_else(|| from_text.as_ref().map(|(id, _)| id.clone()))?;
            let text = created
                .and_then(|task| text_of(task, "subject"))
                .map(str::to_owned)
                .or_else(|| from_text.as_ref().map(|(_, s)| s.clone()))
                .or_else(|| text_of(input, "subject").map(str::to_owned))?;
            let mut next = tasks.clone();
            upsert(
                &mut next,
                &id,
                PlanEntry {
                    content: text,
                    status: PlanEntryStatus::Pending,
                },
            );
            Some(next)
        }
        "TaskUpdate" => {
            if result.get("success").and_then(Value::as_bool) == Some(false)
                || result
                    .as_str()
                    .is_some_and(|text| !text.starts_with("Updated task #"))
            {
                return None;
            }
            let id = text_of(input, "taskId").or_else(|| text_of(result, "taskId"))?;
            let (_, task) = tasks.iter().find(|(k, _)| k == id)?;
            if input.get("status").and_then(Value::as_str) == Some("deleted") {
                return Some(tasks.iter().filter(|(k, _)| k != id).cloned().collect());
            }
            let text = text_of(input, "subject")
                .map(str::to_owned)
                .unwrap_or_else(|| task.content.clone());
            let status = task_status(input.get("status")).unwrap_or(task.status);
            if text == task.content && status == task.status {
                return None;
            }
            let mut next = tasks.clone();
            upsert(
                &mut next,
                id,
                PlanEntry {
                    content: text,
                    status,
                },
            );
            Some(next)
        }
        _ => None,
    }
}

pub fn upsert(tasks: &mut TaskList, id: &str, entry: PlanEntry) {
    match tasks.iter_mut().find(|(k, _)| k == id) {
        Some(slot) => slot.1 = entry,
        None => tasks.push((id.to_owned(), entry)),
    }
}

pub fn read_task_store(directory: &Path) -> Option<TaskList> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort_by_key(|n| {
        let stem = n.split('.').next().unwrap_or(n);
        (stem.parse::<u64>().unwrap_or(u64::MAX), n.clone())
    });
    let mut tasks = TaskList::new();
    for name in names {
        let Ok(contents) = std::fs::read_to_string(directory.join(&name)) else {
            continue;
        };
        let Ok(task) = serde_json::from_str::<Value>(&contents) else {
            continue;
        };
        if task
            .get("metadata")
            .and_then(|m| m.get("_internal"))
            .is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
        {
            continue;
        }
        let (Some(id), Some(subject), Some(status)) = (
            text_of(&task, "id"),
            text_of(&task, "subject"),
            task_status(task.get("status")),
        ) else {
            continue;
        };
        upsert(
            &mut tasks,
            id,
            PlanEntry {
                content: subject.to_owned(),
                status,
            },
        );
    }
    Some(tasks)
}

pub fn task_entries(tasks: &TaskList) -> Vec<PlanEntry> {
    tasks.iter().map(|(_, entry)| entry.clone()).collect()
}

#[derive(Debug, Default)]
pub struct TaskState {
    pub known: bool,
    pub list: Option<TaskList>,
    pub store: Option<PathBuf>,
}

pub fn session_file(
    root: &Path,
    session_id: &str,
    task_id: &str,
    file: impl Fn(PathBuf) -> PathBuf,
) -> Option<PathBuf> {
    for id in [session_id, task_id] {
        if id.is_empty()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return None;
        }
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let candidate = file(entry.path().join(session_id));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn config_dir(env: &Env, cwd: &Path) -> Option<PathBuf> {
    match env
        .get("CLAUDE_CONFIG_DIR")
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
    {
        Some(dir) => Some(cwd.join(s1_provider::expand_home(dir, env))),
        None => Some(PathBuf::from(s1_provider::shell_env::home_from_env(env)?).join(".claude")),
    }
}

pub fn task_store_dir(env: &Env, cwd: &Path, session_id: &str) -> Option<PathBuf> {
    let list_id = env
        .get("CLAUDE_CODE_TASK_LIST_ID")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| session_id.to_owned());
    let sanitized: String = list_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    Some(config_dir(env, cwd)?.join("tasks").join(sanitized))
}

pub fn fresh_tasks(config: &SessionConfig, session_id: &str) -> TaskState {
    TaskState {
        known: false,
        list: None,
        store: task_store_dir(&config.env, &config.cwd, session_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn todo_and_task_lists() {
        let input = json!({"todos": [
            {"content": "a", "status": "completed"},
            {"content": " b ", "status": "in_progress"},
            {"content": "", "status": "pending"},
            {"content": "c", "status": "pending"}
        ]});
        let entries = todo_entries(&input);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1].content, "b");
        assert_eq!(entries[1].status, PlanEntryStatus::InProgress);

        let created = apply_task_tool(
            &TaskList::new(),
            "TaskCreate",
            &json!({"subject": "write tests"}),
            &json!({"task": {"id": "1", "subject": "write tests"}}),
        )
        .unwrap();
        assert_eq!(created.len(), 1);
        let from_text = apply_task_tool(
            &created,
            "TaskCreate",
            &json!({}),
            &json!("Task #2 created successfully: ship it"),
        )
        .unwrap();
        assert_eq!(from_text[1].1.content, "ship it");
        let updated = apply_task_tool(
            &from_text,
            "TaskUpdate",
            &json!({"taskId": "1", "status": "in_progress"}),
            &json!({"success": true}),
        )
        .unwrap();
        assert_eq!(updated[0].1.status, PlanEntryStatus::InProgress);
        assert!(
            apply_task_tool(
                &updated,
                "TaskUpdate",
                &json!({"taskId": "1", "status": "in_progress"}),
                &json!({"success": true}),
            )
            .is_none()
        );
        let deleted = apply_task_tool(
            &updated,
            "TaskUpdate",
            &json!({"taskId": "2", "status": "deleted"}),
            &json!({"success": true}),
        )
        .unwrap();
        assert_eq!(deleted.len(), 1);
    }

    #[test]
    fn task_store_follows_config_dir_and_list_id() {
        let env: Env = [("HOME".to_owned(), "/Users/u".to_owned())]
            .into_iter()
            .collect();
        assert_eq!(
            task_store_dir(&env, Path::new("/w"), "abc-1"),
            Some(PathBuf::from("/Users/u/.claude/tasks/abc-1"))
        );
        let env: Env = [
            ("CLAUDE_CONFIG_DIR".to_owned(), "cfg".to_owned()),
            ("CLAUDE_CODE_TASK_LIST_ID".to_owned(), "a/b".to_owned()),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            task_store_dir(&env, Path::new("/w"), "x"),
            Some(PathBuf::from("/w/cfg/tasks/a-b"))
        );
    }
}
