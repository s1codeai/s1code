use s1_provider::json::{non_blank, str_of, text_of};
use serde_json::{Map, Value, json};

const DESCRIPTOR: &str = "x.ai/tool";
const TARGET_KEYS: [&str; 5] = ["pattern", "query", "url", "path", "directory"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Hidden,
    Subagent,
    Plain,
}

pub(super) fn role(update: &Value) -> Role {
    let descriptor = &update["_meta"][DESCRIPTOR];
    match str_of(descriptor, "kind") {
        Some("ask_user" | "enter_plan" | "exit_plan" | "plan") => Role::Hidden,
        Some("task") => Role::Subagent,
        _ => Role::Plain,
    }
}

pub(super) fn starts_background_task(update: &Value) -> bool {
    update["rawOutput"]["type"] == "BackgroundTaskStarted"
}

pub(super) fn normalize(mut update: Value) -> Value {
    let descriptor = update["_meta"][DESCRIPTOR].clone();
    let raw = update["rawOutput"].take();
    let input = update["rawInput"].clone();
    let Some(fields) = update.as_object_mut() else {
        return update;
    };
    fields.remove("rawOutput");
    if raw["type"] == "BackgroundTaskStarted" {
        fields.remove("title");
        fields.remove("content");
        fields.insert("status".into(), json!("in_progress"));
        return update;
    }
    describe(fields, &descriptor, &input);
    if announces_command(fields, &input) {
        fields.remove("content");
    }
    if raw["type"] == "Bash" {
        let settled = matches!(
            fields.get("status").and_then(Value::as_str),
            Some("completed" | "failed" | "cancelled")
        );
        let mut output = json!({"output": text(&raw["output"])});
        if settled {
            output["exitCode"] = raw["exit_code"].clone();
        }
        fields.insert("rawOutput".into(), output);
    } else if let Some(result) = result(&raw) {
        fields.insert(
            "content".into(),
            json!([{"type": "content", "content": {"type": "text", "text": result}}]),
        );
    }
    update
}

fn describe(fields: &mut Map<String, Value>, descriptor: &Value, input: &Value) {
    if fields
        .get("locations")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
    {
        fields.remove("locations");
    }
    if let Some(tool) = text_of(input, "tool_name").filter(|name| name.contains("__")) {
        fields.insert("title".into(), json!(format!("mcp__{tool}")));
        return;
    }
    let kind = match str_of(descriptor, "kind") {
        Some("write" | "edit") => "edit",
        Some("read") => "read",
        Some("search") => "search",
        Some("list") => "list",
        Some("delete") => "delete",
        Some("execute") => "execute",
        _ => "",
    };
    if !kind.is_empty() {
        fields.insert("kind".into(), json!(kind));
    }
    if kind == "execute" {
        if let Some(description) = text_of(input, "description") {
            fields.insert("title".into(), json!(description));
        }
        return;
    }
    if let Some(label) = text_of(descriptor, "label") {
        fields.insert("title".into(), json!(label));
    }
    let target = TARGET_KEYS
        .iter()
        .find_map(|key| text_of(&descriptor["input"], key));
    if let Some(target) = target
        && !fields.contains_key("locations")
    {
        fields.insert("locations".into(), json!([{"path": target}]));
    }
}

fn announces_command(fields: &Map<String, Value>, input: &Value) -> bool {
    let Some(description) = str_of(input, "description") else {
        return false;
    };
    !fields.contains_key("status")
        && fields
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|content| {
                content.len() == 1 && content[0]["content"]["text"] == *description
            })
}

fn result(raw: &Value) -> Option<String> {
    let text = match str_of(raw, "type")? {
        "MCP" => {
            let output = &raw["output"];
            output["OkayOutput"].as_str().or(output["Error"].as_str())?
        }
        "ListDir" => raw["Content"]["content"].as_str()?,
        "SearchTool" => raw["content"].as_str()?,
        "GrepSearch" => return matches(&raw["file_matches"]),
        _ => return None,
    };
    non_blank(text).map(str::to_owned)
}

fn matches(files: &Value) -> Option<String> {
    let mut lines = Vec::new();
    for file in files.as_array()? {
        let path = file["path"].as_str().unwrap_or_default();
        for hit in file["matches"].as_array().into_iter().flatten() {
            let content = hit["content"].as_str().unwrap_or_default();
            lines.push(match hit["line_number"].as_u64() {
                Some(line) => format!("{path}:{line}:{content}"),
                None => format!("{path}:{content}"),
            });
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub(super) fn text(value: &Value) -> String {
    match value {
        Value::Array(bytes) => {
            let bytes: Vec<u8> = bytes
                .iter()
                .filter_map(|byte| u8::try_from(byte.as_u64()?).ok())
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        value => value.as_str().unwrap_or_default().to_owned(),
    }
}
