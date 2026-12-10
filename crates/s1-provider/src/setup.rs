use std::io;
use std::path::Path;
use std::process::Stdio;

use s1_protocol::onboarding::{AuthPhase, AuthState, Interaction};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, watch};

use crate::LaunchCommand;
#[cfg(windows)]
use crate::process::kill_tree_on_drop;
#[cfg(unix)]
use crate::process::{Termination, signal_group};
use crate::process::{agent_command, configure_background_group};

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

    pub fn verifying(&self) {
        self.state.send_modify(|s| {
            s.revision += 1;
            s.phase = AuthPhase::Verifying;
            s.interaction = None;
            s.authorization_url = None;
        });
    }
}

pub struct SetupChild(pub Child);

impl SetupChild {
    pub fn spawn(cmd: &mut Command) -> io::Result<Self> {
        configure_background_group(cmd);
        Ok(Self(cmd.kill_on_drop(true).spawn()?))
    }
}

impl Drop for SetupChild {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.0.id() {
            signal_group(pid, Termination::Force);
        }
        #[cfg(windows)]
        kill_tree_on_drop(&mut self.0);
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

pub async fn sign_in_url(
    reader: impl AsyncBufRead + Unpin,
    valid: fn(&str) -> bool,
) -> Option<String> {
    let mut lines = reader.take(1024 * 1024).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let url = line.trim();
        if url.len() <= 16_384 && !url.contains(char::is_whitespace) && valid(url) {
            return Some(url.to_owned());
        }
    }
    None
}

pub async fn code_login(
    cmd: &mut Command,
    cx: &mut AuthContext,
    valid: fn(&str) -> bool,
    credentials: bool,
    captured: Option<UrlCapture>,
) -> Option<()> {
    let mut child = SetupChild::spawn(cmd.stdin(Stdio::piped()).stdout(Stdio::piped())).ok()?;
    let mut stdout = BufReader::new(child.0.stdout.take()?);
    let mut stdin = child.0.stdin.take()?;
    let same_machine = captured.is_some();
    let url = if let Some(pipe) = captured {
        tokio::select! {
            result = captured_url(pipe, valid) => result?,
            _ = child.0.wait() => return None,
        }
    } else {
        sign_in_url(&mut stdout, valid).await?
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
    let drain = async { tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await };
    let (success, _) = tokio::join!(complete, drain);
    let success = success?;
    cx.verifying();
    success.then_some(())
}
