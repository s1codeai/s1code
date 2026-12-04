use std::path::Path;

use s1_protocol::item::{
    ActionCode, CommandOutput, DiffHunk, ItemBody, PlanEntry, PlanEntryStatus,
};
use s1_protocol::permission::command_is_delete;
use s1_protocol::shell::{CommandClass, classify};
use s1_provider::HeadTail;
use s1_provider::diff::{count_lines, line_diff};
use s1_provider::output;
use serde_json::Value;

const PREVIEW_LIMIT: usize = 4096;

pub fn normalized_tool_name(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .collect()
}

pub fn input_str<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
}

pub fn command_text(input: &Value) -> Option<&str> {
    input_str(input, &["command", "cmd", "script"])
}

pub fn file_name(input: &Value) -> Option<&str> {
    input_str(
        input,
        &["file_path", "notebook_path", "path", "filename", "fileName"],
    )
}

pub fn is_mcp_tool(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix("mcp__")?.split_once("__")
}

pub fn resolve(cwd: &Path, path: &str) -> std::path::PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

pub fn write_creates_file(name: &str, input: &Value, cwd: &Path) -> bool {
    normalized_tool_name(name) == "write"
        && file_name(input).is_some_and(|p| !resolve(cwd, p).exists())
}

pub fn approval_action(name: &str, input: &Value, creates: bool) -> ActionCode {
    if is_mcp_tool(name).is_some() {
        return ActionCode::Call;
    }
    match normalized_tool_name(name).as_str() {
        "bash" => match command_text(input) {
            Some(command) if command_is_delete(command) => ActionCode::Delete,
            _ => ActionCode::Execute,
        },
        "edit" | "multiedit" | "notebookedit" => ActionCode::Edit,
        "write" if creates => ActionCode::Create,
        "write" => ActionCode::Edit,
        "read" => ActionCode::Read,
        "grep" => ActionCode::Search,
        "glob" | "ls" => ActionCode::List,
        "webfetch" => ActionCode::Fetch,
        "websearch" => ActionCode::Search,
        "agent" | "task" => ActionCode::Delegate,
        _ => ActionCode::Call,
    }
}

pub fn summarize_request(name: &str, input: &Value) -> String {
    match input_str(
        input,
        &[
            "file_path",
            "notebook_path",
            "path",
            "pattern",
            "url",
            "query",
            "description",
        ],
    ) {
        Some(target) => format!("{name} {target}"),
        None => name.to_owned(),
    }
}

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

fn trimmed_field<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a str> {
    value?
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn task_status(value: Option<&Value>) -> Option<PlanEntryStatus> {
    match value?.as_str()? {
        "pending" => Some(PlanEntryStatus::Pending),
        "in_progress" => Some(PlanEntryStatus::InProgress),
        "completed" => Some(PlanEntryStatus::Completed),
        _ => None,
    }
}

fn created_task_from_text(result: &Value) -> Option<(String, String)> {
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
                    trimmed_field(Some(task), "id"),
                    trimmed_field(Some(task), "subject"),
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
            let id = trimmed_field(created, "id")
                .map(str::to_owned)
                .or_else(|| from_text.as_ref().map(|(id, _)| id.clone()))?;
            let text = trimmed_field(created, "subject")
                .map(str::to_owned)
                .or_else(|| from_text.as_ref().map(|(_, s)| s.clone()))
                .or_else(|| trimmed_field(Some(input), "subject").map(str::to_owned))?;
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
            let id = trimmed_field(Some(input), "taskId")
                .or_else(|| trimmed_field(Some(result), "taskId"))?;
            let (_, task) = tasks.iter().find(|(k, _)| k == id)?;
            if input.get("status").and_then(Value::as_str) == Some("deleted") {
                return Some(tasks.iter().filter(|(k, _)| k != id).cloned().collect());
            }
            let text = trimmed_field(Some(input), "subject")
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

fn upsert(tasks: &mut TaskList, id: &str, entry: PlanEntry) {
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
            trimmed_field(Some(&task), "id"),
            trimmed_field(Some(&task), "subject"),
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

#[derive(Clone, Debug, Default)]
pub struct ToolOutcome {
    pub image_result: bool,
    pub is_error: bool,
    pub text: String,
    pub structured: Option<Value>,
}

pub fn tool_result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => b.get("text").and_then(Value::as_str),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub fn command_output_text(outcome: &ToolOutcome) -> String {
    if let Some(value) = outcome.structured.as_ref().filter(|v| v.is_object()) {
        let stdout = value.get("stdout").and_then(Value::as_str);
        let stderr = value.get("stderr").and_then(Value::as_str);
        if stdout.is_some() || stderr.is_some() {
            let out = stdout.filter(|s| !s.trim().is_empty()).unwrap_or("");
            let err = stderr.filter(|s| !s.trim().is_empty()).unwrap_or("");
            let text = if !out.is_empty() && !err.is_empty() && !out.ends_with('\n') {
                format!("{out}\n{err}")
            } else {
                format!("{out}{err}")
            };
            if !text.is_empty() {
                return text;
            }
            return if outcome.is_error {
                outcome.text.clone()
            } else {
                String::new()
            };
        }
    }
    outcome.text.clone()
}

fn exit_code_from_text(text: &str) -> Option<i32> {
    let rest = text.trim_start();
    let rest = rest.strip_prefix("Error: ").unwrap_or(rest);
    let digits: String = rest
        .strip_prefix("Exit code ")?
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

pub struct ToolView<'a> {
    pub name: &'a str,
    pub input: &'a Value,
    pub cwd: &'a Path,
    pub creates: bool,
    pub outcome: Option<&'a ToolOutcome>,
    pub live: Option<&'a HeadTail>,
    pub duration_ms: Option<u64>,
}

impl ToolView<'_> {
    pub fn body(&self) -> ItemBody {
        if let Some((server, tool)) = is_mcp_tool(self.name) {
            if let Some(body) = s1_provider::delegation::delegation_body(
                server,
                tool,
                self.input,
                self.generic_result().as_ref(),
            ) {
                return body;
            }
            return ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Call,
                tool: tool.to_owned(),
                target: Some(server.to_owned()),
                result: self.generic_result(),
            };
        }
        match normalized_tool_name(self.name).as_str() {
            "bash" => self.bash(),
            "read" => self.read(),
            "grep" => self.grep(),
            "glob" => self.glob(),
            "ls" => self.list_dir(),
            "edit" | "multiedit" | "write" | "notebookedit" => self.edit(),
            "webfetch" => self.generic(ActionCode::Fetch, input_str(self.input, &["url"])),
            "websearch" => self.web_search(),
            "exitplanmode" => ItemBody::ProposedPlan {
                text: input_str(self.input, &["plan"])
                    .unwrap_or_default()
                    .to_owned(),
            },
            "agent" | "task" => self.generic(
                ActionCode::Delegate,
                input_str(self.input, &["description", "subagent_type", "prompt"]),
            ),
            _ => self.generic(
                ActionCode::Call,
                input_str(
                    self.input,
                    &[
                        "file_path",
                        "path",
                        "pattern",
                        "url",
                        "query",
                        "command",
                        "description",
                        "skill",
                    ],
                ),
            ),
        }
    }

    fn rel(&self, path: &str) -> String {
        let p = Path::new(path);
        match p.strip_prefix(self.cwd) {
            Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
            _ => path.to_owned(),
        }
    }

    fn structured(&self) -> Option<&Value> {
        self.outcome.and_then(|o| o.structured.as_ref())
    }

    fn result_text(&self) -> Option<String> {
        self.outcome
            .map(|o| o.text.clone())
            .filter(|t| !t.is_empty())
    }

    fn generic_result(&self) -> Option<Value> {
        let outcome = self.outcome?;
        if let Some(structured) = &outcome.structured {
            return Some(structured.clone());
        }
        (!outcome.text.is_empty()).then(|| Value::String(outcome.text.clone()))
    }

    fn generic(&self, action: ActionCode, target: Option<&str>) -> ItemBody {
        ItemBody::Generic {
            viewed_image_path: None,
            action,
            tool: self.name.to_owned(),
            target: target.map(str::to_owned),
            result: self.generic_result(),
        }
    }

    fn web_search(&self) -> ItemBody {
        let mut body = self.generic(ActionCode::Search, input_str(self.input, &["query"]));
        let Some(output) = self.structured() else {
            return body;
        };
        if output["query"].is_string()
            && output["durationSeconds"].is_number()
            && let Some(groups) = output["results"].as_array()
            && let ItemBody::Generic { result, .. } = &mut body
        {
            let results: Vec<_> = groups
                .iter()
                .flat_map(|group| s1_protocol::item::WebResult::from_array(&group["content"]))
                .collect();
            if !results.is_empty() {
                *result = Some(serde_json::json!({"web_results": results}));
            }
        }
        body
    }

    fn command_output(&self) -> CommandOutput {
        if let Some(outcome) = self.outcome {
            return output::from_text(&command_output_text(outcome));
        }
        self.live.map(HeadTail::to_output).unwrap_or_default()
    }

    fn output_text(&self) -> Option<String> {
        if let Some(outcome) = self.outcome {
            return Some(command_output_text(outcome));
        }
        let out = self.live?.to_output();
        Some(format!("{}{}", out.head, out.tail))
    }

    fn bash(&self) -> ItemBody {
        let command = command_text(self.input).unwrap_or_default().to_owned();
        if let Some(body) = self.reclassify(&command) {
            return body;
        }
        let exit_code = self.outcome.and_then(|o| {
            if o.is_error {
                exit_code_from_text(&o.text)
            } else if self
                .structured()
                .and_then(|s| s.get("interrupted"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                None
            } else {
                Some(0)
            }
        });
        ItemBody::ExecCommand {
            command,
            cwd: input_str(self.input, &["cwd"]).map(|c| self.rel(c)),
            exit_code,
            duration_ms: self.outcome.and(self.duration_ms),
            output: self.command_output(),
        }
    }

    fn reclassify(&self, command: &str) -> Option<ItemBody> {
        Some(match classify(command)? {
            CommandClass::Search { target } => {
                let text = self.output_text();
                ItemBody::ReadSearch {
                    viewed_image_path: None,
                    action: ActionCode::Search,
                    target,
                    locations: Vec::new(),
                    lines: None,
                    matches: text
                        .as_deref()
                        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count() as u32),
                    files: None,
                    preview: text.map(|t| truncate(&t)),
                }
            }
            CommandClass::Read { path } => {
                self.read_target(ActionCode::Read, path.map(|p| self.rel(&p)))
            }
            CommandClass::List { path } => self.read_target(
                ActionCode::List,
                Some(path.map(|p| self.rel(&p)).unwrap_or_else(|| ".".into())),
            ),
            CommandClass::Delete { paths } => {
                let paths: Vec<String> = paths.iter().map(|p| self.rel(p)).collect();
                simple_path(ActionCode::Delete, paths.join(" "), None)
            }
            CommandClass::Move { from, to } => {
                simple_path(ActionCode::Move, self.rel(&from), Some(self.rel(&to)))
            }
        })
    }

    fn read_target(&self, action: ActionCode, target: Option<String>) -> ItemBody {
        let text = self.output_text();
        ItemBody::ReadSearch {
            viewed_image_path: None,
            action,
            target: target.unwrap_or_else(|| self.name.to_owned()),
            locations: Vec::new(),
            lines: text.as_deref().map(count_lines),
            matches: None,
            files: None,
            preview: text.map(|t| truncate(&t)),
        }
    }

    fn read(&self) -> ItemBody {
        let file = self.structured().and_then(|s| s.get("file"));
        let content = file
            .and_then(|f| f.get("content"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| self.result_text());
        let lines = file
            .and_then(|f| f.get("numLines"))
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .or_else(|| content.as_deref().map(count_lines));
        let viewed_image_path = file_name(self.input)
            .filter(|path| s1_protocol::attachment::workspace_image_mime(path).is_some())
            .filter(|_| {
                self.outcome
                    .is_some_and(|outcome| outcome.image_result && !outcome.is_error)
            })
            .map(|path| self.rel(path));
        ItemBody::ReadSearch {
            viewed_image_path,
            action: ActionCode::Read,
            target: file_name(self.input)
                .map(|p| self.rel(p))
                .unwrap_or_else(|| self.name.to_owned()),
            locations: Vec::new(),
            lines,
            matches: None,
            files: None,
            preview: content.map(|t| truncate(&t)),
        }
    }

    fn filenames_preview(&self) -> Option<String> {
        let names = self.structured()?.get("filenames")?.as_array()?;
        Some(
            names
                .iter()
                .filter_map(Value::as_str)
                .map(|n| self.rel(n))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    fn count(&self, key: &str) -> Option<u32> {
        self.structured()?.get(key)?.as_u64().map(|n| n as u32)
    }

    fn grep(&self) -> ItemBody {
        let preview = self
            .structured()
            .and_then(|s| s.get("content"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| self.filenames_preview())
            .or_else(|| self.result_text());
        ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Search,
            target: input_str(self.input, &["pattern"])
                .unwrap_or(self.name)
                .to_owned(),
            locations: Vec::new(),
            lines: None,
            matches: self.count("numMatches").or_else(|| self.count("numLines")),
            files: self.count("numFiles"),
            preview: preview.map(|t| truncate(&t)),
        }
    }

    fn glob(&self) -> ItemBody {
        let preview = self.filenames_preview().or_else(|| self.result_text());
        ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::List,
            target: input_str(self.input, &["pattern"])
                .unwrap_or(self.name)
                .to_owned(),
            locations: Vec::new(),
            lines: None,
            matches: None,
            files: self.count("numFiles"),
            preview: preview.map(|t| truncate(&t)),
        }
    }

    fn list_dir(&self) -> ItemBody {
        let text = self.result_text();
        ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::List,
            target: input_str(self.input, &["path"])
                .map(|p| self.rel(p))
                .unwrap_or_else(|| ".".into()),
            locations: Vec::new(),
            lines: text.as_deref().map(count_lines),
            matches: None,
            files: None,
            preview: text.map(|t| truncate(&t)),
        }
    }

    fn edit(&self) -> ItemBody {
        let path = file_name(self.input)
            .or_else(|| {
                self.structured()
                    .and_then(|s| s.get("filePath"))
                    .and_then(Value::as_str)
            })
            .map(|p| self.rel(p))
            .unwrap_or_else(|| self.name.to_owned());
        let structured = self.structured().filter(|s| s.get("filePath").is_some());
        let created = structured
            .and_then(|s| s.get("type"))
            .and_then(Value::as_str)
            .map(|t| t == "create")
            .unwrap_or(self.creates);
        let action = if created {
            ActionCode::Create
        } else {
            ActionCode::Edit
        };
        let hunks = match structured {
            Some(result) => {
                let patch = result
                    .get("structuredPatch")
                    .map(parse_structured_patch)
                    .unwrap_or_default();
                match result.get("content").and_then(Value::as_str) {
                    Some(content) if patch.is_empty() && created => line_diff("", content).hunks,
                    _ => patch,
                }
            }
            None => self.input_hunks(),
        };
        let (added, removed) = count_patch(&hunks);
        ItemBody::EditDiff {
            action,
            path,
            new_path: None,
            added,
            removed,
            hunks,
        }
    }

    fn input_hunks(&self) -> Vec<DiffHunk> {
        let input = self.input;
        match normalized_tool_name(self.name).as_str() {
            "edit" => match (
                input_str(input, &["old_string"]),
                input_str(input, &["new_string"]),
            ) {
                (Some(old), Some(new)) => line_diff(old, new).hunks,
                _ => Vec::new(),
            },
            "multiedit" => input
                .get("edits")
                .and_then(Value::as_array)
                .map(|edits| {
                    edits
                        .iter()
                        .flat_map(|edit| {
                            match (
                                input_str(edit, &["old_string"]),
                                input_str(edit, &["new_string"]),
                            ) {
                                (Some(old), Some(new)) => line_diff(old, new).hunks,
                                _ => Vec::new(),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default(),
            "write" => input_str(input, &["content"])
                .map(|content| line_diff("", content).hunks)
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

fn simple_path(action: ActionCode, path: String, new_path: Option<String>) -> ItemBody {
    ItemBody::EditDiff {
        action,
        path,
        new_path,
        added: 0,
        removed: 0,
        hunks: Vec::new(),
    }
}

pub fn parse_structured_patch(value: &Value) -> Vec<DiffHunk> {
    value
        .as_array()
        .map(|hunks| {
            hunks
                .iter()
                .filter_map(|h| {
                    Some(DiffHunk {
                        old_start: h.get("oldStart")?.as_u64()? as u32,
                        old_lines: h.get("oldLines")?.as_u64()? as u32,
                        new_start: h.get("newStart")?.as_u64()? as u32,
                        new_lines: h.get("newLines")?.as_u64()? as u32,
                        lines: h
                            .get("lines")?
                            .as_array()?
                            .iter()
                            .filter_map(|l| l.as_str().map(str::to_owned))
                            .collect(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn count_patch(hunks: &[DiffHunk]) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for line in hunks.iter().flat_map(|h| h.lines.iter()) {
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    (added, removed)
}

fn truncate(text: &str) -> String {
    if text.len() <= PREVIEW_LIMIT {
        return text.to_owned();
    }
    let mut end = PREVIEW_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn view<'a>(name: &'a str, input: &'a Value, outcome: Option<&'a ToolOutcome>) -> ToolView<'a> {
        ToolView {
            name,
            input,
            cwd: Path::new("/work"),
            creates: false,
            outcome,
            live: None,
            duration_ms: None,
        }
    }

    #[test]
    fn approval_actions_follow_tool_kinds() {
        let rm = json!({"command": "rtk run rm -rf build"});
        assert_eq!(approval_action("Bash", &rm, false), ActionCode::Delete);
        assert_eq!(
            approval_action("Bash", &json!({"command": "cargo test"}), false),
            ActionCode::Execute
        );
        assert_eq!(approval_action("Edit", &json!({}), false), ActionCode::Edit);
        assert_eq!(
            approval_action("MultiEdit", &json!({}), false),
            ActionCode::Edit
        );
        assert_eq!(
            approval_action("Write", &json!({}), true),
            ActionCode::Create
        );
        assert_eq!(
            approval_action("Write", &json!({}), false),
            ActionCode::Edit
        );
        assert_eq!(approval_action("Read", &json!({}), false), ActionCode::Read);
        assert_eq!(
            approval_action("Grep", &json!({}), false),
            ActionCode::Search
        );
        assert_eq!(approval_action("Glob", &json!({}), false), ActionCode::List);
        assert_eq!(
            approval_action("WebFetch", &json!({}), false),
            ActionCode::Fetch
        );
        assert_eq!(
            approval_action("WebSearch", &json!({}), false),
            ActionCode::Search
        );
        assert_eq!(
            approval_action("mcp__github__create_issue", &json!({}), false),
            ActionCode::Call
        );
        assert_eq!(
            approval_action("Skill", &json!({}), false),
            ActionCode::Call
        );
    }

    #[test]
    fn bash_output_joins_stdout_and_stderr_like_t3() {
        let outcome = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "(Bash completed with no output)".into(),
            structured: Some(json!({"stdout": "line", "stderr": "warn", "interrupted": false})),
        };
        let input = json!({"command": "cargo build"});
        match view("Bash", &input, Some(&outcome)).body() {
            ItemBody::ExecCommand {
                command,
                exit_code,
                output,
                ..
            } => {
                assert_eq!(command, "cargo build");
                assert_eq!(exit_code, Some(0));
                assert_eq!(output.head, "line\nwarn");
            }
            other => panic!("unexpected {other:?}"),
        }
        let empty = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "(Bash completed with no output)".into(),
            structured: Some(json!({"stdout": "", "stderr": ""})),
        };
        assert_eq!(command_output_text(&empty), "");
    }

    #[test]
    fn failing_bash_parses_exit_code() {
        let outcome = ToolOutcome {
            image_result: false,
            is_error: true,
            text: "Exit code 2\nno such file".into(),
            structured: None,
        };
        let input = json!({"command": "cargo nope"});
        match view("Bash", &input, Some(&outcome)).body() {
            ItemBody::ExecCommand {
                exit_code, output, ..
            } => {
                assert_eq!(exit_code, Some(2));
                assert!(output.head.contains("no such file"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn every_delete_program_renders_as_a_delete() {
        for command in [
            "rm -rf /work/build",
            "rmdir /work/build",
            "shred -u /work/build",
        ] {
            let input = json!({ "command": command });
            match view("Bash", &input, None).body() {
                ItemBody::EditDiff { action, path, .. } => {
                    assert_eq!(action, ActionCode::Delete, "{command}");
                    assert_eq!(path, "build");
                }
                other => panic!("{command}: unexpected {other:?}"),
            }
        }
    }

    #[test]
    fn rtk_read_commands_become_reads() {
        let input = json!({"command": "rtk read /work/src/lib.rs"});
        match view("Bash", &input, None).body() {
            ItemBody::ReadSearch { action, target, .. } => {
                assert_eq!(action, ActionCode::Read);
                assert_eq!(target, "src/lib.rs");
            }
            other => panic!("unexpected {other:?}"),
        }
        let grep = json!({"command": "rtk grep -n TODO src"});
        assert!(matches!(
            view("Bash", &grep, None).body(),
            ItemBody::ReadSearch {
                action: ActionCode::Search,
                ..
            }
        ));
    }

    #[test]
    fn read_tool_uses_structured_file() {
        let outcome = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "     1\t{".into(),
            structured: Some(
                json!({"type": "text", "file": {"filePath": "/work/package.json", "content": "{\n}\n", "numLines": 2}}),
            ),
        };
        let input = json!({"file_path": "/work/package.json"});
        assert_eq!(
            view("Read", &input, Some(&outcome)).body(),
            ItemBody::ReadSearch {
                viewed_image_path: None,
                action: ActionCode::Read,
                target: "package.json".into(),
                locations: Vec::new(),
                lines: Some(2),
                matches: None,
                files: None,
                preview: Some("{\n}\n".into()),
            }
        );
    }

    #[test]
    fn write_create_without_patch_diffs_against_empty() {
        let outcome = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "File created successfully".into(),
            structured: Some(
                json!({"type": "create", "filePath": "/work/a.txt", "content": "auto mode fixture", "structuredPatch": [], "originalFile": null}),
            ),
        };
        let input = json!({"file_path": "/work/a.txt", "content": "auto mode fixture"});
        match view("Write", &input, Some(&outcome)).body() {
            ItemBody::EditDiff {
                action,
                path,
                added,
                removed,
                hunks,
                ..
            } => {
                assert_eq!(action, ActionCode::Create);
                assert_eq!(path, "a.txt");
                assert_eq!((added, removed), (1, 0));
                assert_eq!(hunks[0].lines, vec!["+auto mode fixture"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn edit_uses_structured_patch_hunks() {
        let outcome = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "ok".into(),
            structured: Some(json!({
                "filePath": "/work/src/a.rs",
                "oldString": "a",
                "newString": "b",
                "structuredPatch": [{"oldStart": 3, "oldLines": 1, "newStart": 3, "newLines": 1, "lines": ["-a", "+b"]}]
            })),
        };
        let input = json!({"file_path": "/work/src/a.rs", "old_string": "a", "new_string": "b"});
        assert_eq!(
            view("Edit", &input, Some(&outcome)).body(),
            ItemBody::EditDiff {
                action: ActionCode::Edit,
                path: "src/a.rs".into(),
                new_path: None,
                added: 1,
                removed: 1,
                hunks: vec![DiffHunk {
                    old_start: 3,
                    old_lines: 1,
                    new_start: 3,
                    new_lines: 1,
                    lines: vec!["-a".into(), "+b".into()],
                }],
            }
        );
    }

    #[test]
    fn mcp_and_generic_tools() {
        let input = json!({"title": "x"});
        let outcome = ToolOutcome {
            image_result: false,
            is_error: false,
            text: "created".into(),
            structured: None,
        };
        assert_eq!(
            view("mcp__github__create_issue", &input, Some(&outcome)).body(),
            ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Call,
                tool: "create_issue".into(),
                target: Some("github".into()),
                result: Some(Value::String("created".into())),
            }
        );
        let plan = json!({"plan": "1. Read\n2. Fix"});
        assert_eq!(
            view("ExitPlanMode", &plan, None).body(),
            ItemBody::ProposedPlan {
                text: "1. Read\n2. Fix".into()
            }
        );
        let agent = json!({"description": "Explore repo", "prompt": "..."});
        assert!(matches!(
            view("Agent", &agent, None).body(),
            ItemBody::Generic { action: ActionCode::Delegate, target: Some(t), .. } if t == "Explore repo"
        ));
    }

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
}
