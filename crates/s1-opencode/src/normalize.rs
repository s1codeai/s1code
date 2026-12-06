use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::model::ModelInfo;
use s1_protocol::shell::effective_words;
use s1_provider::ApprovalRequest;
use s1_provider::output::from_text;
use serde_json::{Value, json};

pub fn parse_model_ref(model: &str, effort: Option<&str>) -> Option<Value> {
    let (provider_id, id) = model.split_once('/')?;
    let mut obj = json!({
        "providerID": provider_id,
        "id": id,
    });
    if let Some(variant) = effort {
        obj["variant"] = json!(variant);
    }
    Some(obj)
}

pub fn parse_models(body: &Value) -> Vec<ModelInfo> {
    let Some(list) = body["data"].as_array().or_else(|| body.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str()?;
            let provider = entry["providerID"].as_str()?;
            let model_id = format!("{provider}/{id}");
            let name = entry["name"].as_str().unwrap_or(id);
            let efforts = entry["variants"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| {
                            v["id"]
                                .as_str()
                                .or_else(|| v["name"].as_str())
                                .or_else(|| v.as_str())
                                .map(str::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(ModelInfo {
                efforts,
                legacy: older_model(entry, list),
                ..ModelInfo::new(&model_id, name)
            })
        })
        .collect()
}

fn release_line(id: &str) -> String {
    let mut line = String::new();
    let id = id.to_ascii_lowercase();
    for token in id.split(['-', '_']) {
        let size = token
            .strip_suffix(['b', 'm'])
            .is_some_and(|prefix| prefix.parse::<f64>().is_ok());
        if size {
            line.push_str(token);
        } else {
            line.extend(token.chars().filter(|c| !c.is_ascii_digit() && *c != '.'));
        }
    }
    line
}

fn released_at(entry: &Value) -> Option<i64> {
    entry["time"]["released"]
        .as_i64()
        .or_else(|| entry["released"].as_i64())
}

fn base_price(entry: &Value) -> Option<(f64, f64)> {
    let cost = entry["cost"]
        .as_array()?
        .iter()
        .find(|cost| cost["tier"].is_null())?;
    Some((cost["input"].as_f64()?, cost["output"].as_f64()?))
}

fn deprecated(entry: &Value) -> bool {
    entry["deprecated"].as_bool() == Some(true) || entry["status"].as_str() == Some("deprecated")
}

fn older_model(entry: &Value, list: &[Value]) -> bool {
    if deprecated(entry) {
        return true;
    }
    let (Some(family), Some(released), Some(id)) = (
        entry["family"].as_str().filter(|family| !family.is_empty()),
        released_at(entry),
        entry["id"].as_str(),
    ) else {
        return false;
    };
    let line = release_line(id);
    let price = base_price(entry);
    list.iter().any(|other| {
        other["providerID"] == entry["providerID"]
            && other["family"].as_str() == Some(family)
            && !deprecated(other)
            && released_at(other).is_some_and(|date| date > released)
            && (other["id"]
                .as_str()
                .is_some_and(|id| release_line(id) == line)
                || price.is_some_and(|price| base_price(other) == Some(price)))
    })
}

pub fn classify_tool(name: &str, input: &Value) -> ActionCode {
    match name {
        "read" => ActionCode::Read,
        "glob" | "grep" | "search" => ActionCode::Search,
        "list" | "ls" => ActionCode::List,
        "edit" | "patch" => ActionCode::Edit,
        "write" => ActionCode::Create,
        "delete" | "remove" => ActionCode::Delete,
        "webfetch" | "websearch" => ActionCode::Fetch,
        "bash" | "shell" => {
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

pub fn tool_body(name: &str, input: &Value, content: Option<&Value>, is_error: bool) -> ItemBody {
    let action = classify_tool(name, input);
    if matches!(name, "bash" | "shell") {
        let command = input["command"].as_str().unwrap_or_default().to_owned();
        let output = content
            .and_then(extract_content_text)
            .map(|text| from_text(&text))
            .unwrap_or_default();
        return ItemBody::ExecCommand {
            command,
            cwd: input["workdir"]
                .as_str()
                .or_else(|| input["cwd"].as_str())
                .map(str::to_owned),
            exit_code: content.map(|_| if is_error { 1 } else { 0 }),
            duration_ms: None,
            output,
        };
    }
    let target = input["filePath"]
        .as_str()
        .or_else(|| input["path"].as_str())
        .or_else(|| input["pattern"].as_str())
        .or_else(|| input["url"].as_str())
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
        result: content.and_then(extract_content_text).map(Value::String),
    }
}

pub fn extract_content_text(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_owned());
    }
    if let Some(arr) = value.as_array() {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|part| part["text"].as_str().or_else(|| part["content"].as_str()))
            .collect();
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }
    value["message"]
        .as_str()
        .or_else(|| value["text"].as_str())
        .map(str::to_owned)
}

pub fn parse_permission(data: &Value) -> Option<ApprovalRequest> {
    let id = data["id"].as_str()?.to_owned();
    let act_name = data["action"].as_str().unwrap_or("call");
    let first_resource = data["resources"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let action = match act_name {
        "bash" | "shell" => first_resource
            .as_deref()
            .map(classify_shell)
            .unwrap_or(ActionCode::Execute),
        "edit" | "patch" => ActionCode::Edit,
        "write" => ActionCode::Create,
        "delete" | "remove" => ActionCode::Delete,
        "read" => ActionCode::Read,
        "glob" | "grep" => ActionCode::Search,
        "list" => ActionCode::List,
        "webfetch" | "websearch" => ActionCode::Fetch,
        _ => ActionCode::Call,
    };
    let command = if matches!(act_name, "bash" | "shell") {
        first_resource.clone()
    } else {
        None
    };
    let path = if !matches!(act_name, "bash" | "shell") {
        first_resource
    } else {
        None
    };
    Some(ApprovalRequest {
        request_key: id,
        tool_key: data["source"]["id"].as_str().map(str::to_owned),
        action,
        title: data["message"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| Some(act_name.to_owned())),
        command,
        path,
        cwd: None,
        offers_session: action != ActionCode::Delete
            && data["save"].as_array().is_some_and(|save| !save.is_empty()),
        session_covers_kind: false,
        always_ask: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_line_deprecation_and_base_price_mark_legacy_models() {
        let release = |provider, id, released, price, status| {
            json!({
                "providerID": provider,
                "id": id,
                "family": "gemini",
                "time": { "released": released },
                "cost": [{ "input": price, "output": price * 2 }],
                "status": status,
            })
        };
        let models = parse_models(&json!([
            release("google", "gemini-3-flash", 1, 4, "active"),
            release("google", "gemini-4-carbon", 2, 5, "active"),
            release("google", "gemini-4-hydrogen", 3, 8, "active"),
            release("google", "gemini-4-flash", 4, 5, "active"),
            release("other", "gemini-3-flash", 1, 4, "active"),
            release("other", "gemini-2-pro", 1, 4, "deprecated"),
            release("other", "local-8B", 2, 5, "active"),
            release("other", "local-70B", 3, 6, "active"),
        ]));
        let legacy = models
            .iter()
            .filter(|model| model.legacy)
            .map(|model| model.model_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            legacy,
            [
                "google/gemini-3-flash",
                "google/gemini-4-carbon",
                "other/gemini-2-pro"
            ]
        );
    }
}
