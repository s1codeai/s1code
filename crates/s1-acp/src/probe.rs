use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::model::ModelInfo;
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version, spawn_piped};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::process::Command;

use crate::peer::{Framing, Peer};
use crate::profile::{AcpProfile, ProbeHistory, ProbeStrategy};
use crate::protocol::{error_message, initialize, is_v2, parse_session_meta, session_capability};

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const MODELS_TIMEOUT: Duration = Duration::from_secs(10);
const DELETE_TIMEOUT: Duration = Duration::from_secs(2);
const DSH_EXECUTABLES: [&str; 3] = ["dsh", "dsh.cmd", "dsh.exe"];
const AUTH_WORDS: [&str; 8] = [
    "authenticate",
    "authenticated",
    "authenticates",
    "authenticating",
    "authentication",
    "credential",
    "credentials",
    "login",
];

pub async fn probe(profile: &AcpProfile, command: LaunchCommand) -> ProviderStatus {
    match &profile.probe {
        ProbeStrategy::ModelsCommand { args } => probe_models_command(command, args).await,
        ProbeStrategy::AcpHandshake { history } => {
            probe_acp_handshake(profile, command, *history).await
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
    match tokio::time::timeout(MODELS_TIMEOUT, output).await {
        Ok(Ok(output)) => ProviderStatus {
            account: ProviderAccount {
                kind: Some(kind.into()),
                label: Some(label.into()),
                email: None,
            },
            models: String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| {
                    let (id, name) = line.split_once('\t')?;
                    Some(ModelInfo::new(id, name))
                })
                .collect(),
            ..ProviderStatus::installed(version)
        },
        _ => ProviderStatus::default(),
    }
}

pub fn write_dsh_temp_patch(root: &Path) -> io::Result<PathBuf> {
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
    history: ProbeHistory,
) -> ProviderStatus {
    let Ok(dir) = tempfile::tempdir() else {
        return ProviderStatus::default();
    };
    let work = dir.path().join("work");
    if std::fs::create_dir_all(&work).is_err() {
        return ProviderStatus::default();
    }
    let version = cli_version(&command).await;
    let Ok(mut cmd) = handshake_command(profile, &command, dir.path(), history) else {
        return ProviderStatus::default();
    };
    cmd.env_clear().envs(&command.env).current_dir(&work);
    let Ok((mut child, io)) = spawn_piped(&mut cmd) else {
        return ProviderStatus::default();
    };
    let mut peer = Peer::new(io, None, Framing::Lenient);
    let result =
        tokio::time::timeout(PROBE_TIMEOUT, discover(&mut peer, &work, version.clone())).await;
    let _ = child.kill().await;
    match result {
        Ok(Some(status)) => status,
        _ => ProviderStatus {
            installed: version.is_some(),
            version,
            ..ProviderStatus::default()
        },
    }
}

fn handshake_command(
    profile: &AcpProfile,
    command: &LaunchCommand,
    root: &Path,
    history: ProbeHistory,
) -> io::Result<Command> {
    let mut cmd = Command::new(&command.program);
    let args: Vec<_> = profile.subcommand.iter().chain(&command.args).collect();
    let separator = args
        .iter()
        .position(|arg| arg.as_str() == "--")
        .unwrap_or(args.len());
    let launcher = &args[..separator];
    cmd.args(launcher);
    if history == ProbeHistory::Redirected || launches_dsh_acp(&command.program, launcher) {
        cmd.arg("--patch").arg(write_dsh_temp_patch(root)?);
    }
    cmd.args(&args[separator..]);
    Ok(cmd)
}

fn launches_dsh_acp(program: &str, launcher: &[&String]) -> bool {
    let executable = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    DSH_EXECUTABLES.contains(&executable.as_str())
        && (launcher.first().is_some_and(|arg| arg.as_str() == "acp")
            || launcher.iter().any(|arg| arg.as_str() == "--profile=acp")
            || launcher
                .windows(2)
                .any(|pair| pair[0] == "--profile" && pair[1] == "acp"))
}

async fn discover<W, R>(
    peer: &mut Peer<W, R>,
    work: &Path,
    version: Option<String>,
) -> Option<ProviderStatus>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let hello = peer
        .exchange(
            "initialize",
            initialize("s1code-provider-test", env!("CARGO_PKG_VERSION")),
        )
        .await
        .ok()?
        .ok()?;
    let info = if is_v2(&hello) {
        &hello["info"]
    } else {
        &hello["agentInfo"]
    };
    let agent_version = info["version"].as_str().map(str::to_owned);
    let cwd = work.canonicalize().unwrap_or_else(|_| work.to_owned());
    let session = peer
        .exchange("session/new", json!({"cwd": cwd, "mcpServers": []}))
        .await;
    let (authenticated, account, models) = match session {
        Ok(Ok(mut session)) => {
            let sid = session["sessionId"].as_str().map(str::to_owned);
            if session_capability(&hello, "delete")
                && let Some(sid) = &sid
            {
                let delete = peer.exchange("session/delete", json!({"sessionId": sid}));
                let _ = tokio::time::timeout(DELETE_TIMEOUT, delete).await;
            }
            if let Some(options) = advertised_options(peer, sid.as_deref()) {
                session["configOptions"] = options;
            }
            (
                None,
                ProviderAccount::default(),
                parse_session_meta(&session).models,
            )
        }
        Ok(Err(error)) if auth_required(&error) => {
            (Some(false), advertised_account(&hello), Vec::new())
        }
        _ => (None, ProviderAccount::default(), Vec::new()),
    };
    Some(ProviderStatus {
        account,
        authenticated,
        models,
        ..ProviderStatus::installed(agent_version.or(version))
    })
}

fn advertised_options<W, R>(peer: &Peer<W, R>, session: Option<&str>) -> Option<Value> {
    let (notified, options) = peer.notifications.iter().rev().find_map(|frame| {
        let params = &frame["params"];
        let update = &params["update"];
        let advertises = frame["method"] == "session/update"
            && update["sessionUpdate"] == "config_option_update"
            && update["configOptions"].is_array();
        let notified = params["sessionId"].as_str().filter(|_| advertises)?;
        Some((notified, &update["configOptions"]))
    })?;
    (Some(notified) == session).then(|| options.clone())
}

fn auth_required(error: &Value) -> bool {
    error["code"] == -32000
        || error_message(error).is_some_and(|message| {
            message
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| AUTH_WORDS.contains(&word.to_ascii_lowercase().as_str()))
                || ["log in", "log-in"]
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
