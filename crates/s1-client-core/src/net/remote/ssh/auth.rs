use std::ffi::OsString;
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::{oneshot, watch};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Password { attempt: u8 },
    Identity { fingerprint: String, changed: bool },
}

pub struct Answer {
    pub value: String,
    pub keep: bool,
}

pub struct Prompt {
    pub id: String,
    pub destination: String,
    pub question: Question,
    pub adding: bool,
    answer: Mutex<Option<oneshot::Sender<Option<Answer>>>>,
}

static PROMPTS: LazyLock<watch::Sender<Option<Arc<Prompt>>>> =
    LazyLock::new(|| watch::channel(None).0);
static NEXT: AtomicU64 = AtomicU64::new(1);
static PRESENT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn prompts() -> watch::Receiver<Option<Arc<Prompt>>> {
    PROMPTS.subscribe()
}

pub fn answer(id: &str, value: Option<Answer>) {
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

async fn request(target: &Target, adding: bool, question: Question) -> Option<Answer> {
    let _lock = PRESENT.lock().await;
    let (tx, rx) = oneshot::channel();
    let prompt = Prompt {
        id: NEXT.fetch_add(1, Ordering::Relaxed).to_string(),
        destination: target.to_string(),
        question,
        adding,
        answer: Mutex::new(Some(tx)),
    };
    PROMPTS.send(Some(Arc::new(prompt))).ok()?;
    let _showing = Showing;
    tokio::select! {
        reply = rx => reply.ok().flatten(),
        () = tokio::time::sleep(Duration::from_secs(180)) => None,
        () = PROMPTS.closed() => None,
    }
}

const HELPER: &str = r#"#!/bin/sh
case "${1:-}" in
  *yes/no*)
    [ -z "${S1_SSH_QUESTION:-}" ] || printf '%s' "$1" >"$S1_SSH_QUESTION"
    [ -n "${S1_SSH_HOST:-}" ] || exit 1
    printf '%s\n' "$S1_SSH_HOST"
    exit 0
    ;;
  *"'yes'"*) exit 1 ;;
esac
[ "${SSH_ASKPASS_PROMPT:-}" != confirm ] || exit 1
[ -n "${S1_SSH_ANSWER:-}" ] || exit 1
printf '%s\n' "$S1_SSH_ANSWER"
"#;
const WINDOWS_HELPER: &str = r#"$question = [string]$args[0]
if ($question -like '*yes/no*') {
  if ($env:S1_SSH_QUESTION) { [IO.File]::WriteAllText($env:S1_SSH_QUESTION, $question) }
  if (!$env:S1_SSH_HOST) { exit 1 }
  [Console]::WriteLine($env:S1_SSH_HOST)
  exit 0
}
if ($question -like "*'yes'*" -or $env:SSH_ASKPASS_PROMPT -eq 'confirm' -or !$env:S1_SSH_ANSWER) { exit 1 }
[Console]::WriteLine($env:S1_SSH_ANSWER)
"#;

pub(super) struct Login {
    directory: tempfile::TempDir,
    helper: OsString,
    password: Option<String>,
    trusted: Option<String>,
}

impl Login {
    pub(super) fn new(
        password: Option<String>,
        trusted: Option<String>,
        native_windows: bool,
    ) -> Result<Self, Error> {
        let directory = tempfile::tempdir().map_err(|_| Error::Start)?;
        let path = directory.path().join("askpass.sh");
        let helper = if native_windows {
            let path = directory.path().join("askpass.ps1");
            std::fs::write(&path, WINDOWS_HELPER).map_err(|_| Error::Start)?;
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
            directory,
            helper,
            password,
            trusted,
        })
    }

    fn question(&self) -> PathBuf {
        self.directory.path().join("question")
    }

    fn unknown_hosts(&self) -> String {
        self.directory.path().join("none").display().to_string()
    }

    pub(super) fn configure(&self, command: &mut Command) {
        let checking = if self.trusted.is_some() { "ask" } else { "yes" };
        self.answer_with(command, checking);
    }

    fn answer_with(&self, command: &mut Command, checking: &str) {
        let prompts = u8::from(self.password.is_some());
        command
            .args(["-o", "BatchMode=no"])
            .args(["-o", &format!("NumberOfPasswordPrompts={prompts}")])
            .args(["-o", &format!("StrictHostKeyChecking={checking}")])
            .env("SSH_ASKPASS", &self.helper)
            .env("SSH_ASKPASS_REQUIRE", "force");
        if let Some(password) = &self.password {
            command.env("S1_SSH_ANSWER", password);
        }
        if let Some(fingerprint) = &self.trusted {
            command.env("S1_SSH_HOST", fingerprint);
        }
        if std::env::var_os("DISPLAY").is_none() {
            command.env("DISPLAY", "s1code");
        }
    }
}

fn fingerprint(question: &str) -> Option<String> {
    question
        .split_whitespace()
        .map(|word| word.trim_end_matches('.'))
        .find(|word| word.starts_with("SHA256:"))
        .map(str::to_owned)
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Resolved {
    pub(super) target: Target,
    pub(super) control: Option<String>,
    alias: Option<String>,
    known_hosts: Vec<PathBuf>,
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
            alias: get("hostkeyalias").map(str::to_owned),
            known_hosts: get("userknownhostsfile")
                .unwrap_or_default()
                .split_whitespace()
                .map(PathBuf::from)
                .collect(),
        }
    }

    fn known_name(&self) -> String {
        match (&self.alias, self.target.port) {
            (Some(alias), _) => alias.clone(),
            (None, Some(port)) if port != 22 => format!("[{}]:{port}", self.target.host),
            (None, _) => self.target.host.clone(),
        }
    }
}

pub(super) struct Key {
    private: PathBuf,
}

impl Key {
    fn at(directory: &Path, target: &Target) -> Self {
        let name = s1_protocol::remote::token_digest(target.to_string());
        Self {
            private: directory.join(name),
        }
    }

    pub(super) fn existing(directory: &Path, target: &Target) -> Option<Self> {
        let key = Self::at(directory, target);
        key.private.is_file().then_some(key)
    }

    pub(super) fn path(&self) -> &Path {
        &self.private
    }

    pub(super) fn public(&self) -> Result<String, Error> {
        std::fs::read_to_string(self.private.with_extension("pub"))
            .map(|text| text.trim().to_owned())
            .map_err(|_| Error::Start)
    }

    pub(super) fn discard(&self) {
        for path in [&self.private, &self.private.with_extension("pub")] {
            let _ = std::fs::remove_file(path);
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

    async fn keygen(&self, args: &[&str]) -> Result<(), Error> {
        let mut command = Command::new(&self.keygen);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(platform::CREATE_NO_WINDOW);
        let done = tokio::time::timeout(COMMAND_TIMEOUT, command.status())
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|error| spawn_failure(&error))?;
        done.success().then_some(()).ok_or(Error::Start)
    }

    async fn new_key(&self, target: &Target) -> Result<Key, Error> {
        let directory = &self.keys;
        std::fs::create_dir_all(directory).map_err(|_| Error::Start)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::Start)?;
        }
        let key = Key {
            private: Key::at(directory, target).private.with_extension("new"),
        };
        key.discard();
        let path = key.private.to_str().ok_or(Error::Start)?;
        self.keygen(&["-q", "-t", "ed25519", "-N", "", "-C", "s1code", "-f", path])
            .await?;
        let public = key.private.with_extension("new.pub");
        std::fs::rename(public, key.private.with_extension("pub")).map_err(|_| Error::Start)?;
        Ok(key)
    }

    pub(super) fn keep_key(&self, target: &Target, offered: &Key) -> Result<(), Error> {
        let kept = Key::at(&self.keys, target);
        std::fs::rename(&offered.private, &kept.private).map_err(|_| Error::Start)
    }

    async fn identity(
        &self,
        target: &Target,
        changed: bool,
        native_windows: bool,
    ) -> Result<String, Error> {
        let witness = Login::new(None, None, native_windows)?;
        let mut options = vec![
            "-T",
            "-o",
            "PreferredAuthentications=none",
            "-o",
            "ControlPath=none",
        ];
        let nowhere = witness.unknown_hosts();
        let (user, global) = (
            format!("UserKnownHostsFile={nowhere}"),
            format!("GlobalKnownHostsFile={nowhere}"),
        );
        if changed {
            options.extend(["-o", &user, "-o", &global]);
        }
        let mut command = Command::new(&self.program);
        witness.answer_with(&mut command, "ask");
        let mut command = self.address(command, target, &options);
        command
            .arg("exit")
            .env("S1_SSH_QUESTION", witness.question())
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        let asked = tokio::time::timeout(COMMAND_TIMEOUT, command.output())
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|error| spawn_failure(&error))?;
        std::fs::read_to_string(witness.question())
            .ok()
            .and_then(|question| fingerprint(&question))
            .ok_or_else(|| explain(&String::from_utf8_lossy(&asked.stderr)))
    }

    async fn forget_identity(&self, resolved: Option<&Resolved>) -> Result<(), Error> {
        let resolved = resolved.ok_or(Error::HostKeyChanged)?;
        let name = resolved.known_name();
        for file in resolved.known_hosts.iter().filter(|file| file.is_file()) {
            let file = file.to_str().ok_or(Error::HostKeyChanged)?;
            self.keygen(&["-R", &name, "-f", file])
                .await
                .map_err(|_| Error::HostKeyChanged)?;
        }
        Ok(())
    }

    async fn trust(
        &self,
        target: &Target,
        slot: &mut manager::Slot,
        changed: bool,
    ) -> Result<(), Error> {
        let refused = if changed {
            Error::HostKeyChanged
        } else {
            Error::HostKeyUnknown
        };
        let native_windows = self.native_windows().await;
        let fingerprint = self.identity(target, changed, native_windows).await?;
        let question = Question::Identity {
            fingerprint: fingerprint.clone(),
            changed,
        };
        request(target, self.adding, question)
            .await
            .ok_or(refused)?;
        if changed {
            self.forget_identity(slot.resolved.as_ref()).await?;
        }
        let password = slot.login.take().and_then(|login| login.password.clone());
        slot.login = Some(Arc::new(Login::new(
            password,
            Some(fingerprint),
            native_windows,
        )?));
        Ok(())
    }

    async fn ask_password(
        &self,
        target: &Target,
        slot: &mut manager::Slot,
        attempt: u8,
    ) -> Result<(), Error> {
        let trusted = slot.login.take().and_then(|login| login.trusted.clone());
        let reply = request(target, self.adding, Question::Password { attempt })
            .await
            .filter(|reply| !reply.value.is_empty() && !reply.value.contains(['\r', '\n', '\0']))
            .ok_or(Error::Authentication)?;
        slot.offer = self.offer_key(target, reply.keep).await;
        slot.login = Some(Arc::new(Login::new(
            Some(reply.value),
            trusted,
            self.native_windows().await,
        )?));
        Ok(())
    }

    pub(super) async fn authorized<T, F: Future<Output = Result<T, Error>> + Send>(
        &self,
        target: &Target,
        slot: &mut manager::Slot,
        operation: impl Fn(Self, Target) -> F,
    ) -> Result<T, Error> {
        let (mut attempt, mut asked) = (0, !self.adding);
        loop {
            let cmd = Self {
                login: slot.login.clone(),
                offer: slot.offer.as_ref().and_then(|key| key.public().ok()),
                ..self.clone()
            };
            let failure = match operation(cmd, target.clone()).await {
                Err(failure) => failure,
                done => return done,
            };
            match failure {
                Error::HostKeyUnknown | Error::HostKeyChanged if !asked => {
                    asked = true;
                    let changed = failure == Error::HostKeyChanged;
                    self.trust(target, slot, changed).await?;
                }
                Error::Authentication if attempt < 2 => {
                    attempt += 1;
                    self.ask_password(target, slot, attempt).await?;
                }
                Error::Authentication => {
                    slot.login = None;
                    return Err(Error::Authentication);
                }
                other => return Err(other),
            }
        }
    }

    async fn offer_key(&self, target: &Target, keep: bool) -> Option<Key> {
        if !keep {
            return None;
        }
        match self.new_key(target).await {
            Ok(key) => Some(key),
            Err(error) => {
                crate::net::remote::journal::note(
                    "ssh",
                    format_args!("could not create a sign-in key: {error}"),
                );
                None
            }
        }
    }
}
