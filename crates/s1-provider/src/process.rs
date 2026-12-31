#[cfg(any(unix, test))]
use std::io;
#[cfg(unix)]
use std::io::PipeWriter;
#[cfg(unix)]
use std::io::Write;
use std::time::Duration;

#[cfg(unix)]
use command_fds::{CommandFdExt, FdMapping};
#[cfg(unix)]
use nix::sys::signal::{Signal, killpg};
#[cfg(unix)]
use nix::unistd::Pid;
#[cfg(unix)]
use tokio::process::Child;
use tokio::process::Command;

#[cfg(unix)]
pub const OWNER_FD: i32 = 3;
#[cfg(unix)]
pub const GATE_FD: i32 = 4;

#[cfg(unix)]
struct Gate {
    ready: PipeWriter,
    owner: PipeWriter,
}

#[cfg(unix)]
fn watch_group(command: &mut Command) -> io::Result<Gate> {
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
    fn release(mut self) -> io::Result<PipeWriter> {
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
pub fn configure_background_group(command: &mut Command) {
    command.creation_flags(s1_protocol::platform::BACKGROUND_PROCESS_FLAGS);
}

#[cfg(unix)]
pub type AgentChild = Child;
#[cfg(unix)]
pub type GroupWatch = PipeWriter;

#[cfg(unix)]
pub fn spawn_agent(command: &mut Command) -> io::Result<AgentChild> {
    command.spawn()
}

#[cfg(unix)]
pub fn spawn_watched(command: &mut Command) -> io::Result<(AgentChild, GroupWatch)> {
    let gate = watch_group(command)?;
    let mut child = command.spawn()?;
    match gate.release() {
        Ok(watch) => Ok((child, watch)),
        Err(error) => {
            let _ = child.start_kill();
            Err(error)
        }
    }
}

#[cfg(windows)]
mod windows_job;

#[cfg(windows)]
pub fn taskkill(pid: u32, termination: Termination) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(system_tool("taskkill.exe"));
    command
        .args(["/T", "/PID", &pid.to_string()])
        .creation_flags(s1_protocol::platform::CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Termination::Force = termination {
        command.arg("/F");
    }
    command
}

#[cfg(windows)]
pub use windows_job::{AgentChild, GroupWatch, spawn_agent, spawn_watched, stop_group};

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

pub async fn kill_child(child: &mut AgentChild) {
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
    use tokio::io::{AsyncBufReadExt, BufReader, Lines};
    use tokio::process::ChildStdout;

    const JOB_ARGS: [&str; 3] = ["--exact", "process::tests::job_fixture", "--nocapture"];
    const WORKER_READY: &str = "descendant ready";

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

    #[test]
    fn job_fixture() {
        use std::io::Write;
        match std::env::var("S1_JOB_FIXTURE").as_deref() {
            Ok("leader") => {
                let mut worker = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(JOB_ARGS)
                    .env("S1_JOB_FIXTURE", "worker")
                    .spawn()
                    .unwrap();
                let _ = worker.try_wait().unwrap();
            }
            Ok("worker") => {
                let mut output = io::stdout().lock();
                writeln!(output, "{WORKER_READY}").unwrap();
                output.flush().unwrap();
                std::sync::Barrier::new(2).wait();
            }
            _ => {}
        }
    }

    async fn descendant_output(child: &mut AgentChild) -> Lines<BufReader<ChildStdout>> {
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.ends_with(WORKER_READY) {
                    return lines;
                }
            }
            panic!("fixture exited before its descendant was ready");
        })
        .await
        .expect("timed out waiting for the descendant to hold stdout")
    }

    #[tokio::test]
    async fn dropping_the_watch_closes_output_held_by_an_orphaned_descendant() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(JOB_ARGS)
            .env("S1_JOB_FIXTURE", "leader")
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let (mut child, watch) = spawn_watched(&mut command).unwrap();
        let mut lines = descendant_output(&mut child).await;
        assert!(
            tokio::time::timeout(Duration::from_secs(5), child.wait_for_leader())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        drop(watch);
        tokio::time::timeout(Duration::from_secs(5), async {
            while lines.next_line().await.unwrap().is_some() {}
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn stopping_a_shim_closes_the_output_held_by_its_descendant() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("fixture.cmd");
        std::fs::write(&shim, "@echo off\r\n\"%S1_JOB_EXE%\" %*\r\n").unwrap();
        let mut command = agent_command(shim.to_str().unwrap(), &inherited());
        command
            .args(JOB_ARGS)
            .env("S1_JOB_EXE", std::env::current_exe().unwrap())
            .env("S1_JOB_FIXTURE", "worker")
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let mut child = spawn_agent(&mut command).unwrap();
        let mut lines = descendant_output(&mut child).await;
        stop_group(&mut child, Duration::ZERO).await;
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
