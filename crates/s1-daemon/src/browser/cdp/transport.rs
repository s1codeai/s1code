use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use super::Router;

const MAX_MESSAGE: usize = 32 * 1024 * 1024;

pub(crate) enum ProfileDir {
    Private(tempfile::TempDir),
    Saved(PathBuf),
}

impl ProfileDir {
    pub(crate) fn private() -> io::Result<Self> {
        tempfile::Builder::new()
            .prefix("s1-browser-")
            .tempdir()
            .map(Self::Private)
    }

    fn path(&self) -> &Path {
        match self {
            Self::Private(dir) => dir.path(),
            Self::Saved(path) => path,
        }
    }
}

pub(crate) fn candidates() -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(path) = std::env::var_os("S1_BROWSER_EXECUTABLE") {
        files.push(PathBuf::from(path));
    }
    files.extend(system_candidates(std::env::var("PATH").ok().as_deref()));
    let mut seen = std::collections::HashSet::new();
    files.retain(|path| {
        path.is_absolute()
            && crate::agent::path::is_executable_file(path)
            && seen.insert(path.clone())
    });
    files
}

fn system_candidates(path_env: Option<&str>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(target_os = "macos")]
    {
        candidates.extend(crate::agent::path::find_executable(
            "chrome-headless-shell",
            path_env,
        ));
        for folder in [
            Some(PathBuf::from("/Applications")),
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications")),
        ]
        .into_iter()
        .flatten()
        {
            for app in [
                "Google Chrome",
                "Microsoft Edge",
                "Chromium",
                "Brave Browser",
            ] {
                candidates.push(folder.join(format!("{app}.app/Contents/MacOS/{app}")));
            }
        }
    }
    #[cfg(windows)]
    for name in [
        "chrome-headless-shell.exe",
        "chrome.exe",
        "msedge.exe",
        "chromium.exe",
    ] {
        candidates.extend(crate::agent::path::find_executable(name, path_env));
    }
    #[cfg(windows)]
    for root in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
    {
        for file in [
            "Google/Chrome/Application/chrome.exe",
            "Microsoft/Edge/Application/msedge.exe",
            "BraveSoftware/Brave-Browser/Application/brave.exe",
        ] {
            candidates.push(root.join(file));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for name in [
            "chrome-headless-shell",
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "chrome",
            "microsoft-edge",
            "brave-browser",
        ] {
            candidates.extend(crate::agent::path::find_executable(name, path_env));
        }
    }
    candidates
}

pub(super) async fn start(dir: &ProfileDir, binary: &Path) -> io::Result<Transport> {
    let mut command = Command::new(binary);
    crate::process::configure_no_window(&mut command);
    let mut path = std::ffi::OsString::from("--user-data-dir=");
    path.push(dir.path());
    command
        .arg(path)
        .args([
            "--headless=new",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            "--disable-default-apps",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-notifications",
            "--disable-backgrounding-occluded-windows",
            "--disable-dev-shm-usage",
            "--disable-features=Translate,MediaRouter",
            "--no-startup-window",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    Transport::start(command).await
}

pub(super) struct Transport {
    child: Child,
    #[cfg(unix)]
    read: tokio::net::UnixStream,
    #[cfg(unix)]
    write: tokio::net::UnixStream,
    #[cfg(windows)]
    socket: Socket,
}

impl Transport {
    #[cfg(unix)]
    async fn start(mut command: Command) -> io::Result<Self> {
        use command_fds::{CommandFdExt, FdMapping};
        use tokio::net::UnixStream;
        let (parent_write, child_read) = UnixStream::pair()?;
        let (parent_read, child_write) = UnixStream::pair()?;
        let receiver = child_read.into_std()?;
        let sender = child_write.into_std()?;
        receiver.set_nonblocking(false)?;
        sender.set_nonblocking(false)?;
        command
            .arg("--remote-debugging-pipe")
            .process_group(0)
            .fd_mappings(vec![
                FdMapping {
                    parent_fd: receiver.into(),
                    child_fd: 3,
                },
                FdMapping {
                    parent_fd: sender.into(),
                    child_fd: 4,
                },
            ])
            .map_err(io::Error::other)?;
        let child = command.spawn()?;
        Ok(Self {
            child,
            read: parent_read,
            write: parent_write,
        })
    }

    #[cfg(windows)]
    async fn start(mut command: Command) -> io::Result<Self> {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut child = command
            .args([
                "--remote-debugging-address=127.0.0.1",
                "--remote-debugging-port=0",
            ])
            .stderr(Stdio::piped())
            .spawn()?;
        let stderr = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let mut lines = BufReader::new(stderr).lines();
        let url = tokio::time::timeout(Duration::from_secs(12), async {
            while let Some(line) = lines.next_line().await? {
                if let Some(url) = line.strip_prefix("DevTools listening on ")
                    && url.starts_with("ws://127.0.0.1:")
                {
                    return Ok(url.to_owned());
                }
            }
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        })
        .await??;
        tokio::spawn(async move { while let Ok(Some(_line)) = lines.next_line().await {} });
        let (socket, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(io::Error::other)?;
        Ok(Self { child, socket })
    }

    pub(super) async fn serve(
        mut self,
        router: &Router,
        input: mpsc::Receiver<Vec<u8>>,
    ) -> io::Result<()> {
        let result = self.messages(router, input).await;
        if tokio::time::timeout(Duration::from_secs(2), self.child.wait())
            .await
            .is_err()
        {
            self.child.kill().await?;
        }
        result
    }

    #[cfg(unix)]
    async fn messages(
        &mut self,
        router: &Router,
        mut input: mpsc::Receiver<Vec<u8>>,
    ) -> io::Result<()> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let mut reader = BufReader::with_capacity(64 * 1024, &mut self.read);
        let read = async {
            let mut pending = Vec::new();
            loop {
                let buf = reader.fill_buf().await?;
                if buf.is_empty() {
                    return Ok(());
                }
                let end = memchr::memchr(0, buf);
                let size = end.unwrap_or(buf.len());
                if pending.len() + size > MAX_MESSAGE {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                pending.extend_from_slice(&buf[..size]);
                reader.consume(size + usize::from(end.is_some()));
                if end.is_some() {
                    router.receive(&pending)?;
                    pending.clear();
                }
            }
        };
        let write = async {
            while let Some(mut message) = input.recv().await {
                message.push(0);
                self.write.write_all(&message).await?;
            }
            self.write.shutdown().await
        };
        tokio::select! {
            status = self.child.wait() => status.map(|_| ()),
            result = read => result,
            result = write => result,
        }
    }

    #[cfg(windows)]
    async fn messages(
        &mut self,
        router: &Router,
        input: mpsc::Receiver<Vec<u8>>,
    ) -> io::Result<()> {
        tokio::select! {
            status = self.child.wait() => status.map(|_| ()),
            result = websocket(&mut self.socket, router, input) => result,
        }
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub(super) async fn connect(endpoint: &str) -> io::Result<Socket> {
    use s1_protocol::browser::debug_endpoint;
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let mut url = debug_endpoint(endpoint).ok_or_else(invalid)?;
    if url.scheme() == "http" {
        url.set_path("/json/version");
        let client = crate::http::loopback().build().map_err(io::Error::other)?;
        let mut response = crate::http::send(client.get(url.clone()))
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(io::Error::other)?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(io::Error::other)? {
            if body.len() + chunk.len() > 65536 {
                return Err(invalid());
            }
            body.extend_from_slice(&chunk);
        }
        let version: serde_json::Value = serde_json::from_slice(&body)?;
        let socket = version["webSocketDebuggerUrl"]
            .as_str()
            .and_then(debug_endpoint)
            .ok_or_else(invalid)?;
        if socket.scheme() != "ws" || socket.port() != url.port() {
            return Err(invalid());
        }
        url.set_scheme("ws").map_err(|()| invalid())?;
        url.set_path(socket.path());
    }
    let port = url.port().ok_or_else(invalid)?;
    let host = if url.host_str() == Some("[::1]") {
        std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
    } else {
        std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
    };
    let stream = tokio::net::TcpStream::connect((host, port)).await?;
    let (socket, _) = tokio_tungstenite::client_async(
        url.as_str(),
        tokio_tungstenite::MaybeTlsStream::Plain(stream),
    )
    .await
    .map_err(io::Error::other)?;
    Ok(socket)
}

pub(super) async fn websocket(
    socket: &mut Socket,
    router: &Router,
    mut input: mpsc::Receiver<Vec<u8>>,
) -> io::Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    loop {
        tokio::select! {
            msg = input.recv() => {
                let Some(data) = msg else { return Ok(()) };
                let text = String::from_utf8(data).map_err(io::Error::other)?;
                socket.send(Message::text(text)).await.map_err(io::Error::other)?;
            },
            msg = socket.next() => {
                let Some(msg) = msg else { return Ok(()) };
                let msg = msg.map_err(io::Error::other)?;
                if msg.is_text() && msg.len() <= MAX_MESSAGE {
                    router.receive(&msg.into_data())?;
                }
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    fn macos_prefers_an_installed_headless_shell_before_desktop_browsers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str();
        let program =
            |name: &str| s1_provider::testing::install_script(dir.path(), name, "exit 0\n");
        for name in [
            "google-chrome",
            "chromium",
            "chrome",
            "microsoft-edge",
            "brave-browser",
        ] {
            program(name);
        }
        assert!(
            system_candidates(path)
                .iter()
                .any(|p| p.ends_with("Google Chrome.app/Contents/MacOS/Google Chrome"))
        );
        let shell = program("chrome-headless-shell");
        assert_eq!(system_candidates(path).first(), Some(&shell));
    }
}
