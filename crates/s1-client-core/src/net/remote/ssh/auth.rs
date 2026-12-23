use std::ffi::OsString;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::{oneshot, watch};

use super::*;

pub struct Prompt {
    pub id: String,
    pub destination: String,
    pub attempt: u8,
    answer: Mutex<Option<oneshot::Sender<Option<String>>>>,
}

static PROMPTS: LazyLock<watch::Sender<Option<Arc<Prompt>>>> =
    LazyLock::new(|| watch::channel(None).0);
static NEXT: AtomicU64 = AtomicU64::new(1);
static PRESENT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn prompts() -> watch::Receiver<Option<Arc<Prompt>>> {
    PROMPTS.subscribe()
}

pub fn answer(id: &str, value: Option<String>) {
    let prompt = PROMPTS.borrow().clone();
    if let Some(prompt) = prompt
        && prompt.id == id
        && let Some(sender) = prompt
            .answer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    {
        let _ = sender.send(value);
    }
}

struct Showing;
impl Drop for Showing {
    fn drop(&mut self) {
        PROMPTS.send_replace(None);
    }
}

async fn request(target: &Target, attempt: u8) -> Result<String, Error> {
    let _lock = PRESENT.lock().await;
    let (tx, rx) = oneshot::channel();
    let prompt = Prompt {
        id: NEXT.fetch_add(1, Ordering::Relaxed).to_string(),
        destination: target.to_string(),
        attempt,
        answer: Mutex::new(Some(tx)),
    };
    PROMPTS
        .send(Some(Arc::new(prompt)))
        .map_err(|_| Error::Authentication)?;
    let _showing = Showing;
    tokio::select! {
        reply = rx => reply.ok().flatten()
            .filter(|value| !value.is_empty() && !value.contains(['\r', '\n', '\0']))
            .ok_or(Error::Authentication),
        () = tokio::time::sleep(Duration::from_secs(180)) => Err(Error::Authentication),
        () = PROMPTS.closed() => Err(Error::Authentication),
    }
}

const HELPER: &str = r#"#!/bin/sh
[ "${SSH_ASKPASS_PROMPT:-}" != confirm ] || exit 1
[ -n "${S1_SSH_ANSWER:-}" ] || exit 1
printf '%s\n' "$S1_SSH_ANSWER"
"#;

pub(super) struct Login {
    _directory: tempfile::TempDir,
    helper: OsString,
    value: String,
}

impl Login {
    pub(super) fn new(value: String, native_windows: bool) -> Result<Self, Error> {
        let dir = tempfile::tempdir().map_err(|_| Error::Start)?;
        let path = dir.path().join("askpass.sh");
        let helper = if native_windows {
            let path = dir.path().join("askpass.ps1");
            std::fs::write(&path, "if ($env:SSH_ASKPASS_PROMPT -eq 'confirm') { exit 1 }; [Console]::WriteLine($env:S1_SSH_ANSWER)").map_err(|_| Error::Start)?;
            OsString::from(format!(
                r#""powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{}""#,
                path.display()
            ))
        } else {
            std::fs::write(&path, HELPER).map_err(|_| Error::Start)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| Error::Start)?;
            }
            path.into_os_string()
        };
        Ok(Self {
            _directory: dir,
            helper,
            value,
        })
    }

    pub(super) fn configure(&self, command: &mut Command) {
        command
            .args([
                "-o",
                "BatchMode=no",
                "-o",
                "NumberOfPasswordPrompts=1",
                "-o",
                "StrictHostKeyChecking=yes",
            ])
            .env("SSH_ASKPASS", &self.helper)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("S1_SSH_ANSWER", &self.value);
        if std::env::var_os("DISPLAY").is_none() {
            command.env("DISPLAY", "s1code");
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Resolved {
    pub(super) target: Target,
    pub(super) control: Option<String>,
}

impl Resolved {
    fn parse(target: &Target, text: &str) -> Self {
        let get = |name| {
            text.lines()
                .filter_map(|line| line.trim().split_once(' '))
                .find_map(|(key, value)| (key == name).then(|| value.trim()))
                .filter(|value| !value.is_empty())
        };
        Self {
            target: Target {
                host: get("hostname").unwrap_or(&target.host).to_owned(),
                user: target
                    .user
                    .clone()
                    .or_else(|| get("user").map(str::to_owned)),
                port: target
                    .port
                    .or_else(|| get("port").and_then(|port| port.parse().ok())),
            },
            control: get("controlpath")
                .filter(|path| *path != "none")
                .map(str::to_owned),
        }
    }
}

impl Ssh {
    pub(super) async fn resolve(&self, target: &Target) -> Result<Resolved, Error> {
        let mut cmd = self.command(target, &["-G"]);
        let result = tokio::time::timeout(COMMAND_TIMEOUT, cmd.stdin(Stdio::null()).output())
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|e| spawn_failure(&e))?;
        if !result.status.success() {
            return Err(explain(&String::from_utf8_lossy(&result.stderr)));
        }
        Ok(Resolved::parse(
            target,
            &String::from_utf8_lossy(&result.stdout),
        ))
    }

    async fn native_windows(&self) -> bool {
        cfg!(windows)
            && Command::new(&self.program)
                .arg("-V")
                .kill_on_drop(true)
                .output()
                .await
                .is_ok_and(|out| {
                    String::from_utf8_lossy(&out.stderr).contains("OpenSSH_for_Windows")
                })
    }

    pub(super) async fn authorized<T, F: Future<Output = Result<T, Error>> + Send>(
        &self,
        target: &Target,
        slot: &mut manager::Slot,
        operation: impl Fn(Self, Target) -> F,
    ) -> Result<T, Error> {
        for attempt in 0..=2 {
            let cmd = Self {
                login: slot.login.clone(),
                ..self.clone()
            };
            match operation(cmd, target.clone()).await {
                Err(Error::Authentication) => slot.login = None,
                result => return result,
            }
            if attempt == 2 {
                break;
            }
            let value = request(target, attempt + 1).await?;
            slot.login = Some(Arc::new(Login::new(value, self.native_windows().await)?));
        }
        Err(Error::Authentication)
    }
}
