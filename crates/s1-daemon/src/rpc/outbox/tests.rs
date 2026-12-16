use std::time::Duration;

use s1_protocol::rpc::{EventFrame, Response, StreamId};
use s1_transport::testing::Link;
use s1_transport::{Connection, Mark as Seen};
use serde_json::{Value, json};

use super::*;

const ROUND_TRIP: Duration = Duration::from_millis(150);
const BYTES_PER_SECOND: u64 = 250_000;

struct Rig {
    flow: Arc<Flow>,
    bulk: Bulk,
    first_part: tokio::sync::oneshot::Receiver<()>,
    control: mpsc::Sender<ServerMessage>,
    out: mpsc::Sender<StreamPacket>,
    arrived: mpsc::UnboundedReceiver<(String, Duration, Value)>,
}

fn rig(joins_parts: bool) -> Rig {
    connected(joins_parts, Some(Link::open(BYTES_PER_SECOND, ROUND_TRIP)))
}

fn connected(joins_parts: bool, link: Option<Link>) -> Rig {
    let (near, mut far) = tokio::io::duplex(64 * 1024);
    if let Some(link) = link {
        let (end, peer) = tokio::io::duplex(64 * 1024);
        tokio::spawn(link.carry(far, end));
        far = peer;
    }
    let (writer, _) = Connection::new(near).split();
    let (_, mut reader) = Connection::new(far).split();
    let flow = Arc::new(Flow::new());
    if joins_parts {
        flow.split_messages();
    }
    let answering = flow.clone();
    let (notice, first_part) = tokio::sync::oneshot::channel();
    let mut notice = Some(notice);
    reader.observe_marks(move |mark| match mark {
        Seen::Ping(mark) => {
            answering.answered(mark);
            if mark == 2
                && let Some(notice) = notice.take()
            {
                let _ = notice.send(());
            }
        }
        Seen::Pong(_) => (),
    });
    let (control, control_rx) = mpsc::channel(64);
    let (_handoffs, handoff_rx) = mpsc::channel(1);
    let (out, out_rx) = mpsc::channel(128);
    let (bulk, bulk_rx) = mpsc::channel(16);
    let lines = Lines {
        control: control_rx,
        handoffs: handoff_rx,
        out: out_rx,
        bulk: bulk_rx,
    };
    let store = Arc::new(crate::store::Store::open_in_memory().unwrap());
    let launcher = crate::agent::launcher::Launcher::new(
        s1_provider::AgentRegistry::empty(),
        s1_provider::Env::new(),
    );
    let engine = Engine::new(store, Arc::new(launcher), "test");
    tokio::spawn(Outbox::new(writer, flow.clone()).run(engine, lines));
    let (seen, arrived) = mpsc::unbounded_channel();
    let start = Instant::now();
    tokio::spawn(async move {
        while let Ok(Some(message)) = reader.recv_json::<Value>().await {
            let name = message["id"]
                .as_str()
                .or_else(|| message["event"]["label"].as_str())
                .unwrap_or("event")
                .to_owned();
            let _ = seen.send((name, start.elapsed(), message["result"].clone()));
        }
    });
    Rig {
        bulk: Bulk::new(bulk, flow.clone()),
        first_part,
        flow,
        control,
        out,
        arrived,
    }
}

fn reply(id: &str, result: Value) -> ServerMessage {
    ServerMessage::Response(Response::success(id, result))
}

fn noise(bytes: usize) -> Value {
    let mut seed = 3u64;
    let text: String = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        char::from(33 + ((seed >> 40) % 90) as u8)
    })
    .take(bytes)
    .collect();
    json!(text)
}

#[tokio::test(start_paused = true)]
async fn a_large_reply_fills_the_link_and_still_lets_short_ones_pass() {
    let mut rig = rig(true);
    let large = noise(2 * 1024 * 1024);
    rig.bulk.send(reply("large", large.clone()), false).await;
    let control = rig.control.clone();
    tokio::spawn(async move {
        let mut clock = tokio::time::interval(Duration::from_millis(100));
        for turn in 0..60 {
            clock.tick().await;
            let sent = control.send(reply("short", json!(turn))).await;
            assert!(sent.is_ok());
        }
    });
    let mut waits = Vec::new();
    let ended = loop {
        let (name, at, result) = rig.arrived.recv().await.unwrap();
        if name == "large" {
            assert_eq!(result, large);
            break at;
        }
        waits.push(at - Duration::from_millis(100) * result.as_u64().unwrap() as u32);
    };
    waits.sort();
    let late = waits[waits.len() * 95 / 100];
    assert!(late < ROUND_TRIP + Duration::from_millis(300), "{late:?}");
    let bytes = large.as_str().unwrap().len();
    let ideal = Duration::from_secs_f64(bytes as f64 / BYTES_PER_SECOND as f64);
    assert!(ended < ideal * 5 / 4 + ROUND_TRIP, "{ended:?} of {ideal:?}");
}

#[tokio::test(start_paused = true)]
async fn a_client_that_cannot_join_parts_gets_one_plain_message() {
    let mut rig = rig(false);
    let large = noise(200 * 1024);
    rig.bulk.send(reply("large", large.clone()), false).await;
    let (name, _, result) = rig.arrived.recv().await.unwrap();
    assert_eq!((name.as_str(), result), ("large", large));
    assert_eq!(rig.flow.course.locked().last, 0);
}

#[tokio::test(start_paused = true)]
async fn the_shortest_reply_is_finished_first() {
    let mut rig = rig(true);
    rig.bulk
        .send(reply("large", noise(900 * 1024)), false)
        .await;
    rig.first_part.await.unwrap();
    rig.bulk.send(reply("small", noise(60 * 1024)), false).await;
    let first = rig.arrived.recv().await.unwrap();
    assert_eq!(first.0, "small");
    assert!(first.1 < Duration::from_millis(1500), "{:?}", first.1);
    assert_eq!(rig.arrived.recv().await.unwrap().0, "large");
}

#[tokio::test(start_paused = true)]
async fn chat_and_older_messages_overtake_a_review_or_terminal_replay_already_in_flight() {
    for source in ["review", "terminal"] {
        let mut rig = rig(true);
        let payload = noise(160 * 1024);
        let history = noise(220 * 1024);
        let transfer = reply(source, payload.clone());
        if source == "terminal" {
            rig.out
                .send(StreamPacket::Opening(
                    StreamId::Terminal("other".into()),
                    transfer,
                ))
                .await
                .unwrap();
        } else {
            rig.bulk.send(transfer, false).await;
        }
        rig.first_part.await.unwrap();
        let started = Instant::now();
        rig.bulk.send(reply("history", history.clone()), true).await;
        rig.out
            .send(StreamPacket::Event(EventFrame {
                stream: StreamId::Thread("selected".into()),
                seq: 1,
                event: json!({"label":"chat"}),
            }))
            .await
            .unwrap();
        let (first, _, _) = rig.arrived.recv().await.unwrap();
        let chat_wait = started.elapsed();
        assert_eq!(first, "chat");
        assert!(
            chat_wait < ROUND_TRIP + Duration::from_millis(300),
            "{chat_wait:?}"
        );
        for (expected, value) in [("history", history), (source, payload)] {
            let (name, _, result) = rig.arrived.recv().await.unwrap();
            assert_eq!(name, expected);
            assert_eq!(result, value);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn long_replies_a_client_does_not_read_fill_the_queue_instead_of_the_memory() {
    let mut rig = rig(true);
    let long = noise(64 * 1024);
    let mut taken = 0;
    while let Ok(sent) = tokio::time::timeout(
        Duration::from_millis(1),
        rig.control.send(reply("long", long.clone())),
    )
    .await
    {
        sent.unwrap_or_else(|_| panic!("the outbox is gone"));
        taken += 1;
        assert!(taken < 1000, "every reply was taken into memory");
    }
    for _ in 0..taken {
        assert_eq!(rig.arrived.recv().await.unwrap().0, "long");
    }
    rig.control.send(reply("short", json!(1))).await.unwrap();
    assert_eq!(rig.arrived.recv().await.unwrap().0, "short");
}

#[tokio::test(start_paused = true)]
async fn an_unrelated_chat_passes_a_large_event_without_reordering_its_stream() {
    let mut rig = rig(true);
    let terminal = StreamId::Terminal("large".into());
    let chat = StreamId::Thread("active".into());
    for (stream, seq, label, body) in [
        (terminal.clone(), 1, "output", noise(8 * 1024 * 1024)),
        (terminal, 2, "exit", Value::Null),
        (chat, 1, "chat", json!("Ready")),
    ] {
        rig.out
            .send(StreamPacket::Event(EventFrame {
                stream,
                seq,
                event: json!({ "label": label, "body": body }),
            }))
            .await
            .unwrap();
    }
    let mut arrivals = Vec::new();
    for _ in 0..3 {
        let (name, at, _) = rig.arrived.recv().await.unwrap();
        arrivals.push((name, at));
    }
    eprintln!("arrivals: {arrivals:?}");
    assert_eq!(arrivals[0].0, "chat");
    assert!(arrivals[0].1 < ROUND_TRIP + Duration::from_millis(300));
    assert_eq!(arrivals[1].0, "output");
    assert_eq!(arrivals[2].0, "exit");
}

#[test]
fn a_busy_compressor_only_holds_the_stream_waiting_for_it() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut rig = connected(true, None);
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (started, entered) = tokio::sync::oneshot::channel();
        let busy = tokio::task::spawn_blocking(move || {
            let _ = started.send(());
            let _ = wait.recv();
        });
        entered.await.unwrap();
        let previous = StreamId::Thread("previous".into());
        rig.out
            .send(StreamPacket::Opening(
                previous.clone(),
                reply("snapshot", noise(300 * 1024)),
            ))
            .await
            .unwrap();
        for (stream, label) in [
            (previous, "follow"),
            (StreamId::Thread("visible".into()), "chat"),
        ] {
            rig.out
                .send(StreamPacket::Event(EventFrame {
                    stream,
                    seq: 1,
                    event: json!({"label":label}),
                }))
                .await
                .unwrap();
        }
        let first = tokio::time::timeout(Duration::from_secs(1), rig.arrived.recv()).await;
        drop(release);
        busy.await.unwrap();
        assert_eq!(
            first.expect("chat blocked by compression").unwrap().0,
            "chat"
        );
        assert_eq!(rig.arrived.recv().await.unwrap().0, "snapshot");
        assert_eq!(rig.arrived.recv().await.unwrap().0, "follow");
    });
}

#[tokio::test(start_paused = true)]
async fn events_wait_for_the_snapshot_they_follow() {
    let mut rig = rig(true);
    rig.bulk
        .send(reply("large", noise(900 * 1024)), false)
        .await;
    rig.out
        .send(StreamPacket::Opening(
            StreamId::Env,
            reply("snapshot", noise(300 * 1024)),
        ))
        .await
        .unwrap_or_else(|_| panic!("the outbox is gone"));
    for seq in 0..3 {
        let event = EventFrame {
            stream: StreamId::Env,
            seq,
            event: json!({ "seq": seq }),
        };
        rig.out
            .send(StreamPacket::Event(event))
            .await
            .unwrap_or_else(|_| panic!("the outbox is gone"));
    }
    rig.control.send(reply("short", json!(1))).await.unwrap();
    let mut order = Vec::new();
    while order.len() < 6 {
        order.push(rig.arrived.recv().await.unwrap().0);
    }
    assert_eq!(
        order,
        ["short", "snapshot", "event", "event", "event", "large"]
    );
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_large_preview_costs_one_round_trip_over_a_constrained_connection() {
    use s1_protocol::Request;
    use s1_protocol::conditional::{Conditional, Params, Reply};
    use s1_protocol::ops::{Hello, HelloParams, WorkspaceFileParams, WorkspaceImageRead};

    let dir = tempfile::tempdir().unwrap();
    let mut seed = 3u64;
    let bytes: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 48) as u8
    })
    .take(8 * 1024 * 1024)
    .collect();
    std::fs::write(dir.path().join("preview.png"), &bytes).unwrap();
    let store = Arc::new(crate::store::Store::open_in_memory().unwrap());
    let project = store
        .create_project(dir.path().to_str().unwrap(), "repo", None, 1)
        .unwrap();
    let thread = store
        .create_thread(crate::store::fixtures::new_thread(project.project_id), 2)
        .unwrap();
    let launcher = crate::agent::launcher::Launcher::new(
        s1_provider::AgentRegistry::empty(),
        s1_provider::Env::new(),
    );
    let engine = Engine::new(store, Arc::new(launcher), "test");
    let (client, upstream) = tokio::io::duplex(65536);
    let (downstream, server) = tokio::io::duplex(65536);
    let (requests, received) = tokio::io::split(upstream);
    let (responses, sent) = tokio::io::split(downstream);
    let link = Link::open(BYTES_PER_SECOND, ROUND_TRIP);
    tokio::spawn(link.clone().carry(requests, sent));
    tokio::spawn(link.carry(responses, received));
    let mut peer = Connection::new(client);
    let server = Connection::new(server);
    let down = server.traffic();
    let up = peer.traffic();
    let host = tokio::spawn(crate::rpc::server::handle_connection(
        engine.clone(),
        server,
    ));
    let hello = HelloParams {
        version: s1_protocol::PROTOCOL_VERSION,
        client_name: "test".into(),
        client_version: s1_protocol::update::VERSION.to_owned(),
        joins_parts: true,
    };
    peer.send_json(&Request::new::<Hello>("hello", &hello).unwrap())
        .await
        .unwrap();
    peer.recv_json::<Response>()
        .await
        .unwrap()
        .unwrap()
        .decode::<Hello>()
        .unwrap();
    let read = WorkspaceFileParams {
        thread_id: thread.thread_id,
        path: "preview.png".into(),
    };
    let mut tag = String::new();
    let mut measurements = Vec::new();
    for pass in 0..3 {
        let previous = tag.clone();
        let input = Params {
            read: read.clone(),
            if_none_match: previous,
        };
        let request = if pass == 0 {
            Request::new::<WorkspaceImageRead>("read", &read).unwrap()
        } else {
            Request::new::<Conditional<WorkspaceImageRead>>("read", &input).unwrap()
        };
        let before = (down.sent(), up.sent(), Instant::now());
        peer.send_json(&request).await.unwrap();
        let reply = peer.recv_json::<Response>().await.unwrap().unwrap();
        let sample = (
            down.sent() - before.0,
            up.sent() - before.1,
            before.2.elapsed(),
        );
        eprintln!(
            "preview {pass}: down={} up={} elapsed={:?}",
            sample.0, sample.1, sample.2
        );
        measurements.push(sample);
        match reply.decode::<Conditional<WorkspaceImageRead>>().unwrap() {
            Reply::Fresh { etag, body } => {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                assert_eq!(pass, 1);
                assert!(STANDARD.decode(body.data_base64).unwrap() == bytes);
                tag = etag;
            }
            Reply::Unchanged { not_modified } => {
                assert_eq!(pass, 2);
                assert_eq!(not_modified, tag);
            }
            Reply::Legacy(body) => {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                assert_eq!(pass, 0);
                assert!(STANDARD.decode(body.data_base64).unwrap() == bytes);
            }
        }
    }
    let (full, checked) = (measurements[0], measurements[2]);
    assert!(measurements[1].0.abs_diff(full.0) < 2048);
    assert!(checked.0 < 512 && checked.1 < 512);
    assert!(checked.2 < ROUND_TRIP * 2 + Duration::from_millis(10));
    assert!(full.2 > checked.2 * 100);
    engine.close_connections().await;
    drop(peer);
    host.await.unwrap();
}
