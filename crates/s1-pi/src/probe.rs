use std::io;
use std::process::Stdio;
use std::time::Duration;

use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::normalize::parse_models;

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);

pub async fn probe(command: LaunchCommand) -> ProviderStatus {
    let Some(version) = cli_version(&command).await else {
        return ProviderStatus::default();
    };
    let fetched = tokio::time::timeout(PROBE_TIMEOUT, async {
        let inventory = inventory(&command, &version, false).await;
        if inventory.as_ref().is_err_and(|error| {
            matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe
            )
        }) && !command
            .args
            .iter()
            .any(|arg| matches!(arg.as_str(), "--approve" | "-a" | "--no-approve" | "-na"))
        {
            return self::inventory(&command, &version, true).await;
        }
        inventory
    })
    .await;

    let mut status = ProviderStatus {
        installed: true,
        version: Some(version),
        ..ProviderStatus::default()
    };
    if let Ok(Ok(models)) = fetched {
        status.authenticated = Some(!models.is_empty());
        status.models = models;
        status.account = ProviderAccount {
            kind: Some("pi".into()),
            ..ProviderAccount::default()
        };
    }
    status
}

pub(crate) fn is_legacy(version: &str) -> bool {
    let mut numbers = version.trim_start_matches('v').split('.');
    matches!(numbers.next(), Some("0"))
        && numbers
            .next()
            .and_then(|minor| minor.parse::<u64>().ok())
            .is_some_and(|minor| minor < 99)
}

async fn inventory(
    command: &LaunchCommand,
    version: &str,
    decline_trust: bool,
) -> io::Result<Vec<s1_protocol::model::ModelInfo>> {
    let mut cmd = Command::new(&command.program);
    let args = crate::launch::args(&command.args, true).map_err(io::Error::other)?;
    cmd.args(["--mode", "rpc", "--no-session"])
        .args(args)
        .args(["--offline", "--no-extensions"]);
    if !is_legacy(version) {
        cmd.arg("--no-mcp");
    }
    if decline_trust {
        cmd.arg("--no-approve");
    }
    let mut child = cmd
        .env_clear()
        .envs(&command.env)
        .env("PI_OFFLINE", "1")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Missing pi stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing pi stdout"))?;
    let mut lines = BufReader::new(stdout).lines();

    let state = rpc(&mut stdin, &mut lines, "p-state", "get_state").await?;
    let models = rpc(&mut stdin, &mut lines, "p-models", "get_available_models").await?;
    drop(stdin);
    let _ = child.kill().await;
    parse_models(&models, &state).ok_or_else(|| io::Error::other("Invalid pi model inventory"))
}

pub(crate) async fn rpc(
    stdin: &mut tokio::process::ChildStdin,
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    id: &str,
    command: &str,
) -> io::Result<Value> {
    let mut bytes = serde_json::to_vec(&json!({"id": id, "type": command}))?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await?;
    stdin.flush().await?;
    loop {
        let line = lines
            .next_line()
            .await?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "pi RPC closed"))?;
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if answers(&frame, id, command) {
            return if frame["success"] == true {
                Ok(frame["data"].clone())
            } else {
                Err(io::Error::other("pi inventory request failed"))
            };
        }
    }
}

pub(crate) fn answers(frame: &Value, id: &str, command: &str) -> bool {
    frame["type"] == "response"
        && match frame["id"].as_str() {
            Some(frame_id) => frame_id == id,
            None => frame["command"] == command,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_responses_by_id() {
        let command = "get_available_models";
        let frame = json!({"id": "p-2", "type": "response", "command": command});
        assert!(answers(&frame, "p-2", command));
        assert!(!answers(&frame, "p-1", command));
    }

    #[test]
    fn matches_recorded_legacy_error_without_id_by_command() {
        let record: Value = serde_json::from_str(
            include_str!("../tests/fixtures/command-0.73.1.jsonl")
                .lines()
                .last()
                .unwrap(),
        )
        .unwrap();
        assert!(answers(
            &record["receive"],
            "levels-4",
            "get_available_thinking_levels"
        ));
        assert!(!answers(&record["receive"], "p-state", "get_state"));
    }
}
