use std::fmt;
use std::future::poll_fn;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::Stdio;
use std::str::FromStr;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use base64::Engine;
use s1_protocol::platform;
use s1_protocol::update::VERSION;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::sync::watch;

use super::Failure;

mod auth;
mod hosts;
mod manager;
#[cfg(all(test, unix))]
mod tests;

pub use auth::{Answer, Prompt, Question, answer, prompts};
pub use hosts::discover;
pub(super) use manager::retain;
pub use manager::{close_all, retire, retiring};

struct Script {
    posix: String,
    windows: String,
}

static ATTACH: LazyLock<Script> = LazyLock::new(|| Script {
    posix: concat!(include_str!("ssh/lock.sh"), include_str!("ssh/attach.sh"))
        .replace("@daemon-lock@", platform::UNIX_DAEMON_LOCK)
        .replace("@service-lock@", platform::SERVICE_LAUNCHER_LOCK)
        .replace("@client-lock@", platform::CLIENT_LAUNCH_LOCK),
    windows: concat!(include_str!("ssh/lock.ps1"), include_str!("ssh/attach.ps1"))
        .replace("@daemon-lock@", platform::WINDOWS_DAEMON_LOCK)
        .replace("@client-lock@", platform::CLIENT_LAUNCH_LOCK),
});
static RELEASE: LazyLock<Script> = LazyLock::new(|| Script {
    posix: concat!(include_str!("ssh/lock.sh"), include_str!("ssh/release.sh")).to_owned(),
    windows: concat!(
        include_str!("ssh/lock.ps1"),
        include_str!("ssh/release.ps1")
    )
    .to_owned(),
});
const UNSUPPORTED: &str = "s1-attach error platform";
const SSH_FAILED: i32 = 255;
const RELEASES: &str = "https://github.com/s1codeai/s1code/releases";
const APPLICATIONS: &str = "/Applications";
const ATTACH_TIMEOUT: Duration = Duration::from_secs(600);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const FORWARD_TIMEOUT: Duration = Duration::from_secs(20);
const FORWARD_PROBE: Duration = Duration::from_millis(50);
const OUTPUT_LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("invalid_target")]
    InvalidTarget,
    #[error("client_missing")]
    ClientMissing,
    #[error("authentication")]
    Authentication,
    #[error("agent_signing")]
    AgentSigning,
    #[error("host_key_unknown")]
    HostKeyUnknown,
    #[error("host_key_changed")]
    HostKeyChanged,
    #[error("unreachable")]
    Unreachable,
    #[error("timeout")]
    Timeout,
    #[error("platform")]
    Platform,
    #[error("download")]
    Download,
    #[error("start")]
    Start,
    #[error("failed")]
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl Target {
    fn named(host: &str) -> Result<Self, Error> {
        let plain = |c: char| c.is_alphanumeric() || "-._:+@%".contains(c);
        if host.is_empty() || host.starts_with('-') || !host.chars().all(plain) {
            return Err(Error::InvalidTarget);
        }
        Ok(Self {
            host: host.into(),
            user: None,
            port: None,
        })
    }

    fn destination(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        }
    }
}

fn port(text: &str) -> Result<u16, Error> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::InvalidTarget);
    }
    text.parse()
        .ok()
        .filter(|port| *port > 0)
        .ok_or(Error::InvalidTarget)
}

fn username(text: &str, uri: bool) -> Result<String, Error> {
    let name = if uri {
        let decoded = percent_encoding::percent_decode_str(text)
            .decode_utf8()
            .map_err(|_| Error::InvalidTarget)?;
        decoded.into_owned()
    } else {
        text.to_owned()
    };
    if name.contains([':', '%']) {
        return Err(Error::InvalidTarget);
    }
    Ok(Target::named(&name)?.host)
}

impl Target {
    pub fn parse_fields(raw: &str, user: &str, port_text: &str) -> Result<Self, Error> {
        let mut target: Target = raw.parse()?;
        if !user.trim().is_empty() {
            target.user = Some(username(user.trim(), false)?);
        }
        if !port_text.trim().is_empty() {
            target.port = Some(port(port_text.trim())?);
        }
        Ok(target)
    }
}

impl FromStr for Target {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        let text = text.trim();
        let uri = text
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ssh://"));
        let text = if uri {
            let tail = &text[6..];
            tail.strip_suffix('/').unwrap_or(tail)
        } else {
            text.strip_prefix("ssh ").unwrap_or(text).trim()
        };
        let (user, address) = match text.rsplit_once('@') {
            Some((user, address)) => (Some(username(user, uri)?), address),
            None => (None, text),
        };
        let (host, port) = if let Some(rest) = address.strip_prefix('[') {
            let (host, rest) = rest.split_once(']').ok_or(Error::InvalidTarget)?;
            let explicit = rest.strip_prefix(':').map(port).transpose()?;
            if explicit.is_none() && !rest.is_empty() {
                return Err(Error::InvalidTarget);
            }
            (host, explicit)
        } else {
            match address.split_once(':') {
                Some((host, rest)) if !rest.contains(':') => (host, Some(port(rest)?)),
                Some(_) | None => (address, None),
            }
        };
        let ip = host.split_once('%').map_or(host, |(ip, _)| ip);
        if host.contains([':', '%']) && ip.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(Error::InvalidTarget);
        }
        Ok(Self {
            user,
            port,
            ..Self::named(host)?
        })
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(user) = &self.user {
            write!(f, "{user}@")?;
        }
        match self.port {
            Some(port) if self.host.contains(':') => write!(f, "[{}]:{port}", self.host),
            Some(port) => write!(f, "{}:{port}", self.host),
            None if self.host.contains(':') => write!(f, "[{}]", self.host),
            None => f.write_str(&self.host),
        }
    }
}

#[derive(Clone, Copy)]
enum Purpose {
    Pair,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Reaching,
    Checking,
    Installing,
    Starting,
    Connecting,
}

impl Stage {
    fn heard(line: &str) -> Option<Self> {
        match line.trim_end().strip_prefix("s1-attach step ")? {
            "check" => Some(Self::Checking),
            "install" => Some(Self::Installing),
            "start" => Some(Self::Starting),
            _newer => None,
        }
    }
}

static STAGE: LazyLock<watch::Sender<Option<Stage>>> = LazyLock::new(|| watch::channel(None).0);

pub fn stages() -> watch::Receiver<Option<Stage>> {
    STAGE.subscribe()
}

struct Adding;

impl Adding {
    fn begin() -> Self {
        STAGE.send_replace(Some(Stage::Reaching));
        Self
    }
}

impl Drop for Adding {
    fn drop(&mut self) {
        STAGE.send_replace(None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Farewell {
    KeepRunning,
    StopIfUnused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Released {
    Stopped,
    Borrowed,
    Kept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attached {
    environment: String,
    pub listener: SocketAddr,
    pub code: Option<String>,
    key_saved: bool,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::InvalidTarget => Self::SshTarget,
            Error::ClientMissing => Self::SshMissing,
            Error::Authentication | Error::AgentSigning => Self::SshAuthentication,
            Error::HostKeyUnknown => Self::SshHostUnknown,
            Error::HostKeyChanged => Self::SshHostChanged,
            Error::Unreachable => Self::EndpointUnavailable,
            Error::Timeout => Self::Timeout,
            Error::Platform => Self::SshPlatform,
            Error::Download => Self::SshDownload,
            Error::Start => Self::SshSetup,
            Error::Failed(_) => Self::EndpointUnavailable,
        }
    }
}

pub(super) fn origin(target: &str) -> Result<String, Error> {
    target
        .parse::<Target>()
        .map(|target| format!("ssh://{target}"))
}

pub(super) async fn pair(target: &str) -> Result<(String, Arc<Tunnel>, String), Failure> {
    let target: Target = target.parse()?;
    let ssh = Ssh {
        adding: true,
        ..Ssh::client().await?
    };
    let _adding = Adding::begin();
    let mut slot = manager::acquire(&ssh, &target).await;
    slot.resolve(&ssh, &target).await?;
    let attached = slot.attach(&ssh, &target, Purpose::Pair).await?;
    STAGE.send_replace(Some(Stage::Connecting));
    let code = attached.code.ok_or(Failure::InvalidResponse)?;
    let tunnel = match slot.tunnel.upgrade().filter(|tunnel| {
        tunnel.environment == attached.environment
            && tunnel.remote == attached.listener
            && tunnel.running()
    }) {
        Some(tunnel) => tunnel,
        None => {
            slot.forward(&ssh, &target, attached.listener, &attached.environment)
                .await?
        }
    };
    Ok((format!("ssh://{target}"), tunnel, code))
}

pub(super) async fn open(origin: &str, expected: &str) -> Result<Arc<Tunnel>, Failure> {
    let target: Target = origin.parse()?;
    let ssh = Ssh::client().await?;
    let mut slot = manager::acquire(&ssh, &target).await;
    slot.resolve(&ssh, &target).await?;
    if let Some(tunnel) = slot.tunnel.upgrade().filter(|tunnel| tunnel.running()) {
        let client = super::http()?;
        if tunnel.environment != expected {
            return Err(Failure::IdentityMismatch);
        }
        match tunnel.describe(&client).await {
            Ok(_) => {
                slot.retain(&tunnel);
                return Ok(tunnel);
            }
            Err(Failure::IdentityMismatch) => return Err(Failure::IdentityMismatch),
            Err(_) => (),
        }
    }
    if let Some(previous) = slot.tunnel.upgrade() {
        previous.close().await;
    }
    let attached = slot.attach(&ssh, &target, Purpose::Open).await?;
    if attached.environment != expected {
        return Err(Failure::IdentityMismatch);
    }
    let tunnel = slot
        .forward(&ssh, &target, attached.listener, expected)
        .await?;
    slot.retain(&tunnel);
    Ok(tunnel)
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn login_shell(args: &[&str]) -> String {
    let args: String = args.iter().map(|arg| format!(" {}", quoted(arg))).collect();
    let nested = quoted(&format!("exec sh -s --{args}"));
    let script = format!(
        r#"case "${{SHELL##*/}}" in bash|zsh|ksh|fish) exec "$SHELL" -l -c {nested} ;; *) exec sh -l -s --{args} ;; esac"#
    );
    format!("sh -c {}", quoted(&script))
}

fn powershell(script: &str, args: &[&str]) -> Result<String, Error> {
    let args: String = args
        .iter()
        .map(|arg| format!(" '{}'", arg.replace('\'', "''")))
        .collect();
    let payload = s1_transport::deflate(script.as_bytes()).map_err(|_| Error::Start)?;
    let script = base64::engine::general_purpose::STANDARD.encode(payload);
    Ok(format!(
        "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \"& \
         ([ScriptBlock]::Create(([IO.StreamReader]::new([IO.Compression.DeflateStream]::new(\
         [IO.MemoryStream]::new([Convert]::FromBase64String('{script}')),\
         [IO.Compression.CompressionMode]::Decompress))).ReadToEnd())){args}\""
    ))
}

fn explain(stderr: &str) -> Error {
    let text = stderr.to_ascii_lowercase();
    let has = |needle: &str| text.contains(needle);
    if has("remote host identification has changed") {
        Error::HostKeyChanged
    } else if has("host key verification failed") {
        Error::HostKeyUnknown
    } else if has("sign_and_send_pubkey: signing failed")
        && (has("from agent") || has("agent refused") || has("communication with agent failed"))
    {
        Error::AgentSigning
    } else if has("permission denied (")
        || has("authentication failed")
        || has("too many authentication failures")
    {
        Error::Authentication
    } else if has("timed out") {
        Error::Timeout
    } else if has("could not resolve hostname")
        || has("connection refused")
        || has("no route to host")
        || has("network is unreachable")
        || has("connection closed by")
        || has("connection reset by")
    {
        Error::Unreachable
    } else {
        let line = stderr
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty() && !line.starts_with("** "));
        Error::Failed(line.unwrap_or_default().into())
    }
}

fn attached(stdout: &str) -> Result<Attached, Error> {
    let field = |name: &str| {
        stdout
            .lines()
            .filter_map(|line| line.trim_end().strip_prefix("s1-attach "))
            .filter_map(|line| line.split_once(' '))
            .find_map(|(key, value)| (key == name).then_some(value))
    };
    match field("error") {
        Some("platform") => return Err(Error::Platform),
        Some("download" | "checksum" | "downloader") => return Err(Error::Download),
        Some("start" | "listener" | "lock" | "stop") => return Err(Error::Start),
        Some(other) => return Err(Error::Failed(other.into())),
        None => (),
    }
    let environment = field("environment")
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .ok_or(Error::Start)?;
    let listener: SocketAddr = match field("listener") {
        Some(address) => address.parse().map_err(|_| Error::Start)?,
        None => {
            let port = field("port")
                .and_then(|p| p.parse::<u16>().ok())
                .ok_or(Error::Start)?;
            (Ipv4Addr::LOCALHOST, port).into()
        }
    };
    if listener.port() == 0 || !s1_protocol::remote::private_address(listener.ip()) {
        return Err(Error::Start);
    }
    Ok(Attached {
        environment: environment.to_string(),
        listener,
        code: field("code").filter(|s| !s.is_empty()).map(str::to_owned),
        key_saved: field("key") == Some("saved"),
    })
}

fn releases() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("S1CODE_RELEASES_URL") {
        return url;
    }
    RELEASES.into()
}

struct Said {
    ok: bool,
    stdout: String,
    stderr: String,
}

#[derive(Clone)]
struct Ssh {
    login: Option<Arc<auth::Login>>,
    offer: Option<String>,
    adding: bool,
    launcher: String,
    program: PathBuf,
    keygen: PathBuf,
    keys: PathBuf,
    releases: String,
    applications: String,
}

impl Ssh {
    async fn client() -> Result<Self, Failure> {
        let home = super::super::application_home().ok_or(Failure::Storage)?;
        Ok(Self::new(super::proof::thumbprint().await?, &home))
    }

    fn new(launcher: String, home: &Path) -> Self {
        Self {
            launcher,
            login: None,
            offer: None,
            adding: false,
            program: "ssh".into(),
            keygen: "ssh-keygen".into(),
            keys: home.join("ssh").join("keys"),
            releases: releases(),
            applications: APPLICATIONS.into(),
        }
    }

    fn command(&self, target: &Target, options: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        match &self.login {
            Some(login) => login.configure(&mut command),
            None => {
                command.args(["-o", "BatchMode=yes"]);
            }
        }
        if let Some(key) = auth::Key::existing(&self.keys, target) {
            command
                .args(["-o", "IdentitiesOnly=yes", "-i"])
                .arg(key.path());
        }
        self.address(command, target, options)
    }

    fn address(&self, mut command: Command, target: &Target, options: &[&str]) -> Command {
        for option in [
            "ConnectTimeout=10",
            "RemoteCommand=none",
            "RequestTTY=no",
            "ServerAliveInterval=15",
            "ServerAliveCountMax=3",
        ] {
            command.args(["-o", option]);
        }
        if let Some(port) = target.port {
            command.args(["-p", &port.to_string()]);
        }
        command
            .args(options)
            .arg("--")
            .arg(target.destination())
            .env("LC_ALL", "C")
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(s1_protocol::platform::CREATE_NO_WINDOW);
        command
    }

    async fn run(
        &self,
        target: &Target,
        script: &Script,
        args: &[&str],
        limit: Duration,
    ) -> Result<String, Error> {
        #[cfg(all(test, unix))]
        let isolated = tests::isolated_scripts(script, target);
        #[cfg(all(test, unix))]
        let (unix, windows) = (isolated.0.as_str(), isolated.1.as_str());
        #[cfg(not(all(test, unix)))]
        let (unix, windows) = (script.posix.as_str(), script.windows.as_str());
        let posix = self.say(target, &login_shell(args), unix, limit).await?;
        if posix.ok && !posix.stdout.contains(UNSUPPORTED) {
            return Ok(posix.stdout);
        }
        let windows = powershell(windows, args)?;
        let windows = self.say(target, &windows, "", limit).await?;
        match (windows.ok, posix.ok) {
            (true, _) => Ok(windows.stdout),
            (false, true) => Ok(posix.stdout),
            (false, false) => Err(explain(&posix.stderr)),
        }
    }

    async fn say(
        &self,
        target: &Target,
        command: &str,
        script: &str,
        limit: Duration,
    ) -> Result<Said, Error> {
        let mut child = self
            .command(target, &["-T"])
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| spawn_failure(&error))?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let heard = |line: &str| {
            if let Some(stage) = Stage::heard(line).filter(|_| self.adding) {
                STAGE.send_replace(Some(stage));
            }
        };
        let conversation = async {
            tokio::join!(
                async {
                    if let Some(mut input) = stdin {
                        let sent = input.write_all(script.as_bytes()).await;
                        drop(input);
                        sent.is_ok()
                    } else {
                        false
                    }
                },
                collect(stdout, heard),
                collect(stderr, |_| ()),
                child.wait(),
            )
        };
        let (_sent, stdout, stderr, status) = tokio::time::timeout(limit, conversation)
            .await
            .map_err(|_| Error::Timeout)?;
        let status = status.map_err(|error| Error::Failed(error.to_string()))?;
        if status.code() == Some(SSH_FAILED) {
            match explain(&stderr) {
                Error::Failed(_) => (),
                known => return Err(known),
            }
        }
        Ok(Said {
            ok: status.success(),
            stdout,
            stderr,
        })
    }

    async fn attach(
        &self,
        target: &Target,
        version: &str,
        purpose: Purpose,
    ) -> Result<Attached, Error> {
        if !semver::Version::parse(version).is_ok_and(|parsed| parsed.build.is_empty()) {
            return Err(Error::InvalidTarget);
        }
        let purpose = match purpose {
            Purpose::Pair => "pair",
            Purpose::Open => "open",
        };
        let args = [
            &self.launcher,
            version,
            &self.releases,
            &self.applications,
            purpose,
            self.offer.as_deref().unwrap_or_default(),
        ];
        attached(&self.run(target, &ATTACH, &args, ATTACH_TIMEOUT).await?)
    }

    async fn release(
        &self,
        target: &Target,
        expected: &str,
        farewell: Farewell,
    ) -> Result<Released, Error> {
        let key = auth::Key::existing(&self.keys, target);
        let public = key.as_ref().and_then(|key| key.public().ok());
        let mode = match farewell {
            Farewell::KeepRunning => "keep",
            Farewell::StopIfUnused => "stop",
        };
        let args = [
            self.launcher.as_str(),
            expected,
            mode,
            public.as_deref().unwrap_or_default(),
        ];
        let output = self.run(target, &RELEASE, &args, COMMAND_TIMEOUT).await?;
        if output
            .lines()
            .any(|line| line.starts_with("s1-attach error "))
        {
            return Err(Error::Start);
        }
        let released = output.lines().find_map(|line| match line.trim_end() {
            "s1-attach release stopped" => Some(Released::Stopped),
            "s1-attach release borrowed" => Some(Released::Borrowed),
            "s1-attach release kept" => Some(Released::Kept),
            _ => None,
        });
        released.ok_or(Error::Start)
    }

    async fn forward(
        &self,
        target: &Target,
        remote: SocketAddr,
        environment: &str,
        local: u16,
    ) -> Result<Tunnel, Error> {
        match self
            .forward_via(target, remote, environment, local, None)
            .await
        {
            Err(Error::Authentication) => {
                let Some(path) = self
                    .resolve(target)
                    .await
                    .ok()
                    .and_then(|resolved| resolved.control)
                else {
                    return Err(Error::Authentication);
                };
                let mut master = self.control(target, &path, &["-O", "check"]);
                let check = master.output();
                if !matches!(tokio::time::timeout(COMMAND_TIMEOUT, check).await, Ok(Ok(out)) if out.status.success())
                {
                    return Err(Error::Authentication);
                }
                self.forward_via(target, remote, environment, local, Some(&path))
                    .await
            }
            result => result,
        }
    }

    fn control(&self, target: &Target, path: &str, options: &[&str]) -> Command {
        let mut args = vec!["-F", "none", "-S", path, "-o", "ProxyCommand=false"];
        args.extend_from_slice(options);
        let client = Self {
            login: None,
            ..self.clone()
        };
        client.command(target, &args)
    }

    async fn forward_via(
        &self,
        target: &Target,
        remote: SocketAddr,
        environment: &str,
        local: u16,
        control: Option<&str>,
    ) -> Result<Tunnel, Error> {
        let mapping = format!("127.0.0.1:{local}:{remote}");
        let mut options = vec![
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ControlMaster=no",
            "-o",
            "ControlPersist=no",
            "-L",
            &mapping,
        ];
        let mut command = if let Some(path) = control {
            options.push("-T");
            let mut command = self.control(target, path, &options);
            command
                .arg("sh -c 'exec cat >/dev/null'")
                .stdin(Stdio::piped());
            command
        } else {
            options.extend(["-o", "ControlPath=none", "-n", "-N"]);
            let mut command = self.command(target, &options);
            command.stdin(Stdio::null());
            command
        };
        let mut child = command
            .stdout(Stdio::null())
            .spawn()
            .map_err(|error| spawn_failure(&error))?;
        let borrowed = control.map(|path| Borrowed {
            _input: child.stdin.take(),
            runtime: tokio::runtime::Handle::current(),
            cancel: Some(self.control(target, path, &["-O", "cancel", "-L", &mapping])),
        });
        let stderr = child.stderr.take();
        let up = async {
            while TcpStream::connect((Ipv4Addr::LOCALHOST, local))
                .await
                .is_err()
            {
                tokio::time::sleep(FORWARD_PROBE).await;
            }
        };
        let output = tokio::spawn(collect(stderr, |_| ()));
        let ended = async {
            let _ = child.wait().await;
            output.await.unwrap_or_default()
        };
        tokio::select! {
            biased;
            stderr = ended => return Err(explain(&stderr)),
            () = up => (),
            () = tokio::time::sleep(FORWARD_TIMEOUT) => return Err(Error::Timeout),
        }
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, local));
        Ok(Tunnel {
            key: (self.launcher.clone(), target.clone()),
            pending_login: Mutex::new(self.login.clone()),
            child: Mutex::new(child),
            borrowed: Mutex::new(borrowed),
            environment: environment.to_owned(),
            remote,
            origin: format!("http://{address}"),
        })
    }
}

#[derive(Debug)]
struct Borrowed {
    _input: Option<tokio::process::ChildStdin>,
    runtime: tokio::runtime::Handle,
    cancel: Option<Command>,
}

impl Borrowed {
    fn cancel(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        let mut cancel = self.cancel.take()?;
        let mut command = cancel
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .ok()?;
        Some(self.runtime.spawn(async move {
            let _ = tokio::time::timeout(COMMAND_TIMEOUT, command.wait()).await;
        }))
    }
}
impl Drop for Borrowed {
    fn drop(&mut self) {
        drop(self.cancel());
    }
}

#[derive(Debug, Clone)]
pub(super) struct Forward(std::sync::Weak<Tunnel>);

impl Forward {
    pub(super) fn watch(tunnel: &Arc<Tunnel>) -> Self {
        Self(Arc::downgrade(tunnel))
    }

    pub(super) fn live(&self) -> bool {
        self.0.upgrade().is_some_and(|tunnel| tunnel.running())
    }
}

impl PartialEq for Forward {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}
impl Eq for Forward {}

pub struct Tunnel {
    key: (String, Target),
    pending_login: Mutex<Option<Arc<auth::Login>>>,
    borrowed: Mutex<Option<Borrowed>>,
    child: Mutex<Child>,
    pub(super) environment: String,
    pub remote: SocketAddr,
    pub origin: String,
}

impl fmt::Debug for Tunnel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tunnel")
            .field("environment", &self.environment)
            .finish_non_exhaustive()
    }
}

impl Tunnel {
    async fn close(&self) {
        self.pending_login
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let borrowed = self
            .borrowed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let child = || self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child().start_kill();
        if let Some(mut borrowed) = borrowed
            && let Some(wait) = borrowed.cancel()
        {
            let _ = wait.await;
        }
        let _ = poll_fn(|cx| pin!(child().wait()).poll(cx)).await;
    }

    pub(super) async fn describe(
        &self,
        client: &super::Http,
    ) -> Result<super::Descriptor, Failure> {
        let check = async {
            for attempt in 0..3 {
                if !self.running() {
                    return Err(Failure::EndpointUnavailable);
                }
                let result = super::descriptor(client, &self.origin).await;
                if !self.running() {
                    return Err(Failure::EndpointUnavailable);
                }
                match result {
                    Ok(server) if server.environment_id != self.environment => {
                        return Err(Failure::IdentityMismatch);
                    }
                    Err(
                        Failure::EndpointUnavailable | Failure::InvalidResponse | Failure::Refused,
                    ) if attempt < 2 => {
                        tokio::time::sleep(FORWARD_PROBE).await;
                    }
                    other => return other,
                }
            }
            Err(Failure::EndpointUnavailable)
        };
        super::bounded(check, Duration::from_secs(5)).await
    }

    pub(super) fn running(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }
}

impl PartialEq for Tunnel {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Tunnel {}

fn spawn_failure(error: &std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        Error::ClientMissing
    } else {
        Error::Failed(error.to_string())
    }
}

async fn collect(
    stream: Option<impl tokio::io::AsyncRead + Unpin>,
    heard: impl Fn(&str),
) -> String {
    let (mut bytes, mut told) = (Vec::new(), 0);
    if let Some(mut stream) = stream {
        let mut chunk = [0; 4096];
        while let Ok(read @ 1..) = stream.read(&mut chunk).await {
            let room = OUTPUT_LIMIT.saturating_sub(bytes.len());
            bytes.extend_from_slice(&chunk[..read.min(room)]);
            while let Some(line) = bytes[told..].iter().position(|byte| *byte == b'\n') {
                heard(&String::from_utf8_lossy(&bytes[told..told + line]));
                told += line + 1;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

async fn free_port(preferred: Option<u16>) -> Result<u16, Error> {
    if let Some(port) = preferred
        && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.is_ok()
    {
        return Ok(port);
    }
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| Error::Failed(error.to_string()))
}
