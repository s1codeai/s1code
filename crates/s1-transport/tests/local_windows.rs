#![cfg(windows)]

use std::io::ErrorKind;
use std::time::Duration;

use s1_transport::{LocalListener, TransportError, connect_local, default_socket_path};
use serde_json::{Value, json};

#[tokio::test]
async fn local_pipe_serves_overlapping_connections_and_releases_its_name() {
    let home = tempfile::tempdir().unwrap();
    let path = default_socket_path(home.path());
    let listener = LocalListener::bind(&path).await.unwrap();
    assert_eq!(listener.path(), path);
    assert!(matches!(
        LocalListener::bind(&path).await,
        Err(TransportError::Io(error)) if error.kind() == ErrorKind::AddrInUse
    ));
    drop(listener);
    let listener = LocalListener::bind(&path).await.unwrap();

    let clients = async {
        let (first, second) = tokio::join!(connect_local(&path), connect_local(&path));
        let mut first = first.unwrap();
        let mut second = second.unwrap();
        first.send_json(&json!("first")).await.unwrap();
        second.send_json(&json!("second")).await.unwrap();
        assert_eq!(
            first.recv_json::<Value>().await.unwrap(),
            Some(json!("first"))
        );
        assert_eq!(
            second.recv_json::<Value>().await.unwrap(),
            Some(json!("second"))
        );
    };
    let server = async {
        let (first, second) = tokio::join!(listener.accept(), listener.accept());
        let mut connections = [first.unwrap(), second.unwrap()];
        for connection in &mut connections {
            let request = connection.recv_json::<Value>().await.unwrap().unwrap();
            connection.send_json(&request).await.unwrap();
        }
        connections
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(clients, server)
    })
    .await
    .unwrap();
}
