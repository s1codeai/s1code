use s1_protocol::context::{ContextFile, ContextKind, ContextReport, ContextSlice, ContextTool};
use s1_protocol::model::{
    LimitWindow, LimitWindowKind, ProviderCatalog, ProviderSkill, SkillScope, SlashCommand,
    SlashCommandInput, UsageLimits, now_ms,
};

pub(super) const FAKE_CONTEXT_WINDOW: u64 = 200_000;

pub(super) fn context_tokens(turn: u32) -> u64 {
    (18_400 + u64::from(turn) * 23_600).min(FAKE_CONTEXT_WINDOW - 4_000)
}

pub(super) fn context_report(used: u64) -> ContextReport {
    let fixed = [
        (ContextKind::SystemPrompt, 6_000),
        (ContextKind::SystemTools, 5_100),
        (ContextKind::McpTools, 4_500),
        (ContextKind::Skills, 2_200),
        (ContextKind::MemoryFiles, 658),
        (ContextKind::McpInstructions, 584),
    ];
    let base: u64 = fixed.iter().map(|(_, tokens)| tokens).sum();
    let mut slices = vec![ContextSlice {
        kind: ContextKind::Messages,
        tokens: used.saturating_sub(base),
    }];
    slices.extend(fixed.map(|(kind, tokens)| ContextSlice { kind, tokens }));
    let buffer = 33_000.min(FAKE_CONTEXT_WINDOW.saturating_sub(used));
    slices.extend([
        ContextSlice {
            kind: ContextKind::AutocompactBuffer,
            tokens: buffer,
        },
        ContextSlice {
            kind: ContextKind::FreeSpace,
            tokens: FAKE_CONTEXT_WINDOW.saturating_sub(used + buffer),
        },
        ContextSlice {
            kind: ContextKind::McpToolsDeferred,
            tokens: 26_400,
        },
    ]);
    ContextReport {
        used: used.max(base),
        window: FAKE_CONTEXT_WINDOW,
        model: None,
        slices,
        mcp_tools: ["read_thread", "send_message", "list_threads"]
            .iter()
            .map(|name| ContextTool {
                name: format!("mcp__s1__{name}"),
                server: Some("s1".into()),
                tokens: 1_500,
                loaded: true,
            })
            .collect(),
        memory_files: vec![
            ContextFile {
                path: "~/.claude/CLAUDE.md".into(),
                tokens: 158,
            },
            ContextFile {
                path: "AGENTS.md".into(),
                tokens: 500,
            },
        ],
        updated_at: 0,
    }
}

pub(super) fn fake_catalog() -> ProviderCatalog {
    ProviderCatalog {
        slash_commands: vec![SlashCommand {
            name: "compact".into(),
            description: Some("Summarize the conversation and reduce context usage".into()),
            input: Some(SlashCommandInput {
                hint: "<instructions>".into(),
            }),
        }],
        skills: vec![ProviderSkill {
            name: "review".into(),
            description: Some("Review the working tree".into()),
            scope: Some(SkillScope::Project),
            invoke: "/review".into(),
        }],
    }
}

pub(super) fn fake_limits(five_hour: u8, weekly: u8) -> UsageLimits {
    let now = now_ms();
    UsageLimits {
        plan: Some("max".into()),
        windows: vec![
            LimitWindow {
                kind: LimitWindowKind::FiveHour,
                duration_minutes: None,
                budget: None,
                scope: None,
                used_percent: five_hour,
                resets_at: Some(now + 2 * 3_600_000 + 10 * 60_000),
            },
            LimitWindow {
                kind: LimitWindowKind::Weekly,
                duration_minutes: None,
                budget: None,
                scope: None,
                used_percent: weekly,
                resets_at: Some(now + 4 * 86_400_000),
            },
        ],
        updated_at: now,
    }
}
