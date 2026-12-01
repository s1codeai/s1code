use std::sync::LazyLock;

use rmcp::model::Tool;

use super::registry::{Capability, Scope};
use super::tools::ToolName;

const TOOLS_JSON: &str = include_str!("../../../../docs/orchestration-tools.json");

static DEFINITIONS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    serde_json::from_str(TOOLS_JSON)
        .expect("docs/orchestration-tools.json holds MCP tool definitions")
});

const LINKED_ENVIRONMENT_TOOLS: &[&str] = &[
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
        for tool in ToolName::IMPLEMENTED {
            assert!(
                definitions().iter().any(|d| d.name == tool.as_str()),
                "{tool:?}"
            );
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
        assert_eq!(resolve("s1_background_wait", &scope(&[])), None);
    }
}
