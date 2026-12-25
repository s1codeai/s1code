#![cfg(unix)]

use s1_protocol::platform::canonicalize;

use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::{self, Principal};
use s1_daemon::service::update::VERSION;
use s1_daemon::store::Store;
use s1_protocol::ops::{
    DaemonInfoGet, DaemonReleaseGet, DaemonRestart, DaemonStop, DaemonUpdate, Empty, EnvSubscribe,
    Hello, HelloParams, HelloResult, PairIssue,
};
use s1_protocol::remote::Grants;
use s1_protocol::rpc::{Request, Response};
use s1_protocol::update::{
    DaemonInstallation, DaemonUpdateFailure, DaemonUpdateParams, RollbackReason,
    UpdateOutcomeStatus,
};
use s1_protocol::{ErrorCode, Op, PROTOCOL_VERSION, ProtocolVersion};
use s1_transport::Connection;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;

const DEADLINE: Duration = Duration::from_secs(15);

async fn request<O: Op>(connection: &mut Connection, params: O::Params) -> Response {
    send(connection, Request::new::<O>("test", &params).unwrap()).await
}

async fn send(connection: &mut Connection, request: Request) -> Response {
    connection.send_json(&request).await.unwrap();
    tokio::time::timeout(DEADLINE, connection.recv_json())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

fn hello(version: ProtocolVersion) -> HelloParams {
    HelloParams {
        version,
        client_name: "test".into(),
        client_version: "0".into(),
        joins_parts: false,
    }
}

fn stage_binary(runtime: &Path, version: &str) -> std::path::PathBuf {
    let version = runtime.join("versions").join(version);
    fs::create_dir_all(&version).unwrap();
    fs::write(version.join(".complete"), []).unwrap();
    version
}

async fn launch_ready(home: &Path, socket: &Path) -> Child {
    start_ready(home, socket, &["service-launcher"]).await
}

async fn start_ready(home: &Path, socket: &Path, args: &[&str]) -> Child {
    let agents = s1_provider::AgentRegistry::builtin()
        .specs()
        .iter()
        .map(|agent| json!({"agent_id": agent.id, "enabled": false}))
        .collect::<Vec<_>>();
    fs::write(
        home.join("settings.json"),
        serde_json::to_vec(&json!({
            "providers_migrated": true,
            "agents": agents,
            "maintenance": {"agent_update_checks": false},
        }))
        .unwrap(),
    )
    .unwrap();
    let mut launcher = tokio::process::Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
        .arg("--home")
        .arg(home)
        .arg("--socket")
        .arg(socket)
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("SHELL", "/bin/sh")
        .env("PATH", "/usr/bin:/bin")
        .env("S1_LOG", "info")
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut logs = BufReader::new(launcher.stderr.take().unwrap()).lines();
    tokio::time::timeout(DEADLINE, async {
        let mut observed = Vec::new();
        loop {
            let line = logs
                .next_line()
                .await
                .unwrap()
                .unwrap_or_else(|| panic!("daemon exited before activation: {observed:?}"));
            if line.contains("remote origin listening") {
                break;
            }
            observed.push(line);
        }
    })
    .await
    .expect("candidate activation deadline");

    launcher
}

#[tokio::test]
async fn desktop_disconnect_keeps_work_alive_and_complete_quit_stops_only_the_local_daemon() {
    use s1_client_core::net::stop_local_for_quit;

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let local = root.path().join("local");
    let other = root.path().join("other");
    fs::create_dir(&local).unwrap();
    fs::create_dir(&other).unwrap();
    let socket = local.join("d.sock");
    let other_socket = other.join("d.sock");
    let args = &["serve", "--supervised"];
    let mut child = start_ready(&local, &socket, args).await;
    let mut peer = start_ready(&other, &other_socket, args).await;
    let mut connection = s1_transport::connect_local(&socket).await.unwrap();
    let mut remote = s1_transport::connect_local(&other_socket).await.unwrap();
    for conn in [&mut connection, &mut remote] {
        assert!(request::<Hello>(conn, hello(PROTOCOL_VERSION)).await.ok);
    }
    drop(connection);
    let mut reopened = s1_transport::connect_local(&socket).await.unwrap();
    assert!(
        request::<Hello>(&mut reopened, hello(PROTOCOL_VERSION))
            .await
            .ok
    );
    let info = request::<DaemonInfoGet>(&mut reopened, Empty {})
        .await
        .decode::<DaemonInfoGet>()
        .unwrap();
    assert_eq!(Some(info.pid), child.id());
    drop(reopened);
    stop_local_for_quit(&socket).await.unwrap();
    assert!(
        tokio::time::timeout(DEADLINE, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(s1_transport::connect_local(&socket).await.is_err());
    assert!(request::<DaemonInfoGet>(&mut remote, Empty {}).await.ok);
    assert!(request::<DaemonStop>(&mut remote, Empty {}).await.ok);
    assert!(
        tokio::time::timeout(DEADLINE, peer.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn an_existing_data_folder_becomes_private_when_the_daemon_starts() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let home = root.path().join("home");
    fs::create_dir(&home).unwrap();
    fs::set_permissions(&home, fs::Permissions::from_mode(0o755)).unwrap();
    let _daemon = start_ready(&home, &home.join("d.sock"), &["serve"]).await;
    let mode = fs::metadata(&home).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[tokio::test]
async fn daemon_stop_acknowledges_then_exits_successfully() {
    for args in [&["serve"][..], &["serve", "--supervised"]] {
        let home = tempfile::Builder::new()
            .prefix("s1stop")
            .tempdir_in("/tmp")
            .unwrap();
        let socket = home.path().join("daemon.sock");
        let mut child = start_ready(home.path(), &socket, args).await;
        let mut conn = s1_transport::connect_local(&socket).await.unwrap();
        assert!(
            request::<Hello>(&mut conn, hello(PROTOCOL_VERSION))
                .await
                .ok
        );
        let info = request::<DaemonInfoGet>(&mut conn, Empty {})
            .await
            .decode::<DaemonInfoGet>()
            .unwrap();
        assert_eq!(info.stop_unavailable, None);
        assert!(request::<DaemonStop>(&mut conn, Empty {}).await.ok);
        assert!(
            tokio::time::timeout(DEADLINE, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        assert!(s1_transport::connect_local(&socket).await.is_err());
        for file in ["remote-port", "connect-port"] {
            let port: u16 = fs::read_to_string(home.path().join(file))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            assert!(
                tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
                    .await
                    .is_err()
            );
        }
    }
}

#[tokio::test]
async fn removing_the_app_stops_the_daemon_it_started() {
    let home = tempfile::Builder::new()
        .prefix("s1gone")
        .tempdir_in("/tmp")
        .unwrap();
    let bundle = home.path().join("s1code.app");
    fs::create_dir(&bundle).unwrap();
    let app = bundle.join("s1code");
    fs::write(&app, []).unwrap();
    let socket = home.path().join("daemon.sock");
    let args = ["serve", "--supervised", "--app", app.to_str().unwrap()];
    let mut child = start_ready(home.path(), &socket, &args).await;
    fs::rename(&bundle, home.path().join("trashed.app")).unwrap();
    assert!(
        tokio::time::timeout(DEADLINE * 2, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(s1_transport::connect_local(&socket).await.is_err());
}

#[tokio::test]
async fn quitting_the_app_stops_an_idle_daemon_but_not_one_open_to_other_devices() {
    let mut daemons = Vec::new();
    for open in [false, true] {
        let home = tempfile::Builder::new()
            .prefix("s1quit")
            .tempdir_in("/tmp")
            .unwrap();
        let app = home.path().join("s1code");
        fs::write(&app, []).unwrap();
        let socket = home.path().join("daemon.sock");
        let args = ["serve", "--supervised", "--app", app.to_str().unwrap()];
        let child = start_ready(home.path(), &socket, &args).await;
        let mut client = s1_transport::connect_local(&socket).await.unwrap();
        assert!(
            request::<Hello>(&mut client, hello(PROTOCOL_VERSION))
                .await
                .ok
        );
        if open {
            let options = serde_json::from_value(json!({})).unwrap();
            assert!(request::<PairIssue>(&mut client, options).await.ok);
        }
        daemons.push((home, socket, child, client));
    }
    let (_open_home, open_socket, _open_child, open_client) = daemons.pop().unwrap();
    let (_home, socket, mut child, client) = daemons.pop().unwrap();
    drop(open_client);
    drop(client);
    assert!(
        tokio::time::timeout(DEADLINE, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(s1_transport::connect_local(&socket).await.is_err());
    assert!(s1_transport::connect_local(&open_socket).await.is_ok());
}

#[tokio::test]
async fn the_stop_command_returns_once_the_daemon_is_gone() {
    let home = tempfile::Builder::new()
        .prefix("s1cli")
        .tempdir_in("/tmp")
        .unwrap();
    let socket = home.path().join("daemon.sock");
    let mut child = start_ready(home.path(), &socket, &["serve", "--supervised"]).await;
    for _ in ["running", "already stopped"] {
        let stopped = tokio::process::Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
            .arg("--home")
            .arg(home.path())
            .arg("--socket")
            .arg(&socket)
            .arg("stop")
            .status();
        assert!(
            tokio::time::timeout(DEADLINE, stopped)
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        assert!(s1_transport::connect_local(&socket).await.is_err());
    }
    assert!(
        tokio::time::timeout(DEADLINE, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

async fn stop_launcher(mut launcher: Child) {
    let pid = nix::unistd::Pid::from_raw(i32::try_from(launcher.id().unwrap()).unwrap());
    nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGTERM).unwrap();
    assert!(
        tokio::time::timeout(DEADLINE, launcher.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn a_host_without_a_service_manager_still_runs_under_the_launcher() {
    let home = tempfile::Builder::new()
        .prefix("s1detach")
        .tempdir_in("/tmp")
        .unwrap();
    let socket = home.path().join("d.sock");
    for _ in 0..2 {
        let args = &["service-launcher", "--detached"];
        let launcher = start_ready(home.path(), &socket, args).await;
        let mut connection = s1_transport::connect_local(&socket).await.unwrap();
        let greeted = request::<Hello>(&mut connection, hello(PROTOCOL_VERSION)).await;
        let greeted = greeted.decode::<Hello>().unwrap();
        assert_eq!(
            greeted.update.installation,
            Some(DaemonInstallation::Service)
        );
        let shown = std::process::Command::new("ps")
            .args(["-ww", "-o", "command=", "-p"])
            .arg(launcher.id().unwrap().to_string())
            .output()
            .unwrap();
        let shown = String::from_utf8(shown.stdout).unwrap();
        assert!(shown.contains("runtime/s1-launcher --home "), "{shown}");
        assert!(shown.trim_end().ends_with("service-launcher"), "{shown}");
        drop(connection);
        stop_launcher(launcher).await;
    }
}

#[tokio::test]
async fn service_update_commits_then_reports_the_launcher_outcome_after_reconnect() {
    let temp = tempfile::Builder::new()
        .prefix("s1u")
        .tempdir_in("/tmp")
        .unwrap();
    let home = canonicalize(temp.path()).unwrap();
    let socket = home.join("daemon.sock");
    let runtime = home.join("runtime");
    let initial = "0.0.0";
    let old = stage_binary(&runtime, initial);
    let candidate = stage_binary(&runtime, VERSION).join("s1-daemon");
    let binary = Path::new(env!("CARGO_BIN_EXE_s1-daemon"));
    fs::copy(binary, candidate).unwrap();
    let command = json!({"type": "request-update", "target_version": VERSION});
    fs::write(old.join("request"), format!("{command}\n")).unwrap();
    s1_provider::testing::install_script(
        &old,
        "s1-daemon",
        r#"#!/bin/sh
set -e
runtime=$(dirname "$0")
printf '{"type":"starting"}\n' >&0
IFS= read -r start <&0
cat "$runtime/request" >&0
IFS= read -r reply <&0
printf '%s\n' "$reply" > "$runtime/accepted"
id=$(printf '%s' "$reply" | cut -d '"' -f 8)
printf '{"type":"restart-ready","update_id":"%s"}\n' "$id" >&0
IFS= read -r stop <&0
"#,
    );
    fs::write(
        runtime.join("service-state.json"),
        serde_json::to_vec(&json!({
            "protocol": 1, "active_version": initial, "pending": null, "outcome": null,
        }))
        .unwrap(),
    )
    .unwrap();
    drop(rusqlite::Connection::open(Store::path(&home)).unwrap());
    let launcher = launch_ready(&home, &socket).await;
    let mut connection = s1_transport::connect_local(&socket).await.unwrap();
    let greeting: HelloResult = request::<Hello>(&mut connection, hello(PROTOCOL_VERSION))
        .await
        .into_result()
        .and_then(|value| serde_json::from_value(value).map_err(s1_protocol::RpcError::internal))
        .unwrap();
    assert_eq!(greeting.daemon_version, VERSION);
    assert_eq!(
        greeting.update.installation,
        Some(DaemonInstallation::Service)
    );
    let info = request::<DaemonInfoGet>(&mut connection, Empty {})
        .await
        .decode::<DaemonInfoGet>()
        .unwrap();
    assert_eq!(info.stop_unavailable, Some(ErrorCode::StopUnsupported));
    assert_eq!(
        request::<DaemonStop>(&mut connection, Empty {})
            .await
            .error
            .unwrap()
            .code,
        ErrorCode::StopUnsupported
    );
    assert!(request::<DaemonInfoGet>(&mut connection, Empty {}).await.ok);
    let outcome = greeting.update_outcome.unwrap();
    assert_eq!(outcome.status, UpdateOutcomeStatus::Committed);
    assert_eq!(outcome.target_version, VERSION);
    assert_eq!(outcome.from_version, initial);
    let accepted: serde_json::Value =
        serde_json::from_slice(&fs::read(old.join("accepted")).unwrap()).unwrap();
    assert_eq!(
        accepted,
        json!({"type": "update-accepted", "update_id": outcome.id})
    );
    let database = rusqlite::Connection::open_with_flags(
        Store::path(&home),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert!(
        database
            .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap()
            > 0
    );
    drop(database);
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(runtime.join("service-state.json")).unwrap()).unwrap();
    assert_eq!(saved["active_version"], VERSION);
    assert_eq!(saved["outcome"], serde_json::to_value(&outcome).unwrap());
    assert!(saved["pending"].is_null());
    drop(connection);
    stop_launcher(launcher).await;
}

#[tokio::test]
async fn service_update_prunes_the_original_runtime_after_two_commits() {
    let temp = tempfile::Builder::new()
        .prefix("s1u")
        .tempdir_in("/tmp")
        .unwrap();
    let home = canonicalize(temp.path()).unwrap();
    let socket = home.join("daemon.sock");
    let runtime = home.join("runtime");
    let initial = "0.0.0";
    let middle = "0.0.1";
    let original = stage_binary(&runtime, initial);
    let previous = stage_binary(&runtime, middle);
    let active = stage_binary(&runtime, VERSION);
    fs::copy(env!("CARGO_BIN_EXE_s1-daemon"), active.join("s1-daemon")).unwrap();
    fs::File::open(original.join(".complete"))
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
        .unwrap();
    for (directory, target) in [(&original, middle), (&previous, VERSION)] {
        fs::write(
            directory.join("request"),
            format!(
                "{}\n",
                json!({"type": "request-update", "target_version": target})
            ),
        )
        .unwrap();
        s1_provider::testing::install_script(
            directory,
            "s1-daemon",
            r#"#!/bin/sh
set -e
runtime=$(dirname "$0")
printf '{"type":"starting"}\n' >&0
IFS= read -r start <&0
case "$S1_SERVICE_LAUNCHER_CONTEXT" in
    *'"trial":null'*) ;;
    *)
        id=$(printf '%s' "$S1_SERVICE_LAUNCHER_CONTEXT" | sed 's/.*"id":"\([^"]*\)".*/\1/')
        printf '{"type":"prepared","update_id":"%s"}\n' "$id" >&0
        IFS= read -r commit <&0
        case "$commit" in
            *'"type":"committed"'*) ;;
            *) exit 2 ;;
        esac
        ;;
esac
cat "$runtime/request" >&0
IFS= read -r reply <&0
id=$(printf '%s' "$reply" | cut -d '"' -f 8)
printf '{"type":"restart-ready","update_id":"%s"}\n' "$id" >&0
IFS= read -r stop <&0
"#,
        );
    }
    fs::write(
        runtime.join("service-state.json"),
        json!({"protocol": 1, "active_version": initial, "pending": null, "outcome": null})
            .to_string(),
    )
    .unwrap();
    drop(Store::open(&Store::path(&home)).unwrap());
    let launcher = launch_ready(&home, &socket).await;
    let mut connection = s1_transport::connect_local(&socket).await.unwrap();
    let greeting: HelloResult = serde_json::from_value(
        request::<Hello>(&mut connection, hello(PROTOCOL_VERSION))
            .await
            .into_result()
            .unwrap(),
    )
    .unwrap();
    let outcome = greeting.update_outcome.unwrap();
    assert_eq!(outcome.status, UpdateOutcomeStatus::Committed);
    assert_eq!(outcome.from_version, middle);
    assert_eq!(outcome.target_version, VERSION);
    drop(connection);
    stop_launcher(launcher).await;
    assert_eq!(
        fs::read_dir(runtime.join("versions"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        [middle.to_owned(), VERSION.to_owned()].into()
    );
    assert_eq!(
        fs::read_dir(runtime.join("database-backups"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn service_update_launcher_restarts_and_restores_an_interrupted_trial() {
    let temp = tempfile::Builder::new()
        .prefix("s1u")
        .tempdir_in("/tmp")
        .unwrap();
    let home = canonicalize(temp.path()).unwrap();
    let socket = home.join("daemon.sock");
    let runtime = home.join("runtime");
    let binary = stage_binary(&runtime, VERSION).join("s1-daemon");
    fs::copy(env!("CARGO_BIN_EXE_s1-daemon"), binary).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let snapshots = runtime.join("database-backups").join(&id);
    fs::create_dir_all(&snapshots).unwrap();
    let database = Store::path(&home);
    drop(Store::open(&database).unwrap());
    {
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection.execute_batch("CREATE TABLE update_fixture (value INTEGER); INSERT INTO update_fixture VALUES (1);").unwrap();
    }
    fs::copy(&database, snapshots.join("database")).unwrap();
    {
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .execute_batch("UPDATE update_fixture SET value = 2;")
            .unwrap();
    }
    let target = "9999.0.0";
    fs::write(runtime.join("service-state.json"), serde_json::to_vec(&json!({
        "protocol": 1,
        "active_version": VERSION,
        "pending": {"id": id, "from_version": VERSION, "target_version": target, "database": database},
        "outcome": null,
    })).unwrap()).unwrap();

    let launcher = launch_ready(&home, &socket).await;
    let mut connection = s1_transport::connect_local(&socket).await.unwrap();
    let greeting = request::<Hello>(&mut connection, hello(PROTOCOL_VERSION))
        .await
        .into_result()
        .unwrap();
    let greeting: HelloResult = serde_json::from_value(greeting).unwrap();
    let outcome = greeting.update_outcome.unwrap();
    assert_eq!(outcome.id, id);
    assert_eq!(outcome.status, UpdateOutcomeStatus::RolledBack);
    assert_eq!(outcome.reason, Some(RollbackReason::RollbackInterrupted));
    let conn = rusqlite::Connection::open_with_flags(
        &database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        conn.query_row("SELECT value FROM update_fixture", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(conn);
    drop(connection);
    stop_launcher(launcher).await;
    assert!(!snapshots.exists());
}

#[tokio::test]
async fn service_update_negotiation_failure_leaves_only_authorized_recovery_operations() {
    for (supervised, installation) in [
        (false, DaemonInstallation::Foreground),
        (true, DaemonInstallation::AppBundled),
    ] {
        let engine = Engine::new(
            Arc::new(Store::open_in_memory().unwrap()),
            Arc::new(Launcher::new(Default::default(), Default::default())),
            "test",
        );
        engine.set_supervised(supervised);
        let current = engine.hello(hello(PROTOCOL_VERSION)).unwrap();
        assert_eq!(current.update.installation, Some(installation));
        assert!(!current.update.self_update);
        let params = DaemonUpdateParams {
            target_version: "9.0.0".into(),
            stage_only: false,
            channel: None,
        };
        for (grants, expected) in [
            (Grants::standard(), ErrorCode::UpdateUnsupported),
            (Grants::read_only(), ErrorCode::InsufficientScope),
        ] {
            let (client, server) = tokio::net::UnixStream::pair().unwrap();
            let task = tokio::spawn(server::handle_as(
                engine.clone(),
                Connection::new(server),
                Principal::PairedClient {
                    session: s1_daemon::rpc::server::SessionRef::new("test".into()),
                    grants,
                },
                std::future::pending(),
            ));
            let mut connection = Connection::new(client);
            let info = request::<DaemonInfoGet>(&mut connection, Empty {}).await;
            assert_eq!(info.error.unwrap().code, ErrorCode::HandshakeRequired);
            let wrong = ProtocolVersion {
                major: PROTOCOL_VERSION.major + 1,
                minor: 0,
            };
            let mismatch = request::<Hello>(&mut connection, hello(wrong)).await;
            let mismatch = mismatch.error.unwrap();
            assert_eq!(mismatch.code, ErrorCode::ProtocolMismatch);
            assert_eq!(mismatch.params["daemon_version"], VERSION);
            assert_eq!(mismatch.params["protocol_version"], json!(PROTOCOL_VERSION));
            assert_eq!(
                mismatch.params["update"]["installation"],
                json!(installation)
            );
            assert_eq!(
                mismatch.params["update"]["daemon_update_denied"].as_bool(),
                (expected == ErrorCode::InsufficientScope).then_some(true)
            );
            assert_eq!(
                mismatch.params["update"]["agent_update_denied"],
                mismatch.params["update"]["daemon_update_denied"]
            );
            assert!(request::<DaemonInfoGet>(&mut connection, Empty {}).await.ok);
            assert_eq!(
                request::<DaemonRestart>(&mut connection, Empty {})
                    .await
                    .error
                    .unwrap()
                    .code,
                ErrorCode::HandshakeRequired
            );
            let bad_release = send(
                &mut connection,
                Request {
                    id: "test".into(),
                    op: DaemonReleaseGet::NAME.into(),
                    params: json!({"channel": false}),
                },
            )
            .await;
            assert_eq!(bad_release.error.unwrap().code, ErrorCode::InvalidParams);
            let unrelated = send(
                &mut connection,
                Request {
                    id: "test".into(),
                    op: EnvSubscribe::NAME.into(),
                    params: json!({}),
                },
            )
            .await;
            assert_eq!(unrelated.error.unwrap().code, ErrorCode::HandshakeRequired);
            let error = request::<DaemonUpdate>(&mut connection, params.clone())
                .await
                .error
                .unwrap();
            assert_eq!(error.code, expected);
            if expected == ErrorCode::UpdateUnsupported {
                let failure: DaemonUpdateFailure =
                    serde_json::from_value(error.params["failure"].clone()).unwrap();
                assert_eq!(failure, DaemonUpdateFailure::NotSupported { installation });
            }
            drop(connection);
            task.await.unwrap();
        }
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        let task = tokio::spawn(server::handle_connection(engine, Connection::new(server)));
        let mut connection = Connection::new(client);
        let wrong = ProtocolVersion {
            major: PROTOCOL_VERSION.major + 1,
            minor: 0,
        };
        assert!(!request::<Hello>(&mut connection, hello(wrong)).await.ok);
        let restart = request::<DaemonRestart>(&mut connection, Empty {}).await;
        if supervised {
            assert!(restart.ok);
        } else {
            assert_eq!(restart.error.unwrap().code, ErrorCode::RestartUnsupported);
        }
        drop(connection);
        task.await.unwrap();
    }
}

#[test]
fn service_update_preflight_checks_database_head_and_launcher_protocol() {
    let temp = tempfile::Builder::new()
        .prefix("s1u")
        .tempdir_in("/tmp")
        .unwrap();
    let database = Store::path(temp.path());
    drop(Store::open(&database).unwrap());
    let invoke = |protocol: &str| {
        let process = std::process::Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
            .arg("--home")
            .arg(temp.path())
            .arg("service-preflight")
            .arg("--database-path")
            .arg(&database)
            .arg("--launcher-protocol")
            .arg(protocol)
            .output()
            .unwrap();
        assert!(
            process.status.success(),
            "{}",
            String::from_utf8_lossy(&process.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&process.stdout).unwrap();
        assert_eq!(result["version"], VERSION);
        result["failure"].clone()
    };
    assert!(invoke("1").is_null());
    assert_eq!(invoke("2"), json!({"code":"launcher_rejected"}));
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .pragma_update(None, "user_version", 9999)
        .unwrap();
    assert_eq!(invoke("1"), json!({"code":"database_ahead"}));
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap(),
        9999
    );
}
