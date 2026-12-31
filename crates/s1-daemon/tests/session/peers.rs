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

use s1_client_core::net::{remote, with_application_home};
use s1_protocol::ops::{
    AccessGet, ComputerClaim, ComputerFinish, ComputerInvite, ComputerRespond, ComputerWait,
    PairIssue, PairRevoke,
};
use s1_protocol::remote::{ComputerAddress, ComputerReceipt, ComputerReply, PairingGrant};

async fn join_computer(host: &Machine, grant: &PairingGrant, computer: bool) -> super::Client {
    let home = tempfile::tempdir().unwrap();
    let link = remote::links(&host.origin, &grant.code, computer)
        .unwrap()
        .1;
    let (handle, inbox) = s1_client_core::net::remote_channel();
    let (updates, rx) = tokio::sync::mpsc::channel(128);
    tokio::spawn(with_application_home(home.path().to_owned(), async move {
        let _home = home;
        let (_wake, signal) = tokio::sync::watch::channel(remote::Wake::default());
        let invite = remote::preview(link.as_str()).await.unwrap();
        assert_eq!(invite.computer, computer);
        let saved = remote::confirm(invite, "Joining desktop".into())
            .await
            .unwrap();
        remote::supervise(saved, inbox, updates, signal).await;
    }));
    let mut client = super::Client::with_updates(handle, rx);
    client
        .until("joined", |c| c.link == super::Link::Online)
        .await;
    client
}

#[tokio::test]
async fn a_computer_invitation_is_distinct_from_an_agent_link_or_device_code() {
    use s1_protocol::ErrorCode;
    let host = Machine::start().await;
    let grant = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let device = host
        .rpc
        .request::<PairIssue>(&Default::default())
        .await
        .unwrap();
    let local = tempfile::tempdir().unwrap();
    with_application_home(local.path().to_owned(), async {
        let ordinary = remote::preview_code(&host.origin, &grant.code)
            .await
            .unwrap();
        assert!(ordinary.descriptor.capabilities.computer_pairing);
        assert!(matches!(
            remote::confirm(ordinary, "Wrong".into()).await,
            Err(remote::Failure::Authentication)
        ));
        let wrong = remote::links(&host.origin, &device.code, true).unwrap().0;
        let computer = remote::preview(wrong.as_str()).await.unwrap();
        assert!(matches!(
            remote::confirm(computer, "Wrong".into()).await,
            Err(remote::Failure::Authentication)
        ));
    })
    .await;
    let wrong = join_computer(&host, &device, false).await;
    let id = DeviceRef {
        id: grant.id.clone(),
    };
    assert_eq!(
        wrong
            .handle
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .unwrap_err()
            .code,
        ErrorCode::PermissionExpired
    );
    let client = join_computer(&host, &grant, true).await;
    assert_eq!(
        client
            .handle
            .request::<ComputerInvite>(&Empty {})
            .await
            .err()
            .unwrap()
            .code,
        ErrorCode::LocalOwnerRequired
    );
    assert_eq!(
        client
            .handle
            .request::<ComputerWait>(&id)
            .await
            .err()
            .unwrap()
            .code,
        ErrorCode::LocalOwnerRequired
    );
    assert_eq!(
        wrong
            .handle
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .unwrap_err()
            .code,
        ErrorCode::PermissionExpired
    );
    let remote_id = uuid::Uuid::new_v4().to_string();
    let mut reply = ComputerReply {
        address: Some(ComputerAddress {
            environment_id: remote_id.clone(),
            code: device.code,
            origins: vec![host.origin.clone()],
        }),
    };
    assert_eq!(
        client
            .handle
            .request::<ComputerRespond>(&reply)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InvalidParams
    );
    reply.address.as_mut().unwrap().origins = vec!["http://100.65.0.12:8000".into()];
    let (answer, ()) = tokio::join!(client.handle.request::<ComputerRespond>(&reply), async {
        let received = host
            .rpc
            .request::<ComputerWait>(&id)
            .await
            .unwrap()
            .address
            .unwrap();
        assert_eq!(received.environment_id, remote_id);
        assert_eq!(
            host.rpc
                .request::<ComputerWait>(&id)
                .await
                .err()
                .unwrap()
                .code,
            ErrorCode::AlreadyExists
        );
        assert_eq!(
            client
                .handle
                .request::<ComputerRespond>(&reply)
                .await
                .unwrap_err()
                .code,
            ErrorCode::AlreadyResolved
        );
        let receipt = ComputerReceipt {
            id: id.id.clone(),
            connected: true,
        };
        assert_eq!(
            client
                .handle
                .request::<ComputerFinish>(&receipt)
                .await
                .unwrap_err()
                .code,
            ErrorCode::LocalOwnerRequired
        );
        host.rpc.request::<ComputerFinish>(&receipt).await.unwrap();
    });
    assert!(answer.unwrap());
    assert_eq!(
        client
            .handle
            .request::<ComputerRespond>(&reply)
            .await
            .unwrap_err()
            .code,
        ErrorCode::PermissionExpired
    );
    assert!(host.list().await.is_empty());
}

#[tokio::test]
async fn only_an_owner_pairing_changes_how_a_host_is_reached_and_any_device_can_leave() {
    use s1_protocol::ErrorCode;
    use s1_protocol::ops::{DeviceLeave, DevicesList, TailnetAccessConfigure};
    use s1_protocol::remote::{NetworkAccessOptions, PairOptions, Scope};
    let host = Machine::start().await;
    let pair = async |owner| {
        let options = PairOptions {
            owner,
            ..Default::default()
        };
        let grant = host.rpc.request::<PairIssue>(&options).await.unwrap();
        join_computer(&host, &grant, false).await
    };
    let (shared, mut owner) = (pair(false).await, pair(true).await);
    let off = NetworkAccessOptions { enabled: false };
    for (client, allowed) in [(&shared, false), (&owner, true)] {
        let access = client.handle.request::<AccessGet>(&Empty {}).await.unwrap();
        assert_eq!(access.scopes.contains(&Scope::RelayConfigure), allowed);
        let changed = client.handle.request::<TailnetAccessConfigure>(&off).await;
        assert_eq!(
            changed.err().map(|error| error.code),
            (!allowed).then_some(ErrorCode::InsufficientScope)
        );
    }
    let active = async || {
        let devices = host.rpc.request::<DevicesList>(&Empty {}).await.unwrap();
        devices.iter().filter(|d| d.active == Some(true)).count()
    };
    assert_eq!(active().await, 2);
    let _closed_before_the_reply = owner.handle.request::<DeviceLeave>(&Empty {}).await;
    owner
        .until("left", |c| matches!(c.link, super::Link::Offline(_)))
        .await;
    assert_eq!(active().await, 1);
    assert_eq!(
        host.rpc
            .request::<DeviceLeave>(&Empty {})
            .await
            .unwrap_err()
            .code,
        ErrorCode::InvalidParams
    );
    drop(shared);
}

#[tokio::test]
async fn a_paired_device_waits_out_a_closed_computer_and_learns_that_it_was_removed() {
    use s1_client_core::net::remote::Failure as Remote;
    use s1_protocol::ops::{DeviceRevoke, SharingConfigure};
    use s1_protocol::remote::SharingOptions;
    let host = Machine::start().await;
    let grant = host.rpc.request::<PairIssue>(&Default::default()).await;
    let mut client = join_computer(&host, &grant.unwrap(), false).await;
    let share = async |enabled| {
        let options = SharingOptions {
            enabled: Some(enabled),
            agents: None,
        };
        host.rpc.request::<SharingConfigure>(&options).await
    };
    share(false).await.unwrap();
    client
        .until("told that the computer is closed", |c| {
            c.failure == Some(Remote::SharingOff)
        })
        .await;
    client.links.clear();
    share(true).await.unwrap();
    client
        .until("back without pairing", |c| c.link == super::Link::Online)
        .await;
    assert!(!client.links.contains(&super::Link::Connecting));
    let access = host.rpc.request::<AccessGet>(&Empty {}).await.unwrap();
    let id = access.devices.unwrap().remove(0).id;
    host.rpc
        .request::<DeviceRevoke>(&DeviceRef { id })
        .await
        .unwrap();
    client
        .until("told that it was removed", |c| {
            c.failure == Some(Remote::DeviceRemoved)
        })
        .await;
}

#[tokio::test]
async fn one_way_computer_access_and_cancellation_never_start_a_return_connection() {
    let host = Machine::start().await;
    let grant = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let id = DeviceRef {
        id: grant.id.clone(),
    };
    let client = join_computer(&host, &grant, true).await;
    assert!(
        !client
            .handle
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .unwrap()
    );
    assert!(
        host.rpc
            .request::<ComputerWait>(&id)
            .await
            .unwrap()
            .address
            .is_none()
    );
    let other = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let pending = DeviceRef { id: other.id };
    host.rpc.request::<PairRevoke>(&pending).await.unwrap();
    assert!(host.rpc.request::<ComputerWait>(&pending).await.is_err());
    assert!(host.list().await.is_empty());
    assert!(
        client
            .handle
            .request::<s1_protocol::ops::RemoteEcho>(&Empty {})
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn losing_the_inviting_app_keeps_the_first_connection_for_a_new_invitation() {
    let host = Machine::start().await;
    let socket = host._home.path().join("issuer.sock");
    let link = super::loopback::Loopback::start(&socket, host._home.path().join("d.sock"));
    let (issuer, _events) = DaemonClient::connect(&socket).await.unwrap();
    issuer.hello("inviting app").await.unwrap();
    let grant = issuer.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let unused = issuer.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let client = join_computer(&host, &grant, true).await;
    let reply = ComputerReply {
        address: Some(ComputerAddress {
            environment_id: uuid::Uuid::new_v4().to_string(),
            code: unused.code,
            origins: vec!["http://100.65.0.12:8000".into()],
        }),
    };
    let (ack, ()) = tokio::join!(client.handle.request::<ComputerRespond>(&reply), async {
        let request = issuer
            .request::<ComputerWait>(&DeviceRef { id: grant.id })
            .await
            .unwrap();
        assert!(request.address.is_some());
        link.set_online(false).await;
    });
    assert_eq!(ack.unwrap_err().code, s1_protocol::ErrorCode::Disconnected);
    let fresh = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let access = host.rpc.request::<AccessGet>(&Empty {}).await.unwrap();
    assert!(!access.links.iter().any(|row| row.id == unused.id));
    client
        .handle
        .request::<ComputerClaim>(&s1_protocol::remote::ComputerClaim {
            code: fresh.code,
            label: "Reconnected desktop".into(),
        })
        .await
        .unwrap();
    assert!(
        !client
            .handle
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .unwrap()
    );
    assert!(
        host.rpc
            .request::<ComputerWait>(&DeviceRef { id: fresh.id })
            .await
            .unwrap()
            .address
            .is_none()
    );
    let after = host.rpc.request::<AccessGet>(&Empty {}).await.unwrap();
    assert_eq!(after.clients.len(), access.clients.len());
    assert!(
        after
            .clients
            .iter()
            .any(|row| row.id == access.clients[0].id && row.name == "Reconnected desktop")
    );
}

#[tokio::test]
async fn an_online_computer_reuses_only_its_own_session_and_an_unspent_invitation() {
    let host = Machine::start().await;
    let ordinary = host
        .rpc
        .request::<PairIssue>(&Default::default())
        .await
        .unwrap();
    let joined = join_computer(&host, &ordinary, false).await;
    let before = host
        .rpc
        .request::<AccessGet>(&Empty {})
        .await
        .unwrap()
        .clients;
    let guest = join_computer(
        &host,
        &host
            .rpc
            .request::<PairIssue>(&Default::default())
            .await
            .unwrap(),
        false,
    )
    .await;
    let grant = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let claim = s1_protocol::remote::ComputerClaim {
        code: grant.code,
        label: "Existing computer".into(),
    };
    let other = s1_protocol::remote::ComputerClaim {
        code: ordinary.code,
        label: "Wrong".into(),
    };
    assert!(
        joined
            .handle
            .request::<ComputerClaim>(&other)
            .await
            .is_err()
    );
    joined
        .handle
        .request::<ComputerClaim>(&claim)
        .await
        .unwrap();
    assert!(guest.handle.request::<ComputerClaim>(&claim).await.is_err());
    assert!(
        guest
            .handle
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .is_err()
    );
    let second = host.rpc.request::<ComputerInvite>(&Empty {}).await.unwrap();
    let pending = s1_protocol::remote::ComputerClaim {
        code: second.code,
        label: "Late".into(),
    };
    assert!(
        joined
            .handle
            .request::<ComputerClaim>(&pending)
            .await
            .is_err()
    );
    joined
        .handle
        .request::<ComputerRespond>(&ComputerReply::default())
        .await
        .unwrap();
    let reply = host
        .rpc
        .request::<ComputerWait>(&DeviceRef { id: grant.id })
        .await
        .unwrap();
    assert!(reply.address.is_none());
    let after = host.rpc.request::<AccessGet>(&Empty {}).await.unwrap();
    let original = after
        .clients
        .iter()
        .find(|row| row.id == before[0].id)
        .unwrap();
    assert_eq!(original.name, "Existing computer");
    assert_eq!(after.clients.len(), before.len() + 1);
    assert!(after.links.iter().any(|link| link.id == second.id));
    assert!(
        joined
            .handle
            .request::<ComputerClaim>(&claim)
            .await
            .is_err()
    );
    host.rpc
        .request::<PairRevoke>(&DeviceRef { id: second.id })
        .await
        .unwrap();
    assert!(
        joined
            .handle
            .request::<ComputerClaim>(&pending)
            .await
            .is_err()
    );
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
                allow_lan: false,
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
                expected_grant_id: None,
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
            allow_lan: false,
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
async fn an_old_unlink_confirmation_does_not_revoke_a_replacement_grant() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    let access = Access::ApprovalRequired;
    let original = a.link(&b, b.issue(access).await, access).await.unwrap();
    let replacement = a.link(&b, b.issue(access).await, access).await.unwrap();
    assert_ne!(original.grant_id, replacement.grant_id);
    let unlink = |grant_id| Remove {
        environment_id: b.id.clone(),
        expected_grant_id: Some(grant_id),
    };
    let reply = a
        .rpc
        .request::<PeerRemove>(&unlink(original.grant_id))
        .await
        .unwrap();
    assert!(reply.changed && !reply.removed && !reply.ended_there);
    let current = a.list().await;
    assert_eq!(current[0].status, Status::Reachable);
    assert_eq!(current[0].access, access);
    assert_eq!(current[0].grant_id, replacement.grant_id);
    let reply = a
        .rpc
        .request::<PeerRemove>(&unlink(replacement.grant_id))
        .await
        .unwrap();
    assert!(reply.removed && reply.ended_there && !reply.changed);
}

#[tokio::test]
async fn relinking_rotates_authorization_and_an_offline_unlink_discards_the_local_secret() {
    let a = Machine::start().await;
    let b = Machine::start().await;
    for access in [
        Access::ReadOnly,
        Access::ApprovalRequired,
        Access::Auto,
        Access::FullAccess,
        Access::AutoAcceptEdits,
    ] {
        a.link(&b, b.issue(access).await, access).await.unwrap();
        assert_eq!(a.list().await[0].access, access);
        let snapshot = b.rpc.request::<AccessGet>(&Empty {}).await.unwrap();
        let active = snapshot
            .clients
            .iter()
            .find(|s| s.revoked_at.is_none())
            .unwrap();
        assert_eq!(json!(active)["peer_access"], json!(access));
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
            allow_lan: false,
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
