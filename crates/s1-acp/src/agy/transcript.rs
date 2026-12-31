use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use s1_protocol::event::DeltaChannel;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::{Timestamp, parse_timestamp};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use s1_provider::Env;
use s1_provider::tool::mcp_body;

const PROFILES: [&str; 2] = ["antigravity-cli", "antigravity-acp"];
const TRANSCRIPT_BYTES: u64 = 2 * 1024 * 1024;
const RECORD_BYTES: u64 = 256 * 1024;
const MAX_FILES: usize = 256;

const READ_TOOLS: [&str; 4] = [
    "read_file",
    "view_file",
    "view_file_outline",
    "view_code_item",
];
const LIST_TOOLS: [&str; 1] = ["list_dir"];
const EDIT_TOOLS: [&str; 5] = [
    "edit_file",
    "write_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
];
const EXEC_TOOLS: [&str; 3] = ["run_command", "bash", "shell"];
const SEARCH_TOOLS: [&str; 4] = ["grep_search", "find_by_name", "glob", "ripgrep"];
const WEB_SEARCH_TOOLS: [&str; 2] = ["search_web", "web_search"];
const FETCH_TOOLS: [&str; 2] = ["read_url_content", "fetch_url"];
const NOT_RESULTS: [&str; 5] = [
    "PLANNER_RESPONSE",
    "SYSTEM_MESSAGE",
    "USER_INPUT",
    "CHECKPOINT",
    "ERROR_MESSAGE",
];

#[derive(Debug, Default)]
pub struct Profile {
    candidates: Vec<PathBuf>,
    found: Option<PathBuf>,
}

impl Profile {
    pub fn new(env: &Env) -> Self {
        let base = env
            .get("GEMINI_HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                s1_provider::shell_env::home_from_env(env)
                    .filter(|home| !home.is_empty())
                    .map(|home| Path::new(home).join(".gemini"))
            });
        Self::at(base.into_iter().collect())
    }

    pub fn at(bases: Vec<PathBuf>) -> Self {
        Self {
            candidates: bases
                .iter()
                .flat_map(|base| PROFILES.iter().map(move |name| base.join(name)))
                .collect(),
            found: None,
        }
    }

    pub fn brain(&mut self, session: &str) -> Option<PathBuf> {
        if !is_native_id(session) {
            return None;
        }
        if self.found.is_none() {
            self.found = self
                .candidates
                .iter()
                .find(|root| root.join("brain").join(session).is_dir())
                .map(|root| root.join("brain"));
        }
        self.found.clone()
    }
}

pub fn is_native_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn system_dir(brain: &Path, conversation: &str) -> PathBuf {
    brain.join(conversation).join(".system_generated")
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "json")
                && path.file_name().is_some_and(|name| name != "read.json")
        })
        .take(MAX_FILES)
        .collect();
    files.sort();
    files
}

fn read_small<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > RECORD_BYTES {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordFile {
    conversation_id: String,
    state: Option<String>,
    #[serde(default)]
    subagent_descriptor: Option<Descriptor>,
    #[serde(default)]
    spawn_step_index: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor {
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    type_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub conversation: String,
    pub role: Option<String>,
}

pub fn records(brain: &Path, parent: &str) -> Vec<Record> {
    let mut found: Vec<(u64, Record)> = json_files(&system_dir(brain, parent).join("subagents"))
        .iter()
        .filter_map(|path| read_small::<RecordFile>(path))
        .filter(|record| is_native_id(&record.conversation_id))
        .map(|record| {
            let role = record
                .subagent_descriptor
                .and_then(|d| d.role.or(d.type_name))
                .map(|role| role.trim().to_owned())
                .filter(|role| !role.is_empty());
            (
                record.spawn_step_index.unwrap_or(u64::MAX),
                Record {
                    conversation: record.conversation_id,
                    role,
                },
            )
        })
        .collect();
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.conversation.cmp(&b.1.conversation))
    });
    found.into_iter().map(|(_, record)| record).collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InboxMessage {
    timestamp: Option<String>,
    #[serde(default)]
    sender: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    source_metadata: Option<SourceMetadata>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceMetadata {
    #[serde(default)]
    conversation_id: Option<String>,
    tool: Option<Value>,
}

fn inbox(brain: &Path, id: &str) -> impl Iterator<Item = InboxMessage> {
    json_files(&system_dir(brain, id).join("messages"))
        .into_iter()
        .filter_map(|path| read_small(&path))
}

pub fn killed(brain: &Path, parent: &str, child: &str) -> bool {
    let path = system_dir(brain, parent)
        .join("subagents")
        .join(format!("{child}.json"));
    read_small::<RecordFile>(&path)
        .is_some_and(|record| record.state.as_deref() == Some("SUBAGENT_STATE_KILLED"))
}

pub struct FollowUp {
    pub launch_key: String,
    pub at: Timestamp,
    pub text: String,
}

pub fn follow_up(brain: &Path, parent: &str, child: &str, id: &str) -> Option<FollowUp> {
    let mut launch = None;
    let mut instruction = None;
    for message in inbox(brain, child).filter(|message| message.sender.as_deref() == Some(parent)) {
        let Some(tool) = message.source_metadata.and_then(|meta| meta.tool) else {
            continue;
        };
        if tool["conversationId"]
            .as_str()
            .is_some_and(|sender| sender != parent)
        {
            continue;
        }
        let call = &tool["toolCall"];
        match call["name"].as_str() {
            Some("invoke_subagent" | "start_subagent") => {
                launch = call["id"].as_str().map(str::to_owned)
            }
            Some("send_message") if call["id"] == id => {
                instruction = Some((parse_timestamp(&message.timestamp?)?, message.content?));
            }
            _ => {}
        }
    }
    let (at, text) = instruction?;
    Some(FollowUp {
        launch_key: launch?,
        at,
        text,
    })
}

pub fn reported(
    brain: &Path,
    parent: &str,
    child: &str,
    after: Option<Timestamp>,
) -> Option<Option<String>> {
    inbox(brain, parent)
        .filter_map(|message| {
            let at = message.timestamp.as_deref().and_then(parse_timestamp);
            if after.is_some() && at <= after {
                return None;
            }
            let sender = message.sender.as_deref()?;
            if sender == child {
                return Some((at, message.content));
            }
            let from_child = sender == "system"
                && message
                    .source_metadata
                    .as_ref()
                    .and_then(|meta| meta.conversation_id.as_deref())
                    == Some(child);
            from_child.then_some((at, None))
        })
        .max_by_key(|(time, content)| (content.is_some(), *time))
        .map(|(_, content)| content)
}

#[derive(Clone, Debug, Deserialize)]
pub struct Step {
    pub step_index: u64,
    pub created_at: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<StepCall>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct StepCall {
    pub name: String,
    #[serde(default)]
    pub args: Option<Value>,
}

pub fn transcript_path(brain: &Path, child: &str) -> PathBuf {
    system_dir(brain, child)
        .join("logs")
        .join("transcript.jsonl")
}

pub fn read_steps(path: &Path) -> Vec<Step> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Vec::new();
    };
    if !meta.is_file() {
        return Vec::new();
    }
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let start = meta.len().saturating_sub(TRANSCRIPT_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        lines.next();
    }
    lines
        .filter_map(|line| serde_json::from_str::<Step>(line).ok())
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Prompt {
        key: String,
        text: String,
    },
    Text {
        key: String,
        channel: DeltaChannel,
        text: String,
    },
    Tool {
        key: String,
        name: String,
        args: Map<String, Value>,
        status: ItemStatus,
        body: ItemBody,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projection {
    pub entries: Vec<Entry>,
    pub report: Option<String>,
    pub settled: bool,
}

fn decoded_args(args: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(map)) = args else {
        return Map::new();
    };
    map.iter()
        .map(|(key, value)| {
            let value = match value {
                Value::String(text) => {
                    serde_json::from_str(text).unwrap_or(Value::String(text.clone()))
                }
                other => other.clone(),
            };
            (key.clone(), value)
        })
        .collect()
}

fn arg<'a>(args: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .filter_map(|key| args.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .find(|text| !text.is_empty())
}

fn delivered(content: &str) -> Option<String> {
    let start = content.find("[Message]")?;
    let inner = &content[start..];
    let inner = inner
        .find("</SYSTEM_MESSAGE>")
        .map_or(inner, |end| &inner[..end]);
    let marker = " content=";
    let at = inner.find(marker)?;
    let text = inner[at + marker.len()..].trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn cleaned(content: Option<&str>) -> Option<String> {
    let lines: Vec<&str> = content?
        .lines()
        .skip_while(|line| line.starts_with("Created At:") || line.starts_with("Completed At:"))
        .collect();
    let text = lines.join("\n").trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn result_status(step: Option<&Step>) -> ItemStatus {
    let Some(step) = step else {
        return ItemStatus::Running;
    };
    match step
        .status
        .as_deref()
        .map(str::to_ascii_uppercase)
        .as_deref()
    {
        Some("ERROR" | "FAILED" | "CANCELED" | "CANCELLED") => ItemStatus::Failed,
        Some("RUNNING" | "PENDING" | "IN_PROGRESS") => ItemStatus::Running,
        _ => ItemStatus::Completed,
    }
}

fn content_result(output: Option<&str>) -> Option<Value> {
    output.map(|text| json!([{"type": "content", "content": {"type": "text", "text": text}}]))
}

fn tool_body(name: &str, args: &Map<String, Value>, output: Option<&str>) -> ItemBody {
    let path = arg(
        args,
        &[
            "Path",
            "AbsolutePath",
            "TargetFile",
            "DirectoryPath",
            "File",
            "file_path",
            "filePath",
        ],
    );
    if EXEC_TOOLS.contains(&name) {
        return crate::normalize::exec_body(args, output);
    }
    let call = json!({"name": name, "rawInput": args});
    if let Some(call) = crate::client_policy::wrapped_call(&call) {
        return mcp_body(call.server, call.tool, call.input, content_result(output));
    }
    let read_search = |action, target: Option<&str>| ItemBody::ReadSearch {
        viewed_image_path: None,
        action,
        target: target.unwrap_or(name).to_owned(),
        locations: Vec::new(),
        lines: None,
        matches: None,
        files: None,
        preview: None,
    };
    if READ_TOOLS.contains(&name) {
        return read_search(ActionCode::Read, path);
    }
    if LIST_TOOLS.contains(&name) {
        return read_search(ActionCode::List, path);
    }
    if SEARCH_TOOLS.contains(&name) {
        return read_search(
            ActionCode::Search,
            arg(args, &["Query", "Pattern", "query", "pattern"]).or(path),
        );
    }
    let generic = |action, tool: Option<&str>, target: Option<&str>| {
        ItemBody::generic(
            action,
            tool.unwrap_or(name),
            target.map(str::to_owned),
            content_result(output),
        )
        .with_input(&Value::Object(args.clone()))
    };
    if EDIT_TOOLS.contains(&name) {
        return generic(ActionCode::Edit, path, path);
    }
    if WEB_SEARCH_TOOLS.contains(&name) {
        return generic(
            ActionCode::Search,
            arg(args, &["query", "Query", "q"]),
            None,
        );
    }
    if FETCH_TOOLS.contains(&name) {
        return generic(ActionCode::Fetch, arg(args, &["Url", "url", "URL"]), None);
    }
    generic(ActionCode::Call, None, path)
}

pub fn project(child: &str, parent: &str, steps: &[Step]) -> Projection {
    let mut projection = Projection::default();
    let mut reported_at = None;
    let mut index = 0;
    while index < steps.len() {
        let step = &steps[index];
        index += 1;
        match step.kind.as_str() {
            "SYSTEM_MESSAGE" => {
                if step.step_index == 0 {
                    continue;
                }
                if let Some(text) = step.content.as_deref().and_then(delivered) {
                    push_prompt(&mut projection, child, step, text);
                    reported_at = None;
                }
            }
            "USER_INPUT" => {
                if let Some(text) = step
                    .content
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                {
                    push_prompt(&mut projection, child, step, text.to_owned());
                    reported_at = None;
                }
            }
            "PLANNER_RESPONSE" => {
                if reported_at.is_some() && step.tool_calls.is_empty() {
                    continue;
                }
                push_planner_text(&mut projection, child, step);
                let results = collect_results(steps, &mut index, step.tool_calls.len());
                if push_tool_calls(&mut projection, child, parent, step, &results) {
                    reported_at = Some(step.step_index);
                }
            }
            _ => {}
        }
    }
    projection.settled = is_settled(steps);
    projection
}

fn step_key(child: &str, index: u64, part: &str) -> String {
    format!("{child}:step:{index}:{part}")
}

fn push_prompt(projection: &mut Projection, child: &str, step: &Step, text: String) {
    projection.report = None;
    projection.entries.push(Entry::Prompt {
        key: step_key(child, step.step_index, "prompt"),
        text,
    });
}

fn push_planner_text(projection: &mut Projection, child: &str, step: &Step) {
    let done = is_done(step);
    if let Some(thinking) = step
        .thinking
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        && done
    {
        projection.entries.push(Entry::Text {
            key: step_key(child, step.step_index, "thinking"),
            channel: DeltaChannel::Thought,
            text: thinking.to_owned(),
        });
    }
    if let Some(content) = step
        .content
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        && done
    {
        projection.entries.push(Entry::Text {
            key: step_key(child, step.step_index, "text"),
            channel: DeltaChannel::Message,
            text: content.to_owned(),
        });
    }
}

fn collect_results<'a>(steps: &'a [Step], index: &mut usize, wanted: usize) -> Vec<&'a Step> {
    let mut results = Vec::new();
    while results.len() < wanted
        && let Some(next) = steps.get(*index)
    {
        if next.kind == "CHECKPOINT" {
            *index += 1;
            continue;
        }
        if NOT_RESULTS.contains(&next.kind.as_str()) {
            break;
        }
        results.push(next);
        *index += 1;
    }
    results
}

fn push_tool_calls(
    projection: &mut Projection,
    child: &str,
    parent: &str,
    step: &Step,
    results: &[&Step],
) -> bool {
    let mut reported = false;
    for (call_index, call) in step.tool_calls.iter().enumerate() {
        let args = decoded_args(call.args.as_ref());
        if call.name == "send_message" && arg(&args, &["Recipient", "recipient"]) == Some(parent) {
            if let Some(message) = arg(&args, &["Message", "message"]) {
                projection.entries.push(Entry::Text {
                    key: step_key(child, step.step_index, &format!("report:{call_index}")),
                    channel: DeltaChannel::Message,
                    text: message.to_owned(),
                });
                projection.report = Some(message.to_owned());
                reported = true;
            }
            continue;
        }
        let result = results.get(call_index).copied();
        let output = cleaned(result.and_then(|r| r.content.as_deref()));
        projection.entries.push(Entry::Tool {
            key: step_key(child, step.step_index, &format!("tool:{call_index}")),
            name: call.name.clone(),
            status: result_status(result),
            body: tool_body(&call.name, &args, output.as_deref()),
            args,
        });
    }
    reported
}

fn is_settled(steps: &[Step]) -> bool {
    steps
        .iter()
        .rev()
        .find(|step| step.kind != "CHECKPOINT" && step.kind != "ERROR_MESSAGE")
        .is_some_and(|step| {
            step.kind == "PLANNER_RESPONSE" && step.tool_calls.is_empty() && is_done(step)
        })
}

fn is_done(step: &Step) -> bool {
    step.status
        .as_deref()
        .is_none_or(|s| s.eq_ignore_ascii_case("DONE"))
}

pub fn same_call(name: &str, args: &Map<String, Value>, acp: &Value) -> bool {
    if acp["name"].as_str() != Some(name) {
        return false;
    }
    let native = acp
        .get("rawInput")
        .filter(|input| input.is_object())
        .or_else(|| acp.get("args"));
    let Some(Value::Object(native)) = native else {
        return args.is_empty();
    };
    args.iter()
        .all(|(key, value)| native.get(key).is_some_and(|other| other == value))
}
