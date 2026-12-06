use base64::Engine;
use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::model::ModelInfo;
use s1_protocol::shell::effective_words;
use s1_provider::output::from_text;
use s1_provider::{ApprovalRequest, SavedAttachment};
use serde_json::{Value, json};

pub const THINKING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

pub fn classify_tool(name: &str, input: &Value) -> ActionCode {
    match name {
        "read" => ActionCode::Read,
        "grep" | "find" => ActionCode::Search,
        "ls" => ActionCode::List,
        "edit" => ActionCode::Edit,
        "write" => ActionCode::Create,
        "bash" | "powershell" => {
            if let Some(cmd) = input["command"].as_str() {
                classify_shell(cmd)
            } else {
                ActionCode::Execute
            }
        }
        _ => ActionCode::Call,
    }
}

fn classify_shell(command: &str) -> ActionCode {
    let Some(words) = effective_words(command) else {
        return ActionCode::Execute;
    };
    let Some(first) = words.first().map(String::as_str) else {
        return ActionCode::Execute;
    };
    match first {
        "cat" | "head" | "tail" | "less" | "more" | "bat" | "sed" | "awk" => ActionCode::Read,
        "rg" | "grep" | "ag" | "fd" | "find" => ActionCode::Search,
        "ls" | "tree" | "pwd" | "wc" => ActionCode::List,
        "rm" | "rmdir" | "unlink" => ActionCode::Delete,
        "mv" => ActionCode::Move,
        _ => ActionCode::Execute,
    }
}

pub fn tool_body(name: &str, input: &Value, result: Option<&Value>, is_error: bool) -> ItemBody {
    let action = classify_tool(name, input);
    if matches!(name, "bash" | "powershell") {
        let command = input["command"].as_str().unwrap_or_default().to_owned();
        let output = result
            .and_then(extract_text)
            .map(|text| from_text(&text))
            .unwrap_or_default();
        return ItemBody::ExecCommand {
            command,
            cwd: input["cwd"].as_str().map(str::to_owned),
            exit_code: result.map(|_| if is_error { 1 } else { 0 }),
            duration_ms: None,
            output,
        };
    }
    let target = input["path"]
        .as_str()
        .or_else(|| input["file_path"].as_str())
        .or_else(|| input["pattern"].as_str())
        .map(str::to_owned);
    let viewed_image_path = target
        .as_deref()
        .filter(|path| {
            action == ActionCode::Read
                && s1_protocol::attachment::workspace_image_mime(path).is_some()
        })
        .map(str::to_owned);
    ItemBody::Generic {
        viewed_image_path,
        action,
        tool: name.to_owned(),
        target,
        result: result.and_then(extract_text).map(Value::String),
    }
}

pub fn extract_text(result: &Value) -> Option<String> {
    if let Some(s) = result.as_str() {
        return Some(s.to_owned());
    }
    let blocks = result["content"].as_array()?;
    let parts: Vec<&str> = blocks
        .iter()
        .filter_map(|block| {
            if block["type"] == "text" {
                block["text"].as_str()
            } else {
                None
            }
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

pub fn parse_approval(id: String, payload: &str) -> Option<ApprovalRequest> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let tool_name = value["toolName"].as_str().unwrap_or("tool");
    let input = &value["input"];
    let action = classify_tool(tool_name, input);
    let command = input["command"].as_str().map(str::to_owned);
    let path = input["path"]
        .as_str()
        .or_else(|| input["file_path"].as_str())
        .map(str::to_owned);
    let offers_session = action != ActionCode::Delete;
    Some(ApprovalRequest {
        request_key: id,
        tool_key: value["toolCallId"].as_str().map(str::to_owned),
        action,
        title: Some(tool_name.to_owned()),
        command,
        path,
        cwd: None,
        offers_session,
        session_covers_kind: false,
        always_ask: false,
    })
}

pub fn encode_images(attachments: &[SavedAttachment]) -> Vec<Value> {
    attachments
        .iter()
        .filter(|item| item.attachment.mime_type.starts_with("image/"))
        .filter_map(|item| {
            let path = item.path.as_ref()?;
            let bytes = std::fs::read(path).ok()?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            Some(json!({
                "type": "image",
                "data": data,
                "mimeType": item.attachment.mime_type,
            }))
        })
        .collect()
}

pub fn parse_models(data: &Value, default_levels: &[String]) -> Vec<ModelInfo> {
    let Some(list) = data["models"].as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str()?;
            let provider = entry["provider"].as_str();
            let model_id = match provider {
                Some(p) if !p.is_empty() && !id.contains('/') => format!("{p}/{id}"),
                _ => id.to_owned(),
            };
            let name = entry["name"].as_str().unwrap_or(id);
            let reasoning = entry["reasoning"].as_bool().unwrap_or(false);
            let efforts = if reasoning {
                if default_levels.is_empty() {
                    THINKING_LEVELS.iter().map(|s| (*s).to_owned()).collect()
                } else {
                    default_levels.to_vec()
                }
            } else {
                Vec::new()
            };
            Some(ModelInfo {
                efforts,
                ..ModelInfo::new(&model_id, name)
            })
        })
        .collect()
}

pub fn split_model_ref(model: &str) -> Option<(&str, &str)> {
    model.split_once('/')
}
