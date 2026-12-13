use std::io::ErrorKind;
use std::path::Path;
use std::process::Stdio;
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use s1_protocol::model::{
    ModelInfo, ProviderCatalog, ProviderSkill, ServiceTier, SkillScope, SlashCommand,
    SlashCommandInput, UsageLimits, now_ms,
};
use s1_provider::json::{owned_text_of, str_of, text_of};
#[cfg(unix)]
use s1_provider::process::Termination;
#[cfg(windows)]
use s1_provider::process::stop_group;
use s1_provider::process::{agent_command, spawn_agent};
use s1_provider::stdio::{ChildPipes, take_pipes};
use s1_provider::{Env, LaunchCommand, ProviderAccount, ProviderStatus, expand_home};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::launch::{apply_sdk_environment, claude_environment};
#[cfg(windows)]
use crate::process::CLOSE_TERM_DELAY;
#[cfg(unix)]
use crate::process::{schedule_close_escalation, signal_process};
use crate::wire::{
    control_request_id, probe_initialize_frame, probe_settings_frame, probe_usage_frame,
};

pub const VERSION_TIMEOUT: Duration = Duration::from_secs(20);
pub const CAPABILITIES_TIMEOUT: Duration = Duration::from_secs(25);
#[cfg(unix)]
const PROBE_FORCE_KILL_AFTER: Duration = Duration::from_secs(1);
const MCP_CONFIG_FLAG: &str = "--mcp-config";
const MANAGED_MCP_CONFIG: &str = if cfg!(target_os = "macos") {
    "/Library/Application Support/ClaudeCode/managed-mcp.json"
} else if cfg!(windows) {
    r"C:\Program Files\ClaudeCode\managed-mcp.json"
} else {
    "/etc/claude-code/managed-mcp.json"
};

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
    let mut command = agent_command(program, env);
    command
        .arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match spawn_agent(&mut command) {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => return VersionOutcome::Missing,
        Err(_) => return VersionOutcome::SpawnFailed,
    };
    #[cfg(unix)]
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
            #[cfg(unix)]
            {
                let exited = Arc::new(AtomicBool::new(false));
                signal_process(pid, &exited, Termination::Graceful);
                tokio::spawn(async move {
                    tokio::time::sleep(PROBE_FORCE_KILL_AFTER).await;
                    signal_process(pid, &exited, Termination::Force);
                });
            }
            #[cfg(windows)]
            stop_group(&mut child, Duration::ZERO).await;
            VersionOutcome::TimedOut
        }
    }
}

pub fn capabilities_args(managed_mcp: Option<&Path>, launch_args: &[String]) -> Vec<String> {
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
    args.extend(without_mcp_configs(launch_args));
    args.push("--strict-mcp-config".into());
    if let Some(managed) = managed_mcp {
        args.push("--mcp-config".into());
        args.push(managed.display().to_string());
    }
    args.push("--no-session-persistence".into());
    args.push("--settings".into());
    args.push("{\"disableAllHooks\":true}".into());
    args
}

fn without_mcp_configs(args: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut in_mcp_config = false;
    for arg in args {
        if arg == MCP_CONFIG_FLAG {
            in_mcp_config = true;
            continue;
        }
        if in_mcp_config && !arg.starts_with('-') {
            continue;
        }
        in_mcp_config = false;
        if arg.starts_with(MCP_CONFIG_FLAG) && arg[MCP_CONFIG_FLAG.len()..].starts_with('=') {
            continue;
        }
        kept.push(arg.clone());
    }
    kept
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

const DEFAULT_ENTRY: &str = "default";
pub fn model_catalog(models: &Value) -> Vec<ModelInfo> {
    let Some(list) = models.as_array() else {
        return Vec::new();
    };
    let mut default = list
        .iter()
        .find(|entry| entry["value"] == DEFAULT_ENTRY)
        .and_then(|entry| text_of(entry, "resolvedModel"));
    let aliases: std::collections::HashSet<_> = list
        .iter()
        .filter_map(|entry| {
            let value = text_of(entry, "value")?;
            let resolved = text_of(entry, "resolvedModel")?;
            (value != DEFAULT_ENTRY && value != resolved).then_some(resolved)
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    list.iter()
        .filter_map(|entry| {
            let id = text_of(entry, "value")?;
            if id == DEFAULT_ENTRY || aliases.contains(id) || !seen.insert(id) {
                return None;
            }
            let display = text_of(entry, "displayName").unwrap_or(id);
            let mut model = ModelInfo::new(id, display);
            model.description = owned_text_of(entry, "description");
            model.is_default = default
                .is_some_and(|value| value == id || text_of(entry, "resolvedModel") == Some(value));
            if model.is_default {
                default = None;
            }
            if entry["supportsEffort"] != false
                && let Some(levels) = entry["supportedEffortLevels"].as_array()
            {
                for level in levels.iter().filter_map(Value::as_str) {
                    model.add_effort(level, None, None);
                }
            }
            if entry["supportsFastMode"] == true {
                model.service_tiers.push(ServiceTier {
                    id: crate::provider::FAST_TIER.to_owned(),
                    name: "Fast".to_owned(),
                });
            }
            Some(model)
        })
        .collect()
}

struct Initialized {
    account: ProviderAccount,
    authenticated: Option<bool>,
    limits: Option<UsageLimits>,
    models: Vec<ModelInfo>,
    catalog: ProviderCatalog,
}

fn skill_scope(ending: &str) -> Option<SkillScope> {
    let ending = ending.trim().trim_start_matches('(').trim_end_matches(')');
    match ending {
        "user" => Some(SkillScope::User),
        "project" => Some(SkillScope::Project),
        "bundled" | "managed" => Some(SkillScope::System),
        other if other.contains("plugin") || other.contains("sync") => Some(SkillScope::Plugin),
        _ => None,
    }
}

pub fn command_catalog(commands: &Value) -> ProviderCatalog {
    let mut catalog = ProviderCatalog::default();
    let mut seen = std::collections::HashSet::new();
    for entry in commands.as_array().into_iter().flatten() {
        let Some(name) = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty() && !name.starts_with("__"))
        else {
            continue;
        };
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let ending = entry
            .get("descriptionEnding")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let description = entry
            .get("description")
            .and_then(Value::as_str)
            .map(|text| text.strip_suffix(ending).unwrap_or(text).trim())
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        if entry.get("builtin").and_then(Value::as_bool) == Some(true) {
            let input = entry
                .get("argumentHint")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|hint| !hint.is_empty())
                .map(|hint| SlashCommandInput {
                    hint: hint.to_owned(),
                });
            catalog.slash_commands.push(SlashCommand {
                name: name.to_owned(),
                description,
                input,
            });
        } else {
            catalog.skills.push(ProviderSkill {
                name: name.to_owned(),
                description,
                scope: skill_scope(ending),
                invoke: format!("/{name}"),
            });
        }
    }
    catalog
}

async fn control_response(
    stdin: &mut (impl tokio::io::AsyncWrite + Unpin),
    lines: &mut tokio::io::Lines<impl tokio::io::AsyncBufRead + Unpin>,
    request: fn(&str) -> String,
) -> Option<Value> {
    let id = control_request_id();
    stdin.write_all(request(&id).as_bytes()).await.ok()?;
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(mut frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if frame["type"] == "control_response" && frame["response"]["request_id"] == id {
            let response = &mut frame["response"];
            return (response["subtype"] == "success" && response["response"].is_object())
                .then(|| response["response"].take());
        }
    }
    None
}

async fn billing(
    stdin: &mut (impl tokio::io::AsyncWrite + Unpin),
    lines: &mut tokio::io::Lines<impl tokio::io::AsyncBufRead + Unpin>,
    account: Option<&Value>,
    env: &Env,
) -> (ProviderAccount, Option<bool>, Option<UsageLimits>) {
    let settings = tokio::time::timeout(
        Duration::from_secs(3),
        control_response(stdin, lines, probe_settings_frame),
    )
    .await
    .ok()
    .flatten();
    let url = settings
        .as_ref()
        .and_then(|s| str_of(&s["effective"]["env"], "ANTHROPIC_BASE_URL"))
        .or_else(|| env.get("ANTHROPIC_BASE_URL").map(String::as_str));
    let custom = custom_endpoint_host(url).is_some();
    let mut metadata = account_metadata(account, custom);
    if !custom && !account_authenticated(account) {
        return (metadata, Some(false), None);
    }
    if metadata.external_billing() {
        return (metadata, Some(true), None);
    }
    let now = now_ms();
    let usage = tokio::time::timeout(
        Duration::from_secs(8),
        control_response(stdin, lines, probe_usage_frame),
    )
    .await
    .ok()
    .flatten();
    let limits = usage
        .as_ref()
        .and_then(|data| crate::limits::probe_limits(data, now));
    if metadata.label.is_none()
        && let Some(plan) = usage
            .as_ref()
            .and_then(|value| text_of(value, "subscription_type"))
    {
        metadata.kind = Some(plan.into());
        metadata.label = Some(subscription_label(plan));
    }
    let verified = limits.is_some()
        || metadata.kind.is_some()
        || account.is_some_and(|a| {
            ["apiProvider", "tokenSource"]
                .iter()
                .any(|key| text_of(a, key).is_some_and(|v| v != "none" && v != "firstParty"))
        });
    (metadata, verified.then_some(true), limits)
}

async fn probe_account(
    program: &str,
    base: &Env,
    launch_args: &[String],
    cwd: Option<&Path>,
) -> Option<Initialized> {
    let managed = Path::new(MANAGED_MCP_CONFIG);
    let managed = managed.exists().then_some(managed);
    let env = capabilities_environment(base);
    let mut command = agent_command(program, &env);
    command
        .args(capabilities_args(managed, launch_args))
        .env_clear()
        .envs(&env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let Ok(mut child) = spawn_agent(&mut command) else {
        return None;
    };
    #[cfg(unix)]
    let pid = child.id().map(|p| p as i32).unwrap_or_default();
    #[cfg(unix)]
    let exited = Arc::new(AtomicBool::new(false));
    let Ok(ChildPipes {
        mut stdin,
        stdout,
        mut stderr,
    }) = take_pipes(&mut child)
    else {
        let _ = child.start_kill();
        return None;
    };
    tokio::spawn(async move {
        let mut sink = Vec::new();
        let _ = stderr.read_to_end(&mut sink).await;
    });
    let mut lines = BufReader::new(stdout).lines();
    let initialized = control_response(&mut stdin, &mut lines, probe_initialize_frame);
    let outcome = match tokio::time::timeout(CAPABILITIES_TIMEOUT, initialized).await {
        Ok(Some(body)) => {
            let (account, authenticated, limits) = if cwd.is_none() {
                billing(&mut stdin, &mut lines, body.get("account"), &env).await
            } else {
                (ProviderAccount::default(), None, None)
            };
            Some(Initialized {
                account,
                authenticated,
                models: model_catalog(&body["models"]),
                catalog: command_catalog(&body["commands"]),
                limits,
            })
        }
        Ok(None) | Err(_) => None,
    };
    drop(stdin);
    #[cfg(unix)]
    {
        let watcher = exited.clone();
        tokio::spawn(async move {
            let _ = child.wait().await;
            watcher.store(true, Ordering::SeqCst);
        });
        schedule_close_escalation(pid, exited);
    }
    #[cfg(windows)]
    tokio::spawn(async move {
        if tokio::time::timeout(CLOSE_TERM_DELAY, child.wait())
            .await
            .is_err()
        {
            stop_group(&mut child, Duration::ZERO).await;
        }
    });
    outcome
}

fn non_empty(account: &Value, key: &str) -> Option<String> {
    str_of(account, key)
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

fn account_metadata(account: Option<&Value>, custom_endpoint: bool) -> ProviderAccount {
    let account = account.unwrap_or(&Value::Null);
    let source = text_of(account, "tokenSource").map(compact);
    let api_key = text_of(account, "apiKeySource").is_some_and(|source| source != "none")
        || matches!(
            source.as_deref(),
            Some("apikey" | "anthropicapikey" | "anthropicauthtoken")
        );
    let external = match text_of(account, "apiProvider") {
        Some("bedrock") => Some(("bedrock", "Amazon Bedrock")),
        Some("vertex") => Some(("vertex", "Google Cloud Vertex AI")),
        Some("foundry") => Some(("foundry", "Microsoft Foundry")),
        _ => None,
    };
    if let Some((kind, label)) = external {
        return ProviderAccount {
            kind: Some(kind.into()),
            label: Some(label.into()),
            email: None,
        };
    }
    if custom_endpoint || api_key {
        return ProviderAccount {
            kind: Some(
                if custom_endpoint {
                    "customEndpoint"
                } else {
                    "apiKey"
                }
                .into(),
            ),
            label: (!custom_endpoint).then(|| "Claude API Key".into()),
            email: None,
        };
    }
    let email = owned_text_of(account, "email");
    let plan = owned_text_of(account, "subscriptionType");
    let label = plan.as_deref().map(subscription_label);
    let kind = plan.or_else(|| {
        (email.is_some()
            || matches!(
                source.as_deref(),
                Some("claude.ai" | "claudeai" | "oauth" | "claudecodeoauthtoken")
            ))
        .then(|| "claudeAi".into())
    });
    ProviderAccount { kind, label, email }
}

fn compact(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase()
}

fn title_case(value: &str) -> String {
    value
        .split([' ', '_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn subscription_label(plan: &str) -> String {
    let known = match compact(plan).as_str() {
        "claudemaxsubscription" | "claudemax5xsubscription" | "max" | "maxplan" | "max5" => {
            Some("Max")
        }
        "claudemax20xsubscription" | "max20" => Some("Ultra"),
        "claudeenterprisesubscription" | "enterprise" => Some("Enterprise"),
        "claudeteamsubscription" | "team" => Some("Team"),
        "claudeprosubscription" | "pro" => Some("Pro"),
        "claudefreesubscription" | "free" => Some("Free"),
        _ => None,
    };
    let label = known.map_or_else(|| title_case(plan), str::to_owned);
    let normalized = compact(&label);
    match (
        normalized.starts_with("claude"),
        normalized.ends_with("subscription"),
    ) {
        (true, true) => label,
        (true, false) => format!("{label} Subscription"),
        (false, true) => format!("Claude {label}"),
        (false, false) => format!("Claude {label} Subscription"),
    }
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

pub async fn workspace_catalog(launch: &LaunchCommand, cwd: &Path) -> Option<ProviderCatalog> {
    let env = probe_environment(&launch.env);
    let program = expand_home(&launch.program, &env);
    Some(
        probe_account(&program, &env, &launch.args, Some(cwd))
            .await?
            .catalog,
    )
}

pub async fn check_status(launch: &LaunchCommand) -> ProviderStatus {
    let env = probe_environment(&launch.env);
    let program = expand_home(&launch.program, &env);
    let installed = ProviderStatus {
        account: Default::default(),
        installed: true,
        ..ProviderStatus::default()
    };
    let (code, stdout, stderr) = match run_version(&program, &env).await {
        VersionOutcome::Missing => return ProviderStatus::default(),
        VersionOutcome::SpawnFailed | VersionOutcome::TimedOut => return installed,
        VersionOutcome::Ran {
            code,
            stdout,
            stderr,
        } => (code, stdout, stderr),
    };
    if code != Some(0) {
        return installed;
    }
    let version = parse_version(&format!("{stdout}\n{stderr}"));
    match probe_account(&program, &env, &launch.args, None).await {
        Some(initialized) => ProviderStatus {
            account: initialized.account,
            authenticated: initialized.authenticated,
            models: initialized.models,
            limits: initialized.limits,
            version,
            ..installed
        },
        None => ProviderStatus {
            version,
            ..installed
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    #[tokio::test]
    async fn provider_account_reads_weekly_and_scoped_usage_without_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let program = s1_provider::testing::install_script(
            dir.path(),
            "claude",
            include_str!("../tests/fixtures/probe-usage.sh"),
        );
        let mut command = LaunchCommand {
            program: program.display().to_string(),
            args: vec![],
            env: Env::new(),
        };
        let result = check_status(&command).await;
        command.env.insert("CUSTOM".into(), "yes".into());
        let custom = check_status(&command).await;
        assert_eq!(custom.account.kind.as_deref(), Some("customEndpoint"));
        assert!(custom.limits.is_none());
        assert_eq!(result.authenticated, Some(true));
        assert_eq!(result.models[0].model_id, "opus");
        let windows = result.limits.unwrap().windows;
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].used_percent, 5);
        assert_eq!(windows[1].used_percent, 0);
        assert_eq!(
            windows[0].resets_at.unwrap() + 74,
            windows[1].resets_at.unwrap()
        );
    }

    #[test]
    fn provider_account_distinguishes_api_tokens_from_stored_subscriptions() {
        let account = json!({"tokenSource":"ANTHROPIC_AUTH_TOKEN","subscriptionType":"Claude Max"});
        assert_eq!(
            account_metadata(Some(&account), false).kind.as_deref(),
            Some("apiKey")
        );
    }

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
    fn subscription_labels_follow_t3() {
        assert_eq!(
            subscription_label("Claude Ultra"),
            "Claude Ultra Subscription"
        );
        assert_eq!(subscription_label("max"), "Claude Max Subscription");
        assert_eq!(
            subscription_label("claude_max_20x_subscription"),
            "Claude Ultra Subscription"
        );
        assert_eq!(
            subscription_label("Claude Pro Subscription"),
            "Claude Pro Subscription"
        );
        assert_eq!(
            subscription_label("business_subscription"),
            "Claude Business Subscription"
        );
        assert_eq!(
            subscription_label("team plus"),
            "Claude Team Plus Subscription"
        );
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
            capabilities_args(None, &[]).join(" "),
            "--output-format stream-json --verbose --input-format stream-json --setting-sources=user,project,local --strict-mcp-config --no-session-persistence --settings {\"disableAllHooks\":true}"
        );
        let managed = capabilities_args(Some(Path::new("/etc/managed-mcp.json")), &[]);
        assert!(managed.contains(&"--strict-mcp-config".to_owned()));
        assert!(
            managed
                .windows(2)
                .any(|w| w == ["--mcp-config", "/etc/managed-mcp.json"])
        );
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
    fn probe_keeps_launch_args_but_never_their_mcp_configs() {
        let launch: Vec<String> = [
            "--fallback-model",
            "sonnet",
            "--mcp-config",
            "a.json",
            "b.json",
            "--mcp-config=c.json",
            "--add-dir",
            "/x",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let args = capabilities_args(None, &launch);
        assert!(args.windows(2).any(|w| w == ["--fallback-model", "sonnet"]));
        assert!(args.windows(2).any(|w| w == ["--add-dir", "/x"]));
        assert!(
            !args
                .iter()
                .any(|a| a.contains("mcp-config") && a != "--strict-mcp-config")
        );
        assert!(!args.iter().any(|a| a.ends_with(".json")));
        let strict = args
            .iter()
            .position(|a| a == "--strict-mcp-config")
            .unwrap();
        let fallback = args.iter().position(|a| a == "--fallback-model").unwrap();
        assert!(fallback < strict);
    }

    #[test]
    fn catalog_keeps_the_cli_aliases_and_unaliased_models_under_their_reported_names() {
        let models: Value =
            serde_json::from_str(include_str!("../tests/support/models.json")).unwrap();
        let catalog = model_catalog(&models);
        let entry = |id: &str| catalog.iter().find(|model| model.model_id == id).unwrap();
        assert!(!catalog.iter().any(|model| model.model_id == DEFAULT_ENTRY));
        let opus = entry("opus");
        assert_eq!(opus.name, "Opus 5.5");
        assert!(opus.is_default);
        assert_eq!(opus.efforts, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(opus.service_tiers[0].id, crate::provider::FAST_TIER);
        assert_eq!(entry("fable").name, "Fable 5.2");
        assert_eq!(entry("sonnet").name, "Sonnet 5.5");
        assert!(entry("sonnet").service_tiers.is_empty());
        assert_eq!(entry("haiku").name, "Haiku 5.5");
        assert!(entry("claude-haiku-4-5-20251001").efforts.is_empty());
        assert_eq!(
            entry("claude-opus-4-6").efforts,
            ["low", "medium", "high", "max"]
        );
        assert_eq!(entry("claude-sonnet-4-6").name, "Sonnet 4.6");
        assert!(model_catalog(&json!({})).is_empty());
        assert_eq!(
            model_catalog(&json!([{"value":"x","resolvedModel":"y","displayName":"Claude X"}]))[0]
                .name,
            "Claude X"
        );
    }

    #[test]
    fn catalog_takes_levels_from_the_cli_without_requiring_a_resolved_model() {
        let catalog = model_catalog(&json!([
            {"value":"default","resolvedModel":"gateway/next"},
            {"value":"plain","displayName":"Plain","supportsEffort":false,"supportedEffortLevels":["low"]},
            {"value":"gateway/next","displayName":"Gateway Next","supportedEffortLevels":["low","deep","deep",""]},
            {"value":"gateway/next","displayName":"Duplicate"},
            {"value":"   ","displayName":"No ID"}
        ]));
        assert_eq!(
            catalog.iter().map(|m| &*m.model_id).collect::<Vec<_>>(),
            ["plain", "gateway/next"]
        );
        assert!(!catalog[0].is_default);
        assert!(catalog[0].efforts.is_empty());
        assert!(catalog[1].is_default);
        assert_eq!(catalog[1].efforts, ["low", "deep"]);
    }

    #[test]
    fn commands_split_into_cli_commands_and_skills() {
        let catalog = command_catalog(&json!([
            {"name":"compact","description":"Clear history but keep a summary","argumentHint":"<instructions>","builtin":true},
            {"name":"review","description":"Review a pull request (user)","argumentHint":"","descriptionEnding":" (user)"},
            {"name":"pdf","description":"Work with PDFs (claude.ai sync)","descriptionEnding":" (claude.ai sync)"},
            {"name":"Review","description":"Duplicate","builtin":true},
            {"name":"__internal","builtin":true},
            {"name":"","builtin":true}
        ]));
        assert_eq!(
            catalog.slash_commands,
            [SlashCommand {
                name: "compact".into(),
                description: Some("Clear history but keep a summary".into()),
                input: Some(SlashCommandInput {
                    hint: "<instructions>".into()
                }),
            }]
        );
        assert_eq!(
            catalog.skills,
            [
                ProviderSkill {
                    name: "review".into(),
                    description: Some("Review a pull request".into()),
                    scope: Some(SkillScope::User),
                    invoke: "/review".into(),
                },
                ProviderSkill {
                    name: "pdf".into(),
                    description: Some("Work with PDFs".into()),
                    scope: Some(SkillScope::Plugin),
                    invoke: "/pdf".into(),
                },
            ]
        );
        assert_eq!(command_catalog(&json!({})), ProviderCatalog::default());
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
        let status = check_status(&LaunchCommand {
            program: "claude-definitely-missing".into(),
            args: Vec::new(),
            env,
        })
        .await;
        assert!(!status.installed);
    }
}
