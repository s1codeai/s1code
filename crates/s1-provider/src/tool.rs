use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::shell::effective_words;
use s1_protocol::tool_result::mcp_name;
use serde_json::Value;

use crate::delegation::{SERVERS, delegation_body};
use crate::exposure::TOOL_CALL;
use crate::output::from_text;

const SECRET_TOOL: &str = "request_secret";

pub fn mcp_body(server: &str, tool: &str, input: &Value, result: Option<Value>) -> ItemBody {
    let own = SERVERS.contains(&server);
    let (tool, input) = match input["name"].as_str() {
        Some(name) if own && tool == TOOL_CALL => (name.trim(), &input["arguments"]),
        _ => (tool, input),
    };
    let input = if own && tool == SECRET_TOOL {
        &Value::Null
    } else {
        input
    };
    delegation_body(server, tool, input, result.as_ref())
        .unwrap_or_else(|| ItemBody::mcp(server, tool, input, result))
}

fn typed_result(value: &Value) -> Option<Value> {
    let nested = &value["structuredContent"];
    if nested["content"].is_array() {
        return typed_result(nested);
    }
    let blocks = value.as_array().or_else(|| value["content"].as_array())?;
    let typed = !value["structuredContent"].is_null()
        || blocks
            .iter()
            .any(|block| block["type"].is_string() && block["type"] != "text");
    if !typed {
        return None;
    }
    let Some(object) = value.as_object() else {
        return Some(value.clone());
    };
    Some(
        object
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "content" | "structuredContent" | "isError"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

pub fn shell_action(command: &str) -> ActionCode {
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

#[derive(Clone, Copy, Debug)]
pub enum ToolOutput<'a> {
    Pending,
    Succeeded(&'a Value),
    Failed(&'a Value),
}

impl<'a> ToolOutput<'a> {
    pub fn value(self) -> Option<&'a Value> {
        match self {
            Self::Pending => None,
            Self::Succeeded(value) | Self::Failed(value) => Some(value),
        }
    }

    pub fn exit_code(self) -> Option<i32> {
        match self {
            Self::Pending => None,
            Self::Succeeded(_) => Some(0),
            Self::Failed(_) => Some(1),
        }
    }
}

pub struct ShellCall<'a> {
    pub command: &'a str,
    pub cwd: Option<&'a str>,
}

pub struct ToolCall<'a> {
    pub name: &'a str,
    pub action: ActionCode,
    pub shell: Option<ShellCall<'a>>,
    pub target: Option<&'a str>,
    pub input: &'a Value,
    pub output: ToolOutput<'a>,
    pub text: Option<String>,
}

pub fn tool_body(call: ToolCall<'_>) -> ItemBody {
    if let Some(shell) = call.shell {
        return ItemBody::ExecCommand {
            command: shell.command.to_owned(),
            cwd: shell.cwd.map(str::to_owned),
            exit_code: call.output.exit_code(),
            duration_ms: None,
            output: call.text.map(|text| from_text(&text)).unwrap_or_default(),
        };
    }
    let result = call
        .output
        .value()
        .and_then(typed_result)
        .or_else(|| call.text.map(Value::String));
    if let Some((server, tool)) = mcp_name(call.name) {
        return mcp_body(server, tool, call.input, result);
    }
    let mut body = ItemBody::generic(
        call.action,
        call.name,
        call.target.map(str::to_owned),
        result,
    )
    .with_input(call.input);
    if let ItemBody::Generic {
        viewed_image_path, ..
    } = &mut body
    {
        *viewed_image_path = ItemBody::viewed_image(call.action, call.target);
    }
    body
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn own_calls_through_the_proxy_read_as_the_tool_they_reach() {
        let input = json!({"name": "project_post", "arguments": {"title": "Shipped"}});
        assert_eq!(
            mcp_body("s1code", TOOL_CALL, &input, None),
            ItemBody::mcp("s1code", "project_post", &json!({"title": "Shipped"}), None)
        );
        assert!(matches!(
            mcp_body("tracker", TOOL_CALL, &input, None),
            ItemBody::Generic { tool, .. } if tool == TOOL_CALL
        ));
        let task = json!({"name": "delegate_task", "arguments": {"title": "Review"}});
        assert!(matches!(
            mcp_body("s1code", TOOL_CALL, &task, None),
            ItemBody::Delegation { task, .. } if task == "Review"
        ));
    }

    #[test]
    fn a_secret_never_reaches_the_item() {
        for input in [
            json!({"label": "Key", "value": "hunter2"}),
            json!({"name": SECRET_TOOL, "arguments": {"value": "hunter2"}}),
        ] {
            let tool = if input["name"].is_string() {
                TOOL_CALL
            } else {
                SECRET_TOOL
            };
            let body = mcp_body("s1code", tool, &input, None);
            let stored = serde_json::to_string(&body).unwrap();
            assert!(
                stored.contains(SECRET_TOOL) && !stored.contains("hunter2"),
                "{stored}"
            );
        }
    }

    #[test]
    fn prefixed_names_and_typed_results_survive() {
        let link = json!({"type": "resource_link", "uri": "https://example.com", "name": "Issue"});
        let output = json!({"content": [link], "details": {"large": true}});
        let input = json!({"title": "Parser"});
        let call = |name, output, text: Option<&str>| {
            tool_body(ToolCall {
                name,
                action: ActionCode::Call,
                shell: None,
                target: None,
                input: &input,
                output,
                text: text.map(str::to_owned),
            })
        };
        assert_eq!(
            call(
                "mcp__tracker__create_issue",
                ToolOutput::Succeeded(&output),
                None
            ),
            ItemBody::mcp(
                "tracker",
                "create_issue",
                &input,
                Some(json!({"content": [link]}))
            )
        );
        let nested = json!({"content": [], "structuredContent": {"content": [link]}});
        assert_eq!(typed_result(&nested), Some(json!({"content": [link]})));
        let plain = json!({"content": [{"type": "text", "text": "ok"}]});
        assert_eq!(
            call("lookup", ToolOutput::Succeeded(&plain), Some("ok")),
            ItemBody::generic(ActionCode::Call, "lookup", None, Some(json!("ok")))
                .with_input(&input)
        );
    }
}
