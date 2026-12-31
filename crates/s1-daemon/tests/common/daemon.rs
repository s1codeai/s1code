use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server;
use s1_daemon::store::Store;
use s1_transport::LocalListener;
use tokio::runtime::Runtime;

pub struct Daemon {
    runtime: Option<Runtime>,
}

impl Daemon {
    pub fn start_configured(
        db: &Path,
        socket: &Path,
        launcher: Arc<Launcher>,
        remote: Option<(Option<SocketAddr>, bool)>,
    ) -> (Self, Option<SocketAddr>) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (db, socket) = (db.to_owned(), socket.to_owned());
        let (ready, started) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            let listener = LocalListener::bind(&socket).await.unwrap();
            let store = Arc::new(Store::open(&db).unwrap());
            let engine = Engine::with_clock(
                store,
                launcher,
                "test",
                s1_daemon::clock::Clock::fixed(std::time::SystemTime::now()),
            );
            let prepared = if let Some((bind, supervised)) = remote {
                engine.set_supervised(supervised);
                engine.set_paths(s1_daemon::engine::DaemonPaths {
                    home: db.parent().unwrap().to_owned(),
                    ..Default::default()
                });
                Some(
                    s1_daemon::remote::prepare(&engine, bind, db.parent().unwrap())
                        .await
                        .unwrap(),
                )
            } else {
                None
            };
            engine.recover().unwrap();
            engine.refresh_agents().await;
            engine.start_mcp().await.unwrap();
            let address = prepared.map(|origin| origin.activate(engine.clone()));
            ready.send(address).unwrap();
            server::serve(engine, listener).await;
        });
        let remote = started.recv_timeout(Duration::from_secs(10)).unwrap();
        (
            Self {
                runtime: Some(runtime),
            },
            remote,
        )
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            std::thread::spawn(move || runtime.shutdown_timeout(Duration::from_secs(10)))
                .join()
                .unwrap();
        }
    }
}
