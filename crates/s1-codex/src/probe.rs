use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use s1_protocol::model::ProviderCatalog;
use s1_provider::process::{agent_command, configure_background_group};
use s1_provider::{Env, LaunchCommand, ProviderAccount, ProviderStatus, expand_home};
use serde_json::{Value, json};
#[cfg(unix)]
use tokio::process::Command;

use crate::catalog;
use crate::rpc::{AppServer, RpcError, app_server_env};
use crate::usage;
use crate::wire;

pub const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(4);
#[cfg(unix)]
pub const STARTUP_WORK_GRACE: Duration = Duration::from_secs(60);
#[cfg(unix)]
pub const STARTUP_WORK_POLL: Duration = Duration::from_millis(500);

pub fn not_installed_message(program: &str) -> String {
    let hint = if program == "codex" {
        " Installing ChatGPT or Codex desktop may not add codex to PATH."
    } else {
        " Make sure the configured executable exists and can be run."
    };
    format!("Could not start Codex CLI (`{program}`).{hint}")
}

pub fn probe_env(env: &Env) -> Env {
    let mut env = app_server_env(env);
    env.insert("MISE_OFFLINE".into(), "1".into());
    env
}

fn account_metadata(account: &Value, usage_plan: Option<&str>) -> ProviderAccount {
    let kind = account.get("type").and_then(Value::as_str);
    let label = match kind {
        Some("apiKey") => Some("OpenAI API Key"),
        Some("amazonBedrock") => Some("Amazon Bedrock"),
        Some("gcp") => Some("Google Cloud Vertex AI"),
        Some("chatgpt") => match usage_plan
            .filter(|plan| !plan.is_empty() && *plan != "unknown")
            .or_else(|| account.get("planType").and_then(Value::as_str))
        {
            Some("free") => Some("ChatGPT Free Subscription"),
            Some("go") => Some("ChatGPT Go Subscription"),
            Some("plus") => Some("ChatGPT Plus Subscription"),
            Some("pro") => Some("ChatGPT Pro 200 Subscription"),
            Some("prolite") => Some("ChatGPT Pro 100 Subscription"),
            Some("promax") => Some("ChatGPT Pro 500 Subscription"),
            Some("self_serve_business_prolite") => Some("ChatGPT Business Premium Subscription"),
            Some("team" | "self_serve_business_usage_based" | "business") => {
                Some("ChatGPT Business Subscription")
            }
            Some(
                "ent26" | "enterprise_cbp_automation" | "enterprise_cbp_usage_based" | "enterprise",
            ) => Some("ChatGPT Enterprise Subscription"),
            Some("edu" | "edu_plus" | "edu_pro") => Some("ChatGPT Edu Subscription"),
            _ => Some("ChatGPT"),
        },
        _ => None,
    };
    ProviderAccount {
        kind: kind.map(str::to_owned),
        label: label.map(str::to_owned),
        email: account
            .get("email")
            .and_then(Value::as_str)
            .filter(|_| kind == Some("chatgpt"))
            .map(str::to_owned),
    }
}

pub fn status_from_account(version: Option<String>, account: &Value) -> ProviderStatus {
    let signed_in = account.get("account").is_some_and(|a| !a.is_null());
    let requires_auth = account.get("requiresOpenaiAuth").and_then(Value::as_bool) == Some(true);
    let authenticated = if signed_in {
        Some(true)
    } else if requires_auth {
        Some(false)
    } else {
        None
    };
    ProviderStatus {
        version_unsupported: false,
        account: account_metadata(&account["account"], None),
        installed: true,
        version,
        authenticated,
        models: Vec::new(),
        limits: None,
    }
}

async fn handshake(server: &AppServer) -> Result<(Option<String>, Value), RpcError> {
    let params = wire::probe_initialize_params(env!("CARGO_PKG_VERSION"));
    let user_agent = server.initialize(params).await?;
    let version = user_agent
        .as_deref()
        .and_then(catalog::version_from_user_agent);
    let account = server.request("account/read", json!({})).await?;
    Ok((version, account))
}

pub async fn workspace_catalog(command: &LaunchCommand, cwd: &Path) -> Option<ProviderCatalog> {
    let env = probe_env(&command.env);
    let server = AppServer::spawn(&command.program, &command.args, &env).ok()?;
    let cwd = cwd.display().to_string();
    let listed = tokio::time::timeout(PROBE_TIMEOUT, async {
        handshake(&server).await?;
        server
            .request("skills/list", wire::skills_list_params(&cwd))
            .await
    })
    .await;
    tokio::spawn(stop_after_startup_work(server));
    let response = listed.ok()?.ok()?;
    Some(ProviderCatalog {
        slash_commands: Vec::new(),
        skills: catalog::skill_infos(&response, &cwd),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Native,
    Custom,
    Unknown,
}

fn route(config: &Value) -> Route {
    if !config.is_object() {
        return Route::Unknown;
    }
    let provider = config["model_provider"].as_str().unwrap_or("openai");
    let url = if provider == "openai" {
        let Some(base) = config["openai_base_url"]
            .as_str()
            .filter(|url| !url.is_empty())
        else {
            return Route::Native;
        };
        base
    } else if let Some(base) = config["model_providers"][provider]["base_url"].as_str() {
        base
    } else {
        return Route::Unknown;
    };
    let Ok(url) = url::Url::parse(url) else {
        return Route::Unknown;
    };
    match (url.scheme(), url.host_str()) {
        ("https", Some("api.openai.com" | "chatgpt.com")) => Route::Native,
        ("http" | "https", Some(_)) => Route::Custom,
        _ => Route::Unknown,
    }
}

async fn probe_billing(server: &AppServer, account: &Value, status: &mut ProviderStatus) {
    let routing = tokio::time::timeout(
        Duration::from_secs(3),
        server.request("config/read", json!({"includeLayers":false})),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .map_or(Route::Unknown, |read| route(&read["config"]));
    if routing == Route::Custom {
        status.account = ProviderAccount {
            kind: Some("customEndpoint".into()),
            ..ProviderAccount::default()
        };
        return;
    }
    if routing != Route::Native
        || account["requiresOpenaiAuth"] != true
        || account["account"]["type"] != "chatgpt"
    {
        return;
    }
    let now = s1_protocol::model::now_ms();
    let Ok(Ok(read)) = tokio::time::timeout(
        PROBE_TIMEOUT,
        server.request("account/rateLimits/read", wire::rate_limits_read_params()),
    )
    .await
    else {
        return;
    };
    let snapshot = read["rateLimitsByLimitId"]
        .get("codex")
        .filter(|s| s.is_object())
        .unwrap_or(&read["rateLimits"]);
    status.limits = usage::usage_limits(snapshot, now);
    status.account = account_metadata(
        &account["account"],
        status.limits.as_ref().and_then(|s| s.plan.as_deref()),
    );
}

pub async fn probe(command: &LaunchCommand) -> ProviderStatus {
    let env = probe_env(&command.env);
    let program = command.program.as_str();
    let server = match AppServer::spawn(program, &command.args, &env) {
        Ok(server) => server,
        Err(_) => {
            return ProviderStatus {
                account: Default::default(),
                installed: false,
                ..ProviderStatus::default()
            };
        }
    };
    let outcome = tokio::time::timeout(PROBE_TIMEOUT, handshake(&server)).await;
    let status = match outcome {
        Err(_) => ProviderStatus {
            account: Default::default(),
            installed: true,
            ..ProviderStatus::default()
        },
        Ok(Err(_)) => ProviderStatus {
            account: Default::default(),
            installed: true,
            version: cli_version(&env, program).await,
            ..ProviderStatus::default()
        },
        Ok(Ok((version, account))) => {
            let mut status = status_from_account(version, &account);
            if status.authenticated != Some(false) {
                let (models, ()) = tokio::join!(
                    server.list_models(),
                    probe_billing(&server, &account, &mut status)
                );
                status.models = models
                    .map(|list| catalog::model_infos(&list))
                    .unwrap_or_default();
            }
            status
        }
    };
    tokio::spawn(stop_after_startup_work(server));
    status
}

async fn cli_version(env: &Env, program: &str) -> Option<String> {
    let mut command = agent_command(&expand_home(program, env), env);
    configure_background_group(&mut command);
    command
        .arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    catalog::cli_version(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(unix)]
async fn group_busy(pid: u32) -> bool {
    let output = Command::new("pgrep")
        .arg("-g")
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await;
    match output {
        Ok(output) => String::from_utf8_lossy(&output.stdout).lines().any(|line| {
            let line = line.trim();
            !line.is_empty() && line.parse::<u32>().ok() != Some(pid)
        }),
        Err(_) => false,
    }
}

async fn stop_after_startup_work(server: Arc<AppServer>) {
    #[cfg(unix)]
    if let Some(pid) = server.pid() {
        let started = Instant::now();
        while server.is_alive() && started.elapsed() < STARTUP_WORK_GRACE && group_busy(pid).await {
            tokio::time::sleep(STARTUP_WORK_POLL).await;
        }
    }
    server
        .shutdown_quietly("Codex provider probe finished.")
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_states_map_like_t3() {
        let ready = status_from_account(
            Some("0.172.0".into()),
            &json!({ "account": { "type": "chatgpt", "email": "a@b", "planType": "plus" }, "requiresOpenaiAuth": true }),
        );
        assert_eq!(
            ready,
            ProviderStatus {
                version_unsupported: false,
                account: ProviderAccount {
                    kind: Some("chatgpt".into()),
                    label: Some("ChatGPT Plus Subscription".into()),
                    email: Some("a@b".into()),
                },
                installed: true,
                version: Some("0.172.0".into()),
                authenticated: Some(true),
                models: Vec::new(),
                limits: None,
            }
        );
        let api = status_from_account(None, &json!({"account": {"type":"apiKey"}}));
        assert_eq!(api.account.label.as_deref(), Some("OpenAI API Key"));
        assert_eq!(api.authenticated, Some(true));
        let no_plan = status_from_account(None, &json!({"account": {"type":"chatgpt"}}));
        assert_eq!(no_plan.account.label.as_deref(), Some("ChatGPT"));
        let missing = status_from_account(
            None,
            &json!({ "account": null, "requiresOpenaiAuth": true }),
        );
        assert_eq!(missing.authenticated, Some(false));
        let custom = status_from_account(
            None,
            &json!({ "account": null, "requiresOpenaiAuth": false }),
        );
        assert_eq!(custom.authenticated, None);
    }

    #[test]
    fn probe_env_adds_mise_offline_and_originator() {
        let env = probe_env(&Env::new());
        assert_eq!(env["MISE_OFFLINE"], "1");
        assert_eq!(env[wire::ORIGINATOR_ENV], "s1code");
        assert_eq!(
            not_installed_message("codex"),
            "Could not start Codex CLI (`codex`). Installing ChatGPT or Codex desktop may not add codex to PATH."
        );
    }
}
