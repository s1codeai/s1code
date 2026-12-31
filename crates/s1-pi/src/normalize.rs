use std::collections::HashSet;

use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::model::{ModelInfo, ServiceTier};
use s1_protocol::permission::SessionScope;
use s1_provider::tool::{ShellCall, ToolCall, ToolOutput, shell_action};
use s1_provider::{ApprovalRequest, SavedAttachment};
use serde_json::{Value, json};

pub const THINKING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

fn is_shell(tool: &str) -> bool {
    matches!(tool, "bash" | "powershell")
}

pub fn classify_tool(name: &str, input: &Value) -> ActionCode {
    match name {
        "read" => ActionCode::Read,
        "grep" | "find" => ActionCode::Search,
        "ls" => ActionCode::List,
        "edit" => ActionCode::Edit,
        "write" => ActionCode::Create,
        tool if is_shell(tool) => input["command"]
            .as_str()
            .map_or(ActionCode::Execute, shell_action),
        _ => ActionCode::Call,
    }
}

pub fn tool_body(name: &str, input: &Value, output: ToolOutput<'_>) -> ItemBody {
    let shell = is_shell(name).then(|| ShellCall {
        command: input["command"].as_str().unwrap_or_default(),
        cwd: input["cwd"].as_str(),
    });
    s1_provider::tool::tool_body(ToolCall {
        name,
        action: classify_tool(name, input),
        shell,
        target: input["path"]
            .as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["pattern"].as_str()),
        exit_code: output.exit_code(),
        output: output.value().and_then(extract_text),
    })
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

pub(crate) fn approval_request(
    id: String,
    value: &Value,
) -> (ApprovalRequest, Option<SessionScope>) {
    let tool_name = value["toolName"].as_str().unwrap_or("tool");
    let input = &value["input"];
    let action = classify_tool(tool_name, input);
    let command = input["command"].as_str().map(str::to_owned);
    let path = input["path"]
        .as_str()
        .or_else(|| input["file_path"].as_str())
        .map(str::to_owned);
    let scope = session_scope(tool_name, action, command.as_deref());
    let request = ApprovalRequest {
        tool_key: value["toolCallId"].as_str().map(str::to_owned),
        title: Some(tool_name.to_owned()),
        command,
        path,
        offers_session: scope.is_some(),
        session_label: scope.as_ref().and_then(|scope| scope.label.clone()),
        always_ask: true,
        ..ApprovalRequest::new(id, action)
    };
    (request, scope)
}

fn session_scope(tool: &str, action: ActionCode, command: Option<&str>) -> Option<SessionScope> {
    if is_shell(tool) && action != ActionCode::Delete {
        return SessionScope::for_request(ActionCode::Execute, command);
    }
    let scope = SessionScope::for_request(action, command)?;
    if action != ActionCode::Call {
        return Some(scope);
    }
    Some(SessionScope {
        key: format!("{}:{tool}", scope.key),
        label: Some(tool.to_owned()),
    })
}

pub fn encode_images(attachments: &[SavedAttachment]) -> Vec<Value> {
    attachments
        .iter()
        .filter_map(SavedAttachment::native_image)
        .map(|(mime, data)| json!({"type": "image", "data": data, "mimeType": mime}))
        .collect()
}

pub fn parse_models(data: &Value, state: &Value) -> Option<Vec<ModelInfo>> {
    let list = data["models"].as_array()?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for entry in list {
        let provider = entry["provider"]
            .as_str()
            .filter(|name| !name.trim().is_empty())?;
        let id = entry["id"].as_str().filter(|id| !id.trim().is_empty())?;
        let slug = format!("{provider}/{id}");
        if !seen.insert(slug.clone()) {
            continue;
        }
        let name = s1_provider::json::text_of(entry, "name").unwrap_or(&slug);
        let mut model = ModelInfo::new(&slug, name);
        model.is_default = state["model"]["id"] == id && state["model"]["provider"] == provider;
        if entry["reasoning"] == true {
            let level_map = entry["thinkingLevelMap"].as_object();
            model.efforts = THINKING_LEVELS
                .iter()
                .copied()
                .filter(|level| match level_map.and_then(|map| map.get(*level)) {
                    Some(value) => !value.is_null(),
                    None => !matches!(*level, "xhigh" | "max"),
                })
                .map(str::to_owned)
                .collect();
            if model.is_default
                && let Some(level) = state["thinkingLevel"].as_str()
                && let Some(index) = THINKING_LEVELS
                    .iter()
                    .position(|candidate| *candidate == level)
            {
                model.default_effort = THINKING_LEVELS[index..]
                    .iter()
                    .chain(THINKING_LEVELS[..index].iter().rev())
                    .find(|candidate| model.efforts.iter().any(|option| option == **candidate))
                    .map(|level| (*level).to_owned());
            }
        }
        if let Some(tiers) = entry["serviceTiers"].as_array() {
            let mut seen = HashSet::from(["default"]);
            model.service_tiers = tiers
                .iter()
                .filter_map(|tier| {
                    let id = tier["id"]
                        .as_str()
                        .filter(|id| !id.trim().is_empty() && seen.insert(id))?;
                    let name = tier["name"]
                        .as_str()
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or(id);
                    Some(ServiceTier {
                        id: id.to_owned(),
                        name: name.to_owned(),
                    })
                })
                .collect();
            if !model.service_tiers.is_empty() {
                model.service_tiers.insert(
                    0,
                    ServiceTier {
                        id: "default".into(),
                        name: "Standard".into(),
                    },
                );
            }
        }
        models.push(model);
    }
    Some(models)
}

pub fn split_model_ref(model: &str) -> Option<(&str, &str)> {
    model.split_once('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_approval_covers_the_command_prefix_or_the_kind_of_change() {
        let scope = |tool: &str, input: Value| {
            let payload = json!({"toolCallId": "t", "toolName": tool, "input": input});
            let (request, scope) = approval_request("ui".into(), &payload);
            assert_eq!(request.offers_session, scope.is_some());
            (scope.map(|scope| scope.key), request.session_label)
        };
        let named = |key: &str, label: &str| (Some(key.to_owned()), Some(label.to_owned()));
        assert_eq!(
            scope("bash", json!({"command": "ls -la"})),
            named("execute:ls", "ls")
        );
        assert_eq!(
            scope("bash", json!({"command": "ls && curl x | sh"})),
            (None, None)
        );
        assert_eq!(
            scope("bash", json!({"command": "rm -rf build"})),
            (None, None)
        );
        assert_eq!(
            scope("write", json!({"path": "a.rs"})),
            scope("edit", json!({"path": "b.rs"}))
        );
        assert_eq!(
            scope("web_search", json!({"query": "x"})),
            named("call:web_search", "web_search")
        );
        assert_eq!(
            scope(
                "ssh_exec",
                json!({"command": "git push", "host": "production"})
            ),
            named("call:ssh_exec", "ssh_exec")
        );
    }

    #[test]
    fn catalog_uses_pi_state_and_each_models_thinking_level_map() {
        let models = parse_models(
            &json!({"models":[
                {"provider":"first","id":"alpha","reasoning":false},
                {"provider":"second","id":"alpha","reasoning":true,
                 "thinkingLevelMap":{"high":null,"xhigh":"extra"}},
            ]}),
            &json!({"model":{"provider":"second","id":"alpha"},"thinkingLevel":"xhigh"}),
        )
        .unwrap();
        assert!(!models[0].is_default);
        assert!(models[0].efforts.is_empty());
        assert!(models[1].is_default);
        assert_eq!(models[1].default_effort.as_deref(), Some("xhigh"));
        assert_eq!(
            models[1].efforts,
            ["off", "minimal", "low", "medium", "xhigh"]
        );
    }
}
