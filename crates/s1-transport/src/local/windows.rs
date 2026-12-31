use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::conn::{Connection, TransportError};

const PIPE_PREFIX: &str = r"\\.\pipe\s1code-";
const PIPE_NAME_LENGTH: usize = PIPE_PREFIX.len() + 32;
const ERROR_PIPE_BUSY: i32 = 231;

pub fn default_socket_path(home: &Path) -> PathBuf {
    home.join("run").join("daemon.sock")
}

fn random_pipe_name() -> io::Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(format!("{PIPE_PREFIX}{:032x}", u128::from_be_bytes(random)))
}

fn read_pipe_name(path: &Path) -> io::Result<String> {
    let mut name = String::new();
    std::fs::File::open(path)?
        .take((PIPE_NAME_LENGTH + 1) as u64)
        .read_to_string(&mut name)?;
    if name.is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    if !name.strip_prefix(PIPE_PREFIX).is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid local pipe name",
        ));
    }
    Ok(name)
}

fn check_stale_pipe(path: &Path) -> io::Result<()> {
    match read_pipe_name(path) {
        Ok(name) => match create_pipe(&name, true) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                Err(io::Error::new(ErrorKind::AddrInUse, error))
            }
            Err(error) => Err(error),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn publish_pipe_name(path: &Path, name: &str) -> io::Result<()> {
    let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(parent)?;
    let mut pointer = tempfile::NamedTempFile::new_in(parent)?;
    pointer.write_all(name.as_bytes())?;
    pointer.persist(path).map_err(|error| error.error)?;
    Ok(())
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
        check_stale_pipe(path)?;
        let name = random_pipe_name()?;
        let pending = create_pipe(&name, true)?;
        publish_pipe_name(path, &name)?;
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

impl Drop for LocalListener {
    fn drop(&mut self) {
        if read_pipe_name(&self.path).is_ok_and(|name| name == self.name)
            && let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %self.path.display(), "could not remove local pipe pointer");
        }
    }
}

pub async fn connect_local(path: &Path) -> Result<Connection, TransportError> {
    let name = read_pipe_name(path)?;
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
