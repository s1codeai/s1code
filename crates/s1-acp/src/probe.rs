use std::process::Stdio;
use std::time::Duration;

use s1_protocol::model::ModelInfo;
use s1_provider::{LaunchCommand, ProviderStatus};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::profile::{AcpProfile, ProbeStrategy};
use crate::protocol::parse_session_meta;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub async fn probe(profile: &AcpProfile, command: LaunchCommand) -> ProviderStatus {
    match &profile.probe {
        ProbeStrategy::ModelsCommand { args } => probe_models_command(command, args).await,
        ProbeStrategy::AcpHandshake { dsh_temp_patch } => {
            probe_acp_handshake(profile, command, *dsh_temp_patch).await
        }
    }
}

async fn cli_version(command: &LaunchCommand) -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new(&command.program)
            .arg("--version")
            .env_clear()
            .envs(&command.env)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?.trim();
    if line.is_empty() {
        return None;
    }
    Some(line.to_owned())
}

async fn probe_models_command(command: LaunchCommand, args: &[String]) -> ProviderStatus {
    let version = cli_version(&command).await;
    let output = Command::new(&command.program)
        .args(args)
        .env_clear()
        .envs(&command.env)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(10), output).await {
        Ok(Ok(output)) => ProviderStatus {
            installed: true,
            version,
            authenticated: Some(output.status.success()),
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
    let sessions = root.join("sessions");
    let storages = root.join("storages");
    let patch_path = root.join("probe.patch.yml");
    let sessions_json = serde_json::to_string(&sessions.to_string_lossy().into_owned())?;
    let storages_json = serde_json::to_string(&storages.to_string_lossy().into_owned())?;
    let body = format!(
        "- id: session-persistence-jsonl\n  config:\n    root: {sessions_json}\n- id: storage-json\n  config:\n    root: {storages_json}\n"
    );
    std::fs::write(&patch_path, body)?;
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
    cmd.args(&profile.subcommand).args(&command.args);
    if dsh_temp_patch {
        let Ok(patch) = write_dsh_temp_patch(dir.path()) else {
            return ProviderStatus::default();
        };
        cmd.arg("--patch").arg(patch);
    }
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

    let result = tokio::time::timeout(PROBE_TIMEOUT, async {
        let hello = handshake_version(&mut stdin, &mut lines).await?;
        let agent_version = hello["agentInfo"]["version"].as_str().map(str::to_owned);
        let can_close = hello["agentCapabilities"]["sessionCapabilities"]["close"].is_object();
        let cwd = work.canonicalize().unwrap_or_else(|_| work.clone());
        let sess = rpc(
            &mut stdin,
            &mut lines,
            3,
            "session/new",
            json!({"cwd": cwd, "mcpServers": []}),
        )
        .await;
        let (authenticated, models) = match sess {
            Ok(session) => {
                if can_close && let Some(sid) = session["sessionId"].as_str() {
                    let _ = rpc(
                        &mut stdin,
                        &mut lines,
                        4,
                        "session/close",
                        json!({"sessionId": sid}),
                    )
                    .await;
                }
                let meta = parse_session_meta(&session);
                (Some(true), meta.models)
            }
            Err(_) => (Some(false), Vec::new()),
        };
        Some(ProviderStatus {
            installed: true,
            version: version.clone().or(agent_version),
            authenticated,
            models,
        })
    })
    .await;

    let _ = child.kill().await;
    match result {
        Ok(Some(status)) => status,
        _ => ProviderStatus {
            installed: version.is_some(),
            version,
            authenticated: None,
            models: Vec::new(),
        },
    }
}

async fn handshake_version(
    stdin: &mut tokio::process::ChildStdin,
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
) -> Option<Value> {
    if let Ok(hello) = rpc(
        stdin,
        lines,
        1,
        "initialize",
        json!({"protocolVersion": 2, "clientCapabilities": {}}),
    )
    .await
        && matches!(hello["protocolVersion"].as_u64(), Some(1 | 2))
    {
        return Some(hello);
    }
    let hello = rpc(
        stdin,
        lines,
        2,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )
    .await
    .ok()?;
    matches!(hello["protocolVersion"].as_u64(), Some(1 | 2)).then_some(hello)
}

async fn rpc(
    stdin: &mut tokio::process::ChildStdin,
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let mut bytes = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    }))
    .map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.map_err(|e| e.to_string())?;
    stdin.flush().await.map_err(|e| e.to_string())?;
    loop {
        let line = lines
            .next_line()
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "ACP connection closed".to_owned())?;
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if frame.get("method").is_some() {
            if let Some(req_id) = frame.get("id") {
                let mut reply = serde_json::to_vec(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {"code": -32601, "message": "Unsupported client method"}
                }))
                .map_err(|e| e.to_string())?;
                reply.push(b'\n');
                let _ = stdin.write_all(&reply).await;
            }
            continue;
        }
        if frame["id"] == id {
            if let Some(err) = frame.get("error") {
                return Err(err.to_string());
            }
            return Ok(frame["result"].clone());
        }
    }
}
