use std::io::{self, PipeWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use command_fds::{CommandFdExt, FdMapping};
use nix::sys::signal::{Signal, kill, killpg};
use nix::unistd::Pid;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::{Env, expand_home};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};

use crate::wire::SDK_VERSION;

pub const ENTRYPOINT: &str = "s1code";
pub const WRAPPER_ARGV0: &str = "s1-claude";
pub const STDERR_TAIL_LENGTH: usize = 2048;
pub const CLOSE_TERM_DELAY: Duration = Duration::from_millis(2000);
pub const CLOSE_KILL_DELAY: Duration = Duration::from_millis(5000);

pub const GROUP_WATCH_SCRIPT: &str = concat!(
    "read -r _ <&4 || exit 1\n",
    "exec 4<&-\n",
    "{ trap '' TERM; read -r _ <&3; kill -TERM 0; sleep 5; kill -KILL 0; } </dev/null >/dev/null 2>&1 &\n",
    "cd -P -- \"$1\" || exit 125\n",
    "shift\n",
    "command -v -- \"$1\" >/dev/null || exit 127\n",
    "exec \"$@\" 3<&-",
);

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
    let config_dir = env
        .get("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(expand_home(dir, env)))
        .or_else(|| env.get("HOME").map(|home| Path::new(home).join(".claude")));
    let mut sources = vec![PathBuf::from(MANAGED_SETTINGS)];
    if let Some(dir) = config_dir {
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

pub fn session_environment(base: &Env, resume: bool, auto_compact: bool) -> Env {
    let mut env = claude_environment(base);
    if resume && !env.contains_key("MCP_CONNECTION_NONBLOCKING") {
        env.insert("MCP_CONNECTION_NONBLOCKING".into(), "0".into());
    }
    if !auto_compact && !env.contains_key("DISABLE_AUTO_COMPACT") {
        env.insert("DISABLE_AUTO_COMPACT".into(), "1".into());
    }
    apply_sdk_environment(&mut env);
    env
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaunchSpec {
    pub program: String,
    pub cwd: PathBuf,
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
            mcp_allowed_tools(server, spec.mode).join(",")
        ));
    }
    args.push("--include-partial-messages".into());
    args.push(format!("--add-dir={}", spec.cwd.display()));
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
    "s1_project_list",
    "s1_project_read",
    "s1_thread_search",
    "s1_environment_links",
    "s1_submit_output",
];

pub fn mcp_allowed_tools(server: &str, mode: PermissionMode) -> Vec<String> {
    if mode == PermissionMode::ApprovalRequired {
        READ_ONLY_MCP_TOOLS
            .iter()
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

pub fn wrapper_cwd(cwd: &Path) -> String {
    let text = cwd.display().to_string();
    if text.starts_with('/') {
        text
    } else {
        format!("./{text}")
    }
}

pub fn wrapper_args(cwd: &Path, program: &str, args: &[String]) -> Vec<String> {
    let mut argv = vec![
        "-c".to_owned(),
        GROUP_WATCH_SCRIPT.to_owned(),
        WRAPPER_ARGV0.to_owned(),
        wrapper_cwd(cwd),
        program.to_owned(),
    ];
    argv.extend(args.iter().cloned());
    argv
}

pub struct Spawned {
    pub child: Child,
    pub pid: i32,
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub stderr: ChildStderr,
    pub watch: PipeWriter,
}

pub fn spawn_group(cwd: &Path, program: &str, args: &[String], env: &Env) -> io::Result<Spawned> {
    let (watch_read, watch_write) = io::pipe()?;
    let (gate_read, mut gate_write) = io::pipe()?;
    let mut command = Command::new("/bin/sh");
    command
        .args(wrapper_args(cwd, program, args))
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(false);
    command
        .fd_mappings(vec![
            FdMapping {
                parent_fd: watch_read.into(),
                child_fd: 3,
            },
            FdMapping {
                parent_fd: gate_read.into(),
                child_fd: 4,
            },
        ])
        .map_err(io::Error::other)?;
    let mut child = command.spawn()?;
    drop(command);
    let pid = child.id().map(|id| id as i32).unwrap_or_default();
    if let Err(error) = gate_write.write_all(b"ready\n") {
        let _ = child.start_kill();
        return Err(error);
    }
    drop(gate_write);
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.start_kill();
        return Err(io::Error::other("missing stdio pipes"));
    };
    Ok(Spawned {
        child,
        pid,
        stdin,
        stdout,
        stderr,
        watch: watch_write,
    })
}

pub fn signal_process(pid: i32, exited: &AtomicBool, signal: Signal) {
    if pid > 1 && !exited.load(Ordering::SeqCst) {
        let _ = kill(Pid::from_raw(pid), signal);
    }
}

pub fn signal_group(pid: i32, signal: Signal) {
    if pid > 1 {
        let _ = killpg(Pid::from_raw(pid), signal);
    }
}

pub fn schedule_close_escalation(pid: i32, exited: Arc<AtomicBool>) {
    tokio::spawn(async move {
        tokio::time::sleep(CLOSE_TERM_DELAY).await;
        if exited.load(Ordering::SeqCst) {
            return;
        }
        signal_process(pid, &exited, Signal::SIGTERM);
        tokio::time::sleep(CLOSE_KILL_DELAY).await;
        signal_process(pid, &exited, Signal::SIGKILL);
    });
}

pub fn push_tail(tail: &mut String, text: &str) {
    tail.push_str(text);
    let count = tail.chars().count();
    if count > STDERR_TAIL_LENGTH {
        let skip = count - STDERR_TAIL_LENGTH;
        let start = tail
            .char_indices()
            .nth(skip)
            .map(|(i, _)| i)
            .unwrap_or(tail.len());
        tail.drain(..start);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ExitInfo {
    pub fn from_status(status: Option<std::process::ExitStatus>) -> Self {
        use std::os::unix::process::ExitStatusExt;
        match status {
            Some(status) => Self {
                code: status.code(),
                signal: status.signal(),
            },
            None => Self {
                code: None,
                signal: None,
            },
        }
    }

    pub fn describe(&self, stderr_tail: &str) -> String {
        let tail = stderr_tail.trim();
        let suffix = if tail.is_empty() {
            String::new()
        } else {
            format!(". stderr: {tail}")
        };
        match (self.code, self.signal) {
            (Some(code), _) if code != 0 => {
                format!("Claude Code process exited with code {code}{suffix}")
            }
            (_, Some(signal)) => {
                let name = Signal::try_from(signal)
                    .map(|s| s.as_str().to_owned())
                    .unwrap_or_else(|_| signal.to_string());
                format!("Claude Code process terminated by signal {name}{suffix}")
            }
            _ => format!("Claude Code process exited{suffix}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(resume: bool, mode: PermissionMode) -> LaunchSpec {
        LaunchSpec {
            program: "claude".into(),
            cwd: PathBuf::from("/work/repo"),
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
            extra: Vec::new(),
        }
    }

    #[test]
    fn mcp_tools_are_preapproved_like_t3() {
        assert_eq!(
            mcp_allowed_tools("s1code", PermissionMode::FullAccess),
            vec!["mcp__s1code__*".to_owned()]
        );
        let read_only = mcp_allowed_tools("s1code", PermissionMode::ApprovalRequired);
        assert!(read_only.contains(&"mcp__s1code__orchestrator_capabilities".to_owned()));
        assert!(!read_only.iter().any(|t| t.ends_with("delegate_task")));
        let mut s = spec(false, PermissionMode::AutoAcceptEdits);
        s.mcp_server = Some("s1code".into());
        assert!(session_args(&s).contains(&"--allowedTools=mcp__s1code__*".to_owned()));
    }

    #[test]
    fn launch_append_system_prompt_moves_into_initialize_like_t3() {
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
    fn auto_mode_maps_like_t3_and_falls_back_when_settings_disable_it() {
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
    fn resumed_full_access_argv_matches_live_t3_shape() {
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
        let env = session_environment(&base, false, true);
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
        let resumed = session_environment(&base, true, true);
        assert_eq!(resumed["MCP_CONNECTION_NONBLOCKING"], "0");
        let mut preset = base.clone();
        preset.insert("MCP_CONNECTION_NONBLOCKING".into(), "1".into());
        preset.insert("DEBUG_CLAUDE_AGENT_SDK".into(), "true".into());
        let kept = session_environment(&preset, true, true);
        assert_eq!(kept["MCP_CONNECTION_NONBLOCKING"], "1");
        assert_eq!(kept["DEBUG"], "1");
        let manual = session_environment(&base, false, false);
        assert_eq!(manual["DISABLE_AUTO_COMPACT"], "1");
        let mut chosen = base.clone();
        chosen.insert("DISABLE_AUTO_COMPACT".into(), "0".into());
        assert_eq!(
            session_environment(&chosen, false, false)["DISABLE_AUTO_COMPACT"],
            "0"
        );
    }

    #[test]
    fn wrapper_argv_matches_t3_layout() {
        let argv = wrapper_args(Path::new("/work/repo"), "claude", &["--verbose".to_owned()]);
        assert_eq!(
            argv,
            vec![
                "-c",
                GROUP_WATCH_SCRIPT,
                "s1-claude",
                "/work/repo",
                "claude",
                "--verbose"
            ]
        );
        assert_eq!(wrapper_cwd(Path::new("rel/dir")), "./rel/dir");
        assert_eq!(
            GROUP_WATCH_SCRIPT,
            "read -r _ <&4 || exit 1\nexec 4<&-\n{ trap '' TERM; read -r _ <&3; kill -TERM 0; sleep 5; kill -KILL 0; } </dev/null >/dev/null 2>&1 &\ncd -P -- \"$1\" || exit 125\nshift\ncommand -v -- \"$1\" >/dev/null || exit 127\nexec \"$@\" 3<&-"
        );
    }

    #[test]
    fn tail_and_exit_text() {
        let mut tail = String::new();
        push_tail(&mut tail, &"a".repeat(3000));
        push_tail(&mut tail, "end");
        assert_eq!(tail.chars().count(), STDERR_TAIL_LENGTH);
        assert!(tail.ends_with("end"));
        let exit = ExitInfo {
            code: Some(1),
            signal: None,
        };
        assert_eq!(
            exit.describe(" boom \n"),
            "Claude Code process exited with code 1. stderr: boom"
        );
        let killed = ExitInfo {
            code: None,
            signal: Some(9),
        };
        assert_eq!(
            killed.describe(""),
            "Claude Code process terminated by signal SIGKILL"
        );
    }
}
