use std::future::Future;
use std::net::SocketAddr;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};

#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};

struct LinkChange {
    online: bool,
    applied: oneshot::Sender<()>,
}

pub struct Loopback {
    changes: mpsc::Sender<LinkChange>,
    forwarder: JoinHandle<()>,
}

impl Loopback {
    #[cfg(unix)]
    pub fn start(socket: &Path, upstream: PathBuf) -> Self {
        let listener = Arc::new(UnixListener::bind(socket).unwrap());
        Self::forward(
            move || {
                let listener = listener.clone();
                async move { listener.accept().await.map(|(s, _)| s) }
            },
            move || UnixStream::connect(upstream.clone()),
        )
    }

    pub async fn tcp(upstream: SocketAddr) -> (Self, SocketAddr) {
        let listener = Arc::new(TcpListener::bind(("127.0.0.1", 0)).await.unwrap());
        let address = listener.local_addr().unwrap();
        (
            Self::forward(
                move || {
                    let listener = listener.clone();
                    async move { listener.accept().await.map(|(s, _)| s) }
                },
                move || TcpStream::connect(upstream),
            ),
            address,
        )
    }

    fn forward<S, A, C>(
        accept: impl Fn() -> A + Send + 'static,
        connect: impl Fn() -> C + Send + 'static,
    ) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        A: Future<Output = std::io::Result<S>> + Send,
        C: Future<Output = std::io::Result<S>> + Send + 'static,
    {
        let (changes, mut commands) = mpsc::channel::<LinkChange>(1);
        let forwarder = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            let mut online = true;
            loop {
                tokio::select! {
                    biased;
                    command = commands.recv() => {
                        let Some(change) = command else { break };
                        online = change.online;
                        if !online {
                            connections.shutdown().await;
                        }
                        change.applied.send(()).ok();
                    }
                    connection = accept() => {
                        let mut downstream = connection.unwrap();
                        if online {
                            let upstream = connect();
                            connections.spawn(async move {
                                if let Ok(mut upstream) = upstream.await {
                                    let _ = tokio::io::copy_bidirectional(&mut upstream, &mut downstream).await;
                                }
                            });
                        }
                    }
                    _ = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Self { changes, forwarder }
    }

    pub async fn set_online(&self, online: bool) {
        let (applied, done) = oneshot::channel();
        self.changes
            .send(LinkChange { online, applied })
            .await
            .unwrap();
        done.await.unwrap();
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}
