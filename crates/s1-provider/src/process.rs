#[cfg(unix)]
use std::io::Write;
use std::io::{self, PipeWriter};
use std::time::Duration;

#[cfg(unix)]
use command_fds::{CommandFdExt, FdMapping};
#[cfg(unix)]
use nix::sys::signal::{Signal, killpg};
#[cfg(unix)]
use nix::unistd::Pid;
use tokio::process::{Child, Command};

#[cfg(unix)]
pub const OWNER_FD: i32 = 3;
#[cfg(unix)]
pub const GATE_FD: i32 = 4;

#[cfg(unix)]
pub struct Gate {
    ready: PipeWriter,
    owner: PipeWriter,
}

#[cfg(unix)]
pub fn watch_group(command: &mut Command) -> io::Result<Gate> {
    let (owner_read, owner) = io::pipe()?;
    let (ready_read, ready) = io::pipe()?;
    command.process_group(0);
    command
        .fd_mappings(vec![
            FdMapping {
                parent_fd: owner_read.into(),
                child_fd: OWNER_FD,
            },
            FdMapping {
                parent_fd: ready_read.into(),
                child_fd: GATE_FD,
            },
        ])
        .map_err(io::Error::other)?;
    Ok(Gate { ready, owner })
}

#[cfg(unix)]
impl Gate {
    pub fn release(mut self) -> io::Result<PipeWriter> {
        self.ready.write_all(b"ready\n")?;
        Ok(self.owner)
    }
}

#[cfg(unix)]
pub async fn stop_group(child: &mut Child, grace: Duration) {
    let Some(pid) = child.id() else {
        return;
    };
    let group = Pid::from_raw(pid as i32);
    let _ = killpg(group, Signal::SIGTERM);
    if tokio::time::timeout(grace, child.wait()).await.is_err() {
        let _ = killpg(group, Signal::SIGKILL);
        let _ = child.wait().await;
    }
}

#[derive(Clone, Copy)]
pub enum Termination {
    Graceful,
    Force,
}

#[cfg(unix)]
impl Termination {
    fn signal(self) -> Signal {
        match self {
            Self::Graceful => Signal::SIGTERM,
            Self::Force => Signal::SIGKILL,
        }
    }
}

#[cfg(unix)]
pub fn signal_process(pid: u32, termination: Termination) {
    let _ = nix::sys::signal::kill(Pid::from_raw(pid as i32), termination.signal());
}

#[cfg(unix)]
pub fn signal_group(pid: u32, termination: Termination) {
    let _ = killpg(Pid::from_raw(pid as i32), termination.signal());
}

#[cfg(unix)]
pub fn configure_background_group(command: &mut Command) {
    command.process_group(0);
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
pub fn configure_background_group(command: &mut Command) {
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(windows)]
pub struct Gate;

#[cfg(windows)]
pub fn watch_group(command: &mut Command) -> io::Result<Gate> {
    configure_background_group(command);
    Ok(Gate)
}

#[cfg(windows)]
impl Gate {
    pub fn release(self) -> io::Result<PipeWriter> {
        let (_, writer) = io::pipe()?;
        Ok(writer)
    }
}

#[cfg(windows)]
fn taskkill(pid: u32, termination: Termination) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(system_tool("taskkill.exe"));
    command
        .args(["/T", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Termination::Force = termination {
        command.arg("/F");
    }
    command
}

#[cfg(windows)]
pub fn signal_group(pid: u32, termination: Termination) {
    if let Err(error) = taskkill(pid, termination).status() {
        tracing::warn!(pid, %error, "failed to run taskkill");
    }
}

#[cfg(windows)]
pub async fn stop_group(child: &mut Child, grace: Duration) {
    let Some(pid) = child.id() else {
        return;
    };
    let waited = tokio::time::timeout(grace, async {
        let _ = Command::from(taskkill(pid, Termination::Graceful))
            .kill_on_drop(true)
            .status()
            .await;
        child.wait().await
    })
    .await;
    if matches!(waited, Ok(Ok(_))) || matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let killed = Command::from(taskkill(pid, Termination::Force))
        .status()
        .await;
    if !killed.is_ok_and(|status| status.success()) {
        let _ = child.start_kill();
    }
    let _ = child.wait().await;
}

#[cfg(windows)]
pub fn kill_tree_on_drop(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None))
        && let Some(pid) = child.id()
    {
        signal_group(pid, Termination::Force);
    }
}

#[cfg(windows)]
fn system_tool(name: &str) -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("System32")
        .join(name)
}

#[cfg(unix)]
pub fn agent_command(program: &str, _env: &crate::Env) -> Command {
    Command::new(program)
}

#[cfg(windows)]
pub fn agent_command(program: &str, env: &crate::Env) -> Command {
    let program = crate::expand_home(program, env);
    let path =
        crate::shell_env::resolve_executable(&program, env).unwrap_or_else(|| program.into());
    let mut command = if path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ps1"))
    {
        let mut shell = Command::new(system_tool(r"WindowsPowerShell\v1.0\powershell.exe"));
        shell.args(["-NoLogo", "-NoProfile", "-File"]).arg(path);
        shell
    } else {
        Command::new(path)
    };
    configure_background_group(&mut command);
    command
}

pub async fn kill_child(child: &mut Child) {
    #[cfg(unix)]
    let _ = child.kill().await;
    #[cfg(windows)]
    stop_group(child, Duration::ZERO).await;
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::shell_env::inherited;
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[tokio::test]
    async fn launches_a_cmd_shim_from_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("fixture.cmd");
        std::fs::write(&shim, "@echo off\r\necho %~1\r\n").unwrap();
        let mut env = inherited();
        env.insert("PATH".into(), dir.path().display().to_string());
        env.insert("PATHEXT".into(), ".CMD".into());
        let output = agent_command("fixture", &env)
            .envs(&env)
            .arg("argument with spaces")
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "argument with spaces"
        );
    }

    #[tokio::test]
    async fn stopping_a_shim_closes_the_output_held_by_its_descendant() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("fixture.cmd");
        std::fs::write(
            &shim,
            "@echo off\r\npowershell.exe -NoProfile -Command \"Write-Output ready; Wait-Event -Timeout 20\"\r\n",
        )
        .unwrap();
        let mut child = agent_command(shim.to_str().unwrap(), &inherited())
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await;
        stop_group(&mut child, Duration::ZERO).await;
        assert_eq!(ready.unwrap().unwrap().as_deref(), Some("ready"));
        assert!(
            tokio::time::timeout(Duration::from_secs(5), lines.next_line())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert!(child.id().is_none());
    }
}
