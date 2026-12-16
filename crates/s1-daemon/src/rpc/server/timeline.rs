use std::sync::Arc;

use s1_protocol::ops::{HistoryWindow, ThreadSubscribeParams, ThreadSubscription, TimelineParams};
use s1_protocol::{EventFrame, RpcError, ThreadEvent, ThreadId};
use tokio::sync::{Notify, broadcast, mpsc};

use super::{Engine, Store, StreamPacket, page_error, page_turns};

const SNAPSHOT_ITEMS: u32 = 50;
const CATCHUP_LIMIT: u32 = 2000;
const MAX_BATCH: usize = 512;
const MAX_TEXT: usize = 64 * 1024;

type Replay = Vec<(u64, ThreadEvent)>;

pub(super) struct ThreadFollow {
    pub live: broadcast::Receiver<EventFrame>,
    pub cursor: u64,
    pub replay: Replay,
}

pub(super) fn open_thread(
    engine: &Engine,
    params: TimelineParams<ThreadSubscribeParams>,
) -> Result<(serde_json::Value, ThreadFollow), RpcError> {
    let id = &params.read.thread_id;
    let live = engine.hub().subscribe_thread(id);
    let (timeline, cursor, replay) = engine
        .store()
        .read_timeline(|reader| {
            let thread = reader.thread(id)?;
            let catchup = params
                .read
                .after_seq
                .filter(|_| thread.worktree_setup.is_none())
                .and_then(|after| {
                    reader
                        .replay(id, after, CATCHUP_LIMIT)
                        .unwrap_or_else(|error| {
                            tracing::warn!(thread = %id, %error, "reading replay failed");
                            None
                        })
                        .map(|events| (after, events))
                });
            let (timeline, cursor, replay) = match catchup {
                Some((after, events)) => (
                    ThreadSubscription::Catchup { from_seq: after },
                    after,
                    events,
                ),
                None => {
                    let compact = params.compact_commands;
                    let limit = if compact {
                        HistoryWindow::RECENT.items
                    } else {
                        SNAPSHOT_ITEMS
                    };
                    let (snapshot_seq, items, has_more) =
                        reader.snapshot_page(id, limit, compact)?;
                    let page = page_turns(&reader, id, items, has_more)?;
                    let git_action_progress = reader.git_progress_through(id, snapshot_seq)?;
                    (
                        ThreadSubscription::Snapshot {
                            snapshot_seq,
                            items: page.items,
                            turns: page.turns,
                            has_more: page.has_more,
                            git_action_progress,
                        },
                        snapshot_seq,
                        Vec::new(),
                    )
                }
            };
            Ok((timeline, cursor, replay))
        })
        .map_err(|error| page_error(id, error))?;
    let reply = serde_json::to_value(timeline).map_err(RpcError::internal)?;
    Ok((
        reply,
        ThreadFollow {
            live,
            cursor,
            replay,
        },
    ))
}

pub(super) struct ThreadOutput {
    out: mpsc::Sender<StreamPacket>,
    lagged: Arc<Notify>,
    compact: bool,
    combine: bool,
    pending: Option<EventFrame>,
    count: usize,
}

impl ThreadOutput {
    pub(super) fn new(
        out: mpsc::Sender<StreamPacket>,
        lagged: Arc<Notify>,
        params: &TimelineParams<ThreadSubscribeParams>,
    ) -> Self {
        Self {
            out,
            lagged,
            compact: params.compact_commands,
            combine: params.coalesce_events,
            pending: None,
            count: 0,
        }
    }

    async fn push(&mut self, frame: EventFrame) -> bool {
        let next = if let Some(current) = &mut self.pending
            && self.count < MAX_BATCH
        {
            match combine(current, frame) {
                Ok(()) => {
                    self.count += 1;
                    return true;
                }
                Err(next) => next,
            }
        } else {
            frame
        };
        if !self.flush().await {
            return false;
        }
        self.count = 1;
        self.pending = Some(next);
        self.combine || self.flush().await
    }

    async fn flush(&mut self) -> bool {
        let Some(mut frame) = self.pending.take() else {
            return true;
        };
        if self.compact
            && frame.event["item"]["kind"] == "exec_command"
            && let Some((thread, ThreadEvent::Item { mut item })) = frame.thread_event()
        {
            item.compact_command();
            frame = EventFrame::thread(thread, frame.seq, &ThreadEvent::Item { item });
        }
        self.out.send(StreamPacket::Event(frame)).await.is_ok()
    }

    async fn replay(&mut self, id: &ThreadId, cursor: &mut u64, events: Replay) -> bool {
        for (seq, event) in events {
            *cursor = seq;
            if !self.push(EventFrame::thread(id.clone(), seq, &event)).await {
                return false;
            }
        }
        self.flush().await
    }
}

fn combine(current: &mut EventFrame, next: EventFrame) -> Result<(), EventFrame> {
    if current.stream != next.stream || current.seq.checked_add(1) != Some(next.seq) {
        return Err(next);
    }
    let (left, right) = (&mut current.event, &next.event);
    if left["type"] == "agent_delta"
        && right["type"] == "agent_delta"
        && left["item_id"] == right["item_id"]
        && left["channel"] == right["channel"]
        && left["turn_id"] == right["turn_id"]
        && let Some(more) = right["text"].as_str()
        && let Some(serde_json::Value::String(text)) = left.get_mut("text")
        && text.len() + more.len() <= MAX_TEXT
    {
        text.push_str(more);
        current.seq = next.seq;
        return Ok(());
    }
    if left["type"] == "item" && right["type"] == "item" {
        let (a, b) = (&left["item"], &right["item"]);
        if a["status"] == "running"
            && b["status"] == "running"
            && a["kind"] == "exec_command"
            && b["kind"] == "exec_command"
            && a["item_id"] == b["item_id"]
            && a["turn_id"] == b["turn_id"]
        {
            *current = next;
            return Ok(());
        }
    }
    Err(next)
}

pub(super) async fn forward_thread(
    store: Arc<Store>,
    thread: ThreadId,
    mut live: broadcast::Receiver<EventFrame>,
    mut cursor: u64,
    replay: Replay,
    mut out: ThreadOutput,
) {
    if !out.replay(&thread, &mut cursor, replay).await {
        return;
    }
    loop {
        match live.recv().await {
            Ok(frame) if frame.seq <= cursor => {}
            Ok(frame) if frame.seq == cursor.saturating_add(1) => {
                cursor = frame.seq;
                if !out.push(frame).await {
                    return;
                }
            }
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {
                let source = store.clone();
                let id = thread.clone();
                let batch =
                    crate::engine::blocking(move || source.replay(&id, cursor, CATCHUP_LIMIT))
                        .await;
                let events = match batch {
                    Ok(Ok(Some(events))) => events,
                    Ok(Ok(None)) => {
                        out.lagged.notify_one();
                        return;
                    }
                    Ok(Err(error)) => {
                        tracing::error!(%thread, %error, "catch-up read failed");
                        out.lagged.notify_one();
                        return;
                    }
                    Err(error) => {
                        tracing::error!(%thread, %error, "catch-up worker failed");
                        out.lagged.notify_one();
                        return;
                    }
                };
                if !out.replay(&thread, &mut cursor, events).await {
                    return;
                }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
        if live.is_empty() && !out.flush().await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::DeltaChannel;
    use s1_protocol::{Item, ItemBody, ItemId, ItemStatus, TurnId};

    fn text(seq: u64, chunk: &str) -> EventFrame {
        EventFrame::thread(
            ThreadId::from_raw("thread"),
            seq,
            &ThreadEvent::AgentDelta {
                item_id: ItemId::from_raw("reply"),
                turn_id: TurnId::from_raw("turn"),
                channel: DeltaChannel::Message,
                text: chunk.into(),
            },
        )
    }

    #[test]
    fn only_consecutive_pieces_of_the_same_text_can_be_joined() {
        let mut frame = text(10, "Hello ");
        combine(&mut frame, text(11, "世界")).unwrap();
        assert_eq!(frame, text(11, "Hello 世界"));
        let mut later = text(12, "!");
        for field in ["turn_id", "channel", "item_id"] {
            let mut other = later.clone();
            other.event[field] = "other".into();
            assert!(combine(&mut frame, other).is_err());
        }
        later.stream = s1_protocol::StreamId::Thread(ThreadId::from_raw("other"));
        assert!(combine(&mut frame, later).is_err());
        assert!(combine(&mut frame, text(13, "gap")).is_err());
        assert!(combine(&mut frame, text(12, &"x".repeat(MAX_TEXT))).is_err());
        assert_eq!(frame, text(11, "Hello 世界"));
    }

    #[test]
    fn running_commands_keep_the_latest_update_and_leave_completion_separate() {
        let mut item = Item::new(
            TurnId::new(),
            ItemStatus::Running,
            ItemBody::ExecCommand {
                command: "build".into(),
                cwd: None,
                output: Default::default(),
                duration_ms: None,
                exit_code: None,
            },
            10,
        );
        let frame = |seq, item| {
            EventFrame::thread(
                ThreadId::from_raw("thread"),
                seq,
                &ThreadEvent::Item { item },
            )
        };
        let mut pending = frame(1, item.clone());
        item.updated_at = 20;
        let newer = frame(2, item.clone());
        combine(&mut pending, newer.clone()).unwrap();
        assert_eq!(pending, newer);
        item.status = ItemStatus::Completed;
        assert!(combine(&mut pending, frame(3, item.clone())).is_err());
        item.status = ItemStatus::Running;
        item.item_id = ItemId::new();
        assert!(combine(&mut pending, frame(3, item)).is_err());
        assert_eq!(pending, newer);
    }

    #[tokio::test]
    async fn live_text_starts_immediately_and_preserves_approval_order_across_a_backlog() {
        let id = ThreadId::from_raw("thread");
        let (source, live) = broadcast::channel(16);
        let (tx, mut received) = mpsc::channel(8);
        let params = TimelineParams {
            read: ThreadSubscribeParams {
                thread_id: id.clone(),
                after_seq: None,
            },
            compact_commands: true,
            coalesce_events: true,
        };
        let output = ThreadOutput::new(tx, Arc::default(), &params);
        let store = Arc::new(Store::open_in_memory().unwrap());
        let forwarding = tokio::spawn(forward_thread(store, id.clone(), live, 0, vec![], output));
        source.send(text(1, "First")).unwrap();
        let StreamPacket::Event(first) = received.recv().await.unwrap() else {
            panic!("missing text")
        };
        assert_eq!(first, text(1, "First"));
        let ask = EventFrame::thread(
            id.clone(),
            4,
            &ThreadEvent::Permission {
                permission: crate::store::fixtures::permission(id),
                outcome: None,
            },
        );
        for frame in [
            text(2, "下一"),
            text(3, "行"),
            ask.clone(),
            text(5, "after"),
        ] {
            source.send(frame).unwrap();
        }
        drop(source);
        forwarding.await.unwrap();
        for expected in [text(3, "下一行"), ask, text(5, "after")] {
            let StreamPacket::Event(frame) = received.recv().await.unwrap() else {
                panic!("missing event")
            };
            assert_eq!(frame, expected);
        }
        assert!(received.recv().await.is_none());
    }
}
