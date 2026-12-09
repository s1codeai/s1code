use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

use crate::conn::{Connection, TransportError};

pub fn default_socket_path(home: &Path) -> PathBuf {
    home.join("run").join("daemon.sock")
}

pub struct LocalListener {
    listener: UnixListener,
    path: PathBuf,
}

impl LocalListener {
    pub async fn bind(path: &Path) -> Result<Self, TransportError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent)?;
            restrict_dir(parent)?;
        }
        if path.exists() {
            if UnixStream::connect(path).await.is_ok() {
                return Err(TransportError::Io(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "daemon socket already in use",
                )));
            }
            std::fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
        restrict_socket(path)?;
        Ok(Self {
            listener,
            path: path.to_owned(),
        })
    }

    pub async fn accept(&self) -> Result<Connection, TransportError> {
        self.accept_owner(nix::unistd::geteuid().as_raw()).await
    }

    async fn accept_owner(&self, owner: u32) -> Result<Connection, TransportError> {
        let (stream, _) = self.listener.accept().await?;
        if stream.peer_cred()?.uid() != owner {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        }
        Ok(Connection::new(stream))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for LocalListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub async fn connect_local(path: &Path) -> Result<Connection, TransportError> {
    let stream = UnixStream::connect(path).await?;
    Ok(Connection::new(stream))
}

#[cfg(unix)]
fn restrict_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(unix)]
fn restrict_socket(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[tokio::test]
    async fn local_socket_roundtrip_and_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run").join("daemon.sock");
        let listener = LocalListener::bind(&path).await.unwrap();
        let server = tokio::spawn(async move {
            let mut conn = listener.accept().await.unwrap();
            let msg: Value = conn.recv_json().await.unwrap().unwrap();
            conn.send_json(&json!({ "echo": msg })).await.unwrap();
            listener
        });
        let mut client = connect_local(&path).await.unwrap();
        client.send_json(&json!({ "op": "ping" })).await.unwrap();
        let reply: Value = client.recv_json().await.unwrap().unwrap();
        assert_eq!(reply["echo"]["op"], "ping");

        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        drop(server.await.unwrap());
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn local_owner_admission_requires_matching_peer_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        let listener = LocalListener::bind(&path).await.unwrap();
        let peer = UnixStream::connect(&path).await.unwrap();
        let different_owner = peer.peer_cred().unwrap().uid() ^ 1;
        assert!(matches!(listener.accept_owner(different_owner).await,
            Err(TransportError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied));
    }

    #[tokio::test]
    async fn leaves_an_existing_parent_directory_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let _listener = LocalListener::bind(&dir.path().join("d.sock"))
            .await
            .unwrap();
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[tokio::test]
    async fn refuses_to_steal_a_live_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("d.sock");
        let _first = LocalListener::bind(&path).await.unwrap();
        assert!(LocalListener::bind(&path).await.is_err());
    }

    #[tokio::test]
    async fn replaces_a_stale_socket_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("d.sock");
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        let _listener = LocalListener::bind(&path).await.unwrap();
    }
}
