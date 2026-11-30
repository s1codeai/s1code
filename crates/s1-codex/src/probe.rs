use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use s1_provider::{Env, ProviderStatus};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::rpc::{AppServer, RpcError, app_server_env, expand_home};
use crate::wire;

pub const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(4);
pub const STARTUP_WORK_GRACE: Duration = Duration::from_secs(60);
pub const STARTUP_WORK_POLL: Duration = Duration::from_millis(500);
pub const TIMED_OUT_MESSAGE: &str = "Timed out while checking Codex app-server provider status.";
pub const NOT_AUTHENTICATED_MESSAGE: &str =
    "Codex CLI is not authenticated. Run `codex login` and try again.";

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

pub fn status_from_account(version: Option<String>, account: &Value, env: &Env) -> ProviderStatus {
    let signed_in = account.get("account").is_some_and(|a| !a.is_null());
    let requires_auth = account.get("requiresOpenaiAuth").and_then(Value::as_bool) == Some(true);
    let (authenticated, message) = if signed_in {
        (Some(true), None)
    } else if requires_auth {
        let message = match env
            .get("CODEX_HOME")
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
        {
            Some(home) => format!(
                "Codex CLI is not authenticated. Run `codex login` with CODEX_HOME set to {} and try again.",
                Value::String(home.to_owned())
            ),
            None => NOT_AUTHENTICATED_MESSAGE.to_owned(),
        };
        (Some(false), Some(message))
    } else {
        (None, None)
    };
    ProviderStatus {
        installed: true,
        version,
        authenticated,
        message,
        models: Vec::new(),
    }
}

async fn handshake(server: &AppServer) -> Result<(Option<String>, Value), RpcError> {
    let params = wire::probe_initialize_params(env!("CARGO_PKG_VERSION"));
    let user_agent = server.initialize(params).await?;
    let version = user_agent
        .as_deref()
        .and_then(wire::version_from_user_agent);
    let account = server.request("account/read", json!({})).await?;
    Ok((version, account))
}

pub async fn probe(env: &Env, program: &str, extra: &[String]) -> ProviderStatus {
    let env = probe_env(env);
    let server = match AppServer::spawn(program, extra, &env) {
        Ok(server) => server,
        Err(_) => {
            return ProviderStatus {
                installed: false,
                version: None,
                authenticated: None,
                message: Some(not_installed_message(program)),
                models: Vec::new(),
            };
        }
    };
    let outcome = tokio::time::timeout(PROBE_TIMEOUT, handshake(&server)).await;
    let models = match &outcome {
        Ok(Ok((_, account)))
            if status_from_account(None, account, &env).authenticated != Some(false) =>
        {
            server
                .list_models()
                .await
                .map(|list| wire::model_infos(&list))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    tokio::spawn(stop_after_startup_work(server));
    let status = match outcome {
        Err(_) => ProviderStatus {
            installed: true,
            version: None,
            authenticated: None,
            message: Some(TIMED_OUT_MESSAGE.to_owned()),
            models: Vec::new(),
        },
        Ok(Err(error)) => ProviderStatus {
            installed: true,
            version: cli_version(&env, program).await,
            authenticated: None,
            message: Some(format!("Codex app-server provider probe failed: {error}.")),
            models: Vec::new(),
        },
        Ok(Ok((version, account))) => status_from_account(version, &account, &env),
    };
    ProviderStatus { models, ..status }
}

async fn cli_version(env: &Env, program: &str) -> Option<String> {
    let mut command = Command::new(expand_home(program, env));
    command
        .arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    wire::cli_version(&String::from_utf8_lossy(&output.stdout))
}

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
    if let Some(pid) = server.pid() {
        let started = Instant::now();
        while server.is_alive() && started.elapsed() < STARTUP_WORK_GRACE && group_busy(pid).await {
            tokio::time::sleep(STARTUP_WORK_POLL).await;
        }
    }
    server
        .shutdown("Codex provider probe finished.", true)
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_states_map_like_t3() {
        let env = Env::new();
        let ready = status_from_account(
            Some("0.172.0".into()),
            &json!({ "account": { "type": "chatgpt", "email": "a@b", "planType": "plus" }, "requiresOpenaiAuth": true }),
            &env,
        );
        assert_eq!(
            ready,
            ProviderStatus {
                installed: true,
                version: Some("0.172.0".into()),
                authenticated: Some(true),
                message: None,
                models: Vec::new(),
            }
        );
        let missing = status_from_account(
            None,
            &json!({ "account": null, "requiresOpenaiAuth": true }),
            &env,
        );
        assert_eq!(missing.authenticated, Some(false));
        assert_eq!(missing.message.as_deref(), Some(NOT_AUTHENTICATED_MESSAGE));
        let mut home = Env::new();
        home.insert("CODEX_HOME".into(), "/tmp/codex home".into());
        let missing = status_from_account(
            None,
            &json!({ "account": null, "requiresOpenaiAuth": true }),
            &home,
        );
        assert_eq!(
            missing.message.as_deref(),
            Some(
                "Codex CLI is not authenticated. Run `codex login` with CODEX_HOME set to \"/tmp/codex home\" and try again."
            )
        );
        let custom = status_from_account(
            None,
            &json!({ "account": null, "requiresOpenaiAuth": false }),
            &env,
        );
        assert_eq!(custom.authenticated, None);
        assert_eq!(custom.message, None);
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
