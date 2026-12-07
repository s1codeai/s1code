use std::io::{self, PipeWriter, Write};
use std::time::Duration;

use command_fds::{CommandFdExt, FdMapping};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use tokio::process::{Child, Command};

pub const OWNER_FD: i32 = 3;
pub const GATE_FD: i32 = 4;

pub struct Gate {
    ready: PipeWriter,
    owner: PipeWriter,
}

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

impl Gate {
    pub fn release(mut self) -> io::Result<PipeWriter> {
        self.ready.write_all(b"ready\n")?;
        Ok(self.owner)
    }
}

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
