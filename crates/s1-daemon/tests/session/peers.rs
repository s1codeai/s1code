use super::Daemon;
use s1_client_core::net::DaemonClient;
use serde_json::json;

struct Machine {
    _home: tempfile::TempDir,
    _daemon: Daemon,
    origin: String,
    id: String,
    rpc: DaemonClient,
}

impl Machine {
    async fn start() -> Self {
        let home = tempfile::Builder::new()
            .prefix("s1p")
            .tempdir_in("/tmp")
            .unwrap();
        let socket = home.path().join("d.sock");
        let (daemon, bind) = Daemon::start_remote(&home.path().join("s1.db"), &socket);
        let (rpc, _) = DaemonClient::connect(&socket).await.unwrap();
        let hello = rpc.hello("tests").await.unwrap();
        Self {
            origin: format!("http://{bind}"),
            id: hello.environment_id.unwrap(),
            rpc,
            _daemon: daemon,
            _home: home,
        }
    }
}

#[tokio::test]
async fn peer_registration_is_distinct_from_desktop_authorization() {
    let host = Machine::start().await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let reply = http
        .post(format!("{}/oauth/mcp/register", host.origin))
        .json(
            &json!({"client_name":"s1code · Laptop","software_id":"s1code-peer-link",
            "redirect_uris":["http://127.0.0.1/s1code-peer-link"]}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 201);
    let registered: serde_json::Value = reply.json().await.unwrap();
    assert!(registered["client_id"].is_string());
    assert!(!host.id.is_empty());
    let response = http
        .post(format!("{}/mcp", host.origin))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    assert!(
        host.rpc
            .request::<s1_protocol::ops::DevicesList>(&s1_protocol::ops::Empty {})
            .await
            .unwrap()
            .is_empty()
    );
}

use s1_protocol::ops::{
    DeviceRevoke, DevicesList, Empty, PeerCreate, PeerIssue, PeerList, PeerRemove,
};
use s1_protocol::peer::{Access, Create, Failure, Issue, Remove, Status, Summary};
use s1_protocol::remote::DeviceRef;

impl Machine {
    async fn issue(&self, access: Access) -> String {
        self.rpc
            .request::<PeerIssue>(&Issue {
                access,
                label: "Remote agent".into(),
            })
            .await
            .unwrap()
            .code
    }

    async fn link(&self, target: &Self, code: String, access: Access) -> Result<Summary, Failure> {
        self.rpc
            .request::<PeerCreate>(&Create {
                urls: vec![
                    "http://192.168.0.2:7777".into(),
                    self.origin.clone(),
                    target.origin.clone(),
                    target.origin.clone(),
                ],
                pairing_code: code,
                access,
                keep_existing: false,
                expected_environment_id: Some(target.id.clone()),
            })
            .await
            .unwrap()
    }

    async fn list(&self) -> Vec<Summary> {
        self.rpc.request::<PeerList>(&Empty {}).await.unwrap()
    }

    async fn unlink(&self, id: &str) -> s1_protocol::peer::Removed {
        self.rpc
            .request::<PeerRemove>(&Remove {
                environment_id: id.to_owned(),
            })
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn pairing_an_agent_is_directional_and_a_failed_return_link_preserves_it() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    let code = b.issue(Access::ReadOnly).await;
    let wrong = a
        .rpc
        .request::<PeerCreate>(&Create {
            urls: vec![a.origin.clone()],
            pairing_code: code.clone(),
            access: Access::ReadOnly,
            keep_existing: false,
            expected_environment_id: Some(b.id.clone()),
        })
        .await
        .unwrap();
    assert_eq!(wrong, Err(Failure::WrongEnvironment));
    assert_eq!(
        a.link(&b, code.clone(), Access::FullAccess).await,
        Err(Failure::Refused)
    );
    let link = a.link(&b, code.clone(), Access::ReadOnly).await.unwrap();
    assert_eq!(link.urls, std::slice::from_ref(&b.origin));
    assert_eq!(link.environment_id, b.id);
    assert_eq!(link.access, Access::ReadOnly);
    assert_eq!(a.list().await[0].status, Status::Reachable);
    assert!(b.list().await.is_empty());
    assert_eq!(
        b.link(&a, code, Access::ReadOnly).await,
        Err(Failure::Refused)
    );
    assert_eq!(a.list().await[0].status, Status::Reachable);
    b.link(
        &a,
        a.issue(Access::ApprovalRequired).await,
        Access::ApprovalRequired,
    )
    .await
    .unwrap();
    assert_eq!(b.list().await[0].status, Status::Reachable);
    let ended = a.unlink(&b.id).await;
    assert!(ended.removed && ended.ended_there);
    assert!(a.list().await.is_empty());
    assert_eq!(b.list().await[0].status, Status::Reachable);
    let devices = a.rpc.request::<DevicesList>(&Empty {}).await.unwrap();
    let device = devices.iter().find(|d| d.revoked_at.is_none()).unwrap();
    a.rpc
        .request::<DeviceRevoke>(&DeviceRef {
            id: device.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(b.list().await[0].status, Status::Expired);
    assert!(b.unlink(&a.id).await.removed);
    assert!(!b.unlink(&a.id).await.removed);
}

#[tokio::test]
async fn relinking_rotates_authorization_and_an_offline_unlink_discards_the_local_secret() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    for access in [Access::ReadOnly, Access::AutoAcceptEdits] {
        a.link(&b, b.issue(access).await, access).await.unwrap();
        assert_eq!(a.list().await[0].access, access);
        let sessions = b.rpc.request::<DevicesList>(&Empty {}).await.unwrap();
        assert_eq!(
            sessions
                .iter()
                .filter(|device| device.revoked_at.is_none())
                .count(),
            1
        );
    }
    let id = b.id.clone();
    let path = a
        ._home
        .path()
        .join("secrets/peer-links")
        .join(format!("{id}.json"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
        0
    );
    drop(b);
    assert_eq!(a.list().await[0].status, Status::Unreachable);
    let ended = a.unlink(&id).await;
    assert!(ended.removed && !ended.ended_there && !path.exists());
}

#[tokio::test]
async fn only_full_access_can_pair_a_client_and_the_new_session_has_its_own_lifetime() {
    use s1_client_core::net::{remote, with_application_home};
    use s1_protocol::{ops::PeerPair, peer::PairClient};
    let a = Machine::start().await;
    let b = Machine::start().await;
    let ask = PairClient {
        environment_id: b.id.clone(),
        for_link: None,
        client_label: "New viewer".into(),
    };
    a.link(&b, b.issue(Access::Auto).await, Access::Auto)
        .await
        .unwrap();
    assert!(matches!(
        a.rpc.request::<PeerPair>(&ask).await.unwrap(),
        Err(Failure::Refused)
    ));
    a.link(&b, b.issue(Access::FullAccess).await, Access::FullAccess)
        .await
        .unwrap();
    let invitation = a.rpc.request::<PeerPair>(&ask).await.unwrap().unwrap();
    assert_eq!(invitation.environment_id, b.id);
    assert_eq!(invitation.urls, std::slice::from_ref(&b.origin));
    let home = tempfile::tempdir().unwrap();
    with_application_home(home.path().to_owned(), async {
        let preview = remote::preview_code(&b.origin, &invitation.code)
            .await
            .unwrap();
        assert_eq!(preview.descriptor.environment_id, b.id);
        let signed = remote::confirm(preview, "Viewer".into()).await.unwrap();
        assert_eq!(signed.id, b.id);
        let replay = remote::preview_code(&b.origin, &invitation.code)
            .await
            .unwrap();
        assert!(matches!(
            remote::confirm(replay, "Replay".into()).await,
            Err(remote::Failure::Authentication)
        ));
    })
    .await;
    assert!(a.unlink(&b.id).await.ended_there);
    let remaining = b.rpc.request::<DevicesList>(&Empty {}).await.unwrap();
    assert!(
        remaining
            .iter()
            .any(|d| d.label == "Viewer" && d.revoked_at.is_none())
    );
}

impl Machine {
    fn change_saved(&self, target: &Self, update: impl FnOnce(&mut serde_json::Value)) {
        let path = self
            ._home
            .path()
            .join("secrets/peer-links")
            .join(format!("{}.json", target.id));
        let mut data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        update(&mut data["summary"]);
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}

#[tokio::test]
async fn a_stalled_alternate_does_not_hide_a_reachable_renamed_machine() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    let fresh = a
        .link(&b, b.issue(Access::ReadOnly).await, Access::ReadOnly)
        .await
        .unwrap();
    let pending = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    a.change_saved(&b, |summary| {
        summary["urls"] = json!([
            format!("http://{}", pending.local_addr().unwrap()),
            b.origin
        ]);
        summary["label"] = json!("Old machine name");
    });
    let link = &a.list().await[0];
    assert_eq!(link.status, Status::Reachable);
    assert_eq!(link.label, fresh.label);
}

#[tokio::test]
async fn a_gateway_denial_does_not_expire_a_machine_link() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let a = Machine::start().await;
    let b = Machine::start().await;
    a.link(&b, b.issue(Access::ReadOnly).await, Access::ReadOnly)
        .await
        .unwrap();
    let gateway = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    a.change_saved(&b, |summary| {
        summary["urls"] = json!([format!("http://{}", gateway.local_addr().unwrap())]);
    });
    let mock = tokio::spawn(async move {
        let (mut request, _) = gateway.accept().await.unwrap();
        let mut head = [0u8; 4096];
        let len = request.read(&mut head).await.unwrap();
        assert!(head[..len].starts_with(b"GET "));
        request
            .write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 6\r\nConnection: close\r\n\r\nDenied",
            )
            .await
            .unwrap();
    });
    let denied = a.list().await;
    mock.await.unwrap();
    assert_eq!(denied[0].status, Status::Unreachable);
    a.change_saved(&b, |summary| summary["urls"] = json!([b.origin]));
    assert_eq!(a.list().await[0].status, Status::Reachable);
}

#[tokio::test]
async fn unlinking_retracts_unused_pairing_codes_before_their_deadline() {
    use s1_client_core::net::{remote, with_application_home};
    use s1_protocol::{ops::PeerPair, peer::PairClient};
    let a = Machine::start().await;
    let b = Machine::start().await;
    a.link(&b, b.issue(Access::FullAccess).await, Access::FullAccess)
        .await
        .unwrap();
    let ask = PairClient {
        environment_id: b.id.clone(),
        for_link: None,
        client_label: "Prospective viewer".into(),
    };
    let issued = a.rpc.request::<PeerPair>(&ask).await.unwrap().unwrap();
    assert!(a.unlink(&b.id).await.ended_there);
    let home = tempfile::tempdir().unwrap();
    with_application_home(home.path().to_owned(), async {
        let preview = remote::preview_code(&b.origin, &issued.code).await.unwrap();
        assert!(matches!(
            remote::confirm(preview, "Too late".into()).await,
            Err(remote::Failure::Authentication)
        ));
    })
    .await;
}

#[tokio::test]
async fn a_late_return_link_must_not_overwrite_an_existing_authorization() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    a.link(&b, b.issue(Access::ReadOnly).await, Access::ReadOnly)
        .await
        .unwrap();
    let link = a
        .rpc
        .request::<PeerCreate>(&Create {
            urls: vec![b.origin.clone()],
            access: Access::FullAccess,
            pairing_code: b.issue(Access::FullAccess).await,
            expected_environment_id: Some(b.id.clone()),
            keep_existing: true,
        })
        .await
        .unwrap();
    assert_eq!(link, Err(Failure::AlreadyLinked));
    assert_eq!(a.list().await[0].access, Access::ReadOnly);
}

#[tokio::test]
async fn a_link_pairing_through_a_full_access_peer_is_neither_a_desktop_code_nor_a_higher_grant() {
    use s1_client_core::net::{remote, with_application_home};
    use s1_protocol::{ops::PeerPair, peer::PairClient};
    let source = Machine::start().await;
    let via = Machine::start().await;
    let target = Machine::start().await;
    via.link(
        &target,
        target.issue(Access::FullAccess).await,
        Access::FullAccess,
    )
    .await
    .unwrap();
    let ask = PairClient {
        environment_id: target.id.clone(),
        client_label: "Third machine".into(),
        for_link: Some(Access::ReadOnly),
    };
    let issued = via.rpc.request::<PeerPair>(&ask).await.unwrap().unwrap();
    let home = tempfile::tempdir().unwrap();
    with_application_home(home.path().to_owned(), async {
        let preview = remote::preview_code(&target.origin, &issued.code)
            .await
            .unwrap();
        assert!(matches!(
            remote::confirm(preview, "Unexpected".into()).await,
            Err(remote::Failure::Authentication)
        ));
    })
    .await;
    assert_eq!(
        source
            .link(&target, issued.code.clone(), Access::FullAccess)
            .await,
        Err(Failure::Refused)
    );
    source
        .link(&target, issued.code, Access::ReadOnly)
        .await
        .unwrap();
    assert!(via.unlink(&target.id).await.ended_there);
    assert_eq!(source.list().await[0].status, Status::Reachable);
    assert!(target.list().await.is_empty());
}

#[tokio::test]
async fn waiting_for_an_offline_link_keeps_the_clients_other_requests_moving() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    a.link(&b, b.issue(Access::ReadOnly).await, Access::ReadOnly)
        .await
        .unwrap();
    let gate = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    a.change_saved(&b, |summary| {
        summary["urls"] = json!([format!("http://{}", gate.local_addr().unwrap())]);
    });
    let listing = a.list();
    tokio::pin!(listing);
    let (connection, _) = tokio::select! {
        result=gate.accept() =>result.unwrap(),
        _=&mut listing=> panic!("the peer was never probed"),
    };
    let info = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        a.rpc
            .request::<s1_protocol::ops::EnvironmentDescribe>(&Empty {}),
    )
    .await
    .expect("a pending peer probe must not block local metadata")
    .unwrap();
    assert_eq!(info.environment_id, a.id);
    drop(connection);
    assert_eq!(listing.await[0].status, Status::Unreachable);
}

#[tokio::test]
async fn linked_history_requires_a_link_session_and_forbids_browser_origins() {
    let host = Machine::start().await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for browser in [false, true] {
        let mut request = client
            .post(format!("{}/api/peer-link/thread", host.origin))
            .json(&json!({"thread_id":"thr_missing","query":{"type":"watch"}}));
        if browser {
            request = request.header("origin", &host.origin);
        }
        assert_eq!(request.send().await.unwrap().status(), 401);
    }
}

#[tokio::test]
async fn a_pairing_with_insufficient_grants_can_be_retried_at_lower_access() {
    use s1_protocol::{
        ops::PairIssue,
        remote::{PairOptions, Scope},
    };
    let a = Machine::start().await;
    let b = Machine::start().await;
    let invitation = b
        .rpc
        .request::<PairIssue>(&PairOptions {
            scopes: vec![Scope::Read],
            ..Default::default()
        })
        .await
        .unwrap();
    let result = a
        .link(&b, invitation.code.clone(), Access::ApprovalRequired)
        .await;
    assert_eq!(result.unwrap_err().as_str(), "no_permission");
    let link = a.link(&b, invitation.code, Access::ReadOnly).await.unwrap();
    assert_eq!(link.access, Access::ReadOnly);
}
