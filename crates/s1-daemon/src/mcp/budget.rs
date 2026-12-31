use s1_provider::{AgentKind, RuntimeInfo};
use serde::{Deserialize, Serialize};

use super::{catalog, instructions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentContextBudget {
    pub claude_system_append_bytes: usize,
    pub codex_additional_context_bytes: usize,
    pub mcp_tool_list_json_bytes: usize,
}

const APPEND_SEPARATOR: &str = "\n\n";

impl AgentContextBudget {
    pub fn measure() -> Self {
        let runtime = |harness| RuntimeInfo {
            harness,
            ..RuntimeInfo::default()
        };
        let mut claude = vec![runtime("Claude Code").instruction()];
        claude.extend(instructions::for_agent(AgentKind::Claude));
        let mut codex = instructions::for_agent(AgentKind::Codex);
        codex.push(runtime("Codex").instruction());
        Self {
            claude_system_append_bytes: claude
                .iter()
                .map(|section| section.text.as_str())
                .collect::<Vec<_>>()
                .join(APPEND_SEPARATOR)
                .len(),
            codex_additional_context_bytes: codex.iter().map(|section| section.text.len()).sum(),
            mcp_tool_list_json_bytes: catalog::advertised_bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASELINE: &str = include_str!("../../agent-context-budget.json");

    #[test]
    fn measured_context_matches_the_committed_budget() {
        let committed: AgentContextBudget = serde_json::from_str(BASELINE).unwrap();
        let measured = AgentContextBudget::measure();
        assert_eq!(
            measured,
            committed,
            "update crates/s1-daemon/agent-context-budget.json to:\n{}",
            serde_json::to_string_pretty(&measured).unwrap()
        );
    }
}
