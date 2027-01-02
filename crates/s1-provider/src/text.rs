use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use crate::process::{agent_command, spawn_agent};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::shell_env::Env;

pub const TEXT_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone, Debug, PartialEq)]
pub struct TextRequest {
    pub program: String,
    pub env: Env,
    pub cwd: PathBuf,
    pub prompt: String,
    pub schema: Value,
    pub model: String,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Searched {
    pub value: Value,
    pub searches: Vec<String>,
    pub opened: Vec<String>,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{detail}")]
pub struct TextError {
    pub detail: String,
}

impl TextError {
    pub fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliOutput {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
    pub code: Option<i32>,
}

pub async fn run_cli(
    program: &str,
    args: &[String],
    request: &TextRequest,
    stdin: &str,
    cli: &str,
) -> Result<CliOutput, TextError> {
    let mut command = agent_command(program, &request.env);
    command
        .args(args)
        .env_clear()
        .envs(&request.env)
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = spawn_agent(&mut command).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            TextError::new(format!("Command not found: {cli}"))
        } else {
            TextError::new(format!("Failed to spawn {cli} CLI process: {err}"))
        }
    })?;
    let mut input = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let stdin = stdin.to_owned();
    let run = async move {
        let write = async {
            if let Some(mut pipe) = input.take() {
                let _ = pipe.write_all(stdin.as_bytes()).await;
            }
        };
        let read_out = async {
            let mut text = String::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_string(&mut text).await;
            }
            text
        };
        let read_err = async {
            let mut text = String::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_string(&mut text).await;
            }
            text
        };
        let ((), out, err) = tokio::join!(write, read_out, read_err);
        let status = child.wait().await;
        (out, err, status)
    };
    match tokio::time::timeout(TEXT_TIMEOUT, run).await {
        Ok((stdout, stderr, Ok(status))) => Ok(CliOutput {
            stdout,
            stderr,
            success: status.success(),
            code: status.code(),
        }),
        Ok((_, _, Err(err))) => Err(TextError::new(format!(
            "Failed to read {cli} CLI exit code: {err}"
        ))),
        Err(_) => Err(TextError::new(format!(
            "{} CLI request timed out.",
            capitalize(cli)
        ))),
    }
}

pub fn cli_failure(cli: &str, output: &CliOutput, reported: Option<String>) -> TextError {
    let stderr = output.stderr.trim();
    let detail = reported.unwrap_or_else(|| {
        if stderr.is_empty() {
            output.stdout.trim().to_owned()
        } else {
            stderr.to_owned()
        }
    });
    let cli = capitalize(cli);
    if detail.is_empty() {
        let code = output.code.unwrap_or(-1);
        TextError::new(format!("{cli} CLI command failed with code {code}."))
    } else {
        TextError::new(format!("{cli} CLI command failed: {detail}"))
    }
}

pub fn capitalize(cli: &str) -> String {
    let mut chars = cli.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
