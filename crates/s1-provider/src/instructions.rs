use s1_protocol::task::InteractionMode;

use crate::driver::Instruction;
use crate::exposure::ToolExposure;

pub const ACP_DEFERRED_PROXY_INSTRUCTIONS: &str = "Deferred s1code tools: only core orchestration tools, `tool_search`, and `tool_call` are declared directly. For any s1code tool not declared directly (including `delegate_task` if omitted, or optional tools like `html_render`, `s1_thread_*`, `s1_project_*`, `s1_worktree_*`, pull requests, `request_secret`, etc.), call `tool_search` to get its schema and `tool_call({ name, arguments })` to run it.";

pub const ACP_DEFAULT_MODE_INSTRUCTIONS: &str = r#"## s1code interaction mode: Default

Prefer making reasonable assumptions and carrying out the user's request. Ask a concise question only when a missing user decision would materially change the result. Treat this mode as active until s1code supplies a different interaction-mode instruction."#;

pub const ACP_PLAN_MODE_INSTRUCTIONS: &str = r#"## s1code interaction mode: Plan

Investigate with read-only actions and do not edit files or otherwise execute the implementation. Resolve discoverable facts before asking questions. When the requirements are decision complete, return a concrete implementation plan and do not start implementing it. Treat this mode as active until s1code supplies a different interaction-mode instruction."#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcpInstructionState {
    pub interaction_mode: InteractionMode,
    pub has_mcp: bool,
    pub exposure: Option<ToolExposure>,
}

pub fn acp_prompt_with_instructions(
    prompt: &str,
    state: AcpInstructionState,
    previous: Option<AcpInstructionState>,
    orchestration: &[Instruction],
) -> Option<String> {
    if prompt.trim_start().starts_with('/') || previous == Some(state) {
        return None;
    }
    let mut sections = vec![match state.interaction_mode {
        InteractionMode::Plan => ACP_PLAN_MODE_INSTRUCTIONS,
        InteractionMode::Default => ACP_DEFAULT_MODE_INSTRUCTIONS,
    }];
    if state.has_mcp {
        sections.extend(
            orchestration
                .iter()
                .map(|instruction| instruction.text.trim())
                .filter(|text| !text.is_empty()),
        );
        match state.exposure {
            Some(ToolExposure::DeferredProxy) => sections.push(ACP_DEFERRED_PROXY_INSTRUCTIONS),
            Some(ToolExposure::Deferred) | None => {}
        }
    }
    Some(format!(
        "<s1code_instructions>\n{}\n</s1code_instructions>\n\n<user_request>\n{prompt}\n</user_request>",
        sections.join("\n\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(mode: InteractionMode, exposure: Option<ToolExposure>) -> AcpInstructionState {
        AcpInstructionState {
            interaction_mode: mode,
            has_mcp: true,
            exposure,
        }
    }

    fn rules() -> Vec<Instruction> {
        vec![Instruction {
            key: "orchestration".into(),
            text: "Use tools wisely.\n".into(),
        }]
    }

    #[test]
    fn first_prompt_carries_the_mode_rules_and_proxy_sentence_like_t3() {
        let proxy = state(InteractionMode::Default, Some(ToolExposure::DeferredProxy));
        let sent = acp_prompt_with_instructions("Do work", proxy, None, &rules()).unwrap();
        assert_eq!(
            sent,
            format!(
                "<s1code_instructions>\n{ACP_DEFAULT_MODE_INSTRUCTIONS}\n\nUse tools wisely.\n\n{ACP_DEFERRED_PROXY_INSTRUCTIONS}\n</s1code_instructions>\n\n<user_request>\nDo work\n</user_request>"
            )
        );
        let dynamic = state(InteractionMode::Default, Some(ToolExposure::Deferred));
        let sent = acp_prompt_with_instructions("Do work", dynamic, None, &rules()).unwrap();
        assert!(!sent.contains(ACP_DEFERRED_PROXY_INSTRUCTIONS));
    }

    #[test]
    fn unchanged_state_and_slash_commands_send_the_prompt_alone() {
        let current = state(InteractionMode::Default, None);
        assert_eq!(
            acp_prompt_with_instructions("Next", current, Some(current), &rules()),
            None
        );
        assert_eq!(
            acp_prompt_with_instructions("  /compact", current, None, &rules()),
            None
        );
    }

    #[test]
    fn a_mode_or_tool_change_resends_the_rules() {
        let before = state(InteractionMode::Default, None);
        let plan = state(InteractionMode::Plan, None);
        let sent = acp_prompt_with_instructions("Plan it", plan, Some(before), &rules()).unwrap();
        assert!(sent.starts_with(&format!(
            "<s1code_instructions>\n{ACP_PLAN_MODE_INSTRUCTIONS}\n\nUse tools wisely."
        )));
        let without_mcp = AcpInstructionState {
            has_mcp: false,
            ..before
        };
        let sent = acp_prompt_with_instructions("Hi", without_mcp, Some(before), &rules()).unwrap();
        assert_eq!(
            sent,
            format!(
                "<s1code_instructions>\n{ACP_DEFAULT_MODE_INSTRUCTIONS}\n</s1code_instructions>\n\n<user_request>\nHi\n</user_request>"
            )
        );
    }
}
