use std::sync::{Arc, LazyLock};

use rmcp::model::{JsonObject, Tool};
use serde_json::Value;

use super::exposure::META_TOOLS;
use super::registry::Scope;
use super::role::{ROLE_ARGUMENTS, Role};
use super::tools::ToolName;

const TOOLS_JSON: &str = include_str!("../../../../docs/orchestration-tools.json");

static DEFINITIONS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    serde_json::from_str(TOOLS_JSON)
        .expect("docs/orchestration-tools.json holds MCP tool definitions")
});

pub fn definitions() -> &'static [Tool] {
    &DEFINITIONS
}

fn visible_to(tool: ToolName, scope: &Scope) -> bool {
    let watches = matches!(
        tool,
        ToolName::WatchPullRequest | ToolName::UnwatchPullRequest
    );
    scope.role.may_use(tool)
        && tool.needs().is_none_or(|needed| scope.has(needed))
        && !(watches && scope.subagent)
}

pub fn resolve(name: &str, scope: &Scope) -> Option<ToolName> {
    ToolName::parse(name).filter(|tool| visible_to(*tool, scope))
}

fn hidden_arguments(name: &str, role: Role) -> impl Iterator<Item = &'static str> {
    let tool = ToolName::parse(name);
    ROLE_ARGUMENTS
        .iter()
        .filter(move |(owner, _, roles)| Some(*owner) == tool && !roles.contains(&role))
        .map(|(_, argument, _)| *argument)
}

fn for_role(tool: &Tool, role: Role) -> Tool {
    let mut tool = tool.clone();
    for argument in hidden_arguments(&tool.name.clone(), role) {
        let schema = Arc::make_mut(&mut tool.input_schema);
        if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
            properties.remove(argument);
        }
    }
    tool
}

pub fn offered(name: &str, scope: &Scope) -> Option<Tool> {
    definition(name).map(|tool| for_role(tool, scope.role))
}

pub fn definition(name: &str) -> Option<&'static Tool> {
    definitions().iter().find(|tool| tool.name == name)
}

const MAX_NAMED_ARGUMENTS: usize = 5;
const MAX_ARGUMENT_NAME_CHARS: usize = 64;

const NULLABLE_ARGUMENTS: &[(&str, &str)] = &[
    ("s1_queue", "beforeRunId"),
    ("s1_workspace_update", "defaultModelSelection"),
    ("s1_workspace_update", "defaultThreadEnvMode"),
];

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
        .filter(|tool| !META_TOOLS.contains(&tool.name.as_ref()))
        .filter(|tool| resolve(&tool.name, scope).is_some_and(|tool| scope.role.lists(tool)))
        .map(|tool| for_role(tool, scope.role))
        .collect()
}

pub fn advertised_bytes(role: Role) -> usize {
    definitions()
        .iter()
        .filter(|tool| !META_TOOLS.contains(&tool.name.as_ref()))
        .filter(|tool| ToolName::parse(&tool.name).is_some_and(|tool| role.lists(tool)))
        .map(|tool| for_role(tool, role))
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
    use crate::mcp::Capability;

    fn scope(capabilities: &[Capability]) -> Scope {
        Scope {
            thread_id: ThreadId::new(),
            provider_session_id: "p".into(),
            agent_id: "claude".into(),
            subagent: false,
            role: Role::Chat,
            capabilities: capabilities.iter().copied().collect(),
        }
    }

    #[test]
    fn every_implemented_tool_has_a_definition() {
        assert!(
            ToolName::ALL
                .iter()
                .all(|tool| definition(tool.as_str()).is_some())
        );
        let names: std::collections::BTreeSet<_> = definitions()
            .iter()
            .map(|tool| tool.name.as_ref())
            .collect();
        assert_eq!(names.len(), definitions().len());
        assert!(names.contains("preview_open"));
        assert!(names.contains("preview_act"));
    }

    #[test]
    fn github_catalog_keeps_target_and_response_shapes_until_tools_are_mounted() {
        let scope = scope(&[Capability::Orchestration]);
        for name in [
            "link_pull_request",
            "unlink_pull_request",
            "watch_pull_request",
            "unwatch_pull_request",
        ] {
            let tool = definition(name).unwrap();
            let properties = &tool.input_schema["properties"];
            assert_eq!(
                properties["url"]["description"],
                "Custom HTTP(S) URLs also need repository and number."
            );
            assert!(!properties["repository"].is_null());
            assert!(!properties["number"].is_null());
            assert!(!tool.description.as_deref().unwrap().contains("mark_done"));
            assert_eq!(resolve(name, &scope), None);
        }
        let merge = definition("pull_request_merge")
            .unwrap()
            .output_schema
            .as_ref()
            .unwrap();
        assert_eq!(merge["properties"]["state"]["anyOf"][1]["type"], "null");
        assert!(
            merge["required"]
                .as_array()
                .unwrap()
                .contains(&Value::from("state"))
        );
        let issue = definition("link_issue").unwrap();
        assert!(!issue.input_schema["properties"]["projectId"].is_null());
        assert_eq!(resolve("link_issue", &scope), None);
    }

    fn noise(path: &str, schema: &Value, optional: bool, found: &mut Vec<String>) {
        let Some(object) = schema.as_object() else {
            if let Some(items) = schema.as_array() {
                for item in items {
                    noise(path, item, false, found);
                }
            }
            return;
        };
        let required: Vec<&str> = object
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (key, value) in object {
            let at = format!("{path}/{key}");
            if key == "additionalProperties" && *value == Value::Bool(true) {
                found.push(at.clone());
            }
            if matches!(key.as_str(), "minimum" | "maximum")
                && value
                    .as_i64()
                    .is_some_and(|bound| bound.unsigned_abs() == (1 << 53) - 1)
            {
                found.push(at.clone());
            }
            if key == "enum"
                && value
                    .as_array()
                    .is_some_and(|values| !values.iter().all(Value::is_string))
            {
                found.push(at.clone());
            }
            match (key.as_str(), value.as_object()) {
                ("properties", Some(properties)) => {
                    for (name, property) in properties {
                        noise(
                            &format!("{at}/{name}"),
                            property,
                            !required.contains(&name.as_str()),
                            found,
                        );
                    }
                }
                _ => noise(&at, value, false, found),
            }
        }
        let branches = object.get("anyOf").and_then(Value::as_array);
        for branch in branches.into_iter().flatten() {
            let bare = branch
                .as_object()
                .is_some_and(|b| b.len() == 1 && b.contains_key("anyOf"));
            let null = *branch == serde_json::json!({ "type": "null" });
            if bare || (optional && null) {
                found.push(format!("{path}/anyOf"));
            }
        }
        if branches.is_some_and(|branches| branches.len() == 1) {
            found.push(format!("{path}/anyOf"));
        }
    }

    #[test]
    fn every_input_schema_is_compacted() {
        let mut found = Vec::new();
        for tool in definitions() {
            let mut schema = Value::Object((*tool.input_schema).clone());
            for (owner, argument) in NULLABLE_ARGUMENTS {
                if tool.name == *owner {
                    schema["properties"][*argument] = serde_json::json!({ "type": "string" });
                }
            }
            noise(&tool.name, &schema, false, &mut found);
        }
        assert_eq!(found, Vec::<String>::new());
        assert_eq!(
            definition("s1_queue").unwrap().input_schema["properties"]["beforeRunId"],
            serde_json::json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] })
        );
    }

    #[test]
    fn subagents_do_not_see_pull_request_watches() {
        let mut child = scope(&[Capability::PullRequests]);
        child.subagent = true;
        for name in ["watch_pull_request", "unwatch_pull_request"] {
            assert_eq!(resolve(name, &child), None);
            assert!(resolve(name, &scope(&[Capability::PullRequests])).is_some());
        }
        assert!(resolve("link_pull_request", &child).is_some());
    }

    #[test]
    fn background_wait_is_always_loaded() {
        let scope = scope(&[Capability::Orchestration, Capability::BackgroundWait]);
        let tool = visible(&scope)
            .into_iter()
            .find(|tool| tool.name == "s1_background_wait")
            .unwrap();
        assert_eq!(tool.meta.unwrap().0["anthropic/alwaysLoad"], true);
        assert_eq!(tool.input_schema["properties"]["taskIds"]["type"], "array");
        assert!(
            tool.input_schema["required"]
                .as_array()
                .unwrap()
                .contains(&Value::from("taskIds"))
        );
    }

    #[test]
    fn arguments_are_checked_against_the_advertised_schema() {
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
        let linked = visible(&scope(&[Capability::PeerLinks]));
        assert!(
            linked
                .iter()
                .any(|tool| tool.name == "s1_environment_links")
        );
        assert!(
            linked
                .iter()
                .any(|tool| tool.name == "s1_environment_unlink")
        );
        assert!(!plain.iter().any(|t| META_TOOLS.contains(&t.name.as_ref())));
        assert!(resolve("tool_search", &scope(&[])).is_some());
        assert_eq!(resolve("s1_background_wait", &scope(&[])), None);
    }

    #[test]
    fn a_role_sees_only_its_tools_and_arguments() {
        let as_role = |role| Scope {
            role,
            ..scope(&[Capability::Browser])
        };
        for &role in Role::ALL {
            let scope = as_role(role);
            let listed = visible(&scope);
            let has = |tool: ToolName| listed.iter().any(|entry| entry.name == tool.as_str());
            assert!(listed.iter().all(|entry| {
                ToolName::parse(&entry.name).is_some_and(|tool| role.lists(tool))
            }));
            assert_eq!(has(ToolName::WorkstreamAsk), role != Role::Chat);
            assert_eq!(has(ToolName::DelegateTask), role == Role::Chat);
            assert_eq!(has(ToolName::ProjectTasks), role == Role::ProjectLead);
            assert_eq!(has(ToolName::ProjectReport), role == Role::ProjectChat);
            let open = offered("preview_open", &scope).unwrap();
            let shows = open.input_schema["properties"].get("show").is_some();
            assert_eq!(shows, role == Role::Chat);
            assert_eq!(
                definition("preview_open").unwrap().input_schema["properties"]["show"]["type"],
                "boolean"
            );
        }
    }

    #[test]
    fn github_checkouts_mount_the_association_read_and_review_tools() {
        let github = scope(&[Capability::PullRequests]);
        let plain = scope(&[]);
        for tool in ToolName::ALL
            .iter()
            .copied()
            .filter(|tool| tool.pull_request())
        {
            assert_eq!(resolve(tool.as_str(), &github), Some(tool));
            assert_eq!(resolve(tool.as_str(), &plain), None);
        }
        assert_eq!(
            visible(&github)
                .iter()
                .filter(|tool| ToolName::parse(&tool.name).is_some_and(ToolName::pull_request))
                .count(),
            15
        );
    }

    #[test]
    fn issue_tools_require_the_issue_capability() {
        let issues = scope(&[Capability::Issues]);
        let plain = scope(&[Capability::PullRequests]);
        let mounted: Vec<_> = visible(&issues)
            .into_iter()
            .filter(|tool| ToolName::parse(&tool.name).is_some_and(ToolName::issue))
            .collect();
        assert_eq!(mounted.len(), 8);
        for tool in mounted {
            assert!(resolve(&tool.name, &plain).is_none());
        }
    }
}
