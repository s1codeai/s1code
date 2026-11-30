use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use s1_protocol::item::CommandOutput;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use crate::client::TerminalRequest;
use crate::jsonrpc::JsonRpcError;
use crate::output::{HeadTail, RollingWindow};
use crate::schema::CreateTerminalRequest;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    Output { terminal_id: String, chunk: String },
    Exited { terminal_id: String, exit: ExitInfo },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSnapshot {
    pub command: String,
    pub cwd: Option<String>,
    pub output: CommandOutput,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub running: bool,
}

struct Buffers {
    window: RollingWindow,
    capture: HeadTail,
}

struct Entry {
    command: String,
    cwd: Option<String>,
    pgid: Option<i32>,
    buffers: Mutex<Buffers>,
    exit: watch::Receiver<Option<ExitInfo>>,
}

#[derive(Clone)]
pub struct TerminalManager {
    entries: Arc<Mutex<HashMap<String, Arc<Entry>>>>,
    events: mpsc::UnboundedSender<TerminalEvent>,
    next: Arc<AtomicU64>,
}

impl TerminalManager {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<TerminalEvent>) {
        let (events, rx) = mpsc::unbounded_channel();
        let manager = Self {
            entries: Arc::default(),
            events,
            next: Arc::new(AtomicU64::new(1)),
        };
        (manager, rx)
    }

    pub fn create(
        &self,
        request: &CreateTerminalRequest,
        default_cwd: &Path,
    ) -> std::io::Result<String> {
        let cwd: PathBuf = request
            .cwd
            .clone()
            .unwrap_or_else(|| default_cwd.to_owned());
        let mut command = if request.args.is_empty() {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&request.command);
            c
        } else {
            let mut c = Command::new(&request.command);
            c.args(&request.args);
            c
        };
        command
            .current_dir(&cwd)
            .envs(
                request
                    .env
                    .iter()
                    .map(|e| (e.name.clone(), e.value.clone())),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.spawn()?;
        let id = format!("term_{}", self.next.fetch_add(1, Ordering::Relaxed));
        let limit = request.output_byte_limit.map(|l| l as usize);
        let (exit_tx, exit_rx) = watch::channel(None);
        let entry = Arc::new(Entry {
            command: display_command(&request.command, &request.args),
            cwd: Some(cwd.display().to_string()),
            pgid: child.id().map(|p| p as i32),
            buffers: Mutex::new(Buffers {
                window: RollingWindow::new(limit),
                capture: HeadTail::default(),
            }),
            exit: exit_rx,
        });
        self.lock().insert(id.clone(), entry.clone());

        let started = Instant::now();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let readers = [
            stdout.map(|s| self.spawn_reader(id.clone(), entry.clone(), s)),
            stderr.map(|s| self.spawn_reader(id.clone(), entry.clone(), s)),
        ];
        let events = self.events.clone();
        let terminal_id = id.clone();
        tokio::spawn(async move {
            let status = child.wait().await;
            for reader in readers.into_iter().flatten() {
                let _ = reader.await;
            }
            let exit = ExitInfo {
                exit_code: status.as_ref().ok().and_then(|s| s.code()),
                signal: status.as_ref().ok().and_then(signal_name),
                duration_ms: started.elapsed().as_millis() as u64,
            };
            let _ = exit_tx.send(Some(exit.clone()));
            let _ = events.send(TerminalEvent::Exited { terminal_id, exit });
        });
        Ok(id)
    }

    fn spawn_reader<R>(
        &self,
        id: String,
        entry: Arc<Entry>,
        mut reader: R,
    ) -> tokio::task::JoinHandle<()>
    where
        R: AsyncRead + Unpin + Send + 'static,
    {
        let events = self.events.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            loop {
                let n = match reader.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                {
                    let mut buffers = entry.buffers.lock().unwrap_or_else(|e| e.into_inner());
                    buffers.window.push(&buf[..n]);
                    buffers.capture.push(&buf[..n]);
                }
                let chunk = String::from_utf8_lossy(&buf[..n]).into_owned();
                let _ = events.send(TerminalEvent::Output {
                    terminal_id: id.clone(),
                    chunk,
                });
            }
        })
    }

    pub fn output(&self, id: &str) -> Option<Value> {
        let entry = self.get(id)?;
        let buffers = entry.buffers.lock().unwrap_or_else(|e| e.into_inner());
        let exit = entry.exit.borrow().clone();
        Some(json!({
            "output": buffers.window.text(),
            "truncated": buffers.window.truncated(),
            "exitStatus": exit.map(|e| exit_json(&e)),
        }))
    }

    pub async fn wait_for_exit(&self, id: &str) -> Option<Value> {
        let entry = self.get(id)?;
        let mut rx = entry.exit.clone();
        let exit = rx.wait_for(Option::is_some).await.ok()?.clone()?;
        Some(exit_json(&exit))
    }

    pub fn kill(&self, id: &str) -> bool {
        match self.get(id) {
            Some(entry) => {
                kill_group(&entry);
                true
            }
            None => false,
        }
    }

    pub fn release(&self, id: &str) -> bool {
        match self.lock().remove(id) {
            Some(entry) => {
                if entry.exit.borrow().is_none() {
                    kill_group(&entry);
                }
                true
            }
            None => false,
        }
    }

    pub fn kill_all(&self) {
        let entries: Vec<_> = self.lock().drain().map(|(_, e)| e).collect();
        for entry in entries {
            if entry.exit.borrow().is_none() {
                kill_group(&entry);
            }
        }
    }

    pub fn snapshot(&self, id: &str) -> Option<TerminalSnapshot> {
        let entry = self.get(id)?;
        let output = entry
            .buffers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capture
            .to_output();
        let exit = entry.exit.borrow().clone();
        Some(TerminalSnapshot {
            command: entry.command.clone(),
            cwd: entry.cwd.clone(),
            output,
            exit_code: exit.as_ref().and_then(|e| e.exit_code),
            duration_ms: exit.as_ref().map(|e| e.duration_ms),
            running: exit.is_none(),
        })
    }

    pub async fn handle(
        &self,
        request: TerminalRequest,
        default_cwd: &Path,
    ) -> Result<Value, JsonRpcError> {
        let missing = |id: &str| JsonRpcError::invalid_params(format!("unknown terminal {id}"));
        match request {
            TerminalRequest::Create(req) => self
                .create(&req, default_cwd)
                .map(|id| json!({ "terminalId": id }))
                .map_err(JsonRpcError::internal),
            TerminalRequest::Output(req) => {
                let id = req.terminal_id.0.as_ref();
                self.output(id).ok_or_else(|| missing(id))
            }
            TerminalRequest::WaitForExit(req) => {
                let id = req.terminal_id.0.as_ref();
                self.wait_for_exit(id).await.ok_or_else(|| missing(id))
            }
            TerminalRequest::Kill(req) => {
                let id = req.terminal_id.0.as_ref();
                self.kill(id).then(|| json!({})).ok_or_else(|| missing(id))
            }
            TerminalRequest::Release(req) => {
                let id = req.terminal_id.0.as_ref();
                self.release(id)
                    .then(|| json!({}))
                    .ok_or_else(|| missing(id))
            }
        }
    }

    fn get(&self, id: &str) -> Option<Arc<Entry>> {
        self.lock().get(id).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Entry>>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn exit_json(exit: &ExitInfo) -> Value {
    json!({ "exitCode": exit.exit_code, "signal": exit.signal })
}

#[cfg(unix)]
fn kill_group(entry: &Entry) {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    if let Some(pgid) = entry.pgid {
        let _ = killpg(Pid::from_raw(pgid), Signal::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_group(_entry: &Entry) {}

#[cfg(unix)]
fn signal_name(status: &std::process::ExitStatus) -> Option<String> {
    use std::os::unix::process::ExitStatusExt;
    status.signal().map(|s| {
        nix::sys::signal::Signal::try_from(s)
            .map(|sig| sig.as_str().to_owned())
            .unwrap_or_else(|_| s.to_string())
    })
}

#[cfg(not(unix))]
fn signal_name(_status: &std::process::ExitStatus) -> Option<String> {
    None
}

const SHELLS: &[&str] = &["sh", "bash", "zsh", "fish", "dash"];

pub fn display_command(command: &str, args: &[String]) -> String {
    let program = command.rsplit('/').next().unwrap_or(command);
    if SHELLS.contains(&program)
        && let [flag, script, ..] = args
        && flag.starts_with('-')
        && flag.contains('c')
    {
        return script.clone();
    }
    if args.is_empty() {
        return command.to_owned();
    }
    let mut parts = vec![command.to_owned()];
    parts.extend(args.iter().map(|a| {
        if a.is_empty()
            || a.chars()
                .any(|c| c.is_whitespace() || "'\"$`\\".contains(c))
        {
            format!("'{}'", a.replace('\'', "'\\''"))
        } else {
            a.clone()
        }
    }));
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn request(command: &str, args: &[&str]) -> CreateTerminalRequest {
        serde_json::from_value(json!({
            "sessionId": "s1",
            "command": command,
            "args": args,
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn runs_shell_line_and_captures_output() {
        let (manager, mut events) = TerminalManager::new();
        let dir = tempfile::tempdir().unwrap();
        let id = manager
            .create(
                &request("echo hello; echo oops 1>&2; exit 3", &[]),
                dir.path(),
            )
            .unwrap();
        let exit = manager.wait_for_exit(&id).await.unwrap();
        assert_eq!(exit["exitCode"], 3);
        let out = manager.output(&id).unwrap();
        let text = out["output"].as_str().unwrap();
        assert!(text.contains("hello") && text.contains("oops"));
        assert_eq!(out["truncated"], false);
        let snap = manager.snapshot(&id).unwrap();
        assert_eq!(snap.exit_code, Some(3));
        assert!(!snap.running);
        assert_eq!(snap.command, "echo hello; echo oops 1>&2; exit 3");
        let mut saw_exit = false;
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(2), events.recv()).await {
            if matches!(ev, TerminalEvent::Exited { .. }) {
                saw_exit = true;
                break;
            }
        }
        assert!(saw_exit);
    }

    #[tokio::test]
    async fn respects_output_byte_limit() {
        let (manager, _events) = TerminalManager::new();
        let dir = tempfile::tempdir().unwrap();
        let mut req = request("printf 0123456789", &[]);
        req.output_byte_limit = Some(4);
        let id = manager.create(&req, dir.path()).unwrap();
        manager.wait_for_exit(&id).await.unwrap();
        let out = manager.output(&id).unwrap();
        assert_eq!(out["output"], "6789");
        assert_eq!(out["truncated"], true);
    }

    #[tokio::test]
    async fn kill_stops_the_whole_process_group() {
        let (manager, _events) = TerminalManager::new();
        let dir = tempfile::tempdir().unwrap();
        let id = manager
            .create(&request("sh", &["-c", "sleep 30 & sleep 30"]), dir.path())
            .unwrap();
        assert_eq!(
            manager.snapshot(&id).unwrap().command,
            "sleep 30 & sleep 30"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(manager.kill(&id));
        let exit = tokio::time::timeout(Duration::from_secs(5), manager.wait_for_exit(&id))
            .await
            .expect("process group should die")
            .unwrap();
        assert_eq!(exit["signal"], "SIGKILL");
        assert!(manager.release(&id));
        assert!(manager.output(&id).is_none());
    }

    #[test]
    fn display_command_unwraps_shell_and_quotes_args() {
        assert_eq!(
            display_command("bash", &["-lc".into(), "cargo test".into()]),
            "cargo test"
        );
        assert_eq!(
            display_command("git", &["commit".into(), "-m".into(), "a b".into()]),
            "git commit -m 'a b'"
        );
        assert_eq!(display_command("ls", &[]), "ls");
    }
}
