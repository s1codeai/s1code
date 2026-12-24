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

pub(crate) fn configure_group(command: &mut Command) {
    s1_provider::process::configure_background_group(command);
}

pub(crate) fn configure_no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        command.creation_flags(s1_protocol::platform::CREATE_NO_WINDOW);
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
        use s1_provider::process::{Termination, taskkill};

        if let Some(pid) = child.id()
            && let Err(error) = Command::from(taskkill(pid, Termination::Force))
                .status()
                .await
        {
            tracing::warn!(pid, %error, "failed to run taskkill");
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

fn macos_tailscale(path: Option<&str>) -> Command {
    let binary = crate::agent::path::find_executable(TAILSCALE, path)
        .unwrap_or_else(|| "/Applications/Tailscale.app/Contents/MacOS/Tailscale".into());
    let mut command = Command::new(binary);
    command.env("TAILSCALE_BE_CLI", "1");
    command
}

pub(crate) async fn run_bounded(
    program: &Path,
    args: &[&str],
    timeout: Duration,
    bytes: usize,
) -> Result<CommandOutput, ProcessError> {
    let mut command = if cfg!(target_os = "macos") && program == Path::new(TAILSCALE) {
        macos_tailscale(std::env::var("PATH").ok().as_deref())
    } else {
        Command::new(program)
    };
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

    #[test]
    fn finder_can_use_the_tailscale_app_without_a_cli_launcher_or_opening_its_gui() {
        let dir = tempfile::tempdir().unwrap();
        let search = dir.path().to_str();
        let bundled = macos_tailscale(search);
        assert_eq!(
            bundled.as_std().get_program(),
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale"
        );
        assert!(
            bundled.as_std().get_envs().any(|(key, value)| {
                key == "TAILSCALE_BE_CLI" && value.is_some_and(|v| v == "1")
            })
        );
        s1_provider::testing::install_script(dir.path(), TAILSCALE, "#!/bin/sh\nexit 1\n");
        assert_eq!(
            macos_tailscale(search).as_std().get_program(),
            dir.path().join(TAILSCALE)
        );
    }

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
