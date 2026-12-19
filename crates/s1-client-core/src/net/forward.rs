use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use s1_protocol::browser::{FORWARD_CHUNK, FORWARD_LIMIT, ForwardData, ForwardPort, ForwardStream};
use s1_protocol::ops::{ForwardClose, ForwardOpen, ForwardRead, ForwardWrite};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, JoinSet};

use super::SessionHandle;

static NEXT: AtomicU64 = AtomicU64::new(1);
const MAX_PORTS: usize = 128;

pub struct Forwarding {
    session: SessionHandle,
    ports: BTreeMap<u16, Binding>,
    limit: Arc<Semaphore>,
}

struct Binding {
    local: u16,
    task: JoinHandle<()>,
}

impl Drop for Binding {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Forwarding {
    pub fn new(session: SessionHandle) -> Self {
        Self {
            session,
            ports: BTreeMap::new(),
            limit: Arc::new(Semaphore::new(FORWARD_LIMIT)),
        }
    }

    pub async fn sync(
        &mut self,
        requested: &BTreeSet<u16>,
        advertised: &[u16],
    ) -> io::Result<BTreeMap<u16, u16>> {
        if requested.contains(&0) || requested.len() > MAX_PORTS {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut wanted = requested.clone();
        for &port in advertised {
            if wanted.len() == MAX_PORTS {
                break;
            }
            if port >= 1024 {
                wanted.insert(port);
            }
        }
        self.ports
            .retain(|port, binding| wanted.contains(port) && !binding.task.is_finished());
        for remote in wanted {
            if let std::collections::btree_map::Entry::Vacant(entry) = self.ports.entry(remote) {
                let (ipv4, ipv6) = bind(remote).await?;
                let local = ipv4.local_addr()?.port();
                let task = tokio::spawn(accept(
                    ipv4,
                    ipv6,
                    remote,
                    self.session.clone(),
                    self.limit.clone(),
                ));
                entry.insert(Binding { local, task });
            }
        }
        Ok(self.ports.iter().map(|(k, v)| (*k, v.local)).collect())
    }
}

async fn bind(port: u16) -> io::Result<(TcpListener, Option<TcpListener>)> {
    let pair = async |port| {
        let ipv4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let actual = ipv4.local_addr()?.port();
        let ipv6 = match TcpListener::bind((Ipv6Addr::LOCALHOST, actual)).await {
            Ok(listener) => Some(listener),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::AddrNotAvailable | io::ErrorKind::Unsupported
                ) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        Ok((ipv4, ipv6))
    };
    if port >= 1024 && port != 8790 {
        match pair(port).await {
            Ok(listeners) => return Ok(listeners),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                ) => {}
            Err(error) => return Err(error),
        }
    }
    pair(0).await
}

async fn accept(
    ipv4: TcpListener,
    ipv6: Option<TcpListener>,
    port: u16,
    session: SessionHandle,
    limit: Arc<Semaphore>,
) {
    let mut tasks = JoinSet::new();
    loop {
        let next = tokio::select! {
            socket = ipv4.accept() => socket,
            socket = async {
                match &ipv6 {
                    Some(listener) => listener.accept().await,
                    None => std::future::pending().await,
                }
            } => socket,
            Some(result) = tasks.join_next() => {
                if let Err(error) = result {
                    session.note(format_args!("preview task failed: {error}"));
                }
                continue;
            }
        };
        let (socket, _) = match next {
            Ok(next) => next,
            Err(error) => {
                session.note(format_args!("preview listener failed: {error}"));
                return;
            }
        };
        let Ok(slot) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let session = session.clone();
        tasks.spawn(async move {
            let _slot = slot;
            if let Err(error) = relay(socket, &session, port).await {
                session.note(format_args!("preview stream ended: {}", error.kind()));
            }
        });
    }
}

struct Stream<'a> {
    session: &'a SessionHandle,
    key: ForwardStream,
}

impl Drop for Stream<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.session.ask::<ForwardClose>(&self.key) {
            self.session
                .note(format_args!("preview close failed: {}", error.code));
        }
    }
}

async fn relay(socket: TcpStream, session: &SessionHandle, port: u16) -> io::Result<()> {
    let stream = NEXT.fetch_add(1, Ordering::Relaxed);
    let guard = Stream {
        session,
        key: ForwardStream { stream },
    };
    session
        .request::<ForwardOpen>(&ForwardPort { port, stream })
        .await
        .map_err(io::Error::other)?;
    socket.set_nodelay(true)?;
    let (mut reader, mut writer) = socket.into_split();
    let upload = async {
        let mut buffer = vec![0; FORWARD_CHUNK];
        loop {
            let n = reader.read(&mut buffer).await?;
            let data = STANDARD.encode(&buffer[..n]);
            session
                .request::<ForwardWrite>(&ForwardData { stream, data })
                .await
                .map_err(io::Error::other)?;
            if n == 0 {
                return Ok::<(), io::Error>(());
            }
        }
    };
    let download = async {
        loop {
            let bytes = session
                .request::<ForwardRead>(&guard.key)
                .await
                .map_err(io::Error::other)?;
            if bytes.is_empty() {
                return writer.shutdown().await;
            }
            if bytes.len() > FORWARD_CHUNK.div_ceil(3) * 4 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            writer
                .write_all(&STANDARD.decode(bytes).map_err(io::Error::other)?)
                .await?;
        }
    };
    tokio::try_join!(upload, download)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn occupied_port_is_remapped_and_shared_until_the_last_request_leaves() {
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = occupied.local_addr().unwrap().port();
        let (session, _inbox) = super::super::channel();
        let mut forwards = Forwarding::new(session);
        let requested = BTreeSet::from([port]);
        let map = forwards.sync(&requested, &[port, port]).await.unwrap();
        let local = map[&port];
        assert_ne!(local, port);
        assert_eq!(forwards.sync(&requested, &[]).await.unwrap()[&port], local);
        assert!(
            forwards
                .sync(&BTreeSet::new(), &[])
                .await
                .unwrap()
                .is_empty()
        );
        assert!(forwards.sync(&BTreeSet::from([0]), &[]).await.is_err());
    }
}
