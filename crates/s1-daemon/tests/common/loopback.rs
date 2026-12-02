use std::path::{Path, PathBuf};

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
    pub fn start(socket: &Path, upstream: PathBuf) -> Self {
        let listener = UnixListener::bind(socket).unwrap();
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
                    connection = listener.accept() => {
                        let (mut downstream, _) = connection.unwrap();
                        if online {
                            let upstream = upstream.clone();
                            connections.spawn(async move {
                                if let Ok(mut upstream) = UnixStream::connect(upstream).await {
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
