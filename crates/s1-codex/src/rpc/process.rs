use std::io;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_provider::expand_home;
use s1_provider::output::Utf8Carry;
#[cfg(windows)]
use s1_provider::process::stop_group;
use s1_provider::process::{AgentChild, agent_command, configure_background_group};
#[cfg(unix)]
use s1_provider::process::{Termination, signal_group};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
#[cfg(windows)]
use tokio::sync::oneshot;
use tokio::sync::{mpsc, watch};

use super::exit::exit_message;
use super::{
    AppServer, EXIT_STATUS_GRACE, FORCE_KILL_AFTER, INPUT_STREAM_ENDED, MAX_INCOMING_MESSAGE_BYTES,
    STDERR_TAIL_MAX_BYTES, Trigger,
};
use crate::wire;

pub fn spawn_command(program: &str, args: &[&str], env: &s1_provider::Env) -> Command {
    let mut command = agent_command(&expand_home(program, env), env);
    configure_background_group(&mut command);
    command
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

pub fn app_server_env(env: &s1_provider::Env) -> s1_provider::Env {
    let mut env = env.clone();
    env.entry(wire::ORIGINATOR_ENV.to_owned())
        .or_insert_with(|| wire::CLIENT_NAME.to_owned());
    env
}

pub(super) async fn wait_child(
    mut child: AgentChild,
    #[cfg(unix)] pid: Option<u32>,
    #[cfg(windows)] stop: oneshot::Receiver<()>,
    exit: watch::Sender<Option<ExitStatus>>,
) {
    #[cfg(unix)]
    let status = child.wait().await;
    #[cfg(windows)]
    let status = tokio::select! {
        status = child.wait() => status,
        _ = stop => {
            stop_group(&mut child, FORCE_KILL_AFTER).await;
            child.wait().await
        }
    };
    if let Ok(status) = status {
        #[cfg(unix)]
        if status.code().is_some_and(|code| code != 0)
            && let Some(pid) = pid
        {
            signal_group(pid, Termination::Graceful);
        }
        let _ = exit.send(Some(status));
    }
}

pub(super) async fn drain_stderr(
    mut stderr: ChildStderr,
    tail: Arc<Mutex<String>>,
    drained: watch::Sender<bool>,
) {
    let mut buf = vec![0u8; 4096];
    let mut carry = Utf8Carry::default();
    loop {
        match stderr.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let text = carry.push(&buf[..n]);
                if let Ok(mut tail) = tail.lock() {
                    append_tail(&mut tail, &text);
                }
            }
        }
    }
    let _ = drained.send(true);
}

pub fn append_tail(tail: &mut String, chunk: &str) {
    tail.push_str(chunk);
    if tail.len() > STDERR_TAIL_MAX_BYTES {
        let mut cut = tail.len() - STDERR_TAIL_MAX_BYTES;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
    }
}

pub(super) async fn write_lines(
    mut stdin: ChildStdin,
    mut lines: mpsc::UnboundedReceiver<String>,
    trigger: mpsc::UnboundedSender<Trigger>,
) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            let _ = trigger.send(Trigger::Ended);
            return;
        }
    }
}

pub async fn read_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
    max: usize,
) -> io::Result<bool> {
    line.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(!line.is_empty());
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            if line.len() + pos > max {
                return Err(io::Error::other(format!(
                    "Incoming message exceeded {max} bytes."
                )));
            }
            line.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            return Ok(true);
        }
        let len = available.len();
        if line.len() + len > max {
            return Err(io::Error::other(format!(
                "Incoming message exceeded {max} bytes."
            )));
        }
        line.extend_from_slice(available);
        reader.consume(len);
    }
}

pub fn decode_line(raw: &[u8]) -> Option<Result<Value, String>> {
    let text = String::from_utf8_lossy(raw);
    let text = text.strip_suffix('\r').unwrap_or(&text);
    if text.trim().is_empty() {
        return None;
    }
    Some(
        serde_json::from_str(text)
            .map_err(|e| format!("Codex App Server sent a line that is not JSON: {e}")),
    )
}

pub(super) async fn read_lines(
    server: std::sync::Weak<AppServer>,
    stdout: ChildStdout,
    trigger: mpsc::UnboundedSender<Trigger>,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        match read_line(&mut reader, &mut line, MAX_INCOMING_MESSAGE_BYTES).await {
            Ok(true) => {}
            Ok(false) => {
                let _ = trigger.send(Trigger::Ended);
                return;
            }
            Err(error) => {
                let _ = trigger.send(Trigger::Failed(error.to_string()));
                return;
            }
        }
        let Some(decoded) = decode_line(&line) else {
            continue;
        };
        let Some(server) = server.upgrade() else {
            return;
        };
        let routed = decoded.and_then(|message| server.dispatch(message));
        if let Err(detail) = routed {
            let _ = trigger.send(Trigger::Failed(detail));
            return;
        }
    }
}

pub(super) async fn supervise(
    server: std::sync::Weak<AppServer>,
    mut trigger: mpsc::UnboundedReceiver<Trigger>,
    mut exit: watch::Receiver<Option<ExitStatus>>,
    mut drained: watch::Receiver<bool>,
    terminated: watch::Sender<Option<String>>,
    #[cfg(windows)] stop: oneshot::Sender<()>,
) {
    let first = trigger.recv().await.unwrap_or(Trigger::Ended);
    #[cfg(unix)]
    let pid = server.upgrade().and_then(|s| s.pid());
    let detail = match first {
        Trigger::Retire(detail) | Trigger::Failed(detail) => detail,
        Trigger::Ended => {
            let status = wait_exit(&mut exit, EXIT_STATUS_GRACE).await;
            let _ = tokio::time::timeout(EXIT_STATUS_GRACE, drained.wait_for(|done| *done)).await;
            let tail = server
                .upgrade()
                .map(|s| s.stderr_tail())
                .unwrap_or_default();
            match status {
                Some(status) => exit_message(status.code(), &tail),
                None => INPUT_STREAM_ENDED.to_owned(),
            }
        }
    };
    if let Some(server) = server.upgrade() {
        server.terminate(detail.clone());
    }
    let _ = terminated.send(Some(detail));
    #[cfg(unix)]
    if let Some(pid) = pid {
        kill_group(pid, &mut exit).await;
    }
    #[cfg(windows)]
    let _ = stop.send(());
}

pub(super) async fn wait_exit(
    exit: &mut watch::Receiver<Option<ExitStatus>>,
    within: Duration,
) -> Option<ExitStatus> {
    let exited = tokio::time::timeout(within, exit.wait_for(Option::is_some)).await;
    exited.ok()?.ok().and_then(|status| *status)
}

#[cfg(unix)]
pub async fn kill_group(pid: u32, exit: &mut watch::Receiver<Option<ExitStatus>>) {
    signal_group(pid, Termination::Graceful);
    if wait_exit(exit, FORCE_KILL_AFTER).await.is_none() {
        signal_group(pid, Termination::Force);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn lines_are_split_and_bounded() {
        let data: &[u8] = b"{\"a\":1}\r\n\n{\"b\":2}";
        let mut reader = BufReader::new(data);
        let mut line = Vec::new();
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), Some(Ok(json!({ "a": 1 }))));
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), None);
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), Some(Ok(json!({ "b": 2 }))));
        assert!(!read_line(&mut reader, &mut line, 1024).await.unwrap());
        let big: &[u8] = b"0123456789\n";
        let mut reader = BufReader::new(big);
        assert!(read_line(&mut reader, &mut line, 4).await.is_err());
    }

    #[test]
    fn stderr_tail_keeps_last_bytes_on_char_boundary() {
        let mut tail = String::new();
        append_tail(&mut tail, &"x".repeat(STDERR_TAIL_MAX_BYTES));
        append_tail(&mut tail, "中文");
        assert!(tail.len() <= STDERR_TAIL_MAX_BYTES);
        assert!(tail.ends_with("中文"));
    }

    #[test]
    fn app_server_env_sets_originator() {
        let mut env = s1_provider::Env::new();
        env.insert("HOME".into(), "/Users/me".into());
        let merged = app_server_env(&env);
        assert_eq!(merged[wire::ORIGINATOR_ENV], "s1code");
        env.insert(wire::ORIGINATOR_ENV.into(), "mine".into());
        assert_eq!(app_server_env(&env)[wire::ORIGINATOR_ENV], "mine");
        assert!(!app_server_env(&env).contains_key("CODEX_HOME"));
    }
}
