use std::io::{self, PipeWriter};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(unix)]
use nix::sys::signal::Signal;
use s1_provider::Env;
#[cfg(windows)]
use s1_provider::process::agent_command;
use s1_provider::process::{Termination, signal_group as signal_tree, watch_group};
use s1_provider::stdio::{ChildPipes, take_pipes};
use tokio::process::Child;
#[cfg(unix)]
use tokio::process::Command;

#[cfg(unix)]
pub const WRAPPER_ARGV0: &str = "s1-claude";

pub const STDERR_TAIL_LENGTH: usize = 2048;

pub const CLOSE_TERM_DELAY: Duration = Duration::from_millis(2000);

pub const CLOSE_KILL_DELAY: Duration = Duration::from_millis(5000);

#[cfg(unix)]
pub const GROUP_WATCH_SCRIPT: &str = concat!(
    "read -r _ <&4 || exit 1\n",
    "exec 4<&-\n",
    "{ trap '' TERM; read -r _ <&3; kill -TERM 0; sleep 5; kill -KILL 0; } </dev/null >/dev/null 2>&1 &\n",
    "cd -P -- \"$1\" || exit 125\n",
    "shift\n",
    "command -v -- \"$1\" >/dev/null || exit 127\n",
    "exec \"$@\" 3<&-",
);

#[cfg(unix)]
pub fn wrapper_cwd(cwd: &Path) -> String {
    let text = cwd.display().to_string();
    if text.starts_with('/') {
        text
    } else {
        format!("./{text}")
    }
}

#[cfg(unix)]
pub fn wrapper_args(cwd: &Path, program: &str, args: &[String]) -> Vec<String> {
    let mut argv = vec![
        "-c".to_owned(),
        GROUP_WATCH_SCRIPT.to_owned(),
        WRAPPER_ARGV0.to_owned(),
        wrapper_cwd(cwd),
        program.to_owned(),
    ];
    argv.extend(args.iter().cloned());
    argv
}

pub struct Spawned {
    pub child: Child,
    pub pid: i32,
    pub pipes: ChildPipes,
    pub watch: PipeWriter,
}

pub fn spawn_group(cwd: &Path, program: &str, args: &[String], env: &Env) -> io::Result<Spawned> {
    #[cfg(unix)]
    let mut command = {
        let mut command = Command::new("/bin/sh");
        command.args(wrapper_args(cwd, program, args));
        command
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = agent_command(program, env);
        command.current_dir(cwd).args(args);
        command
    };
    command
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(cfg!(windows));
    let gate = watch_group(&mut command)?;
    let mut child = command.spawn()?;
    drop(command);
    let pid = child.id().map(|id| id as i32).unwrap_or_default();
    let opened = gate
        .release()
        .and_then(|watch| Ok((watch, take_pipes(&mut child)?)));
    match opened {
        Ok((watch, pipes)) => Ok(Spawned {
            child,
            pid,
            pipes,
            watch,
        }),
        Err(error) => {
            let _ = child.start_kill();
            Err(error)
        }
    }
}

pub fn signal_process(pid: i32, exited: &AtomicBool, termination: Termination) {
    if pid > 1 && !exited.load(Ordering::SeqCst) {
        #[cfg(unix)]
        s1_provider::process::signal_process(pid as u32, termination);
        #[cfg(windows)]
        signal_tree(pid as u32, termination);
    }
}

pub fn kill_group(pid: i32) {
    if pid > 1 {
        signal_tree(pid as u32, Termination::Force);
    }
}

pub fn schedule_close_escalation(pid: i32, exited: Arc<AtomicBool>) {
    tokio::spawn(async move {
        tokio::time::sleep(CLOSE_TERM_DELAY).await;
        if exited.load(Ordering::SeqCst) {
            return;
        }
        signal_process(pid, &exited, Termination::Graceful);
        tokio::time::sleep(CLOSE_KILL_DELAY).await;
        signal_process(pid, &exited, Termination::Force);
    });
}

pub fn push_tail(tail: &mut String, text: &str) {
    tail.push_str(text);
    let count = tail.chars().count();
    if count > STDERR_TAIL_LENGTH {
        let skip = count - STDERR_TAIL_LENGTH;
        let start = tail
            .char_indices()
            .nth(skip)
            .map(|(i, _)| i)
            .unwrap_or(tail.len());
        tail.drain(..start);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ExitInfo {
    pub fn from_status(status: Option<std::process::ExitStatus>) -> Self {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        match status {
            Some(status) => Self {
                code: status.code(),
                #[cfg(unix)]
                signal: status.signal(),
                #[cfg(windows)]
                signal: None,
            },
            None => Self {
                code: None,
                signal: None,
            },
        }
    }

    pub fn describe(&self, stderr_tail: &str) -> String {
        let tail = stderr_tail.trim();
        let suffix = if tail.is_empty() {
            String::new()
        } else {
            format!(". stderr: {tail}")
        };
        match (self.code, self.signal) {
            (Some(code), _) if code != 0 => {
                format!("Claude Code process exited with code {code}{suffix}")
            }
            (_, Some(signal)) => {
                #[cfg(unix)]
                let name = Signal::try_from(signal)
                    .map(|s| s.as_str().to_owned())
                    .unwrap_or_else(|_| signal.to_string());
                #[cfg(windows)]
                let name = signal.to_string();
                format!("Claude Code process terminated by signal {name}{suffix}")
            }
            _ => format!("Claude Code process exited{suffix}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn wrapper_argv_matches_t3_layout() {
        let argv = wrapper_args(Path::new("/work/repo"), "claude", &["--verbose".to_owned()]);
        assert_eq!(
            argv,
            vec![
                "-c",
                GROUP_WATCH_SCRIPT,
                "s1-claude",
                "/work/repo",
                "claude",
                "--verbose"
            ]
        );
        assert_eq!(wrapper_cwd(Path::new("rel/dir")), "./rel/dir");
        assert_eq!(
            GROUP_WATCH_SCRIPT,
            "read -r _ <&4 || exit 1\nexec 4<&-\n{ trap '' TERM; read -r _ <&3; kill -TERM 0; sleep 5; kill -KILL 0; } </dev/null >/dev/null 2>&1 &\ncd -P -- \"$1\" || exit 125\nshift\ncommand -v -- \"$1\" >/dev/null || exit 127\nexec \"$@\" 3<&-"
        );
    }

    #[test]
    fn tail_and_exit_text() {
        let mut tail = String::new();
        push_tail(&mut tail, &"a".repeat(3000));
        push_tail(&mut tail, "end");
        assert_eq!(tail.chars().count(), STDERR_TAIL_LENGTH);
        assert!(tail.ends_with("end"));
        let exit = ExitInfo {
            code: Some(1),
            signal: None,
        };
        assert_eq!(
            exit.describe(" boom \n"),
            "Claude Code process exited with code 1. stderr: boom"
        );
        #[cfg(unix)]
        let killed = ExitInfo {
            code: None,
            signal: Some(9),
        };
        #[cfg(unix)]
        assert_eq!(
            killed.describe(""),
            "Claude Code process terminated by signal SIGKILL"
        );
    }
}
