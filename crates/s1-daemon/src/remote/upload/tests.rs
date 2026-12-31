use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_protocol::attachment::Attachment;
use s1_protocol::ids::ClientMsgId;
use s1_protocol::model::AgentKind;
use s1_protocol::ops::{
    AttachmentDiscard, AttachmentDiscardParams, AttachmentPrepare, AttachmentStore,
    AttachmentStoreParams, AttachmentUpload, AttachmentUploadParams, MessageAccepted, MessageSend,
    MessageSendParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
};
use s1_protocol::remote::UPLOAD;
use s1_provider::fake::FakeProvider;
use s1_provider::{AgentRegistry, AgentSpec, Env};
use s1_transport::Connection;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::agent::launcher::Launcher;
use crate::engine::DaemonPaths;
use crate::remote::Proof;
use crate::rpc::server::{self, Principal, SessionRef};
use crate::store::Store;
use crate::store::remote::Issue;

struct Host {
    engine: Arc<Engine>,
    address: SocketAddr,
    http: reqwest::Client,
    files: PathBuf,
}

struct Peer {
    rpc: DaemonClient,
    session: String,
    device: String,
}

impl Host {
    async fn start(files: &Path, home: &Path) -> Self {
        let registry =
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
        let launcher = Launcher::new(registry, Env::new())
            .with_provider(AgentKind::Fake, Arc::new(FakeProvider::new(Duration::ZERO)));
        let engine = Engine::new(
            Arc::new(Store::open(&files.join("s1.db")).unwrap()),
            Arc::new(launcher),
            "test",
        );
        engine.set_paths(DaemonPaths {
            home: files.to_owned(),
            ..Default::default()
        });
        engine.refresh_agents().await;
        let address = crate::remote::listen(engine.clone(), (Ipv4Addr::LOCALHOST, 0).into(), home)
            .await
            .unwrap();
        Self {
            engine,
            address,
            http: crate::http::loopback().build().unwrap(),
            files: attachments::dir(files),
        }
    }

    fn pair(&self, device: &str) -> Peer {
        let store = self.engine.store();
        let now = self.engine.clock().now_ms();
        let code = uuid::Uuid::new_v4().to_string();
        let soon = now + 60_000;
        store
            .grant(
                &code,
                &Default::default(),
                &Grants::standard(),
                now,
                soon,
                None,
            )
            .unwrap();
        let proof = |step: &str| Proof {
            key: device.into(),
            jti: format!("{code}-{step}"),
            expires: soon,
        };
        store
            .exchange(Issue {
                code: &code,
                label: device,
                digest: &code,
                proof: Some(&proof("exchange")),
                requested: None,
                machine: None,
                ask: false,
                now,
                expires: now + 3_600_000,
            })
            .unwrap();
        store
            .ticket(&code, &code, Some(&proof("ticket")), now, soon, false)
            .unwrap();
        let admitted = store
            .admit(&code, Some(&proof("socket")), now, false)
            .unwrap();
        let (client, conn) = tokio::io::duplex(64 * 1024);
        tokio::spawn(server::handle_as(
            self.engine.clone(),
            Connection::new(conn),
            Principal::PairedClient {
                grants: admitted.grants,
                session: SessionRef::new(admitted.id.clone()),
            },
            std::future::pending(),
        ));
        Peer {
            rpc: DaemonClient::over(Connection::new(client)).0,
            session: admitted.id,
            device: admitted.device,
        }
    }

    async fn send(&self, token: &str, start: usize, bytes: &[u8]) -> (u16, serde_json::Value) {
        let request = self
            .http
            .post(format!("http://{}{UPLOAD}", self.address))
            .bearer_auth(token)
            .header(UPLOAD_OFFSET, start)
            .body(bytes.to_vec());
        let reply = crate::http::send(request).await.unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap())
    }

    async fn begin(&self, token: &str, start: usize, len: usize) -> TcpStream {
        let mut stream = TcpStream::connect(self.address).await.unwrap();
        let head = format!(
            "POST {UPLOAD} HTTP/1.1\r\nhost: {}\r\nauthorization: Bearer {token}\r\n\
             {UPLOAD_OFFSET}: {start}\r\ncontent-length: {len}\r\nexpect: 100-continue\r\n\
             connection: close\r\n\r\n",
            self.address,
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        let mut go = [0; b"HTTP/1.1 100 Continue\r\n\r\n".len()];
        stream.read_exact(&mut go).await.unwrap();
        assert_eq!(&go, b"HTTP/1.1 100 Continue\r\n\r\n");
        stream
    }

    fn stored(&self, attachment: &Attachment) -> Option<Vec<u8>> {
        std::fs::read(self.files.join(attachments::relative_path(attachment))).ok()
    }

    fn partial(&self, attachment: &Attachment) -> bool {
        partial_path(&self.files, &attachment.id).exists()
    }
}

impl Peer {
    async fn prepare(&self, size_bytes: usize) -> UploadGrant {
        self.rpc.hello("peer").await.unwrap();
        self.rpc
            .request::<AttachmentPrepare>(&AttachmentPrepareParams {
                name: "shot.png".into(),
                mime_type: "image/PNG".into(),
                size_bytes: size_bytes as u64,
            })
            .await
            .unwrap()
    }

    async fn upload(&self) -> Result<Attachment, RpcError> {
        self.rpc.hello("peer").await.unwrap();
        self.rpc
            .request::<AttachmentUpload>(&AttachmentUploadParams {
                name: "shot.png".into(),
                mime_type: "image/png".into(),
                data_base64: "aGVsbG8=".into(),
            })
            .await
    }

    async fn discard(&self, attachment: &Attachment) {
        self.rpc
            .request::<AttachmentDiscard>(&AttachmentDiscardParams {
                attachment_ids: vec![attachment.id.clone()],
            })
            .await
            .unwrap();
    }

    async fn message(
        &self,
        workspace: &Path,
        attachment: &Attachment,
    ) -> Result<MessageAccepted, RpcError> {
        self.rpc.hello("peer").await.unwrap();
        let root = workspace.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&root).unwrap();
        let project = self
            .rpc
            .request::<ProjectCreate>(&ProjectCreateParams {
                workspace_root: root.display().to_string(),
                name: None,
                default_agent_id: None,
                tracked_folders: Vec::new(),
            })
            .await
            .unwrap();
        let create: ThreadCreateParams = serde_json::from_value(serde_json::json!({
            "project_id": project.project_id,
            "agent_id": "fake",
        }))
        .unwrap();
        let thread = self.rpc.request::<ThreadCreate>(&create).await.unwrap();
        self.rpc
            .request::<MessageSend>(&MessageSendParams {
                follow_up: None,
                thread_id: thread.thread_id,
                client_msg_id: ClientMsgId::from_raw(uuid::Uuid::new_v4().to_string()),
                text: "look".into(),
                title_seed: None,
                fresh_context: false,
                context: None,
                attachments: vec![attachment.clone()],
            })
            .await
    }
}

fn picture(len: usize) -> Vec<u8> {
    (0..len).map(|at| (at % 251) as u8).collect()
}

fn received(reply: (u16, serde_json::Value)) -> u64 {
    assert_eq!(reply.0, 200, "{}", reply.1);
    serde_json::from_value::<UploadReceipt>(reply.1)
        .unwrap()
        .received
}

#[test]
fn a_full_disk_has_its_own_answer() {
    let reply = |kind: ErrorKind| {
        Refusal::disk(&std::io::Error::from(kind))
            .reply()
            .unwrap()
            .status()
            .as_u16()
    };
    assert_eq!(reply(ErrorKind::StorageFull), 507);
    assert_eq!(reply(ErrorKind::QuotaExceeded), 507);
    assert_eq!(reply(ErrorKind::PermissionDenied), 500);
}

#[tokio::test]
async fn pieces_in_any_order_become_one_file_and_repeats_change_nothing() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let bytes = picture(300_000);
    let grant = peer.prepare(bytes.len()).await;
    assert_eq!(grant.attachment.mime_type, "image/png");

    let piece = |start: usize| &bytes[start..(start + 100_000)];
    assert_eq!(
        received(host.send(&grant.token, 200_000, piece(200_000)).await),
        100_000
    );
    assert_eq!(
        received(host.send(&grant.token, 0, piece(0)).await),
        200_000
    );
    assert_eq!(
        received(host.send(&grant.token, 0, piece(0)).await),
        200_000
    );
    assert_eq!(host.stored(&grant.attachment), None);
    let early = peer.message(home.path(), &grant.attachment).await;
    assert_eq!(early.unwrap_err().params["reason"], "unavailable");

    assert_eq!(
        received(host.send(&grant.token, 100_000, piece(100_000)).await),
        300_000
    );
    assert_eq!(host.stored(&grant.attachment).unwrap(), bytes);
    assert!(!host.partial(&grant.attachment));
    assert_eq!(
        received(host.send(&grant.token, 100_000, &picture(50)).await),
        300_000
    );
    assert_eq!(host.stored(&grant.attachment).unwrap(), bytes);
    peer.message(home.path(), &grant.attachment).await.unwrap();
}

#[tokio::test]
async fn a_piece_begun_before_the_file_started_over_is_asked_for_again() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let bytes = picture(200_000);
    let grant = peer.prepare(bytes.len()).await;
    let (early, rest) = bytes.split_at(100_000);

    let mut late = host.begin(&grant.token, 0, early.len()).await;

    let origin = host.engine.remote.get().unwrap();
    let transfer = origin.uploads.find(&grant.attachment.id).unwrap();
    let part = partial_path(&host.files, &grant.attachment.id);
    restart(&mut *transfer.write().await, &part).await;

    late.write_all(early).await.unwrap();
    let mut status = [0; 12];
    late.read_exact(&mut status).await.unwrap();
    assert_eq!(&status, b"HTTP/1.1 408");

    assert_eq!(
        received(host.send(&grant.token, 100_000, rest).await),
        100_000
    );
    assert_eq!(host.stored(&grant.attachment), None);
    assert_eq!(received(host.send(&grant.token, 0, early).await), 200_000);
    assert_eq!(host.stored(&grant.attachment).unwrap(), bytes);
}

#[tokio::test]
async fn a_piece_outside_the_file_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let grant = peer.prepare(100).await;
    for (start, len) in [(100, 1), (50, 51), (0, 0)] {
        let (status, reply) = host.send(&grant.token, start, &picture(len)).await;
        assert_eq!(
            (status, reply["code"].as_str()),
            (400, Some("invalid_request"))
        );
    }
    assert_eq!(
        received(host.send(&grant.token, 0, &picture(100)).await),
        100
    );
}

#[tokio::test]
async fn a_revoked_device_neither_finishes_nor_uses_its_upload() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let (half, whole) = (peer.prepare(200).await, peer.prepare(100).await);
    received(host.send(&half.token, 0, &picture(100)).await);
    received(host.send(&whole.token, 0, &picture(100)).await);

    let origin = host.engine.remote.get().unwrap();
    let now = host.engine.clock().now_ms();
    host.engine
        .store()
        .remove_device(None, &peer.device, now)
        .unwrap();
    origin.sessions_changed();
    let (status, reply) = host.send(&half.token, 100, &picture(100)).await;
    assert_eq!(
        (status, reply["code"].as_str()),
        (401, Some("invalid_credential"))
    );
    assert_eq!(host.stored(&half.attachment), None);
    let refused = peer.message(home.path(), &whole.attachment).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::InsufficientScope);
}

#[tokio::test]
async fn a_file_belongs_to_the_device_that_sent_it() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let (laptop, phone) = (host.pair("laptop"), host.pair("phone"));
    let grant = laptop.prepare(100).await;
    received(host.send(&grant.token, 0, &picture(100)).await);

    let taken = phone.message(home.path(), &grant.attachment).await;
    assert_eq!(taken.unwrap_err().params["reason"], "unavailable");
    phone.discard(&grant.attachment).await;
    assert!(host.stored(&grant.attachment).is_some());

    let reconnected = host.pair("laptop");
    reconnected
        .message(home.path(), &grant.attachment)
        .await
        .unwrap();
    reconnected.discard(&grant.attachment).await;
    assert_eq!(host.stored(&grant.attachment), None);
}

#[tokio::test]
async fn files_sent_over_the_old_call_have_an_owner_too() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let (laptop, phone) = (host.pair("laptop"), host.pair("phone"));
    let attachment = laptop.upload().await.unwrap();
    let taken = phone.message(home.path(), &attachment).await;
    assert_eq!(taken.unwrap_err().params["reason"], "unavailable");
    laptop.message(home.path(), &attachment).await.unwrap();
    laptop.discard(&attachment).await;
    assert_eq!(host.stored(&attachment), None);
}

#[tokio::test]
async fn the_old_call_gets_no_more_room_than_a_signed_upload() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let (laptop, phone) = (host.pair("laptop"), host.pair("phone"));
    let full = Attachment {
        size_bytes: DEVICE_BYTES,
        ..attachments::pending_attachment("full.png", "image/png", 1).unwrap()
    };
    let now = host.engine.clock().now_ms();
    host.engine
        .store()
        .begin_upload(
            NewUpload {
                attachment: &full,
                session: &laptop.session,
                token: Some(&dpop::digest("full")),
                now,
                expires: now + BASE_TTL_MS,
            },
            &Room {
                files: DEVICE_FILES,
                bytes: DEVICE_BYTES,
                disk: None,
            },
        )
        .unwrap()
        .unwrap();
    assert!(host.engine.store().finish_upload(&full.id, now).unwrap());
    let refused = laptop.upload().await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::AttachmentRejected);
    assert_eq!(refused.params["reason"], "quota");
    assert_eq!(std::fs::read_dir(&host.files).map_or(0, Iterator::count), 0);
    phone.upload().await.unwrap();

    laptop.discard(&full).await;
    let kept = laptop.upload().await.unwrap();
    assert_eq!(host.stored(&kept).unwrap(), b"hello");
}

#[tokio::test]
async fn only_the_owner_at_this_machine_hands_over_a_file_by_path() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let (client, conn) = tokio::io::duplex(64 * 1024);
    tokio::spawn(server::handle_as(
        host.engine.clone(),
        Connection::new(conn),
        Principal::LocalOwner,
        std::future::pending(),
    ));
    let owner = DaemonClient::over(Connection::new(client)).0;
    let hello = owner.hello("owner").await.unwrap();
    assert!(hello.capabilities.attachment_handoff && !hello.capabilities.attachment_transfer);
    let grant = owner
        .request::<AttachmentPrepare>(&AttachmentPrepareParams {
            name: "clip.mov".into(),
            mime_type: "video/quicktime".into(),
            size_bytes: 5,
        })
        .await
        .unwrap();
    let params = AttachmentStoreParams {
        attachment: grant.attachment,
    };
    let early = owner.request::<AttachmentStore>(&params).await.unwrap_err();
    assert_eq!(early.params["reason"], "unreadable");
    std::fs::write(grant.path.unwrap(), b"video").unwrap();
    let stored = owner.request::<AttachmentStore>(&params).await.unwrap();
    assert_eq!(host.stored(&stored).unwrap(), b"video");

    let guest = host.pair("laptop");
    assert!(guest.prepare(5).await.path.is_none());
    let refused = guest.rpc.request::<AttachmentStore>(&params).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::LocalOwnerRequired);
}

#[tokio::test]
async fn a_late_repeat_cannot_change_a_finished_file() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let bytes = picture(200);
    let grant = peer.prepare(bytes.len()).await;
    let mut late = host.begin(&grant.token, 0, bytes.len()).await;
    assert_eq!(received(host.send(&grant.token, 0, &bytes).await), 200);
    assert_eq!(host.stored(&grant.attachment).unwrap(), bytes);

    late.write_all(&[7; 200]).await.unwrap();
    let mut reply = String::new();
    late.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert_eq!(host.stored(&grant.attachment).unwrap(), bytes);
    assert!(!host.partial(&grant.attachment));
}

#[tokio::test]
async fn a_cancelled_upload_cannot_come_back() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let grant = peer.prepare(200).await;
    let mut slow = host.begin(&grant.token, 0, 200).await;
    slow.write_all(&picture(100)).await.unwrap();
    assert!(host.partial(&grant.attachment));

    peer.discard(&grant.attachment).await;
    slow.write_all(&picture(100)).await.unwrap();
    let mut reply = String::new();
    slow.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 401"), "{reply}");
    assert_eq!(host.stored(&grant.attachment), None);
    assert!(!host.partial(&grant.attachment));
    assert_eq!(host.send(&grant.token, 0, &picture(200)).await.0, 401);

    let again = peer.prepare(200).await;
    assert_ne!(again.attachment.id, grant.attachment.id);
    assert_eq!(
        received(host.send(&again.token, 0, &picture(200)).await),
        200
    );
}

#[tokio::test]
async fn a_restart_keeps_the_grant_and_asks_for_the_bytes_again() {
    let home = tempfile::tempdir().unwrap();
    let before = Host::start(home.path(), home.path()).await;
    let peer = before.pair("laptop");
    let bytes = picture(300);
    let (grant, cancelled) = (peer.prepare(300).await, peer.prepare(300).await);
    received(before.send(&grant.token, 0, &picture(200)).await);
    received(before.send(&cancelled.token, 0, &picture(200)).await);
    peer.discard(&cancelled.attachment).await;

    let elsewhere = tempfile::tempdir().unwrap();
    let after = Host::start(home.path(), elsewhere.path()).await;
    assert_eq!(
        received(after.send(&grant.token, 200, &bytes[200..]).await),
        100
    );
    assert_eq!(after.stored(&grant.attachment), None);
    assert_eq!(
        received(after.send(&grant.token, 0, &bytes[..200]).await),
        300
    );
    assert_eq!(after.stored(&grant.attachment).unwrap(), bytes);
    assert_eq!(
        after.send(&cancelled.token, 200, &bytes[200..]).await.0,
        401
    );
}

#[tokio::test]
async fn an_expired_or_invented_grant_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let peer = host.pair("laptop");
    let attachment = attachments::pending_attachment("a.png", "image/png", 10).unwrap();
    let now = host.engine.clock().now_ms();
    host.engine
        .store()
        .begin_upload(
            NewUpload {
                attachment: &attachment,
                session: &peer.session,
                token: Some(&dpop::digest("late")),
                now: now - 2000,
                expires: now - 1000,
            },
            &Room {
                files: 1,
                bytes: 10,
                disk: None,
            },
        )
        .unwrap()
        .unwrap();
    for token in ["late", "invented"] {
        assert_eq!(host.send(token, 0, &picture(10)).await.0, 401);
    }
    assert!(!host.partial(&attachment));
}

#[tokio::test]
async fn a_browser_on_another_origin_may_upload() {
    let home = tempfile::tempdir().unwrap();
    let host = Host::start(home.path(), home.path()).await;
    let preflight = host.http.request(
        reqwest::Method::OPTIONS,
        format!("http://{}{UPLOAD}", host.address),
    );
    let reply = crate::http::send(preflight).await.unwrap();
    assert_eq!(reply.status(), 204);
    let header = |name: &str| reply.headers()[name].to_str().unwrap().to_owned();
    assert_eq!(header("access-control-allow-origin"), "*");
    assert!(header("access-control-allow-methods").contains("POST"));
    for name in ["authorization", UPLOAD_OFFSET] {
        assert!(header("access-control-allow-headers").contains(name));
    }
    assert!(header("access-control-max-age").parse::<u32>().unwrap() > 0);
}
