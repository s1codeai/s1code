use s1_protocol::model::AgentKind;

pub fn legacy(kind: AgentKind, id: &str) -> bool {
    match kind {
        AgentKind::Claude => {
            let id = id.strip_prefix("claude-").unwrap_or(id).replace('.', "-");
            matches!(
                id.as_str(),
                "fable-5-1"
                    | "fable-5"
                    | "opus-5"
                    | "opus-5-0"
                    | "opus-4-8"
                    | "opus-4-7"
                    | "opus-4-6"
                    | "opus-4-6-20251117"
                    | "opus-4-5"
                    | "sonnet-5"
                    | "sonnet-5-0"
                    | "sonnet-4-6"
                    | "sonnet-4-6-20251117"
                    | "haiku-4-5"
                    | "haiku-4-5-20251001"
            )
        }
        AgentKind::Codex => matches!(
            id.strip_prefix("openai.").unwrap_or(id),
            "gpt-6-sol"
                | "gpt-5.6-sol"
                | "gpt-5.6-terra"
                | "gpt-5.6-luna"
                | "gpt-5.5"
                | "gpt-5.4-mini"
                | "gpt-5.3-codex-spark"
        ),
        AgentKind::Agy => matches!(
            id,
            "gemini-3.7-flash-high"
                | "gemini-3.7-flash-medium"
                | "gemini-3.7-flash-low"
                | "gemini-3.6-flash-high"
                | "gemini-3.6-flash-medium"
                | "gemini-3.6-flash-low"
                | "gemini-pro-agent"
                | "gemini-3.1-pro-low"
        ),
        AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake | AgentKind::Opencode | AgentKind::Pi => {
            false
        }
    }
}
