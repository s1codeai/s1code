use std::path::{Path, PathBuf};

use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::{Env, expand_home};

use crate::wire::SDK_VERSION;

pub const ENTRYPOINT: &str = "s1code";
const HOST_SESSION_VARIABLES: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_DESKTOP_APP_VERSION",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
    "CLAUDE_AGENT_SDK_VERSION",
];

const MANAGED_SETTINGS: &str = if cfg!(target_os = "macos") {
    "/Library/Application Support/ClaudeCode/managed-settings.json"
} else {
    "/etc/claude-code/managed-settings.json"
};

pub fn auto_mode_disabled(env: &Env, cwd: &Path) -> bool {
    let mut sources = vec![PathBuf::from(MANAGED_SETTINGS)];
    if let Some(dir) = crate::tasks::config_dir(env, cwd) {
        sources.push(dir.join("settings.json"));
    }
    sources.push(cwd.join(".claude").join("settings.json"));
    sources.push(cwd.join(".claude").join("settings.local.json"));
    sources.iter().any(|path| settings_disable_auto(path))
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AutoModeSettings {
    disable_auto_mode: Option<String>,
    permissions: Option<AutoModePermissions>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AutoModePermissions {
    disable_auto_mode: Option<String>,
}

impl AutoModeSettings {
    fn disables_auto(&self) -> bool {
        let permissions = self
            .permissions
            .as_ref()
            .and_then(|p| p.disable_auto_mode.as_deref());
        [self.disable_auto_mode.as_deref(), permissions].contains(&Some("disable"))
    }
}

fn settings_disable_auto(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<AutoModeSettings>(&text).ok())
        .is_some_and(|settings| settings.disables_auto())
}

pub fn claude_environment(base: &Env) -> Env {
    let mut env = base.clone();
    env.insert("CLAUDE_CODE_ENTRYPOINT".into(), ENTRYPOINT.into());
    for name in HOST_SESSION_VARIABLES {
        env.remove(*name);
    }
    env.remove("ELECTRON_RUN_AS_NODE");
    env
}

fn truthy(value: Option<&String>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

pub fn apply_sdk_environment(env: &mut Env) {
    if env
        .get("CLAUDE_CODE_ENTRYPOINT")
        .is_none_or(String::is_empty)
    {
        env.insert("CLAUDE_CODE_ENTRYPOINT".into(), "sdk-ts".into());
    }
    if env
        .get("CLAUDE_AGENT_SDK_VERSION")
        .is_none_or(String::is_empty)
    {
        env.insert("CLAUDE_AGENT_SDK_VERSION".into(), SDK_VERSION.into());
    }
    if !env
        .keys()
        .any(|k| k.to_uppercase() == "CLAUDE_CODE_SDK_READS_SESSION_STATE")
    {
        env.insert("CLAUDE_CODE_SDK_READS_SESSION_STATE".into(), "1".into());
    }
    env.remove("NODE_OPTIONS");
    if truthy(env.get("DEBUG_CLAUDE_AGENT_SDK")) {
        env.insert("DEBUG".into(), "1".into());
    } else {
        env.remove("DEBUG");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionEnv {
    pub resume: bool,
    pub auto_compact: bool,
}

pub fn session_environment(base: &Env, session: SessionEnv) -> Env {
    let mut env = claude_environment(base);
    if session.resume && !env.contains_key("MCP_CONNECTION_NONBLOCKING") {
        env.insert("MCP_CONNECTION_NONBLOCKING".into(), "0".into());
    }
    if !session.auto_compact && !env.contains_key("DISABLE_AUTO_COMPACT") {
        env.insert("DISABLE_AUTO_COMPACT".into(), "1".into());
    }
    apply_sdk_environment(&mut env);
    env
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaunchSpec {
    pub program: String,
    pub cwd: PathBuf,
    pub extra_roots: Vec<PathBuf>,
    pub session_id: String,
    pub resume: bool,
    pub resume_at: Option<String>,
    pub mode: PermissionMode,
    pub interaction_mode: InteractionMode,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub fast: Option<bool>,
    pub auto_disabled: bool,
    pub mcp_server: Option<String>,
    pub unasked_tools: Vec<String>,
    pub leads: bool,
    pub renders_prompt_again: bool,
    pub extra: Vec<String>,
}

impl LaunchSpec {
    pub fn permission_mode_flag(&self) -> &'static str {
        match (self.interaction_mode, self.mode) {
            (InteractionMode::Plan, _) => "plan",
            (_, PermissionMode::ApprovalRequired) => "default",
            (_, PermissionMode::AutoAcceptEdits) => "acceptEdits",
            (_, PermissionMode::Auto) if self.auto_disabled => "default",
            (_, PermissionMode::Auto) => "auto",
            (_, PermissionMode::FullAccess) => "bypassPermissions",
        }
    }
}

const LEAD_WITHOUT: &[&str] = &[
    "Agent",
    "Workflow",
    "ScheduleWakeup",
    "CronCreate",
    "CronDelete",
    "CronList",
    "RemoteTrigger",
    "EnterWorktree",
    "ExitWorktree",
    "ListAgents",
    "SendMessage",
];

const RENDERS_PROMPT_AGAIN: semver::Version = semver::Version::new(2, 1, 267);

pub fn can_render_prompt_again(version: Option<&str>) -> bool {
    version
        .and_then(|version| semver::Version::parse(version).ok())
        .is_some_and(|version| version >= RENDERS_PROMPT_AGAIN)
}

pub fn session_args(spec: &LaunchSpec) -> Vec<String> {
    let mut args: Vec<String> = [
        "--output-format",
        "stream-json",
        "--verbose",
        "--input-format",
        "stream-json",
        "--thinking=adaptive",
        "--thinking-display=summarized",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Some(model) = spec.model.as_deref().filter(|m| !m.is_empty()) {
        args.push(format!("--model={model}"));
    }
    if let Some(effort) = spec.effort.as_deref().filter(|e| !e.is_empty()) {
        args.push(format!("--effort={effort}"));
    }
    args.push("--permission-prompt-tool=stdio".into());
    if spec.resume {
        args.push(format!("--resume={}", spec.session_id));
        if let Some(message) = &spec.resume_at {
            args.push(format!("--resume-session-at={message}"));
        }
    }
    args.push("--tools=default".into());
    args.push(format!("--permission-mode={}", spec.permission_mode_flag()));
    if spec.mode == PermissionMode::FullAccess {
        args.push("--allow-dangerously-skip-permissions".into());
    }
    if let Some(server) = spec.mcp_server.as_deref() {
        args.push(format!(
            "--allowedTools={}",
            mcp_allowed_tools(server, &spec.unasked_tools, spec.mode).join(",")
        ));
    }
    if spec.leads {
        args.push(format!("--disallowedTools={}", LEAD_WITHOUT.join(",")));
    }
    if spec.renders_prompt_again {
        args.push("--system-prompt-snapshot=off".into());
    }
    args.push("--include-partial-messages".into());
    args.push(format!("--add-dir={}", spec.cwd.display()));
    args.extend(
        spec.extra_roots
            .iter()
            .map(|root| format!("--add-dir={}", root.display())),
    );
    if !spec.resume {
        args.push(format!("--session-id={}", spec.session_id));
    }
    args.push("--thinking-display".into());
    args.push("summarized".into());
    args.push("--settings".into());
    args.push(match spec.fast {
        Some(fast) => format!("{{\"showThinkingSummaries\":true,\"fastMode\":{fast}}}"),
        None => "{\"showThinkingSummaries\":true}".into(),
    });
    args.extend(spec.extra.iter().cloned());
    args
}

const READ_ONLY_MCP_TOOLS: &[&str] = &[
    "orchestrator_capabilities",
    "s1_background_wait",
    "s1_thread_list",
    "s1_thread_wait",
    "s1_worktree_status",
    "s1_worktree_list",
    "s1_workspace_list",
    "s1_workspace_read",
    "s1_thread_search",
    "s1_environment_links",
    "s1_submit_output",
];

pub fn mcp_allowed_tools(server: &str, unasked: &[String], mode: PermissionMode) -> Vec<String> {
    if mode == PermissionMode::ApprovalRequired {
        READ_ONLY_MCP_TOOLS
            .iter()
            .copied()
            .chain(unasked.iter().map(String::as_str))
            .map(|tool| format!("mcp__{server}__{tool}"))
            .collect()
    } else {
        vec![format!("mcp__{server}__*")]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchArgs {
    pub rest: Vec<String>,
    pub append_system_prompt: Vec<String>,
}

pub fn split_append_system_prompt(args: &[String], cwd: &Path, env: &Env) -> LaunchArgs {
    let mut rest = Vec::new();
    let mut inline = Vec::new();
    let mut files = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (arg.as_str(), None),
        };
        let target = match flag {
            "--append-system-prompt" => &mut inline,
            "--append-system-prompt-file" => &mut files,
            _ => {
                rest.push(arg.clone());
                continue;
            }
        };
        if let Some(value) = value.or_else(|| iter.next().cloned()) {
            target.push(value);
        }
    }
    let mut append_system_prompt: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let path = PathBuf::from(expand_home(file, env));
            std::fs::read_to_string(cwd.join(path)).ok()
        })
        .map(|text| text.strip_suffix('\n').map(str::to_owned).unwrap_or(text))
        .collect();
    append_system_prompt.extend(inline);
    append_system_prompt.retain(|text| !text.is_empty());
    LaunchArgs {
        rest,
        append_system_prompt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(resume: bool, mode: PermissionMode) -> LaunchSpec {
        LaunchSpec {
            program: "claude".into(),
            cwd: PathBuf::from("/work/repo"),
            extra_roots: Vec::new(),
            session_id: "11111111-2222-4333-8444-555555555555".into(),
            resume,
            resume_at: None,
            mode,
            interaction_mode: InteractionMode::Default,
            model: Some("claude-opus-5-5".into()),
            effort: None,
            fast: None,
            auto_disabled: false,
            mcp_server: None,
            unasked_tools: Vec::new(),
            leads: false,
            renders_prompt_again: false,
            extra: Vec::new(),
        }
    }

    #[test]
    fn mcp_tools_are_preapproved() {
        assert_eq!(
            mcp_allowed_tools("s1code", &[], PermissionMode::FullAccess),
            vec!["mcp__s1code__*".to_owned()]
        );
        let unasked = ["project_memory".to_owned()];
        let quiet = mcp_allowed_tools("s1code", &unasked, PermissionMode::ApprovalRequired);
        for tool in ["orchestrator_capabilities", "project_memory"] {
            assert!(quiet.contains(&format!("mcp__s1code__{tool}")));
        }
        assert!(!quiet.iter().any(|t| t.ends_with("delegate_task")));
        let mut s = spec(false, PermissionMode::AutoAcceptEdits);
        s.mcp_server = Some("s1code".into());
        assert!(session_args(&s).contains(&"--allowedTools=mcp__s1code__*".to_owned()));
    }

    #[test]
    fn launch_append_system_prompt_moves_into_initialize() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("extra.md"), "from file\n").unwrap();
        let args: Vec<String> = [
            "--append-system-prompt",
            "inline",
            "--append-system-prompt-file=extra.md",
            "--verbose",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let split = split_append_system_prompt(&args, dir.path(), &Env::new());
        assert_eq!(split.rest, vec!["--verbose".to_owned()]);
        assert_eq!(
            split.append_system_prompt,
            vec!["from file".to_owned(), "inline".to_owned()]
        );
    }

    #[test]
    fn auto_mode_falls_back_when_settings_disable_it() {
        let mut auto = spec(false, PermissionMode::Auto);
        assert_eq!(auto.permission_mode_flag(), "auto");
        auto.auto_disabled = true;
        assert_eq!(auto.permission_mode_flag(), "default");
        let mut plan = spec(false, PermissionMode::FullAccess);
        plan.interaction_mode = InteractionMode::Plan;
        assert_eq!(plan.permission_mode_flag(), "plan");
        let dir = tempfile::tempdir().unwrap();
        let mut env = Env::new();
        env.insert("HOME".into(), dir.path().display().to_string());
        assert!(!auto_mode_disabled(&env, dir.path()));
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::write(
            dir.path().join(".claude").join("settings.json"),
            r#"{"permissions":{"disableAutoMode":"disable"}}"#,
        )
        .unwrap();
        assert!(auto_mode_disabled(&env, dir.path()));
    }

    #[test]
    fn new_session_argv_follows_sdk_order() {
        assert_eq!(
            session_args(&spec(false, PermissionMode::ApprovalRequired)).join(" "),
            "--output-format stream-json --verbose --input-format stream-json --thinking=adaptive --thinking-display=summarized --model=claude-opus-5-5 --permission-prompt-tool=stdio --tools=default --permission-mode=default --include-partial-messages --add-dir=/work/repo --session-id=11111111-2222-4333-8444-555555555555 --thinking-display summarized --settings {\"showThinkingSummaries\":true}"
        );
    }

    #[test]
    fn resumed_full_access_argv() {
        let args = session_args(&spec(true, PermissionMode::FullAccess));
        assert_eq!(
            args.join(" "),
            "--output-format stream-json --verbose --input-format stream-json --thinking=adaptive --thinking-display=summarized --model=claude-opus-5-5 --permission-prompt-tool=stdio --resume=11111111-2222-4333-8444-555555555555 --tools=default --permission-mode=bypassPermissions --allow-dangerously-skip-permissions --include-partial-messages --add-dir=/work/repo --thinking-display summarized --settings {\"showThinkingSummaries\":true}"
        );
        assert_eq!(args[args.len() - 1], "{\"showThinkingSummaries\":true}");
        assert_eq!(args[args.len() - 2], "--settings");
        let rewound = session_args(&LaunchSpec {
            resume_at: Some("message-uuid".into()),
            ..spec(true, PermissionMode::FullAccess)
        });
        let at = rewound
            .iter()
            .position(|arg| arg == "--resume-session-at=message-uuid");
        let resume = rewound.iter().position(|arg| arg.starts_with("--resume="));
        assert_eq!(at, resume.map(|index| index + 1));
        let fresh = session_args(&LaunchSpec {
            resume_at: Some("message-uuid".into()),
            ..spec(false, PermissionMode::FullAccess)
        });
        assert!(!fresh.iter().any(|arg| arg.starts_with("--resume")));
    }

    #[test]
    fn a_lead_keeps_its_file_tools_but_not_its_own_agents_and_timers() {
        let mut s = spec(true, PermissionMode::Auto);
        s.leads = true;
        s.renders_prompt_again = true;
        let args = session_args(&s);
        let denied = args
            .iter()
            .find_map(|arg| arg.strip_prefix("--disallowedTools="))
            .unwrap();
        let denied: Vec<_> = denied.split(',').collect();
        assert!(denied.contains(&"Agent") && denied.contains(&"CronCreate"));
        assert!(!denied.contains(&"Edit") && !denied.contains(&"Bash"));
        assert!(args.contains(&"--system-prompt-snapshot=off".to_owned()));
        assert!(can_render_prompt_again(Some("2.1.267")));
        assert!(can_render_prompt_again(Some("2.1.357")));
        assert!(!can_render_prompt_again(Some("2.1.266")));
        assert!(!can_render_prompt_again(None));
    }

    #[test]
    fn effort_follows_model() {
        let mut s = spec(false, PermissionMode::ApprovalRequired);
        s.effort = Some("xhigh".into());
        let args = session_args(&s);
        let model = args
            .iter()
            .position(|a| a == "--model=claude-opus-5-5")
            .unwrap();
        assert_eq!(args[model + 1], "--effort=xhigh");
        s.effort = Some(String::new());
        assert!(!session_args(&s).iter().any(|a| a.starts_with("--effort")));
    }

    #[test]
    fn fast_mode_and_extra_args_come_last() {
        let mut s = spec(false, PermissionMode::ApprovalRequired);
        s.fast = Some(true);
        s.extra = vec!["--fallback-model".into(), "sonnet".into()];
        let args = session_args(&s);
        let n = args.len();
        assert_eq!(
            args[n - 3],
            "{\"showThinkingSummaries\":true,\"fastMode\":true}"
        );
        assert_eq!(&args[n - 2..], ["--fallback-model", "sonnet"]);
    }

    #[test]
    fn accept_edits_mode_and_no_model() {
        let mut s = spec(false, PermissionMode::AutoAcceptEdits);
        s.model = None;
        let args = session_args(&s);
        assert!(args.contains(&"--permission-mode=acceptEdits".to_owned()));
        assert!(!args.iter().any(|a| a.starts_with("--model")));
        assert!(!args.contains(&"--allow-dangerously-skip-permissions".to_owned()));
    }

    #[test]
    fn environment_strips_host_session_and_sets_sdk_values() {
        let base: Env = [
            ("PATH", "/usr/bin"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_SESSION_ID", "x"),
            ("CLAUDE_AGENT_SDK_VERSION", "9"),
            ("ELECTRON_RUN_AS_NODE", "1"),
            ("NODE_OPTIONS", "--inspect"),
            ("DEBUG", "*"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let env = session_environment(
            &base,
            SessionEnv {
                resume: false,
                auto_compact: true,
            },
        );
        assert_eq!(env["CLAUDE_CODE_ENTRYPOINT"], "s1code");
        assert_eq!(env["CLAUDE_AGENT_SDK_VERSION"], "0.3.321");
        assert_eq!(env["CLAUDE_CODE_SDK_READS_SESSION_STATE"], "1");
        assert_eq!(env["PATH"], "/usr/bin");
        for gone in [
            "CLAUDECODE",
            "CLAUDE_CODE_SESSION_ID",
            "ELECTRON_RUN_AS_NODE",
            "NODE_OPTIONS",
            "DEBUG",
            "MCP_CONNECTION_NONBLOCKING",
            "DISABLE_AUTO_COMPACT",
        ] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        let resumed = session_environment(
            &base,
            SessionEnv {
                resume: true,
                auto_compact: true,
            },
        );
        assert_eq!(resumed["MCP_CONNECTION_NONBLOCKING"], "0");
        let mut preset = base.clone();
        preset.insert("MCP_CONNECTION_NONBLOCKING".into(), "1".into());
        preset.insert("DEBUG_CLAUDE_AGENT_SDK".into(), "true".into());
        let kept = session_environment(
            &preset,
            SessionEnv {
                resume: true,
                auto_compact: true,
            },
        );
        assert_eq!(kept["MCP_CONNECTION_NONBLOCKING"], "1");
        assert_eq!(kept["DEBUG"], "1");
        let manual = session_environment(
            &base,
            SessionEnv {
                resume: false,
                auto_compact: false,
            },
        );
        assert_eq!(manual["DISABLE_AUTO_COMPACT"], "1");
        let mut chosen = base.clone();
        chosen.insert("DISABLE_AUTO_COMPACT".into(), "0".into());
        assert_eq!(
            session_environment(
                &chosen,
                SessionEnv {
                    resume: false,
                    auto_compact: false
                }
            )["DISABLE_AUTO_COMPACT"],
            "0"
        );
    }
}
