use serde::{Deserialize, Serialize};

use crate::macros::string_enum;
use crate::model::Timestamp;

string_enum! {
    pub enum ContextKind {
        Messages => "messages",
        SystemPrompt => "system_prompt",
        SystemTools => "system_tools",
        McpTools => "mcp_tools",
        McpInstructions => "mcp_instructions",
        CustomAgents => "custom_agents",
        MemoryFiles => "memory_files",
        Skills => "skills",
        CachedInput => "cached_input",
        NewInput => "new_input",
        Output => "output",
        Reasoning => "reasoning",
        Other => "other",
        AutocompactBuffer => "autocompact_buffer",
        FreeSpace => "free_space",
        McpToolsDeferred => "mcp_tools_deferred",
        SystemToolsDeferred => "system_tools_deferred",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSlice {
    pub kind: ContextKind,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub tokens: u64,
    #[serde(default)]
    pub loaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextFile {
    pub path: String,
    pub tokens: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextReport {
    pub used: u64,
    pub window: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<ContextSlice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_tools: Vec<ContextTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_files: Vec<ContextFile>,
    #[serde(default)]
    pub updated_at: Timestamp,
}

impl ContextReport {
    pub fn from_turn_tokens(
        used: u64,
        window: u64,
        cached: u64,
        input: u64,
        output: u64,
        reasoning: u64,
    ) -> Option<Self> {
        if used == 0 || window == 0 {
            return None;
        }
        let mut slices = Vec::new();
        let mut push = |kind, tokens: u64| {
            if tokens > 0 {
                slices.push(ContextSlice { kind, tokens });
            }
        };
        let cached = cached.min(input);
        let reasoning = reasoning.min(output);
        push(ContextKind::CachedInput, cached);
        push(ContextKind::NewInput, input - cached);
        push(ContextKind::Output, output - reasoning);
        push(ContextKind::Reasoning, reasoning);
        let counted: u64 = slices.iter().map(|slice| slice.tokens).sum();
        if counted > 0 && counted < used {
            slices.push(ContextSlice {
                kind: ContextKind::Other,
                tokens: used - counted,
            });
        }
        if counted > used {
            slices.clear();
        }
        if !slices.is_empty() {
            slices.push(ContextSlice {
                kind: ContextKind::FreeSpace,
                tokens: window.saturating_sub(used),
            });
        }
        Some(Self {
            used,
            window,
            slices,
            ..Self::default()
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<ContextReport>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_tokens_split_into_slices_that_add_up() {
        let report = ContextReport::from_turn_tokens(1000, 10_000, 600, 900, 100, 40).unwrap();
        let kinds: Vec<_> = report.slices.iter().map(|s| (s.kind, s.tokens)).collect();
        assert_eq!(
            kinds,
            vec![
                (ContextKind::CachedInput, 600),
                (ContextKind::NewInput, 300),
                (ContextKind::Output, 60),
                (ContextKind::Reasoning, 40),
                (ContextKind::FreeSpace, 9000),
            ]
        );
    }

    #[test]
    fn missing_window_or_usage_reports_nothing() {
        assert_eq!(ContextReport::from_turn_tokens(0, 10, 0, 0, 0, 0), None);
        assert_eq!(ContextReport::from_turn_tokens(10, 0, 0, 10, 0, 0), None);
    }

    #[test]
    fn breakdowns_larger_than_the_gauge_are_dropped() {
        let report = ContextReport::from_turn_tokens(100, 1000, 0, 200, 0, 0).unwrap();
        assert!(report.slices.is_empty());
        assert_eq!(report.used, 100);
    }
}
