use std::fs::File;
use std::io::{self, Read};
use std::os::{fd::AsFd, unix::net::UnixStream};

use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::sys::termios::{LocalFlags, SetArg, Termios, tcgetattr, tcsetattr};
use s1_client_core::net::remote::account::{Account, BrowserLogin};
use tokio::sync::mpsc;

struct Keys {
    tty: File,
    original: Termios,
    _stop: UnixStream,
    keys: mpsc::UnboundedReceiver<u8>,
}

impl Keys {
    fn open() -> io::Result<Self> {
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

pub(super) async fn authorize(login: BrowserLogin) -> anyhow::Result<Option<Account>> {
    let url = login.authorize.clone();
    let mut keys = Keys::open()?;
    println!("Press Enter to open your browser, or H to sign in with a device code.");
    let finish = login.finish();
    tokio::pin!(finish);
    loop {
        tokio::select! {
            result = &mut finish => return Ok(Some(result?)),
            _ = tokio::signal::ctrl_c() => anyhow::bail!("Sign-in cancelled"),
            key = keys.keys.recv() => match key.ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))? {
                b'h' | b'H' => return Ok(None),
                b'\n' | b'\r' => {
                    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                    let child = tokio::process::Command::new(opener).arg(url.as_str()).spawn();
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
