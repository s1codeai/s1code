use std::process::Stdio;
use std::time::Duration;

use s1_provider::{LaunchCommand, ProviderStatus, cli_version};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::normalize::parse_models;

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);

pub async fn probe(command: LaunchCommand) -> ProviderStatus {
    let version = cli_version(&command).await;
    let Some(version) = version else {
        return ProviderStatus::default();
    };
    let mut env = command.env.clone();
    env.insert("PI_OFFLINE".into(), "1".into());
    let mut cmd = Command::new(&command.program);
    cmd.args(["--mode", "rpc", "--no-session"])
        .args(&command.args)
        .env_clear()
        .envs(&env)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return ProviderStatus {
            account: Default::default(),
            installed: true,
            version: Some(version),
            authenticated: None,
            models: Vec::new(),
        };
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return ProviderStatus {
            account: Default::default(),
            installed: true,
            version: Some(version),
            authenticated: None,
            models: Vec::new(),
        };
    };
    let mut lines = BufReader::new(stdout).lines();

    let fetched = tokio::time::timeout(PROBE_TIMEOUT, async {
        let levels = rpc(
            &mut stdin,
            &mut lines,
            "p-1",
            json!({"id": "p-1", "type": "get_available_thinking_levels"}),
        )
        .await
        .ok()
        .and_then(|data| {
            data["levels"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
        })
        .unwrap_or_default();

        let models_data = rpc(
            &mut stdin,
            &mut lines,
            "p-2",
            json!({"id": "p-2", "type": "get_available_models"}),
        )
        .await
        .ok()?;
        let models = parse_models(&models_data, &levels);
        Some(models)
    })
    .await;

    drop(stdin);
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    let _ = child.kill().await;

    match fetched {
        Ok(Some(models)) => ProviderStatus {
            account: Default::default(),
            installed: true,
            version: Some(version),
            authenticated: Some(!models.is_empty()),
            models,
        },
        _ => ProviderStatus {
            account: Default::default(),
            installed: true,
            version: Some(version),
            authenticated: None,
            models: Vec::new(),
        },
    }
}

async fn rpc(
    stdin: &mut tokio::process::ChildStdin,
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    id: &str,
    payload: Value,
) -> Result<Value, String> {
    let mut bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.map_err(|e| e.to_string())?;
    stdin.flush().await.map_err(|e| e.to_string())?;
    loop {
        let line = lines
            .next_line()
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "pi RPC closed".to_owned())?;
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if answers(&frame, id, &payload) {
            if frame["success"] == true {
                return Ok(frame["data"].clone());
            }
            return Err(frame["error"]
                .as_str()
                .unwrap_or("pi RPC command failed")
                .to_owned());
        }
    }
}

fn answers(frame: &Value, id: &str, payload: &Value) -> bool {
    if frame["type"] != "response" {
        return false;
    }
    match frame["id"].as_str() {
        Some(frame_id) => frame_id == id,
        None => frame["command"] == payload["type"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_responses_by_id() {
        let payload = json!({"id": "p-2", "type": "get_available_models"});
        assert!(answers(
            &json!({"id": "p-2", "type": "response", "command": "get_available_models"}),
            "p-2",
            &payload
        ));
        assert!(!answers(
            &json!({"id": "p-1", "type": "response", "command": "get_available_models"}),
            "p-2",
            &payload
        ));
    }

    #[test]
    fn matches_unknown_command_errors_without_id_by_command() {
        let payload = json!({"id": "p-1", "type": "get_available_thinking_levels"});
        let frame = json!({
            "type": "response",
            "command": "get_available_thinking_levels",
            "success": false,
            "error": "Unknown command: get_available_thinking_levels"
        });
        assert!(answers(&frame, "p-1", &payload));
        assert!(!answers(
            &json!({"type": "response", "command": "get_state"}),
            "p-1",
            &payload
        ));
    }
}
