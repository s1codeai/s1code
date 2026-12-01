use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nix::sys::signal::Signal;
use s1_provider::{Env, ProviderStatus};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::launch::{
    apply_sdk_environment, claude_environment, expand_home, schedule_close_escalation,
    signal_process,
};
use crate::wire::{control_request_id, probe_initialize_frame};

pub const VERSION_TIMEOUT: Duration = Duration::from_secs(20);
pub const CAPABILITIES_TIMEOUT: Duration = Duration::from_secs(25);
const PROBE_FORCE_KILL_AFTER: Duration = Duration::from_secs(1);
const MANAGED_MCP_CONFIG: &str = if cfg!(target_os = "macos") {
    "/Library/Application Support/ClaudeCode/managed-mcp.json"
} else {
    "/etc/claude-code/managed-mcp.json"
};

pub const NOT_FOUND_MESSAGE: &str = "Claude Agent CLI (`claude`) was not found on PATH.";
pub const HEALTH_CHECK_FAILED_MESSAGE: &str = "Failed to execute Claude Agent CLI health check.";
pub const VERSION_TIMEOUT_MESSAGE: &str =
    "Claude Agent CLI is installed but failed to run. Timed out while running command.";
pub const FAILED_TO_RUN_MESSAGE: &str = "Claude Agent CLI is installed but failed to run.";
pub const UNAUTHENTICATED_MESSAGE: &str =
    "Claude Code is not authenticated. Run `claude auth login` and try again.";
pub const ACCOUNT_FAILED_MESSAGE: &str = "Claude Agent CLI failed while checking account status.";
pub const ACCOUNT_UNVERIFIED_MESSAGE: &str =
    "Could not verify Claude authentication status from initialization result.";

pub fn probe_environment(base: &Env) -> Env {
    let mut env = claude_environment(base);
    env.insert("MISE_OFFLINE".into(), "1".into());
    env
}

pub fn parse_version(output: &str) -> Option<String> {
    let chars: Vec<char> = output.chars().collect();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for start in 0..chars.len() {
        if start > 0 && is_word(chars[start - 1]) {
            continue;
        }
        let mut i = start;
        if chars[i] == 'v' {
            i += 1;
        }
        let mut groups = Vec::new();
        for group in 0..3 {
            let begin = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i == begin {
                break;
            }
            groups.push(chars[begin..i].iter().collect::<String>());
            if group < 2 {
                if i < chars.len() && chars[i] == '.' {
                    i += 1;
                } else {
                    break;
                }
            }
        }
        if groups.len() == 3 && (i >= chars.len() || !is_word(chars[i])) {
            return Some(groups.join("."));
        }
    }
    None
}

enum VersionOutcome {
    Ran {
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    Missing,
    SpawnFailed,
    TimedOut,
}

async fn run_version(program: &str, env: &Env) -> VersionOutcome {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => return VersionOutcome::Missing,
        Err(_) => return VersionOutcome::SpawnFailed,
    };
    let pid = child.id().map(|p| p as i32).unwrap_or_default();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let collect = async {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let read_out = async {
            if let Some(s) = stdout.as_mut() {
                let _ = s.read_to_end(&mut out).await;
            }
        };
        let read_err = async {
            if let Some(s) = stderr.as_mut() {
                let _ = s.read_to_end(&mut err).await;
            }
        };
        tokio::join!(read_out, read_err);
        let status = child.wait().await.ok();
        (status, out, err)
    };
    match tokio::time::timeout(VERSION_TIMEOUT, collect).await {
        Ok((status, out, err)) => VersionOutcome::Ran {
            code: status.and_then(|s| s.code()),
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
        },
        Err(_) => {
            let exited = Arc::new(AtomicBool::new(false));
            signal_process(pid, &exited, Signal::SIGTERM);
            tokio::spawn(async move {
                tokio::time::sleep(PROBE_FORCE_KILL_AFTER).await;
                signal_process(pid, &exited, Signal::SIGKILL);
            });
            VersionOutcome::TimedOut
        }
    }
}

pub fn capabilities_args(managed_mcp: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "--output-format",
        "stream-json",
        "--verbose",
        "--input-format",
        "stream-json",
        "--setting-sources=user,project,local",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if !managed_mcp {
        args.push("--strict-mcp-config".into());
    }
    args.push("--no-session-persistence".into());
    args.push("--settings".into());
    args.push("{\"disableAllHooks\":true}".into());
    args
}

pub fn capabilities_environment(base: &Env) -> Env {
    let mut env = probe_environment(base);
    env.insert("ENABLE_CLAUDEAI_MCP_SERVERS".into(), "false".into());
    env.remove("FORCE_CODE_TERMINAL");
    env.insert("CLAUDE_CODE_AUTO_CONNECT_IDE".into(), "0".into());
    env.insert("CLAUDE_CODE_IDE_SKIP_AUTO_INSTALL".into(), "1".into());
    apply_sdk_environment(&mut env);
    env
}

enum AccountOutcome {
    Account(Option<Value>),
    TimedOut,
    Failed,
}

async fn probe_account(program: &str, base: &Env) -> AccountOutcome {
    let managed = Path::new(MANAGED_MCP_CONFIG).exists();
    let env = capabilities_environment(base);
    let mut command = Command::new(program);
    command
        .args(capabilities_args(managed))
        .env_clear()
        .envs(&env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = command.spawn() else {
        return AccountOutcome::Failed;
    };
    let pid = child.id().map(|p| p as i32).unwrap_or_default();
    let exited = Arc::new(AtomicBool::new(false));
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.start_kill();
        return AccountOutcome::Failed;
    };
    tokio::spawn(async move {
        let mut sink = Vec::new();
        let _ = stderr.read_to_end(&mut sink).await;
    });
    let request_id = control_request_id();
    let exchange = async {
        if stdin
            .write_all(probe_initialize_frame(&request_id).as_bytes())
            .await
            .is_err()
        {
            return AccountOutcome::Failed;
        }
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if frame.get("type").and_then(Value::as_str) != Some("control_response") {
                continue;
            }
            let Some(response) = frame.get("response") else {
                continue;
            };
            if response.get("request_id").and_then(Value::as_str) != Some(request_id.as_str()) {
                continue;
            }
            if response.get("subtype").and_then(Value::as_str) != Some("success") {
                return AccountOutcome::Failed;
            }
            return AccountOutcome::Account(
                response
                    .get("response")
                    .and_then(|r| r.get("account"))
                    .cloned(),
            );
        }
        AccountOutcome::Failed
    };
    let outcome = tokio::time::timeout(CAPABILITIES_TIMEOUT, exchange)
        .await
        .unwrap_or(AccountOutcome::TimedOut);
    drop(stdin);
    let watcher = exited.clone();
    tokio::spawn(async move {
        let _ = child.wait().await;
        watcher.store(true, Ordering::SeqCst);
    });
    schedule_close_escalation(pid, exited);
    outcome
}

fn non_empty(account: &Value, key: &str) -> Option<String> {
    account
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn account_authenticated(account: Option<&Value>) -> bool {
    let empty = Value::Null;
    let account = account.unwrap_or(&empty);
    let api_provider = non_empty(account, "apiProvider");
    if api_provider.as_deref().is_some_and(|p| p != "firstParty") {
        return true;
    }
    if account.get("tokenSource").and_then(Value::as_str) != Some("none") {
        return true;
    }
    let has_api_key = non_empty(account, "apiKeySource").is_some_and(|s| s != "none");
    has_api_key
        || non_empty(account, "email").is_some()
        || non_empty(account, "subscriptionType").is_some()
}

pub fn custom_endpoint_host(base_url: Option<&str>) -> Option<String> {
    let url = base_url?.trim();
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(stripped) = host_port.strip_prefix('[') {
        stripped.split(']').next().unwrap_or_default().to_owned()
    } else {
        host_port.split(':').next().unwrap_or_default().to_owned()
    };
    (!host.is_empty() && host != "api.anthropic.com").then_some(host)
}

pub async fn check_status(env: &Env, program: &str) -> ProviderStatus {
    let env = probe_environment(env);
    let program = expand_home(program, &env);
    let (code, stdout, stderr) = match run_version(&program, &env).await {
        VersionOutcome::Missing => {
            return ProviderStatus {
                installed: false,
                version: None,
                authenticated: None,
                message: Some(NOT_FOUND_MESSAGE.into()),
                models: Vec::new(),
            };
        }
        VersionOutcome::SpawnFailed => {
            return ProviderStatus {
                installed: true,
                version: None,
                authenticated: None,
                message: Some(HEALTH_CHECK_FAILED_MESSAGE.into()),
                models: Vec::new(),
            };
        }
        VersionOutcome::TimedOut => {
            return ProviderStatus {
                installed: true,
                version: None,
                authenticated: None,
                message: Some(VERSION_TIMEOUT_MESSAGE.into()),
                models: Vec::new(),
            };
        }
        VersionOutcome::Ran {
            code,
            stdout,
            stderr,
        } => (code, stdout, stderr),
    };
    if code != Some(0) {
        return ProviderStatus {
            installed: true,
            version: None,
            authenticated: None,
            message: Some(FAILED_TO_RUN_MESSAGE.into()),
            models: Vec::new(),
        };
    }
    let version = parse_version(&format!("{stdout}\n{stderr}"));
    let account = match probe_account(&program, &env).await {
        AccountOutcome::Account(account) => account,
        AccountOutcome::TimedOut => {
            return ProviderStatus {
                installed: true,
                version,
                authenticated: None,
                message: Some(format!(
                    "Timed out after {}s while checking Claude account status.",
                    CAPABILITIES_TIMEOUT.as_secs()
                )),
                models: Vec::new(),
            };
        }
        AccountOutcome::Failed => {
            return ProviderStatus {
                installed: true,
                version,
                authenticated: None,
                message: Some(ACCOUNT_FAILED_MESSAGE.into()),
                models: Vec::new(),
            };
        }
    };
    let custom_endpoint =
        custom_endpoint_host(env.get("ANTHROPIC_BASE_URL").map(String::as_str)).is_some();
    if !custom_endpoint && !account_authenticated(account.as_ref()) {
        let message = match env.get("CLAUDE_CONFIG_DIR") {
            Some(dir) => crate::normalize::signed_out_message(
                Some(dir),
                &std::env::current_dir().unwrap_or_else(|_| "/".into()),
            ),
            None => UNAUTHENTICATED_MESSAGE.to_owned(),
        };
        return ProviderStatus {
            installed: true,
            version,
            authenticated: Some(false),
            message: Some(message),
            models: Vec::new(),
        };
    }
    ProviderStatus {
        installed: true,
        version,
        authenticated: Some(true),
        message: None,
        models: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_cli_versions_like_t3() {
        assert_eq!(
            parse_version("2.1.332 (Claude Code)\n").as_deref(),
            Some("2.1.332")
        );
        assert_eq!(parse_version("claude v2.0.1").as_deref(), Some("2.0.1"));
        assert_eq!(parse_version("x2.0.1 1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(parse_version("1.2.34abc"), None);
        assert_eq!(parse_version("no version"), None);
    }

    #[test]
    fn auth_rule_only_token_source_none_disproves() {
        assert!(account_authenticated(Some(
            &json!({"email": "a@b.c", "subscriptionType": "Claude Ultra", "apiProvider": "firstParty"})
        )));
        assert!(account_authenticated(Some(&json!({}))));
        assert!(!account_authenticated(Some(
            &json!({"tokenSource": "none"})
        )));
        assert!(!account_authenticated(Some(
            &json!({"tokenSource": "none", "apiKeySource": "none"})
        )));
        assert!(account_authenticated(Some(
            &json!({"tokenSource": "none", "apiKeySource": "ANTHROPIC_API_KEY"})
        )));
        assert!(account_authenticated(Some(
            &json!({"tokenSource": "none", "apiProvider": "bedrock"})
        )));
        assert!(account_authenticated(None));
    }

    #[test]
    fn probe_argv_and_env() {
        assert_eq!(
            capabilities_args(false).join(" "),
            "--output-format stream-json --verbose --input-format stream-json --setting-sources=user,project,local --strict-mcp-config --no-session-persistence --settings {\"disableAllHooks\":true}"
        );
        assert!(!capabilities_args(true).contains(&"--strict-mcp-config".to_owned()));
        let base: Env = [
            ("FORCE_CODE_TERMINAL".to_owned(), "1".to_owned()),
            ("CLAUDECODE".to_owned(), "1".to_owned()),
        ]
        .into_iter()
        .collect();
        let env = capabilities_environment(&base);
        assert_eq!(env["MISE_OFFLINE"], "1");
        assert_eq!(env["ENABLE_CLAUDEAI_MCP_SERVERS"], "false");
        assert_eq!(env["CLAUDE_CODE_AUTO_CONNECT_IDE"], "0");
        assert_eq!(env["CLAUDE_CODE_IDE_SKIP_AUTO_INSTALL"], "1");
        assert_eq!(env["CLAUDE_CODE_ENTRYPOINT"], "s1code");
        assert!(!env.contains_key("FORCE_CODE_TERMINAL"));
        assert!(!env.contains_key("CLAUDECODE"));
    }

    #[test]
    fn custom_endpoint_detection() {
        assert_eq!(
            custom_endpoint_host(Some("https://proxy.local:8080/v1")).as_deref(),
            Some("proxy.local")
        );
        assert_eq!(
            custom_endpoint_host(Some("https://api.anthropic.com")),
            None
        );
        assert_eq!(custom_endpoint_host(Some("ftp://x")), None);
        assert_eq!(custom_endpoint_host(None), None);
    }

    #[tokio::test]
    async fn missing_binary_is_not_installed() {
        let env: Env = [("PATH".to_owned(), "/nonexistent".to_owned())]
            .into_iter()
            .collect();
        let status = check_status(&env, "claude-definitely-missing").await;
        assert!(!status.installed);
        assert_eq!(status.message.as_deref(), Some(NOT_FOUND_MESSAGE));
    }
}
