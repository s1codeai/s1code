use serde_json::{Map, Value};

const WRAPPERS: [&str; 5] = ["text", "output", "message", "result", "content"];
const MAX_INLINE_VALUES: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Markdown(String),
    Json(String),
    Fields(Vec<Field>),
    Link {
        title: String,
        uri: Option<String>,
        mime_type: Option<String>,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub text: String,
    pub json: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundTool {
    pub server: Option<String>,
    pub name: String,
    pub description: Option<String>,
}

pub fn mcp_name(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix("mcp__")?
        .split_once("__")
        .filter(|(server, tool)| !server.is_empty() && !tool.is_empty())
}

pub fn is_tool_search(tool: &str) -> bool {
    let name: String = tool
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    matches!(name.as_str(), "toolsearch" | "searchtools" | "searchtool")
}

pub fn found_tools(result: &Value) -> Option<Vec<FoundTool>> {
    match result {
        Value::String(text) => found_tools(&container(text)?),
        Value::Array(blocks) => blocks.iter().find_map(found_tools).or_else(|| {
            let names: Vec<_> = blocks
                .iter()
                .filter(|block| block["type"] == "tool_reference")
                .filter_map(|block| found_tool(&block["tool_name"], None))
                .collect();
            (!names.is_empty()).then_some(names)
        }),
        Value::Object(object) => {
            for key in ["matches", "tools"] {
                if let Some(Value::Array(entries)) = object.get(key) {
                    return Some(listed(entries, None));
                }
            }
            if let Some(Value::Array(groups)) = object.get("results")
                && groups.iter().all(|group| group["tools"].is_array())
            {
                return Some(
                    groups
                        .iter()
                        .flat_map(|group| {
                            let tools = group["tools"].as_array().map_or(&[][..], Vec::as_slice);
                            listed(tools, group["server"].as_str())
                        })
                        .collect(),
                );
            }
            ["structuredContent", "content", "text"]
                .iter()
                .find_map(|key| found_tools(object.get(*key)?))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
    }
}

fn listed(entries: &[Value], server: Option<&str>) -> Vec<FoundTool> {
    entries
        .iter()
        .filter_map(|entry| found_tool(entry, server))
        .collect()
}

fn found_tool(entry: &Value, server: Option<&str>) -> Option<FoundTool> {
    let name = entry
        .as_str()
        .or_else(|| entry["name"].as_str())
        .or_else(|| entry["tool_name"].as_str())?;
    let (server, name) = match mcp_name(name) {
        Some((server, name)) => (Some(server), name),
        None => (server, name),
    };
    Some(FoundTool {
        server: server.map(str::to_owned),
        name: name.to_owned(),
        description: entry["description"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
    })
}

pub fn fields(input: &Value) -> Vec<Field> {
    match input {
        Value::Object(object) => object
            .iter()
            .filter_map(|(name, value)| field(name, value))
            .collect(),
        other => field("", other).into_iter().collect(),
    }
}

fn field(name: &str, value: &Value) -> Option<Field> {
    let (text, json) = match value {
        Value::Null => return None,
        Value::String(text) => match container(text) {
            Some(parsed) => (pretty(&parsed), true),
            None if text.trim().is_empty() => return None,
            None => (text.trim_end().to_owned(), false),
        },
        Value::Bool(_) | Value::Number(_) => (value.to_string(), false),
        Value::Array(values) if values.is_empty() => return None,
        Value::Object(object) if object.is_empty() => return None,
        Value::Array(values)
            if values.len() <= MAX_INLINE_VALUES
                && values.iter().all(|v| !v.is_array() && !v.is_object()) =>
        {
            let texts: Vec<_> = values
                .iter()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .collect();
            (texts.join(", "), false)
        }
        Value::Array(_) | Value::Object(_) => (pretty(value), true),
    };
    Some(Field {
        name: name.to_owned(),
        text,
        json,
    })
}

pub fn parts(result: &Value, failed: bool) -> Vec<Part> {
    let mut out = Vec::new();
    collect(result, failed, &mut out);
    out
}

pub fn failure_text(result: &Value) -> Option<String> {
    let texts: Vec<_> = parts(result, true)
        .into_iter()
        .filter_map(|part| match part {
            Part::Error(text) => Some(text),
            _ => None,
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

fn collect(result: &Value, failed: bool, out: &mut Vec<Part>) {
    match result {
        Value::Array(blocks) if is_blocks(blocks) => {
            for block in blocks {
                push_block(block, failed, out);
            }
        }
        Value::Object(object) => collect_object(object, result, failed, out),
        other => push_value(other, failed, out),
    }
}

fn collect_object(object: &Map<String, Value>, result: &Value, failed: bool, out: &mut Vec<Part>) {
    if let Some(Value::String(message)) = object.get("error")
        && object.keys().all(|key| key == "error" || key == "result")
    {
        push_text(message, true, out);
        if let Some(inner) = object.get("result") {
            collect(inner, false, out);
        }
        return;
    }
    let failed = failed || object.get("isError") == Some(&Value::Bool(true));
    let structured = object
        .get("structuredContent")
        .filter(|value| !value.is_null());
    let content = object
        .get("content")
        .filter(|content| match content {
            Value::Array(blocks) => is_blocks(blocks),
            _ => false,
        })
        .and_then(Value::as_array);
    if content.is_none() && structured.is_none() {
        match object.get("text") {
            Some(Value::String(text)) => push_text(text, failed, out),
            _ => push_value(result, failed, out),
        }
        return;
    }
    let mut said = Vec::new();
    for block in content.into_iter().flatten() {
        let text = block["text"].as_str().filter(|_| block["type"] == "text");
        if structured.is_some() && text.is_some_and(|text| container(text).is_some()) {
            continue;
        }
        said.extend(text.map(str::trim));
        push_block(block, failed, out);
    }
    if let Some(structured) = structured
        && !wrapped(structured).is_some_and(|text| said.contains(&text.trim()))
    {
        push_value(structured, failed, out);
    }
}

fn is_blocks(blocks: &[Value]) -> bool {
    blocks.iter().all(|block| block["type"].is_string())
}

fn push_block(block: &Value, failed: bool, out: &mut Vec<Part>) {
    let text = |key: &str| block[key].as_str().map(str::to_owned);
    match block["type"].as_str() {
        Some("content") => push_block(&block["content"], failed, out),
        Some("text") => push_text(block["text"].as_str().unwrap_or_default(), failed, out),
        Some("image" | "diff" | "terminal") => {}
        Some("audio") => out.push(Part::Link {
            title: text("mimeType").unwrap_or_else(|| "audio".to_owned()),
            uri: None,
            mime_type: text("mimeType"),
        }),
        Some("resource_link") => {
            let Some(uri) = text("uri") else {
                return;
            };
            out.push(Part::Link {
                title: text("title")
                    .or_else(|| text("name"))
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| uri.clone()),
                uri: Some(uri),
                mime_type: text("mimeType"),
            });
        }
        Some("resource") => push_resource(&block["resource"], failed, out),
        _ => push_value(block, failed, out),
    }
}

fn push_resource(resource: &Value, failed: bool, out: &mut Vec<Part>) {
    let mime_type = resource["mimeType"].as_str();
    if let Some(uri) = resource["uri"].as_str() {
        out.push(Part::Link {
            title: uri.to_owned(),
            uri: Some(uri.to_owned()),
            mime_type: mime_type.map(str::to_owned),
        });
    }
    let Some(text) = resource["text"].as_str() else {
        return;
    };
    match mime_type {
        Some("text/markdown") if !failed => out.push(Part::Markdown(text.to_owned())),
        Some("text/plain") if !failed => out.push(Part::Text(text.trim_end().to_owned())),
        _ => push_text(text, failed, out),
    }
}

fn push_text(text: &str, failed: bool, out: &mut Vec<Part>) {
    if text.trim().is_empty() {
        return;
    }
    if let Some(value) = container(text) {
        push_value(&value, failed, out);
    } else if let Some((said, value)) = trailing_container(text) {
        push_text(said, failed, out);
        push_value(&value, failed, out);
    } else if failed {
        out.push(Part::Error(text.trim().to_owned()));
    } else if is_markdown(text) {
        out.push(Part::Markdown(text.to_owned()));
    } else {
        out.push(Part::Text(text.trim_end().to_owned()));
    }
}

fn push_value(value: &Value, failed: bool, out: &mut Vec<Part>) {
    match value {
        Value::Null => {}
        Value::String(text) => push_text(text, failed, out),
        Value::Bool(_) | Value::Number(_) => push_text(&value.to_string(), failed, out),
        Value::Object(object) => {
            if failed && let Some(message) = message_of(object) {
                push_text(message, true, out);
                let rest: Map<String, Value> = object
                    .iter()
                    .filter(|(key, _)| !matches!(key.as_str(), "_tag" | "message" | "error"))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                push_fields(fields(&Value::Object(rest)), out);
            } else if let Some(text) = wrapped(value) {
                push_text(text, failed, out);
            } else {
                push_fields(fields(value), out);
            }
        }
        Value::Array(_) => out.push(Part::Json(pretty(value))),
    }
}

fn push_fields(fields: Vec<Field>, out: &mut Vec<Part>) {
    if !fields.is_empty() {
        out.push(Part::Fields(fields));
    }
}

fn message_of(object: &Map<String, Value>) -> Option<&str> {
    let error = object.get("error");
    [
        object.get("message"),
        error,
        error.and_then(|error| error.get("message")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .find(|text| !text.trim().is_empty())
}

fn wrapped(value: &Value) -> Option<&str> {
    let object = value.as_object().filter(|object| object.len() == 1)?;
    let (key, inner) = object.iter().next()?;
    inner.as_str().filter(|_| WRAPPERS.contains(&key.as_str()))
}

fn container(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let shaped = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    shaped.then(|| serde_json::from_str(trimmed).ok()).flatten()
}

fn trailing_container(text: &str) -> Option<(&str, Value)> {
    let text = text.trim_end();
    let marker = match text.chars().next_back()? {
        '}' => "\n{",
        ']' => "\n[",
        _ => return None,
    };
    text.rmatch_indices(marker)
        .find_map(|(at, _)| Some((&text[..at], container(&text[at + 1..])?)))
        .filter(|(said, _)| !said.trim().is_empty())
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn is_markdown(text: &str) -> bool {
    let mut lines = text.lines().peekable();
    let mut bullets = 0;
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        let level = line.bytes().take_while(|b| *b == b'#').count();
        let heading = (1..=6).contains(&level) && line[level..].starts_with(' ');
        if heading && lines.peek().is_none_or(|next| next.trim().is_empty()) {
            return true;
        }
        let rule = line.starts_with('|') && line.contains("---");
        let bold = line
            .split_once("**")
            .and_then(|(_, rest)| rest.split_once("**"))
            .is_some_and(|(inner, _)| !inner.trim().is_empty());
        if line.starts_with("```") || rule || bold || line.contains("](http") {
            return true;
        }
        bullets += usize::from(line.starts_with("- ") || line.starts_with("* "));
    }
    bullets > 1
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text_field(name: &str, text: &str) -> Field {
        Field {
            name: name.into(),
            text: text.into(),
            json: false,
        }
    }

    #[test]
    fn a_tool_search_lists_what_it_found_in_every_agents_shape() {
        let expected = |description: Option<&str>| {
            Some(vec![FoundTool {
                server: Some("tracker".into()),
                name: "create_issue".into(),
                description: description.map(str::to_owned),
            }])
        };
        let schema = json!({"type": "object", "properties": {"title": {"type": "string"}}});
        let entry = json!({"name": "mcp__tracker__create_issue", "description": "Open an issue.", "inputSchema": schema});
        for (result, description) in [
            (
                json!({"matches": ["mcp__tracker__create_issue"], "query": "issue", "total_deferred_tools": 83}),
                None,
            ),
            (
                json!([{"type": "tool_reference", "tool_name": "mcp__tracker__create_issue"}]),
                None,
            ),
            (
                json!({"structuredContent": {"tools": [entry]}}),
                Some("Open an issue."),
            ),
            (
                json!([{"type": "content", "content": {"type": "text", "text": json!({
                    "results": [{"server": "tracker", "tools": [{"name": "create_issue"}]}]
                }).to_string()}}]),
                None,
            ),
        ] {
            assert_eq!(found_tools(&result), expected(description), "{result}");
        }
        assert_eq!(found_tools(&json!({"matches": []})), Some(Vec::new()));
        assert_eq!(found_tools(&json!("No tools are deferred")), None);
        for name in ["ToolSearch", "tool_search", "Search tools"] {
            assert!(is_tool_search(name), "{name}");
        }
        assert!(!is_tool_search("web_search"));
    }

    #[test]
    fn an_unknown_result_becomes_typed_parts() {
        let result = json!({
            "content": [
                {"type": "text", "text": "## Created\n\nIssue **48** is open."},
                {"type": "text", "text": "plain line"},
                {"type": "image", "mimeType": "image/png", "data": "AAAA"},
                {"type": "resource_link", "uri": "https://tracker.example/48", "name": "Issue 48"},
                {"type": "resource", "resource": {"uri": "notes://1", "mimeType": "text/markdown", "text": "Notes"}}
            ],
            "structuredContent": {"id": 48, "labels": ["bug", "ui"], "owner": {"team": "core"}, "due": null}
        });
        assert_eq!(
            parts(&result, false),
            [
                Part::Markdown("## Created\n\nIssue **48** is open.".into()),
                Part::Text("plain line".into()),
                Part::Link {
                    title: "Issue 48".into(),
                    uri: Some("https://tracker.example/48".into()),
                    mime_type: None,
                },
                Part::Link {
                    title: "notes://1".into(),
                    uri: Some("notes://1".into()),
                    mime_type: Some("text/markdown".into()),
                },
                Part::Markdown("Notes".into()),
                Part::Fields(vec![
                    text_field("id", "48"),
                    text_field("labels", "bug, ui"),
                    Field {
                        name: "owner".into(),
                        text: "{\n  \"team\": \"core\"\n}".into(),
                        json: true,
                    },
                ]),
            ]
        );
    }

    #[test]
    fn structured_content_is_not_said_twice() {
        for result in [
            json!({"content": [{"type": "text", "text": "Done"}], "structuredContent": {"result": "Done"}}),
            json!({"content": [{"type": "text", "text": "Done"}]}),
            json!([{"type": "text", "text": "Done"}]),
            json!([{"type": "content", "content": {"type": "text", "text": "Done"}}]),
            json!({"status": 200, "text": "Done"}),
            json!("Done"),
        ] {
            assert_eq!(
                parts(&result, false),
                [Part::Text("Done".into())],
                "{result}"
            );
        }
        let body = json!({"id": 1});
        let result = json!({"content": [{"type": "text", "text": body.to_string()}], "structuredContent": body});
        assert_eq!(
            parts(&result, false),
            [Part::Fields(vec![text_field("id", "1")])]
        );
        assert_eq!(
            parts(&json!("Log\n[skip]\n{\"id\":\n1}\n"), false),
            [
                Part::Text("Log\n[skip]".into()),
                Part::Fields(vec![text_field("id", "1")]),
            ]
        );
        assert_eq!(parts(&Value::Null, false), []);
        assert_eq!(parts(&json!([{"a": 1}]), false).len(), 1);
    }

    #[test]
    fn failures_lead_with_the_message() {
        let payload = json!({"_tag": "TaskError", "code": "not_found", "message": "No such agent"});
        for result in [
            json!({"isError": true, "content": [{"type": "text", "text": payload.to_string()}]}),
            json!([{"type": "text", "text": payload.to_string()}]),
            json!(payload.to_string()),
            payload.clone(),
        ] {
            assert_eq!(
                parts(&result, true),
                [
                    Part::Error("No such agent".into()),
                    Part::Fields(vec![text_field("code", "not_found")]),
                ],
                "{result}"
            );
            assert_eq!(failure_text(&result).as_deref(), Some("No such agent"));
        }
        let codex = json!({"error": "Timed out", "result": {"content": [{"type": "text", "text": "Partial"}]}});
        assert_eq!(
            parts(&codex, true),
            [
                Part::Error("Timed out".into()),
                Part::Text("Partial".into())
            ]
        );
        assert_eq!(failure_text(&Value::Null), None);
    }

    #[test]
    fn logs_and_scripts_stay_plain_text() {
        for text in [
            "# comment\nmake build",
            "PASS a.test\nPASS b.test",
            "a - b",
            "x ** y",
            "- one",
        ] {
            assert!(!is_markdown(text), "{text}");
        }
        for text in [
            "# Title\n\nBody",
            "- a\n- b",
            "| a |\n| --- |",
            "see [docs](https://example.com)",
            "```\ncode\n```",
        ] {
            assert!(is_markdown(text), "{text}");
        }
    }
}
