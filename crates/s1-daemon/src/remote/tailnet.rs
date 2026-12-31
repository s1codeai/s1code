use crate::{atomic_file::write_atomic, sync::RwLockExt};
use s1_protocol::{
    ErrorCode, RpcError,
    remote::{DirectEndpoint, Network},
};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::RwLock,
};
use tokio::{
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
};

pub(super) struct Direct {
    path: PathBuf,
    target: SocketAddr,
    configurable: bool,
    gate: tokio::sync::Mutex<()>,
    state: RwLock<State>,
}

struct State {
    enabled: bool,
    node: Option<IpAddr>,
    active: Option<Listener>,
}

struct Listener {
    addr: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) fn tailnet(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]),
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

impl Direct {
    pub(super) fn load(home: &Path, target: SocketAddr, configurable: bool) -> io::Result<Self> {
        let path = home.join("tailnet-access.json");
        let enabled = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            target,
            configurable: configurable && target.ip().is_loopback(),
            gate: Default::default(),
            state: RwLock::new(State {
                enabled,
                node: None,
                active: None,
            }),
        })
    }

    pub(super) fn preference(&self) -> Option<bool> {
        let state = self.state.read_locked();
        (self.configurable && (state.node.is_some() || state.enabled)).then_some(state.enabled)
    }

    pub(super) fn endpoint(&self) -> Option<DirectEndpoint> {
        let state = self.state.read_locked();
        let addr = if self.target.ip().is_unspecified() {
            SocketAddr::new(state.node.filter(|ip| ip.is_ipv4())?, self.target.port())
        } else {
            let live = state.active.as_ref()?;
            if live.task.is_finished() {
                return None;
            }
            live.addr
        };
        Some(DirectEndpoint {
            http_base_url: format!("http://{addr}/"),
            kind: Network::Tailnet,
        })
    }

    pub(super) async fn configure(&self, enabled: bool) -> Result<(), RpcError> {
        if !self.configurable {
            return Err(ErrorCode::InvalidParams.into());
        }
        let _guard = self.gate.lock().await;
        let node = if enabled {
            Some(
                super::tailscale::direct_address()
                    .await
                    .ok_or(ErrorCode::TailnetUnavailable)?,
            )
        } else {
            None
        };
        let next = if let Some(ip) = node {
            self.bind(ip).await.map_err(|e| {
                tracing::warn!(%e, "could not bind to Tailscale");
                RpcError::new(ErrorCode::TailnetUnavailable)
            })?
        } else {
            None
        };
        write_atomic(&self.path, |file| {
            serde_json::to_writer(&mut *file, &enabled)?;
            file.sync_all()
        })
        .map_err(RpcError::internal)?;
        let mut state = self.state.write_locked();
        state.enabled = enabled;
        if enabled {
            state.node = node;
            if next.is_some() {
                state.active = next;
            }
        } else {
            state.active = None;
        }
        Ok(())
    }

    pub(super) async fn refresh(&self, node: Option<IpAddr>) {
        let _guard = self.gate.lock().await;
        let ip =
            {
                let mut state = self.state.write_locked();
                state.node = node.filter(|ip| tailnet(*ip));
                if !self.configurable || !state.enabled {
                    return;
                }
                if state.active.as_ref().is_some_and(|live| {
                    Some(live.addr.ip()) != state.node || live.task.is_finished()
                }) {
                    state.active = None;
                }
                let Some(ip) = state.node else { return };
                ip
            };
        match self.bind(ip).await {
            Ok(Some(listener)) => self.state.write_locked().active = Some(listener),
            Ok(None) => (),
            Err(e) => tracing::warn!(%e, "could not restore Tailscale access"),
        }
    }

    async fn bind(&self, ip: IpAddr) -> io::Result<Option<Listener>> {
        let addr = SocketAddr::new(ip, self.target.port());
        if self
            .state
            .read_locked()
            .active
            .as_ref()
            .is_some_and(|l| l.addr == addr && !l.task.is_finished())
        {
            return Ok(None);
        }
        let listener = TcpListener::bind(addr).await?;
        let task = tokio::spawn(forward(listener, self.target));
        Ok(Some(Listener { addr, task }))
    }
}

async fn forward(listener: TcpListener, target: SocketAddr) {
    let mut streams = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept(), if streams.len() < 128 => {
                let Ok((mut socket, from)) = accepted else { break };
                if !tailnet(from.ip()) { continue; }
                streams.spawn(async move {
                    let mut local = TcpStream::connect(target).await?;
                    tokio::io::copy_bidirectional(&mut socket, &mut local).await
                });
            }
            Some(done) = streams.join_next() => {
                match done {
                    Ok(Ok(_)) => (),
                    Ok(Err(e)) => tracing::debug!(%e,"Tailscale connection ended"),
                    Err(e) => tracing::warn!(%e,"Tailscale relay task failed"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_direct_listener_requires_local_consent_and_a_tailnet_address() {
        for ip in [
            "127.0.0.1",
            "192.168.0.3",
            "100.63.10.4",
            "100.128.0.1",
            "::1",
            "fe80::1",
        ] {
            assert!(!tailnet(ip.parse().unwrap()));
        }
        let root = tempfile::tempdir().unwrap();
        let local = "127.0.0.1:0".parse().unwrap();
        let direct = Direct::load(root.path(), local, true).unwrap();
        let ip = "100.65.0.2".parse().unwrap();
        direct.refresh(Some(ip)).await;
        assert_eq!(direct.preference(), Some(false));
        assert!(direct.endpoint().is_none());
        let fixed = Direct::load(root.path(), local, false).unwrap();
        fixed.refresh(Some(ip)).await;
        assert_eq!(fixed.preference(), None);
        assert!(fixed.configure(true).await.is_err());
        assert!(fixed.endpoint().is_none());
        std::fs::write(&direct.path, "unknown").unwrap();
        assert!(Direct::load(root.path(), local, true).is_err());
    }
}
