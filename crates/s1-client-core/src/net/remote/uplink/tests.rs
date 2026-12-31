use std::collections::{HashMap, VecDeque};

use s1_protocol::attachment::{AttachmentKind, Coverage};

use super::*;

const KIB: usize = 1024;
const ROUND_TRIP: Duration = Duration::from_millis(100);
const BYTES_PER_MS: usize = 512;

enum Fate {
    Lost,
    Forgotten,
    Status(u16, &'static str),
}

#[derive(Default)]
struct Held {
    size: u64,
    covered: Coverage,
    stored: bool,
}

#[derive(Default)]
struct Ledger {
    prepared: usize,
    files: HashMap<String, Held>,
    posts: Vec<(String, Range<u64>)>,
    fates: VecDeque<Fate>,
    blocked: bool,
    silent: bool,
    whole: Vec<String>,
    discarded: Vec<String>,
    echoes: usize,
    clear: Option<tokio::time::Instant>,
    folder: Option<PathBuf>,
    kept: Vec<String>,
}

impl Ledger {
    fn keep(&mut self, token: &str, range: Range<u64>) -> (u16, Vec<u8>) {
        let Some(held) = self.files.get_mut(token) else {
            return (401, Vec::new());
        };
        held.covered.add(range);
        held.stored |= held.covered.received() == held.size;
        let received = if held.stored {
            held.size
        } else {
            held.covered.received()
        };
        (200, receipt(received))
    }
}

#[derive(Default)]
struct Machine(Mutex<Ledger>);

impl Machine {
    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.0.lock().unwrap()
    }

    fn sent(&self) -> u64 {
        self.ledger()
            .posts
            .iter()
            .map(|(_, r)| r.end - r.start)
            .sum()
    }

    fn reply_to(&self, bytes: usize) -> impl Future<Output = ()> + use<> {
        let now = tokio::time::Instant::now();
        let mut ledger = self.ledger();
        let start = ledger.clear.map_or(now, |clear| clear.max(now));
        let clear = start + Duration::from_millis((bytes / BYTES_PER_MS) as u64);
        ledger.clear = Some(clear);
        tokio::time::sleep_until(clear + ROUND_TRIP)
    }

    async fn after(&self, posts: usize) {
        while self.ledger().posts.len() < posts {
            delay(Duration::from_millis(10)).await;
        }
    }
}

impl Host for Machine {
    async fn prepare(&self, params: &AttachmentPrepareParams) -> Result<UploadGrant, RpcError> {
        self.reply_to(0).await;
        let mut ledger = self.ledger();
        ledger.prepared += 1;
        let token = format!("token-{}", ledger.prepared);
        let attachment = Attachment {
            id: format!("pending-{}", ledger.prepared),
            size_bytes: params.size_bytes,
            ..file(&params.name)
        };
        ledger.files.insert(
            token.clone(),
            Held {
                size: params.size_bytes,
                ..Held::default()
            },
        );
        Ok(UploadGrant {
            attachment,
            token,
            expires_at: 1,
            path: ledger.folder.as_ref().map(|folder| {
                let path = folder.join(format!("{}.part", ledger.prepared));
                path.to_string_lossy().into_owned()
            }),
        })
    }

    async fn keep(&self, params: &AttachmentStoreParams) -> Result<Attachment, RpcError> {
        self.ledger().kept.push(params.attachment.id.clone());
        Ok(params.attachment.clone())
    }

    async fn store(&self, params: &AttachmentUploadParams) -> Result<Attachment, RpcError> {
        self.ledger().whole.push(params.name.clone());
        Ok(Attachment {
            id: "pending-whole".into(),
            ..file(&params.name)
        })
    }

    async fn answers(&self) -> bool {
        !self.ledger().silent
    }

    fn echo(&self) -> impl Future<Output = bool> {
        self.ledger().echoes += 1;
        let reply = self.reply_to(0);
        async move {
            reply.await;
            true
        }
    }

    async fn post(&self, parcel: Parcel) -> Result<(u16, Vec<u8>), Failure> {
        self.reply_to(parcel.body.len()).await;
        let range = parcel.start..parcel.start + parcel.body.len() as u64;
        let next = {
            let mut ledger = self.ledger();
            ledger.posts.push((parcel.url, range.clone()));
            if ledger.blocked {
                return Err(Failure::EndpointUnavailable);
            }
            match ledger.fates.pop_front() {
                Some(Fate::Lost) => return Err(Failure::Timeout),
                Some(Fate::Forgotten) => ledger.posts.len() + 1,
                Some(Fate::Status(200, _)) | None => {
                    return Ok(ledger.keep(&parcel.token, range));
                }
                Some(Fate::Status(status, code)) => {
                    let body = serde_json::json!({ "code": code }).to_string();
                    return Ok((status, body.into_bytes()));
                }
            }
        };
        self.after(next).await;
        Ok((200, receipt(range.end - range.start)))
    }

    fn discard(&self, id: &str) {
        self.ledger().discarded.push(id.to_owned());
    }

    fn suspect(&self) {}
}

fn receipt(received: u64) -> Vec<u8> {
    serde_json::to_vec(&UploadReceipt { received }).unwrap()
}

fn file(name: &str) -> Attachment {
    Attachment {
        kind: AttachmentKind::File,
        id: "local-1".into(),
        name: name.into(),
        mime_type: "text/plain".into(),
        size_bytes: 1,
        source: None,
    }
}

fn road(origin: &str) -> Road {
    Road {
        online: true,
        capable: true,
        origin: Some(ActiveAddress {
            origin: Arc::from(origin),
            #[cfg(not(target_arch = "wasm32"))]
            forward: None,
        }),
        ..Road::default()
    }
}

fn online() -> Uplink {
    let uplink = Uplink::default();
    uplink.enter(road("http://one"));
    uplink
}

async fn send(
    uplink: &Uplink,
    host: &Machine,
    name: &str,
    size: usize,
    partial: Option<Partial>,
    urgent: bool,
    report: impl FnMut(&Partial),
) -> Result<Attachment, Fault> {
    let source = Source::from(vec![7u8; size]);
    let seat = uplink.join(Arc::new(AtomicBool::new(urgent)));
    transfer(uplink, host, seat, name, &source, partial, report).await
}

async fn transfer(
    uplink: &Uplink,
    host: &Machine,
    seat: Seat<'_>,
    name: &str,
    source: &Source,
    partial: Option<Partial>,
    report: impl FnMut(&Partial),
) -> Result<Attachment, Fault> {
    Transfer {
        host,
        uplink,
        seat,
        file: &file(name),
        source,
        partial,
        report,
    }
    .run()
    .await
}

#[tokio::test(start_paused = true)]
async fn a_file_arrives_once_and_its_progress_only_moves_forward() {
    let (uplink, host) = (online(), Machine::default());
    let mut seen = Vec::new();
    let sent = send(&uplink, &host, "a", 700 * KIB, None, false, |partial| {
        seen.push(partial.covered.received())
    })
    .await
    .unwrap();
    assert_eq!(sent.id, "pending-1");
    assert_eq!(host.sent(), 700 * KIB as u64);
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen[0], 0);
    assert!(host.ledger().whole.is_empty());
    let yard = uplink.yard();
    assert!(yard.places.is_empty());
}

#[tokio::test]
async fn a_host_on_this_machine_is_handed_the_file_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (uplink, host) = (Uplink::default(), Machine::default());
    host.ledger().folder = Some(dir.path().to_owned());
    uplink.enter(Road {
        online: true,
        handoff: true,
        ..Road::default()
    });
    let original = dir.path().join("video.mov");
    std::fs::write(&original, vec![9u8; 64 * KIB]).unwrap();
    let pasted = Source::from(vec![7u8; COPY_PIECE as usize + 5]);
    let picked = Source::open(original.clone()).unwrap();
    for (index, source) in [pasted, picked.clone()].iter().enumerate() {
        let mut seen = Vec::new();
        let seat = uplink.join(Arc::default());
        let sent = transfer(&uplink, &host, seat, "a", source, None, |partial| {
            seen.push(partial.covered.received())
        });
        assert_eq!(sent.await.unwrap().id, format!("pending-{}", index + 1));
        let stored = dir.path().join(format!("{}.part", index + 1));
        assert_eq!(std::fs::read(stored).unwrap(), source.read_all().unwrap());
        assert_eq!(seen[0], 0);
        if index == 0 {
            assert_eq!(seen, [0, COPY_PIECE, COPY_PIECE + 5]);
        }
    }
    assert_eq!(host.ledger().kept, ["pending-1", "pending-2"]);
    std::fs::write(&original, "edited since").unwrap();
    let seat = uplink.join(Arc::default());
    let sent = transfer(&uplink, &host, seat, "a", &picked, None, |_| ()).await;
    assert_eq!(sent, Err(Fault::Rejected(AttachmentRejection::Unreadable)));
    let ledger = host.ledger();
    assert!(ledger.whole.is_empty() && ledger.posts.is_empty());
}

#[tokio::test]
async fn a_file_sent_from_disk_is_read_piece_by_piece_and_refused_once_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.bin");
    std::fs::write(&path, vec![7u8; 300 * KIB]).unwrap();
    let (uplink, host) = (online(), Machine::default());
    let source = Source::open(path.clone()).unwrap();
    let seat = uplink.join(Arc::default());
    let sent = transfer(&uplink, &host, seat, "a", &source, None, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-1");
    assert_eq!(host.sent(), 300 * KIB as u64);
    std::fs::write(&path, "shorter").unwrap();
    let seat = uplink.join(Arc::default());
    let sent = transfer(&uplink, &host, seat, "a", &source, None, |_| ()).await;
    assert_eq!(sent, Err(Fault::Rejected(AttachmentRejection::Unreadable)));
}

#[tokio::test(start_paused = true)]
async fn a_small_file_and_a_host_without_the_capability_use_one_message() {
    let (uplink, host) = (online(), Machine::default());
    let small = SMALLEST_PIECE as usize;
    send(&uplink, &host, "small", small, None, false, |_| ())
        .await
        .unwrap();
    uplink.enter(Road {
        online: true,
        ..Road::default()
    });
    send(&uplink, &host, "old host", 700 * KIB, None, false, |_| ())
        .await
        .unwrap();
    let ledger = host.ledger();
    assert_eq!(ledger.whole, ["small", "old host"]);
    assert!(ledger.prepared == 0 && ledger.posts.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_transfer_goes_on_where_it_was_when_the_connection_returns_on_another_route() {
    let (uplink, host) = (online(), Machine::default());
    let mut held = 0;
    let transfer = send(&uplink, &host, "a", 2000 * KIB, None, false, |partial| {
        held = partial.covered.received()
    });
    let network = async {
        host.after(20).await;
        uplink.close();
        delay(Duration::from_secs(2)).await;
        let before = host.ledger().posts.len();
        uplink.enter(road("http://two"));
        before
    };
    let (sent, before) = tokio::join!(transfer, network);
    assert_eq!(sent.unwrap().id, "pending-1");
    let ledger = host.ledger();
    assert!(
        ledger.posts[..before]
            .iter()
            .all(|(url, _)| url.starts_with("http://one"))
    );
    assert!(
        ledger.posts[before..]
            .iter()
            .all(|(url, _)| url.starts_with("http://two"))
    );
    assert_eq!(ledger.prepared, 1);
    drop(ledger);
    assert!(host.sent() < 2000 * KIB as u64 * 5 / 4, "{}", host.sent());
    assert!(held > 0);
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_stays_away_hands_back_what_the_host_already_has() {
    let (uplink, host) = (online(), Machine::default());
    let mut held = None;
    let transfer = send(&uplink, &host, "a", 2000 * KIB, None, false, |partial| {
        held = Some(partial.clone())
    });
    let (lost, ()) = tokio::join!(transfer, async {
        host.after(20).await;
        uplink.close();
    });
    assert_eq!(lost.unwrap_err(), LOST);
    let held = held.unwrap();
    let before = held.covered.received();
    assert!(before > 0);
    uplink.enter(road("http://one"));
    let posted = host.sent();
    let sent = send(&uplink, &host, "a", 2000 * KIB, Some(held), false, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-1");
    assert_eq!(host.sent() - posted, 2000 * KIB as u64 - before);
}

#[tokio::test(start_paused = true)]
async fn a_host_that_restarted_is_sent_everything_again() {
    let (uplink, host) = (online(), Machine::default());
    let transfer = send(&uplink, &host, "a", 1000 * KIB, None, false, |_| ());
    let restart = async {
        host.after(12).await;
        let mut ledger = host.ledger();
        ledger.files.get_mut("token-1").unwrap().covered = Coverage::default();
        ledger.posts.len()
    };
    let (sent, before) = tokio::join!(transfer, restart);
    assert_eq!(sent.unwrap().id, "pending-1");
    let ledger = host.ledger();
    let mut again = Coverage::default();
    for (_, range) in &ledger.posts[before..] {
        again.add(range.clone());
    }
    assert_eq!(again.received(), 1000 * KIB as u64);
}

#[tokio::test(start_paused = true)]
async fn a_late_receipt_from_before_a_restart_does_not_leave_the_file_unfinished() {
    let (uplink, host) = (online(), Machine::default());
    host.ledger().fates.push_back(Fate::Forgotten);
    let size = 2 * SMALLEST_PIECE as usize;
    let transfer = send(&uplink, &host, "a", size, None, false, |_| ());
    let sent = tokio::time::timeout(Duration::from_secs(60), transfer).await;
    assert_eq!(
        sent.expect("the transfer waits forever").unwrap().id,
        "pending-1"
    );
    assert!(host.ledger().files["token-1"].stored);
}

#[tokio::test(start_paused = true)]
async fn lost_pieces_are_sent_again_without_losing_the_rest() {
    let (uplink, host) = (online(), Machine::default());
    host.ledger().fates.extend([
        Fate::Status(200, ""),
        Fate::Lost,
        Fate::Status(503, "server_busy"),
        Fate::Status(200, ""),
        Fate::Status(408, "interrupted"),
    ]);
    let sent = send(&uplink, &host, "a", 400 * KIB, None, false, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-1");
    let ledger = host.ledger();
    assert!(ledger.whole.is_empty());
    assert_eq!(ledger.prepared, 1);
}

#[tokio::test(start_paused = true)]
async fn a_dead_grant_is_renewed_and_a_refusal_is_final() {
    let (uplink, host) = (online(), Machine::default());
    let transfer = send(&uplink, &host, "a", 1000 * KIB, None, false, |_| ());
    let (sent, ()) = tokio::join!(transfer, async {
        host.after(6).await;
        host.ledger().files.clear();
    });
    assert_eq!(sent.unwrap().id, "pending-2");
    for (status, code, reason) in [
        (507, "disk_full", AttachmentRejection::DiskFull),
        (500, "persist_failed", AttachmentRejection::PersistFailed),
    ] {
        host.ledger().fates.push_back(Fate::Status(status, code));
        let refused = send(&uplink, &host, "a", 400 * KIB, None, false, |_| ()).await;
        assert_eq!(refused.unwrap_err(), Fault::Rejected(reason));
        host.ledger().fates.clear();
    }
}

#[tokio::test(start_paused = true)]
async fn a_blocked_path_falls_back_only_while_the_socket_answers() {
    let (uplink, host) = (online(), Machine::default());
    host.ledger().blocked = true;
    host.ledger().silent = true;
    let lost = send(&uplink, &host, "a", 400 * KIB, None, false, |_| ()).await;
    assert_eq!(lost.unwrap_err(), LOST);
    assert!(host.ledger().whole.is_empty());
    host.ledger().silent = false;
    let sent = send(&uplink, &host, "a", 400 * KIB, None, false, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-whole");
    assert_eq!(host.ledger().discarded, ["pending-2"]);
    let tried = host.ledger().posts.len();
    send(&uplink, &host, "b", 400 * KIB, None, false, |_| ())
        .await
        .unwrap();
    assert_eq!(host.ledger().posts.len(), tried);
    assert_eq!(host.ledger().whole, ["a", "b"]);
    uplink.enter(road("http://two"));
    host.ledger().blocked = false;
    let sent = send(&uplink, &host, "c", 400 * KIB, None, false, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-3");
}

#[tokio::test(start_paused = true)]
async fn a_route_that_rejects_the_request_itself_is_not_tried_again() {
    let (uplink, host) = (online(), Machine::default());
    host.ledger()
        .fates
        .push_back(Fate::Status(404, "not_found"));
    let sent = send(&uplink, &host, "a", 400 * KIB, None, false, |_| ()).await;
    assert_eq!(sent.unwrap().id, "pending-whole");
    assert!(host.ledger().posts.len() <= 4);
}

#[tokio::test(start_paused = true)]
async fn a_submitted_file_goes_ahead_at_the_next_piece() {
    let (uplink, host) = (online(), Machine::default());
    let start = tokio::time::Instant::now();
    let finish = |done: Result<Attachment, Fault>| {
        done.unwrap();
        start.elapsed()
    };
    let draft =
        async { finish(send(&uplink, &host, "draft", 8000 * KIB, None, false, |_| ()).await) };
    let other =
        async { finish(send(&uplink, &host, "other", 1000 * KIB, None, false, |_| ()).await) };
    let submitted = async {
        host.after(30).await;
        let from = start.elapsed();
        finish(send(&uplink, &host, "sent", 500 * KIB, None, true, |_| ()).await) - from
    };
    let (draft, other, submitted) = tokio::join!(draft, other, submitted);
    assert!(submitted * 3 < draft, "{submitted:?} of {draft:?}");
    assert!(other > draft / 2, "{other:?} of {draft:?}");
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_transfer_gives_its_share_back() {
    let (uplink, host) = (online(), Machine::default());
    tokio::select! {
        _ = send(&uplink, &host, "a", 4000 * KIB, None, false, |_| ()) => panic!("too fast"),
        () = host.after(10) => (),
    }
    {
        let yard = uplink.yard();
        assert!(yard.places.is_empty());
        assert!(format!("{:?}", yard.pace).contains("flying: 0, pieces: 0"));
    }
    send(&uplink, &host, "b", 400 * KIB, None, false, |_| ())
        .await
        .unwrap();
}
