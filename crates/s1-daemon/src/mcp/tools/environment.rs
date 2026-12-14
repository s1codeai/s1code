use s1_protocol::settings::{
    ChatDefaultsUpdate, Maintenance, Settings, SettingsUpdateParams, SourceControlWritingStyleMode,
    SourceControlWritingStylePatch, ThreadEnvMode,
};
use serde::{Deserialize, Serialize};
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

use super::Context;
use crate::mcp::LOCAL_ENVIRONMENT;
use crate::mcp::error::{ToolResult, ensure_local};

const INSTRUCTIONS_LIMIT: usize = 4000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadArgs {
    environment_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferencesArgs {
    environment_id: Option<String>,
    default_thread_env_mode: Option<ThreadEnvMode>,
    new_worktrees_start_from_origin: Option<bool>,
    enable_provider_update_checks: Option<bool>,
    source_control_writing_style: Option<WritingStylePatch>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WritingStylePatch {
    mode: Option<SourceControlWritingStyleMode>,
    custom_instructions: Option<String>,
    follow_change_request_templates: Option<bool>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    environment_id: &'static str,
    label: String,
    server_version: &'static str,
    platform: Platform,
    preferences: Preferences,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Platform {
    os: &'static str,
    arch: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    default_thread_env_mode: Option<ThreadEnvMode>,
    new_worktrees_start_from_origin: bool,
    enable_provider_update_checks: bool,
    source_control_writing_style: WritingStyle,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WritingStyle {
    mode: SourceControlWritingStyleMode,
    follow_change_request_templates: bool,
    custom_instructions: String,
    truncated: bool,
}

impl Preferences {
    fn of(settings: &Settings) -> Self {
        let style = &settings.source_control_writing_style;
        let (custom_instructions, truncated) =
            cut_instructions(&style.custom_instructions, INSTRUCTIONS_LIMIT);
        Self {
            default_thread_env_mode: settings.worktree_launch.mode,
            new_worktrees_start_from_origin: settings
                .worktree_launch
                .start_from_origin
                .unwrap_or(true),
            enable_provider_update_checks: settings.maintenance.agent_update_checks(),
            source_control_writing_style: WritingStyle {
                mode: style.mode,
                follow_change_request_templates: style.follow_change_request_templates,
                custom_instructions: custom_instructions.to_owned(),
                truncated,
            },
        }
    }
}

pub fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<Environment> {
    ensure_local(args.environment_id.as_deref())?;
    Ok(Environment {
        environment_id: LOCAL_ENVIRONMENT,
        label: cx.engine.name(),
        server_version: crate::service::update::VERSION,
        platform: Platform {
            os: platform_os(std::env::consts::OS),
            arch: platform_arch(std::env::consts::ARCH),
        },
        preferences: Preferences::of(&cx.engine.settings()),
    })
}

pub async fn update_preferences(
    cx: &Context<'_>,
    args: PreferencesArgs,
) -> ToolResult<Preferences> {
    ensure_local(args.environment_id.as_deref())?;
    cx.environment_writer()?;
    let current = cx.engine.settings();
    let launch =
        args.default_thread_env_mode.is_some() || args.new_worktrees_start_from_origin.is_some();
    let update = SettingsUpdateParams {
        chat_defaults: launch.then(|| ChatDefaultsUpdate {
            mode: args.default_thread_env_mode.map(Some),
            start_from_origin: args.new_worktrees_start_from_origin.map(Some),
            ..Default::default()
        }),
        maintenance: args
            .enable_provider_update_checks
            .map(|enabled| Maintenance {
                agent_update_checks: Some(enabled),
                ..current.maintenance.clone()
            }),
        source_control_writing_style: args.source_control_writing_style.map(|patch| {
            SourceControlWritingStylePatch {
                mode: patch.mode,
                custom_instructions: patch.custom_instructions,
                follow_change_request_templates: patch.follow_change_request_templates,
            }
        }),
        ..Default::default()
    };
    if update == SettingsUpdateParams::default() {
        return Ok(Preferences::of(&current));
    }
    let settings = cx.engine.update_settings(update).await?;
    Ok(Preferences::of(&settings))
}

fn platform_os(os: &str) -> &'static str {
    match os {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "windows",
        _ => "unknown",
    }
}

fn platform_arch(arch: &str) -> &'static str {
    match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => "other",
    }
}

fn cut_instructions(text: &str, limit: usize) -> (&str, bool) {
    let mut starts = Vec::new();
    let mut count = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        count += grapheme.chars().count();
        if count > limit {
            let mut end = index;
            while end > 0 && text[end..].chars().next().is_some_and(is_combining_mark) {
                end = starts.pop().unwrap_or(0);
            }
            return (&text[..end], true);
        }
        starts.push(index);
    }
    (text, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_are_cut_at_whole_graphemes_like_t3() {
        assert_eq!(cut_instructions("abc", 3), ("abc", false));
        assert_eq!(cut_instructions("abcd", 3), ("abc", true));
        assert_eq!(cut_instructions("ab🇯🇵", 3), ("ab", true));
        assert_eq!(cut_instructions("aé", 2), ("aé", false));
        assert_eq!(cut_instructions("ae\u{301}", 2), ("a", true));
    }

    #[test]
    fn platforms_use_t3_names() {
        assert_eq!(platform_os("macos"), "darwin");
        assert_eq!(platform_os("freebsd"), "unknown");
        assert_eq!(platform_arch("aarch64"), "arm64");
        assert_eq!(platform_arch("x86_64"), "x64");
        assert_eq!(platform_arch("riscv64"), "other");
    }
}
