use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus};
use s1_protocol::message::MessagePhase;
use s1_provider::json::{non_blank, owned_text_of, str_of};
use serde_json::{Value, json};

pub(super) fn subagent_name(item: &Value) -> Option<String> {
    str_of(item, "agentPath")
        .and_then(|path| path.rsplit('/').next())
        .and_then(non_blank)
        .map(|name| name.replace('_', " "))
}

pub fn user_text(item: &Value) -> Option<String> {
    let text: Vec<&str> = item
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|part| str_of(part, "type") == Some("text"))
        .filter_map(|part| str_of(part, "text"))
        .collect();
    non_blank(&text.join("\n")).map(str::to_owned)
}

pub fn item_status(status: Option<&str>) -> ItemStatus {
    match status {
        Some("completed") => ItemStatus::Completed,
        Some("failed") => ItemStatus::Failed,
        Some("declined" | "interrupted") => ItemStatus::Cancelled,
        _ => ItemStatus::Running,
    }
}

pub(super) fn message_phase(item: &Value) -> Option<MessagePhase> {
    match str_of(item, "phase")? {
        "commentary" => Some(MessagePhase::Commentary),
        "partial_answer" | "final_answer" => Some(MessagePhase::Answer),
        phase => {
            tracing::warn!(phase, "unknown phase of a message");
            None
        }
    }
}

pub(super) fn plan_status(status: Option<&str>) -> PlanEntryStatus {
    match status {
        Some("completed") => PlanEntryStatus::Completed,
        Some("inProgress") => PlanEntryStatus::InProgress,
        _ => PlanEntryStatus::Pending,
    }
}

pub fn plan_entries(params: &Value) -> Vec<PlanEntry> {
    params
        .get("plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, step)| PlanEntry {
            content: owned_text_of(step, "step").unwrap_or_else(|| format!("Step {}", index + 1)),
            status: plan_status(str_of(step, "status")),
        })
        .collect()
}

pub(super) fn web_search_target(item: &Value) -> Option<String> {
    let action = item.get("action").filter(|a| !a.is_null());
    let query = str_of(item, "query");
    let candidates: Vec<Option<&str>> = match action.and_then(|a| str_of(a, "type")) {
        Some("search") => {
            let action = action.unwrap_or(&Value::Null);
            let mut values: Vec<Option<&str>> = action
                .get("queries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(Value::as_str)
                .collect();
            values.push(str_of(action, "query"));
            values.push(query);
            values
        }
        Some("openPage") => vec![action.and_then(|a| str_of(a, "url")), query],
        Some("findInPage") => vec![
            action.and_then(|a| str_of(a, "pattern")),
            action.and_then(|a| str_of(a, "url")),
            query,
        ],
        _ => vec![query],
    };
    candidates
        .into_iter()
        .flatten()
        .find_map(non_blank)
        .map(str::to_owned)
}

pub(super) fn mcp_result(item: &Value) -> Option<Value> {
    let result = item.get("result").filter(|r| !r.is_null()).cloned();
    match item.get("error").and_then(|e| str_of(e, "message")) {
        None => result,
        Some(message) => Some(match result {
            Some(result) => json!({ "error": message, "result": result }),
            None => json!({ "error": message }),
        }),
    }
}

pub(super) fn dynamic_result(item: &Value) -> Option<Value> {
    match item.get("contentItems").filter(|c| !c.is_null()) {
        Some(content) => Some(content.clone()),
        None => (item.get("success").and_then(Value::as_bool) == Some(false))
            .then(|| json!({ "success": false })),
    }
}

pub(super) fn other_body(item: &Value) -> Option<(ItemBody, ItemStatus)> {
    let kind = str_of(item, "type")?;
    let status = item_status(str_of(item, "status"));
    let body = match kind {
        "mcpToolCall" | "dynamicToolCall" => {
            let (server, result) = if kind == "mcpToolCall" {
                (str_of(item, "server"), mcp_result(item))
            } else {
                (str_of(item, "namespace"), dynamic_result(item))
            };
            let tool = str_of(item, "tool").unwrap_or_default();
            s1_provider::delegation::delegation_body(
                server.unwrap_or_default(),
                tool,
                item.get("arguments").unwrap_or(&Value::Null),
                result.as_ref(),
            )
            .unwrap_or_else(|| {
                let target = server.and_then(non_blank).map(str::to_owned);
                ItemBody::generic(ActionCode::Call, tool, target, result)
            })
        }
        "collabAgentToolCall" => {
            let tool = str_of(item, "tool")?;
            let states = item.get("agentsStates").and_then(Value::as_object);
            let (action, result) = if tool == "spawnAgent" {
                let message = states.and_then(|states| {
                    states
                        .values()
                        .find_map(|state| owned_text_of(state, "message"))
                });
                (ActionCode::Delegate, message.map(Value::String))
            } else {
                (
                    ActionCode::Call,
                    states
                        .filter(|states| !states.is_empty())
                        .cloned()
                        .map(Value::Object),
                )
            };
            ItemBody::generic(action, tool, owned_text_of(item, "prompt"), result)
        }
        "plan" => ItemBody::ProposedPlan {
            text: str_of(item, "text").unwrap_or_default().to_owned(),
        },
        "webSearch" => {
            let results = s1_protocol::item::WebResult::from_array(&item["results"]);
            let result = (!results.is_empty()).then(|| json!({"web_results": results}));
            ItemBody::generic(
                ActionCode::Search,
                "web_search",
                web_search_target(item),
                result,
            )
        }
        "imageView" => ItemBody::Generic {
            viewed_image_path: owned_text_of(item, "path")
                .filter(|path| s1_protocol::attachment::workspace_image_mime(path).is_some()),
            action: ActionCode::Read,
            tool: "view_image".into(),
            target: owned_text_of(item, "path"),
            result: None,
        },
        "imageGeneration" => {
            let image_status = match str_of(item, "status") {
                Some("completed") => ItemStatus::Completed,
                Some("failed") => ItemStatus::Failed,
                _ if item.get("failure").is_some_and(|f| !f.is_null()) => ItemStatus::Failed,
                _ => ItemStatus::Running,
            };
            let body = ItemBody::generic(
                ActionCode::Call,
                "image_generation",
                owned_text_of(item, "revisedPrompt"),
                str_of(item, "savedPath").map(|p| json!(p)),
            );
            return Some((body, image_status));
        }
        "contextCompaction" => ItemBody::compaction(),
        _ => return None,
    };
    Some((body, status))
}
