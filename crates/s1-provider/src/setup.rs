use std::convert::Infallible;
use std::io;
use std::path::Path;
use std::process::Stdio;

use s1_protocol::onboarding::{AuthPhase, AuthState, Interaction};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdout, Command};
use tokio::sync::{mpsc, watch};

use crate::LaunchCommand;
use crate::process::{AgentChild, agent_command, configure_background_group, spawn_agent};
#[cfg(unix)]
use crate::process::{Termination, signal_group};

#[cfg(unix)]
pub type UrlCapture = tokio::net::unix::pipe::Receiver;

#[cfg(windows)]
pub struct UrlCapture(pub std::path::PathBuf);

#[cfg(unix)]
async fn captured_url(pipe: UrlCapture, valid: fn(&str) -> bool) -> Option<String> {
    sign_in_url(BufReader::new(pipe), valid).await
}

#[cfg(windows)]
async fn captured_url(file: UrlCapture, valid: fn(&str) -> bool) -> Option<String> {
    loop {
        match tokio::fs::File::open(&file.0).await {
            Ok(reader) => return sign_in_url(BufReader::new(reader), valid).await,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            Err(error) => {
                tracing::warn!(%error, "failed to open login URL capture");
                return None;
            }
        }
    }
}

pub const API_KEY_METHOD: &str = "apiKey";

pub struct AuthContext {
    pub state: watch::Sender<AuthState>,
    pub input: mpsc::Receiver<String>,
}

impl AuthContext {
    pub fn waiting(&self, interaction: Interaction, url: Option<String>) {
        self.state.send_modify(|s| {
            s.revision += 1;
            s.phase = AuthPhase::Waiting;
            s.interaction = Some(interaction);
            s.authorization_url = url;
        });
    }

    pub async fn api_key(&mut self) -> Option<String> {
        self.waiting(
            Interaction::Credentials {
                id: API_KEY_METHOD.into(),
                field: API_KEY_METHOD.into(),
                secret: true,
            },
            None,
        );
        self.input.recv().await
    }

    pub fn verifying(&self) {
        self.state.send_modify(|s| {
            s.revision += 1;
            s.phase = AuthPhase::Verifying;
            s.interaction = None;
            s.authorization_url = None;
        });
    }
}

pub struct SetupChild(pub AgentChild);

impl SetupChild {
    pub fn spawn(cmd: &mut Command) -> io::Result<Self> {
        configure_background_group(cmd);
        Ok(Self(spawn_agent(cmd.kill_on_drop(true))?))
    }
}

#[cfg(unix)]
impl Drop for SetupChild {
    fn drop(&mut self) {
        if let Some(pid) = self.0.id() {
            signal_group(pid, Termination::Force);
        }
    }
}

pub fn command(launch: &LaunchCommand, cwd: &Path) -> Command {
    let mut cmd = agent_command(&launch.program, &launch.env);
    cmd.args(&launch.args)
        .env_clear()
        .envs(&launch.env)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

async fn sign_in_url(reader: impl AsyncBufRead + Unpin, valid: fn(&str) -> bool) -> Option<String> {
    let mut lines = reader.take(1024 * 1024).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let url = line.trim();
        if url.len() <= 16_384 && !url.contains(char::is_whitespace) && valid(url) {
            return Some(url.to_owned());
        }
    }
    None
}

struct Printed {
    stdout: BufReader<ChildStdout>,
    stderr: BufReader<ChildStderr>,
}

impl Printed {
    fn of(child: &mut SetupChild) -> Option<Self> {
        Some(Self {
            stdout: BufReader::new(child.0.stdout.take()?),
            stderr: BufReader::new(child.0.stderr.take()?),
        })
    }

    async fn url(&mut self, valid: fn(&str) -> bool) -> Option<String> {
        tokio::select! {
            Some(url) = sign_in_url(&mut self.stdout, valid) => Some(url),
            Some(url) = sign_in_url(&mut self.stderr, valid) => Some(url),
            else => None,
        }
    }

    async fn discard(&mut self) -> Infallible {
        let (mut stdout, mut stderr) = (tokio::io::sink(), tokio::io::sink());
        let _ = tokio::join!(
            tokio::io::copy(&mut self.stdout, &mut stdout),
            tokio::io::copy(&mut self.stderr, &mut stderr),
        );
        std::future::pending().await
    }
}

fn piped(cmd: &mut Command) -> &mut Command {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped())
}

pub async fn browser_login(
    cmd: &mut Command,
    cx: &AuthContext,
    valid: fn(&str) -> bool,
    interaction: fn(&str) -> Interaction,
) -> Option<()> {
    let mut child = SetupChild::spawn(piped(cmd)).ok()?;
    let mut printed = Printed::of(&mut child)?;
    let mut exited = None;
    tokio::select! {
        url = printed.url(valid) => if let Some(url) = url {
            cx.waiting(interaction(&url), Some(url));
        },
        status = child.0.wait() => exited = Some(status),
    }
    let status = match exited {
        Some(status) => status,
        None => tokio::select! {
            status = child.0.wait() => status,
            never = printed.discard() => match never {},
        },
    };
    if !status.ok()?.success() {
        return None;
    }
    cx.verifying();
    Some(())
}

pub async fn code_login(
    cmd: &mut Command,
    cx: &mut AuthContext,
    valid: fn(&str) -> bool,
    credentials: bool,
    captured: Option<UrlCapture>,
) -> Option<()> {
    let mut child = SetupChild::spawn(piped(cmd).stdin(Stdio::piped())).ok()?;
    let mut printed = Printed::of(&mut child)?;
    let mut stdin = child.0.stdin.take()?;
    let same_machine = captured.is_some();
    let url = if let Some(pipe) = captured {
        tokio::select! {
            url = captured_url(pipe, valid) => url,
            _ = child.0.wait() => None,
            never = printed.discard() => match never {},
        }
    } else {
        tokio::select! {
            url = printed.url(valid) => url,
            _ = child.0.wait() => None,
        }
    };
    let Some(url) = url else {
        let finished = child.0.wait().await.ok()?.success();
        return finished.then(|| cx.verifying());
    };
    let interaction = if credentials {
        Interaction::Credentials {
            id: "code".into(),
            field: "code".into(),
            secret: true,
        }
    } else {
        Interaction::Browser {
            id: "browser".into(),
            url: url.clone(),
            accepts_callback: !same_machine,
        }
    };
    cx.waiting(interaction, Some(url));
    let complete = async {
        if !same_machine {
            let code = tokio::select! { code = cx.input.recv() => code?, _ = child.0.wait() => return None };
            stdin.write_all(format!("{code}\n").as_bytes()).await.ok()?;
            stdin.flush().await.ok()?;
        }
        Some(child.0.wait().await.ok()?.success())
    };
    let success = tokio::select! {
        success = complete => success?,
        never = printed.discard() => match never {},
    };
    cx.verifying();
    success.then_some(())
}
