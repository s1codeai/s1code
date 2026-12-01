use std::sync::OnceLock;

use rmcp::model::Tool;
use serde_json::Value;

use super::registry::{Capability, Scope};
use super::tools::IMPLEMENTED;

const TOOLS_JSON: &str = include_str!("../../../../docs/orchestration-tools.json");

const LINKED_ENVIRONMENT_TOOLS: &[&str] = &[
    "s1_environment_links",
    "s1_environment_link",
    "s1_environment_unlink",
    "s1_thread_handoff",
];

pub fn definitions() -> &'static [Value] {
    static DEFINITIONS: OnceLock<Vec<Value>> = OnceLock::new();
    DEFINITIONS.get_or_init(|| serde_json::from_str(TOOLS_JSON).expect("orchestration-tools.json"))
}

fn name_of(definition: &Value) -> &str {
    definition["name"].as_str().unwrap_or_default()
}

fn visible_to(name: &str, scope: &Scope) -> bool {
    match name {
        "s1_background_wait" => scope.has(Capability::BackgroundWait),
        name if LINKED_ENVIRONMENT_TOOLS.contains(&name) => false,
        _ => true,
    }
}

pub fn is_callable(name: &str, scope: &Scope) -> bool {
    IMPLEMENTED.contains(&name) && visible_to(name, scope)
}

pub fn visible(scope: &Scope) -> Vec<Tool> {
    definitions()
        .iter()
        .filter(|definition| is_callable(name_of(definition), scope))
        .filter_map(|definition| serde_json::from_value::<Tool>(definition.clone()).ok())
        .collect()
}

pub fn advertised_bytes() -> usize {
    definitions()
        .iter()
        .map(|definition| {
            let entry = serde_json::json!({
                "name": definition["name"],
                "description": definition["description"],
                "inputSchema": definition["inputSchema"],
            });
            serde_json::to_string(&entry).map(|s| s.len()).unwrap_or(0)
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use s1_protocol::ids::ThreadId;

    use super::*;

    fn scope(capabilities: &[Capability]) -> Scope {
        Scope {
            thread_id: ThreadId::new(),
            provider_session_id: "p".into(),
            agent_id: "claude".into(),
            subagent: false,
            capabilities: capabilities.iter().copied().collect::<BTreeSet<_>>(),
        }
    }

    #[test]
    fn every_definition_parses_as_an_mcp_tool() {
        assert_eq!(definitions().len(), 33);
        for definition in definitions() {
            serde_json::from_value::<Tool>(definition.clone()).unwrap();
        }
    }

    #[test]
    fn tool_list_budget_matches_the_ratchet() {
        assert_eq!(advertised_bytes(), 22_265);
    }

    #[test]
    fn listing_follows_capabilities_and_hides_linked_environment_tools() {
        let plain = visible(&scope(&[Capability::Orchestration]));
        assert!(plain.iter().any(|t| t.name == "orchestrator_capabilities"));
        assert!(!plain.iter().any(|t| t.name == "s1_environment_links"));
        assert!(!is_callable("s1_background_wait", &scope(&[])));
    }
}
