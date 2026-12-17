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
    fn path(&self) -> &Path {
        match self {
            Self::Private(dir) => dir.path(),
            Self::Saved(path) => path,
        }
    }
}

pub(crate) fn executable() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("S1_BROWSER_EXECUTABLE") {
        let file = PathBuf::from(path);
        return (file.is_absolute() && crate::agent::path::is_executable_file(&file))
            .then_some(file);
    }
    system_candidates(std::env::var("PATH").ok().as_deref())
        .into_iter()
        .find(|path| crate::agent::path::is_executable_file(path))
}

fn system_candidates(path_env: Option<&str>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(target_os = "macos")]
    {
        candidates.extend(crate::agent::path::find_executable(
            "chrome-headless-shell",
            path_env,
        ));
    }
    #[cfg(windows)]
    let _ = path_env;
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
    socket: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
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
        mut input: mpsc::Receiver<Vec<u8>>,
    ) -> io::Result<()> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let (mut write, mut read) = self.socket.split();
        loop {
            tokio::select! {
                status = self.child.wait() => return status.map(|_| ()),
                msg = input.recv() => {
                    let Some(data) = msg else { return Ok(()) };
                    let text = String::from_utf8(data).map_err(io::Error::other)?;
                    write.send(Message::text(text)).await.map_err(io::Error::other)?;
                },
                msg = read.next() => {
                    let Some(msg) = msg else { return Ok(()) };
                    let msg = msg.map_err(io::Error::other)?;
                    if msg.is_text() && msg.len() <= MAX_MESSAGE {
                        router.receive(&msg.into_data())?;
                    }
                }
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    fn macos_automatic_launch_never_registers_a_gui_browser() {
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
        assert!(system_candidates(path).is_empty());
        let shell = program("chrome-headless-shell");
        assert_eq!(system_candidates(path), [shell]);
    }
}
