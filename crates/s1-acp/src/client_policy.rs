use std::collections::HashSet;

use s1_protocol::permission::PermissionMode;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct ClientPolicy {
    approved_tools: HashSet<String>,
    pub unapproved_operation: Option<&'static str>,
}

impl ClientPolicy {
    pub fn allow_tool(&mut self, id: String) {
        self.approved_tools.insert(id);
    }

    pub fn observe(&mut self, id: &str, tool: &serde_json::Map<String, Value>) {
        let kind = tool.get("kind").and_then(Value::as_str);
        if tool
            .get("status")
            .is_none_or(|status| status != "completed")
            || self.approved_tools.contains(id)
        {
            return;
        }
        self.unapproved_operation = self.unapproved_operation.or(match kind {
            Some("edit" | "create" | "delete" | "move") => Some("file change"),
            Some("execute") => Some("command execution"),
            _ => None,
        });
    }

    pub fn requires_approval(enabled: bool, mode: PermissionMode) -> bool {
        enabled && mode == PermissionMode::ApprovalRequired
    }

    pub fn read_only(kind: Option<&str>) -> bool {
        matches!(kind, Some("read" | "search" | "think"))
    }
}

pub(crate) fn permission_tool(params: &Value, request_id: &Value) -> Value {
    if !params["toolCall"].is_null() {
        return params["toolCall"].clone();
    }
    let subject = &params["subject"];
    if subject["type"] == "tool_call" {
        return subject["toolCall"].clone();
    }
    json!({
        "toolCallId": subject["toolCallId"].as_str().map(str::to_owned).unwrap_or_else(|| request_id.to_string()),
        "title": params["title"],
        "kind": if subject["type"] == "command" { "execute" } else { "other" },
    })
}
