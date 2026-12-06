use std::process::Stdio;
use std::time::Duration;

use s1_protocol::model::ModelInfo;
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::profile::{AcpProfile, ProbeStrategy};
use crate::protocol::{error_message, initialize, is_v2, parse_session_meta, session_capability};

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub async fn probe(profile: &AcpProfile, command: LaunchCommand) -> ProviderStatus {
    match &profile.probe {
        ProbeStrategy::ModelsCommand { args } => probe_models_command(command, args).await,
        ProbeStrategy::AcpHandshake { dsh_temp_patch } => {
            probe_acp_handshake(profile, command, *dsh_temp_patch).await
        }
    }
}

async fn probe_models_command(command: LaunchCommand, args: &[String]) -> ProviderStatus {
    let version = cli_version(&command).await;
    let has_env = |key| {
        command
            .env
            .get(key)
            .is_some_and(|value| !value.trim().is_empty())
    };
    let (kind, label) = if has_env("GOOGLE_API_KEY") || has_env("GOOGLE_CLOUD_PROJECT") {
        ("agent-platform", "Agent Platform")
    } else if has_env("GEMINI_API_KEY") {
        ("gemini-api-key", "Gemini API key")
    } else {
        ("oauth-personal", "Google account")
    };
    let output = Command::new(&command.program)
        .args(args)
        .args(&command.args)
        .env_clear()
        .envs(&command.env)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(10), output).await {
        Ok(Ok(output)) => ProviderStatus {
            version_unsupported: false,
            limits: None,
            account: ProviderAccount {
                kind: Some(kind.into()),
                label: Some(label.into()),
                email: None,
            },
            installed: true,
            version,
            authenticated: None,
            models: String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| {
                    let (id, name) = line.split_once('\t')?;
                    Some(ModelInfo::new(id, name))
                })
                .collect(),
        },
        _ => ProviderStatus::default(),
    }
}

pub fn write_dsh_temp_patch(root: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let patch_path = root.join("probe.json");
    let body = json!([
        {"id": "session-persistence-jsonl", "config": {"root": root.join("sessions")}},
        {"id": "session-projection-cache", "disabled": true}
    ]);
    std::fs::write(&patch_path, serde_json::to_vec(&body)?)?;
    Ok(patch_path)
}

async fn probe_acp_handshake(
    profile: &AcpProfile,
    command: LaunchCommand,
    dsh_temp_patch: bool,
) -> ProviderStatus {
    let Ok(dir) = tempfile::tempdir() else {
        return ProviderStatus::default();
    };
    let work = dir.path().join("work");
    if std::fs::create_dir_all(&work).is_err() {
        return ProviderStatus::default();
    }
    let version = cli_version(&command).await;

    let mut cmd = Command::new(&command.program);
    let args: Vec<_> = profile.subcommand.iter().chain(&command.args).collect();
    let separator = args
        .iter()
        .position(|arg| arg.as_str() == "--")
        .unwrap_or(args.len());
    let executable = std::path::Path::new(&command.program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let launcher = &args[..separator];
    let dsh_acp = matches!(executable.as_str(), "dsh" | "dsh.cmd" | "dsh.exe")
        && (launcher.first().is_some_and(|arg| arg.as_str() == "acp")
            || launcher.iter().any(|arg| arg.as_str() == "--profile=acp")
            || launcher
                .windows(2)
                .any(|pair| pair[0] == "--profile" && pair[1] == "acp"));
    cmd.args(launcher);
    if dsh_temp_patch || dsh_acp {
        let Ok(patch) = write_dsh_temp_patch(dir.path()) else {
            return ProviderStatus::default();
        };
        cmd.arg("--patch").arg(patch);
    }
    cmd.args(&args[separator..]);
    cmd.env_clear()
        .envs(&command.env)
        .current_dir(&work)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let Ok(mut child) = cmd.spawn() else {
        return ProviderStatus::default();
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return ProviderStatus::default();
    };
    let mut lines = BufReader::new(stdout).lines();
    let mut advertised = None;

    let result = tokio::time::timeout(PROBE_TIMEOUT, async {
        let hello = rpc(
            &mut stdin,
            &mut lines,
            &mut advertised,
            1,
            "initialize",
            initialize("s1code-provider-test", env!("CARGO_PKG_VERSION")),
        )
        .await
        .ok()?;
        let info = if is_v2(&hello) {
            &hello["info"]
        } else {
            &hello["agentInfo"]
        };
        let agent_version = info["version"].as_str().map(str::to_owned);
        let cwd = work.canonicalize().unwrap_or_else(|_| work.clone());
        let sess = rpc(
            &mut stdin,
            &mut lines,
            &mut advertised,
            2,
            "session/new",
            json!({"cwd": cwd, "mcpServers": []}),
        )
        .await;
        let (authenticated, account, models) = match sess {
            Ok(mut session) => {
                let sid = session["sessionId"].as_str().map(str::to_owned);
                if session_capability(&hello, "delete")
                    && let Some(sid) = &sid
                {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        rpc(
                            &mut stdin,
                            &mut lines,
                            &mut advertised,
                            3,
                            "session/delete",
                            json!({"sessionId": sid}),
                        ),
                    )
                    .await;
                }
                if let Some((notified_sid, config)) = advertised.take()
                    && Some(notified_sid) == sid
                {
                    session["configOptions"] = config;
                }
                (
                    None,
                    ProviderAccount::default(),
                    parse_session_meta(&session).models,
                )
            }
            Err(error) if auth_required(&error) => {
                (Some(false), advertised_account(&hello), Vec::new())
            }
            Err(_) => (None, ProviderAccount::default(), Vec::new()),
        };
        Some(ProviderStatus {
            version_unsupported: false,
            limits: None,
            account,
            installed: true,
            version: agent_version.or(version.clone()),
            authenticated,
            models,
        })
    })
    .await;

    let _ = child.kill().await;
    match result {
        Ok(Some(status)) => status,
        _ => ProviderStatus {
            version_unsupported: false,
            limits: None,
            account: Default::default(),
            installed: version.is_some(),
            version,
            authenticated: None,
            models: Vec::new(),
        },
    }
}

fn auth_required(error: &Value) -> bool {
    error["code"] == -32000
        || error_message(error).is_some_and(|message| {
            message.split(|c: char| !c.is_alphanumeric()).any(|word| {
                matches!(
                    word.to_ascii_lowercase().as_str(),
                    "authenticate"
                        | "authenticated"
                        | "authenticates"
                        | "authenticating"
                        | "authentication"
                        | "credential"
                        | "credentials"
                        | "login"
                )
            }) || ["log in", "log-in"]
                .iter()
                .any(|text| message.to_ascii_lowercase().contains(text))
        })
}

fn advertised_account(hello: &Value) -> ProviderAccount {
    let Some((method, id)) = hello["authMethods"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|method| {
            let id = method["id"]
                .as_str()
                .or_else(|| method["methodId"].as_str())?;
            let id = id.trim();
            (!id.is_empty()).then_some((method, id))
        })
    else {
        return ProviderAccount::default();
    };
    ProviderAccount {
        kind: Some(method["type"].as_str().unwrap_or("agent").to_owned()),
        label: Some(
            method["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(id)
                .to_owned(),
        ),
        email: None,
    }
}

async fn rpc(
    stdin: &mut tokio::process::ChildStdin,
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    advertised: &mut Option<(String, Value)>,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value, Value> {
    let mut bytes = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    }))
    .map_err(|e| json!(e.to_string()))?;
    bytes.push(b'\n');
    stdin
        .write_all(&bytes)
        .await
        .map_err(|e| json!(e.to_string()))?;
    stdin.flush().await.map_err(|e| json!(e.to_string()))?;
    loop {
        let line = lines
            .next_line()
            .await
            .map_err(|e| json!(e.to_string()))?
            .ok_or_else(|| json!("ACP connection closed"))?;
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if frame["method"] == "session/update"
            && frame["params"]["update"]["sessionUpdate"] == "config_option_update"
            && let Some(session) = frame["params"]["sessionId"].as_str()
        {
            let options = &frame["params"]["update"]["configOptions"];
            if options.is_array() {
                *advertised = Some((session.to_owned(), options.clone()));
            }
        }
        if frame.get("method").is_some() {
            if let Some(req_id) = frame.get("id") {
                let mut reply = serde_json::to_vec(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {"code": -32601, "message": "Unsupported client method"}
                }))
                .map_err(|e| json!(e.to_string()))?;
                reply.push(b'\n');
                let _ = stdin.write_all(&reply).await;
            }
            continue;
        }
        if frame["id"] == id {
            if let Some(err) = frame.get("error") {
                return Err(err.clone());
            }
            return Ok(frame["result"].clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_authentication_failure_uses_the_advertised_auth_method() {
        assert!(!auth_required(
            &json!({"code": -32603, "message": "Could not create session"})
        ));
        assert!(auth_required(
            &json!({"code": -32000, "message": "Setup needed"})
        ));
        assert!(auth_required(
            &json!({"code": -32603, "message": "Missing credentials"})
        ));
        let account = advertised_account(&json!({"authMethods": [
            {"methodId": "auth", "type": "env_var", "name": "Access token", "vars": [{"name": "KEY"}]}
        ]}));
        assert_eq!(account.kind.as_deref(), Some("env_var"));
        assert_eq!(account.label.as_deref(), Some("Access token"));
        assert_eq!(account.email, None);
    }

    #[test]
    fn dsh_patch_disables_projection_cache_and_redirects_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_dsh_temp_patch(dir.path()).unwrap();
        let patch: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(
            patch,
            json!([
                {"id": "session-persistence-jsonl", "config": {"root": dir.path().join("sessions")}},
                {"id": "session-projection-cache", "disabled": true}
            ])
        );
    }
}
