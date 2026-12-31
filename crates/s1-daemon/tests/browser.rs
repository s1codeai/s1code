use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::time::Duration;

use futures::StreamExt;
use s1_client_core::net::forward::Forwarding;
use s1_client_core::net::{Link, SessionConfig, SessionHandle, Update, channel, run};
use s1_protocol::browser::{FORWARD_CHUNK, FORWARD_WINDOW, ForwardPort, ForwardStream};
use s1_protocol::ops::{
    Empty, ForwardClose, ForwardOpen, ForwardRead, ForwardSubscribe, ForwardUnsubscribe,
};
use s1_protocol::{ErrorCode, StreamId};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

mod common;
#[path = "common/daemon.rs"]
mod daemon;

async fn connect(socket: &std::path::Path) -> (SessionHandle, mpsc::Receiver<Update>) {
    let (handle, inbox) = channel();
    let (tx, mut updates) = mpsc::channel(128);
    let config = SessionConfig {
        socket: socket.to_owned(),
        launch: None,
        client_name: "browser-test".into(),
        client_version: "0".into(),
    };
    tokio::spawn(run(config, inbox, tx));
    while !matches!(updates.recv().await.unwrap(), Update::Link(Link::Online)) {}
    (handle, updates)
}

#[tokio::test]
async fn preview_forwards_binary_traffic_in_both_directions_and_releases_the_socket() {
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, _) = daemon::Daemon::start_configured(
        &home.path().join("db"),
        &socket,
        common::fake_launcher(Duration::ZERO),
        None,
    );
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let remote = server.local_addr().unwrap().port();
    let (handle, mut updates) = connect(&socket).await;
    handle.request::<ForwardSubscribe>(&Empty {}).await.unwrap();
    let ports: Vec<u16> = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Update::Event(frame) = updates.recv().await.unwrap()
                && frame.stream == StreamId::ForwardPorts
            {
                return serde_json::from_value(frame.event).unwrap();
            }
        }
    })
    .await
    .unwrap();
    assert!(ports.contains(&remote), "{ports:?}");
    handle
        .request::<ForwardUnsubscribe>(&Empty {})
        .await
        .unwrap();
    let mut table = Forwarding::new(handle);
    let local = table.sync(&BTreeSet::from([remote]), &[]).await.unwrap()[&remote];
    assert_ne!(remote, local);
    let exercise = async {
        let mut user = TcpStream::connect((Ipv4Addr::LOCALHOST, local))
            .await
            .unwrap();
        let (mut target, peer) = server.accept().await.unwrap();
        assert!(peer.ip().is_loopback());
        target.write_all(b"ready").await.unwrap();
        let mut greeting = [0; 5];
        user.read_exact(&mut greeting).await.unwrap();
        assert_eq!(&greeting, b"ready");
        let request = [0, 255, 17, 34].repeat(FORWARD_CHUNK);
        let mut bytes = Vec::new();
        let send = async {
            user.write_all(&request).await.unwrap();
            user.shutdown().await.unwrap();
        };
        let receive = async { target.read_to_end(&mut bytes).await.unwrap() };
        tokio::join!(send, receive);
        assert_eq!(bytes, request);
        let response: Vec<u8> = (0..2 * FORWARD_WINDOW * FORWARD_CHUNK / 4)
            .flat_map(|word| (word as u32).to_le_bytes())
            .collect();
        let mut result = Vec::new();
        let send = async {
            target.write_all(&response).await.unwrap();
            target.shutdown().await.unwrap();
        };
        let receive = async { user.read_to_end(&mut result).await.unwrap() };
        tokio::join!(send, receive);
        assert!(result == response, "{} bytes arrived", result.len());
        let mut second = TcpStream::connect((Ipv4Addr::LOCALHOST, local))
            .await
            .unwrap();
        let (mut target, _) = server.accept().await.unwrap();
        drop(table);
        let mut byte = [0];
        assert_eq!(target.read(&mut byte).await.unwrap(), 0);
        assert_eq!(second.read(&mut byte).await.unwrap(), 0);
    };
    tokio::time::timeout(Duration::from_secs(10), exercise)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_full_window_of_reads_is_answered_in_order_and_after_the_end() {
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, _) = daemon::Daemon::start_configured(
        &home.path().join("db"),
        &socket,
        common::fake_launcher(Duration::ZERO),
        None,
    );
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = server.local_addr().unwrap().port();
    let (handle, _updates) = connect(&socket).await;
    let open = ForwardPort { port, stream: 1 };
    handle.request::<ForwardOpen>(&open).await.unwrap();
    let (mut target, _) = server.accept().await.unwrap();
    let key = ForwardStream { stream: 1 };
    let mut reads: futures::stream::FuturesOrdered<_> = (0..FORWARD_WINDOW)
        .map(|_| handle.request::<ForwardRead>(&key))
        .collect();
    let exercise = async {
        assert!(futures::poll!(reads.next()).is_pending());
        handle
            .request::<ForwardUnsubscribe>(&Empty {})
            .await
            .unwrap();
        target.write_all(b"page").await.unwrap();
        assert_eq!(reads.next().await.unwrap().unwrap(), "cGFnZQ==");
        target.shutdown().await.unwrap();
        while let Some(rest) = reads.next().await {
            assert_eq!(rest.unwrap(), "");
        }
    };
    tokio::time::timeout(Duration::from_secs(10), exercise)
        .await
        .unwrap();
}

#[tokio::test]
async fn forwarding_is_connection_local_and_cannot_choose_another_host() {
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, _) = daemon::Daemon::start_configured(
        &home.path().join("db"),
        &socket,
        common::fake_launcher(Duration::ZERO),
        None,
    );
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = server.local_addr().unwrap().port();
    let (first, _events) = connect(&socket).await;
    let (second, _other) = connect(&socket).await;
    let open = ForwardPort { port, stream: 1 };
    assert!(
        serde_json::from_value::<ForwardPort>(
            serde_json::json!({"port":port,"stream":1,"host":"example.org"})
        )
        .is_err()
    );
    assert_eq!(
        first
            .request::<ForwardOpen>(&ForwardPort { port: 0, stream: 2 })
            .await
            .unwrap_err()
            .code,
        ErrorCode::InvalidParams
    );
    first.request::<ForwardOpen>(&open).await.unwrap();
    let (mut target, _) = server.accept().await.unwrap();
    let key = ForwardStream {
        stream: open.stream,
    };
    assert_eq!(
        second.request::<ForwardRead>(&key).await.unwrap_err().code,
        ErrorCode::BrowserClosed
    );
    second.request::<ForwardClose>(&key).await.unwrap();
    assert_eq!(
        first.request::<ForwardOpen>(&open).await.unwrap_err().code,
        ErrorCode::InvalidParams
    );
    target.write_all(b"ok").await.unwrap();
    assert_eq!(first.request::<ForwardRead>(&key).await.unwrap(), "b2s=");
    first.request::<ForwardClose>(&key).await.unwrap();
    assert_eq!(target.read(&mut [0]).await.unwrap(), 0);
}
