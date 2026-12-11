pub(crate) mod capture;

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

#[cfg(unix)]
use nix::sys::signal::{Signal, killpg};
#[cfg(unix)]
use nix::unistd::Pid;
use tokio::process::{Child, Command};

use capture::{ExchangeError, Limits, exchange};

#[cfg(unix)]
pub(crate) const LOGINCTL: &str = "loginctl";
#[cfg(unix)]
pub(crate) const BUSCTL: &str = "busctl";
pub(crate) const HOSTNAMECTL: &str = "hostnamectl";
#[cfg(unix)]
pub(crate) const LAUNCHCTL: &str = "/bin/launchctl";
pub(crate) const SCUTIL: &str = "scutil";
pub(crate) const TAILSCALE: &str = "tailscale";
#[cfg(unix)]
pub(crate) const SYSTEMCTL: &str = "systemctl";
const OUTPUT_LIMIT: usize = 64 * 1024;

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) fn configure_group(command: &mut Command) {
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
}

pub(crate) fn configure_no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

pub(crate) async fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id().and_then(|pid| i32::try_from(pid).ok()) {
        let _ = killpg(Pid::from_raw(pid), Signal::SIGKILL);
        let _ = child.wait().await;
    }
    #[cfg(windows)]
    {
        if let Some(pid) = child.id() {
            let mut killer = Command::new("taskkill");
            killer
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            let _ = killer.status().await;
        }
        let _ = child.kill().await;
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProcessError {
    #[error("command is not installed")]
    NotInstalled,
    #[error("could not start command: {0}")]
    Spawn(io::Error),
    #[error(transparent)]
    Exchange(#[from] ExchangeError),
    #[error("command timed out after {0:?}")]
    Timeout(Duration),
    #[error("command exceeded its output limit")]
    OutputLimit,
    #[error("command was terminated by a signal")]
    Signalled,
    #[error("command returned invalid UTF-8: {0}")]
    Encoding(#[from] std::string::FromUtf8Error),
    #[error("command exited with status {code}: {stderr}")]
    Exit { code: i32, stderr: String },
}

#[derive(Debug)]
pub(crate) struct CommandOutput {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl CommandOutput {
    pub(crate) fn check(self) -> Result<String, ProcessError> {
        if self.code == 0 {
            Ok(self.stdout)
        } else {
            Err(ProcessError::Exit {
                code: self.code,
                stderr: self.stderr.trim().to_owned(),
            })
        }
    }
}

pub(crate) fn connector(program: &Path, token: &str, http2: bool) -> io::Result<Child> {
    let mut command = Command::new(program);
    if std::env::var_os("TUNNEL_POST_QUANTUM").is_none() {
        command.env("TUNNEL_POST_QUANTUM", "true");
    }
    command.args([
        "tunnel",
        "--no-autoupdate",
        "--loglevel",
        "info",
        "--output",
        "default",
        "--metrics",
        "127.0.0.1:0",
    ]);
    if http2 {
        command.args(["--protocol", "http2"]);
    }
    command
        .arg("run")
        .env("TUNNEL_TOKEN", token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_group(&mut command);
    command.spawn()
}

pub(crate) async fn run(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<CommandOutput, ProcessError> {
    run_bounded(program, args, timeout, OUTPUT_LIMIT).await
}

pub(crate) async fn run_bounded(
    program: &Path,
    args: &[&str],
    timeout: Duration,
    bytes: usize,
) -> Result<CommandOutput, ProcessError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_group(&mut command);
    let mut child = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ProcessError::NotInstalled,
        _ => ProcessError::Spawn(error),
    })?;
    let limits = Limits {
        bytes,
        marker: false,
        keep: None,
    };
    let (status, stdout, stderr) = match tokio::time::timeout(
        timeout,
        exchange(&mut child, None, limits, &mut (), &mut ()),
    )
    .await
    {
        Ok(output) => output?,
        Err(_) => {
            kill_group(&mut child).await;
            return Err(ProcessError::Timeout(timeout));
        }
    };
    if stdout.truncated || stderr.truncated {
        return Err(ProcessError::OutputLimit);
    }
    Ok(CommandOutput {
        code: status.code().ok_or(ProcessError::Signalled)?,
        stdout: String::from_utf8(stdout.bytes)?,
        stderr: String::from_utf8(stderr.bytes)?,
    })
}

#[cfg(unix)]
pub(crate) fn service_child(
    program: &Path,
    home: &Path,
    socket: &Path,
    bind: Option<std::net::SocketAddr>,
    context_variable: &str,
    context: &str,
    channel: std::os::unix::net::UnixStream,
) -> io::Result<Child> {
    let channel: std::os::fd::OwnedFd = channel.into();
    let mut command = Command::new(program);
    command
        .arg("--home")
        .arg(home)
        .arg("--socket")
        .arg(socket)
        .arg("serve");
    if let Some(bind) = bind {
        command.arg("--remote-bind").arg(bind.to_string());
    }
    command
        .env(context_variable, context)
        .stdin(Stdio::from(channel))
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[tokio::test]
    async fn dropping_a_tunnel_generation_stops_its_connector() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/connect/connector.sh");
        let mut child = connector(&fixture, "fixture", false).unwrap();
        let mut stderr = BufReader::new(child.stderr.take().unwrap()).lines();
        assert_eq!(
            stderr.next_line().await.unwrap().as_deref(),
            Some("started")
        );
        drop(child);
        assert!(
            tokio::time::timeout(Duration::from_secs(5), stderr.next_line())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
    }
}
