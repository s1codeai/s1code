use std::time::Duration;

use s1_protocol::ErrorCode;

mod common;

#[path = "common/daemon.rs"]
mod daemon;

use daemon::Daemon;

#[tokio::test]
async fn network_access_survives_restart_preserving_the_port_and_explicit_bind() {
    use s1_protocol::ops::{AccessGet, Empty, NetworkAccessConfigure};
    use s1_protocol::remote::NetworkAccessOptions;
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let db = home.path().join("db");
    let start = |bind, supervised| {
        let launcher = common::fake_launcher(Duration::ZERO);
        let (daemon, address) =
            Daemon::start_configured(&db, &socket, launcher, Some((bind, supervised)));
        (daemon, address.unwrap())
    };
    let connect = || async {
        let (client, _events) = s1_client_core::net::DaemonClient::connect(&socket)
            .await
            .unwrap();
        client.hello("test").await.unwrap();
        client
    };
    let status = async |client: &s1_client_core::net::DaemonClient| {
        let s = client
            .request::<AccessGet>(&Empty {})
            .await
            .unwrap()
            .network_access;
        (s.enabled, s.active, s.locked)
    };
    let (daemon, remote) = start(None, true);
    let client = connect().await;
    let port = remote.port();
    assert!(remote.ip().is_loopback());
    assert_eq!(status(&client).await, (false, false, false));
    client
        .request::<NetworkAccessConfigure>(&NetworkAccessOptions { enabled: true })
        .await
        .unwrap();
    assert_eq!(status(&client).await, (true, false, false));
    drop((client, daemon));
    let (daemon, remote) = start(None, true);
    let client = connect().await;
    assert!(remote.ip().is_unspecified());
    assert_eq!(remote.port(), port);
    assert_eq!(status(&client).await, (true, true, false));
    drop((client, daemon));
    let (daemon, _) = start(Some(([127, 0, 0, 1], 0).into()), true);
    let client = connect().await;
    assert_eq!(status(&client).await, (true, false, true));
    let disable = NetworkAccessOptions { enabled: false };
    assert_eq!(
        client
            .request::<NetworkAccessConfigure>(&disable)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InvalidParams
    );
    drop((client, daemon));
    let (daemon, _) = start(None, true);
    let client = connect().await;
    client
        .request::<NetworkAccessConfigure>(&disable)
        .await
        .unwrap();
    assert_eq!(status(&client).await, (false, true, false));
    drop((client, daemon));
    let (_daemon, remote) = start(None, false);
    let client = connect().await;
    assert_eq!(status(&client).await, (false, false, true));
    assert_eq!(remote.port(), port);
    assert_eq!(
        client
            .request::<NetworkAccessConfigure>(&NetworkAccessOptions { enabled: true })
            .await
            .unwrap_err()
            .code,
        ErrorCode::RestartUnsupported
    );
}
