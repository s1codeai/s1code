use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ProjectId;
use s1_protocol::ops::{Empty, EnvSubscribe};
use s1_transport::Connection;

mod common;

#[tokio::test]
async fn lagging_env_subscriber_is_disconnected_to_resync() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, common::fake_launcher(Duration::ZERO), "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, mut events) = DaemonClient::over(Connection::new(client_io));
    client.hello("lag").await.unwrap();
    client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    for _ in 0..5000 {
        engine.hub().publish_env(&EnvEvent::ProjectRemoved {
            project_id: ProjectId::new(),
        });
    }
    let closed = tokio::time::timeout(Duration::from_secs(10), async {
        while events.recv().await.is_some() {}
    })
    .await;
    assert!(closed.is_ok(), "lagged connection stays open");
}
