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

#[tokio::test]
async fn a_slow_reader_with_many_requests_in_flight_stays_connected() {
    use s1_protocol::ops::{GitStatusRefresh, Hello, HelloParams};
    use s1_protocol::rpc::{Op, Request, ServerMessage};

    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, common::fake_launcher(Duration::ZERO), "test");
    let (client_io, server_io) = tokio::io::duplex(4096);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let mut client = Connection::new(client_io);
    let hello = HelloParams {
        version: s1_protocol::PROTOCOL_VERSION,
        client_name: "slow".into(),
        client_version: "test".into(),
        joins_parts: false,
    };
    client
        .send_json(&Request::new::<Hello>("hello", &hello).unwrap())
        .await
        .unwrap();
    client.recv_json::<ServerMessage>().await.unwrap().unwrap();
    client
        .send_json(&Request::new::<EnvSubscribe>("env", &Empty {}).unwrap())
        .await
        .unwrap();
    client.recv_json::<ServerMessage>().await.unwrap().unwrap();

    const EVENTS: usize = 300;
    const DETACHED: usize = 100;
    for _ in 0..EVENTS {
        engine.hub().publish_env(&EnvEvent::ProjectRemoved {
            project_id: ProjectId::new(),
        });
    }
    for index in 0..DETACHED {
        let request = Request {
            id: format!("detached-{index}"),
            op: GitStatusRefresh::NAME.into(),
            params: serde_json::json!({}),
        };
        client.send_json(&request).await.unwrap();
    }
    client
        .send_json(&Request::new::<Hello>("inline", &hello).unwrap())
        .await
        .unwrap();

    let (mut events, mut replies) = (0, 0);
    let drained = tokio::time::timeout(Duration::from_secs(10), async {
        while events < EVENTS || replies < DETACHED + 1 {
            match client.recv_json::<ServerMessage>().await.unwrap() {
                Some(ServerMessage::Event(_)) => events += 1,
                Some(ServerMessage::Response(_)) => replies += 1,
                None => break,
            }
        }
    })
    .await;
    assert!(drained.is_ok(), "the daemon stopped answering");
    assert_eq!((events, replies), (EVENTS, DETACHED + 1));
}
