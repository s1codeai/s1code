use std::io;
use std::process::Stdio;

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};

use crate::driver::StartError;
use crate::process::{AgentChild, spawn_agent};

pub struct JsonLines<W, R> {
    writer: Option<W>,
    lines: Lines<R>,
}

pub type ChildLines = JsonLines<ChildStdin, BufReader<ChildStdout>>;

impl<W, R> JsonLines<W, R>
where
    W: AsyncWrite + Unpin,
    R: AsyncBufRead + Unpin,
{
    pub fn new(writer: W, reader: R) -> Self {
        Self {
            writer: Some(writer),
            lines: reader.lines(),
        }
    }

    pub async fn send(&mut self, value: &Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(value)?;
        bytes.push(b'\n');
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "writer closed"))?;
        writer.write_all(&bytes).await?;
        writer.flush().await
    }

    pub async fn next(&mut self) -> io::Result<Option<Value>> {
        while let Some(line) = self.lines.next_line().await? {
            if let Ok(value) = serde_json::from_str(&line) {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    pub async fn next_strict(&mut self) -> io::Result<Option<Value>> {
        match self.lines.next_line().await? {
            Some(line) => serde_json::from_str(&line)
                .map(Some)
                .map_err(io::Error::other),
            None => Ok(None),
        }
    }

    pub async fn close_writer(&mut self) {
        if let Some(mut writer) = self.writer.take() {
            let _ = writer.shutdown().await;
        }
    }
}

pub fn spawn_piped(command: &mut Command) -> io::Result<(AgentChild, ChildLines)> {
    command
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = spawn_agent(command)?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("missing stdio pipes"));
    };
    Ok((child, JsonLines::new(stdin, BufReader::new(stdout))))
}

pub struct ChildPipes {
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub stderr: ChildStderr,
}

pub fn take_pipes(child: &mut Child) -> io::Result<ChildPipes> {
    match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
        (Some(stdin), Some(stdout), Some(stderr)) => Ok(ChildPipes {
            stdin,
            stdout,
            stderr,
        }),
        _ => Err(io::Error::other("missing stdio pipes")),
    }
}

pub fn start_error(program: &str, error: io::Error) -> StartError {
    if error.kind() == io::ErrorKind::NotFound {
        StartError::NotInstalled(format!("{program} not found"))
    } else {
        StartError::Failed(error.to_string())
    }
}
