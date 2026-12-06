use std::sync::LazyLock;

use rmcp::model::{JsonObject, Tool};
use serde_json::Value;

use super::registry::{Capability, Scope};
use super::tools::ToolName;

const TOOLS_JSON: &str = include_str!("../../../../docs/orchestration-tools.json");

#[expect(
    clippy::expect_used,
    reason = "the definitions are compiled in from a checked-in file that a unit test parses"
)]
static DEFINITIONS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    serde_json::from_str(TOOLS_JSON)
        .expect("docs/orchestration-tools.json holds MCP tool definitions")
});

pub const LINKED_ENVIRONMENT_TOOLS: &[&str] = &[
    "s1_environment_links",
    "s1_environment_link",
    "s1_environment_unlink",
    "s1_thread_handoff",
];

pub fn definitions() -> &'static [Tool] {
    &DEFINITIONS
}

fn visible_to(name: &str, scope: &Scope) -> bool {
    match name {
        "s1_background_wait" => scope.has(Capability::BackgroundWait),
        name => !LINKED_ENVIRONMENT_TOOLS.contains(&name),
    }
}

pub fn resolve(name: &str, scope: &Scope) -> Option<ToolName> {
    ToolName::parse(name).filter(|_| visible_to(name, scope))
}

pub fn definition(name: &str) -> Option<&'static Tool> {
    definitions().iter().find(|tool| tool.name == name)
}

const MAX_NAMED_ARGUMENTS: usize = 5;
const MAX_ARGUMENT_NAME_CHARS: usize = 64;

const NULLABLE_ARGUMENTS: &[(&str, &str)] = &[("s1_queue", "beforeRunId")];

fn keeps_null(tool: &str, argument: &str) -> bool {
    NULLABLE_ARGUMENTS.contains(&(tool, argument))
}

pub fn normalize_arguments(tool: &Tool, mut args: JsonObject) -> Result<JsonObject, String> {
    let properties = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object);
    let accepted: Vec<&str> = properties
        .map(|p| p.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let unknown: Vec<&String> = args
        .keys()
        .filter(|key| !accepted.contains(&key.as_str()))
        .collect();
    if !unknown.is_empty() {
        let named: Vec<String> = unknown
            .iter()
            .take(MAX_NAMED_ARGUMENTS)
            .map(|key| {
                let cut: String = key.chars().take(MAX_ARGUMENT_NAME_CHARS).collect();
                Value::String(cut).to_string()
            })
            .collect();
        let more = match unknown.len() - named.len() {
            0 => String::new(),
            extra => format!(" and {extra} more"),
        };
        let plural = if unknown.len() == 1 { "" } else { "s" };
        let accepted = if accepted.is_empty() {
            "none".to_owned()
        } else {
            accepted.join(", ")
        };
        return Err(format!(
            "Unknown argument{plural} {}{more}. Accepted arguments: {accepted}.",
            named.join(", ")
        ));
    }
    args.retain(|key, value| !value.is_null() || keeps_null(&tool.name, key));
    Ok(args)
}

pub fn visible(scope: &Scope) -> Vec<Tool> {
    definitions()
        .iter()
        .filter(|tool| resolve(&tool.name, scope).is_some())
        .cloned()
        .collect()
}

pub fn advertised_bytes() -> usize {
    definitions()
        .iter()
        .map(|tool| {
            let entry = serde_json::json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input_schema,
            });
            entry.to_string().len()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::ThreadId;

    use super::*;

    fn scope(capabilities: &[Capability]) -> Scope {
        Scope {
            thread_id: ThreadId::new(),
            provider_session_id: "p".into(),
            agent_id: "claude".into(),
            subagent: false,
            capabilities: capabilities.iter().copied().collect(),
        }
    }

    #[test]
    fn every_implemented_tool_has_a_definition() {
        assert_eq!(definitions().len(), 33);
        for tool in ToolName::ALL {
            assert!(
                definitions().iter().any(|d| d.name == tool.as_str()),
                "{tool:?}"
            );
        }
    }

    #[test]
    fn arguments_are_checked_against_the_advertised_schema_like_t3() {
        let tool = definition("task_status").unwrap();
        let args = |value: Value| value.as_object().unwrap().clone();
        assert_eq!(
            normalize_arguments(tool, args(serde_json::json!({ "taskId": "t", "foo": 1 })))
                .unwrap_err(),
            "Unknown argument \"foo\". Accepted arguments: taskId."
        );
        let queue = definition("s1_queue").unwrap();
        let kept = normalize_arguments(
            queue,
            args(serde_json::json!({ "action": "reorder", "beforeRunId": null, "cursor": null })),
        )
        .unwrap();
        assert!(kept.contains_key("beforeRunId"));
        assert!(!kept.contains_key("cursor"));
    }

    #[test]
    fn listing_follows_capabilities_and_hides_linked_environment_tools() {
        let plain = visible(&scope(&[Capability::Orchestration]));
        assert!(plain.iter().any(|t| t.name == "orchestrator_capabilities"));
        assert!(!plain.iter().any(|t| t.name == "s1_environment_links"));
        assert_eq!(resolve("s1_background_wait", &scope(&[])), None);
    }
}
