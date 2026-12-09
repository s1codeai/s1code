use std::io::{self, ErrorKind};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::conn::{Connection, TransportError};

const ERROR_PIPE_BUSY: i32 = 231;

pub fn default_socket_path(home: &Path) -> PathBuf {
    home.join("run").join("daemon.sock")
}

fn pipe_name(path: &Path) -> String {
    const FNV_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const FNV_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let hash = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .fold(FNV_OFFSET, |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(FNV_PRIME)
        });
    format!(r"\\.\pipe\s1code-{hash:032x}")
}

fn create_pipe(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    ServerOptions::new()
        .first_pipe_instance(first)
        .reject_remote_clients(true)
        .create(name)
}

pub struct LocalListener {
    pending: Mutex<NamedPipeServer>,
    name: String,
    path: PathBuf,
}

impl LocalListener {
    pub async fn bind(path: &Path) -> Result<Self, TransportError> {
        let name = pipe_name(path);
        let pending = create_pipe(&name, true).map_err(|error| {
            if error.kind() == ErrorKind::PermissionDenied {
                io::Error::new(ErrorKind::AddrInUse, error)
            } else {
                error
            }
        })?;
        Ok(Self {
            pending: Mutex::new(pending),
            name,
            path: path.to_owned(),
        })
    }

    pub async fn accept(&self) -> Result<Connection, TransportError> {
        let mut pending = self.pending.lock().await;
        let connected = pending.connect().await;
        let next = create_pipe(&self.name, false)?;
        let accepted = std::mem::replace(&mut *pending, next);
        connected?;
        Ok(Connection::new(accepted))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub async fn connect_local(path: &Path) -> Result<Connection, TransportError> {
    let name = pipe_name(path);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match ClientOptions::new().open(&name) {
            Ok(client) => return Ok(Connection::new(client)),
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline =>
            {
                sleep(Duration::from_millis(10)).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
}
