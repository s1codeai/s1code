use s1_client_core::net::remote::account::{Account, BrowserLogin};

#[cfg(unix)]
mod tty {
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::{fd::AsFd, unix::net::UnixStream};

    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::sys::termios::{LocalFlags, SetArg, Termios, tcgetattr, tcsetattr};
    use tokio::sync::mpsc;

    pub(super) struct Keys {
        tty: File,
        original: Termios,
        _stop: UnixStream,
        pub(super) keys: mpsc::UnboundedReceiver<u8>,
    }

    impl Keys {
        pub(super) fn open() -> io::Result<Self> {
            let tty = File::open("/dev/tty")?;
            let original = tcgetattr(&tty)?;
            let mut mode = original.clone();
            mode.local_flags
                .remove(LocalFlags::ICANON | LocalFlags::ECHO);
            let (stop, closed) = UnixStream::pair()?;
            let mut input = tty.try_clone()?;
            let (send, keys) = mpsc::unbounded_channel();
            let result = Self {
                tty,
                original,
                _stop: stop,
                keys,
            };
            tcsetattr(&result.tty, SetArg::TCSANOW, &mode)?;
            std::thread::Builder::new()
                .name("connect-prompt".into())
                .spawn(move || {
                    loop {
                        let mut fds = [
                            PollFd::new(input.as_fd(), PollFlags::POLLIN),
                            PollFd::new(closed.as_fd(), PollFlags::POLLIN),
                        ];
                        match poll(&mut fds, PollTimeout::NONE) {
                            Err(nix::errno::Errno::EINTR) => continue,
                            Ok(_) if fds[1].revents() == Some(PollFlags::empty()) => (),
                            _ => break,
                        }
                        let mut byte = [0];
                        if input.read_exact(&mut byte).is_err() || send.send(byte[0]).is_err() {
                            break;
                        }
                    }
                })?;
            Ok(result)
        }
    }

    impl Drop for Keys {
        fn drop(&mut self) {
            if let Err(error) = tcsetattr(&self.tty, SetArg::TCSANOW, &self.original) {
                eprintln!("Could not restore terminal settings: {error}");
            }
        }
    }
}

#[cfg(not(unix))]
mod tty {
    use std::io::{self, Read};
    use tokio::sync::mpsc;

    pub(super) struct Keys {
        pub(super) keys: mpsc::UnboundedReceiver<u8>,
    }

    impl Keys {
        pub(super) fn open() -> io::Result<Self> {
            let (send, keys) = mpsc::unbounded_channel();
            std::thread::Builder::new()
                .name("connect-prompt".into())
                .spawn(move || {
                    let mut stdin = io::stdin();
                    let mut byte = [0];
                    while stdin.read_exact(&mut byte).is_ok() {
                        if send.send(byte[0]).is_err() {
                            break;
                        }
                    }
                })?;
            Ok(Self { keys })
        }
    }
}

fn open_browser(url: &str) -> std::io::Result<tokio::process::Child> {
    #[cfg(target_os = "macos")]
    {
        tokio::process::Command::new("open").arg(url).spawn()
    }
    #[cfg(target_os = "windows")]
    {
        windows_browser_command(url).spawn()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        tokio::process::Command::new("xdg-open").arg(url).spawn()
    }
}

pub(super) async fn authorize(login: BrowserLogin) -> anyhow::Result<Option<Account>> {
    let url = login.authorize.clone();
    let mut keys = tty::Keys::open()?;
    println!("Press Enter to open your browser, or H to sign in with a device code.");
    let finish = login.finish();
    tokio::pin!(finish);
    loop {
        tokio::select! {
            result = &mut finish => return Ok(Some(result?)),
            _ = tokio::signal::ctrl_c() => anyhow::bail!("Sign-in cancelled"),
            key = keys.keys.recv() => match key.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::UnexpectedEof))? {
                b'h' | b'H' => return Ok(None),
                b'\n' | b'\r' => {
                    let child = open_browser(url.as_str());
                    tokio::spawn(async move {
                        let result = match child { Ok(mut child) => child.wait().await, Err(error) => Err(error) };
                        if !result.is_ok_and(|status| status.success()) {
                            eprintln!("Open the URL manually, or press H to use a device code.");
                        }
                    });
                }
                _ => (),
            }
        }
    }
}

#[cfg(any(windows, test))]
fn windows_browser_command(url: &str) -> tokio::process::Command {
    let program = std::env::var_os("SystemRoot")
        .map(|root| {
            std::path::PathBuf::from(root)
                .join("System32")
                .join("rundll32.exe")
        })
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "rundll32.exe".into());
    let mut command = tokio::process::Command::new(program);
    command.args(["url.dll,FileProtocolHandler", url]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_browser_launch_preserves_the_full_login_url() {
        let url = "https://example.com/authorize?client_id=s1&state=abc&port=1234";
        let command = windows_browser_command(url);
        let command = command.as_std();
        assert_eq!(
            std::path::Path::new(command.get_program()).file_name(),
            Some(std::ffi::OsStr::new("rundll32.exe"))
        );
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["url.dll,FileProtocolHandler", url]
        );
    }
}
