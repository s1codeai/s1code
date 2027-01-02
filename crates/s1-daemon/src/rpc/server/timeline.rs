use std::collections::HashMap;
use std::sync::Arc;

use s1_protocol::ops::{HistoryWindow, ThreadSubscribeParams, ThreadSubscription, TimelineParams};
use s1_protocol::{EventFrame, Item, ItemBody, RpcError, ThreadEvent, ThreadId};
use tokio::sync::{Notify, broadcast, mpsc};

use super::{Engine, Store, StreamPacket, page_error};

const SNAPSHOT_ITEMS: u32 = 50;
const CATCHUP_LIMIT: u32 = 2000;
const MAX_BATCH: usize = 512;
const MAX_TEXT: usize = 64 * 1024;

type Replay = Vec<(u64, ThreadEvent)>;

#[derive(Clone, Copy)]
pub(crate) struct Reads {
    pub asks: bool,
    pub cards: bool,
    pub news: bool,
}

impl<P> From<&TimelineParams<P>> for Reads {
    fn from(params: &TimelineParams<P>) -> Self {
        Self {
            asks: params.project_asks,
            cards: params.project_cards,
            news: params.project_news,
        }
    }
}

impl Reads {
    fn item(self, item: &Item) -> bool {
        (self.asks || !matches!(item.body, ItemBody::Ask { .. }))
            && (self.cards || !matches!(item.body, ItemBody::ProjectFile { .. }))
            && (self.news || !matches!(item.body, ItemBody::TaskNews { .. }))
    }

    fn frame(self, frame: &EventFrame) -> bool {
        let kind = &frame.event["item"]["kind"];
        (self.asks || kind != "ask")
            && (self.cards || kind != "project_file")
            && (self.news || kind != "task_news")
    }

    pub(crate) fn only(self, mut items: Vec<Item>) -> Vec<Item> {
        items.retain(|item| self.item(item));
        items
    }
}

pub(crate) struct ThreadFollow {
    pub live: broadcast::Receiver<EventFrame>,
    pub cursor: u64,
    pub replay: Replay,
}

pub(super) fn open_thread(
    engine: &Engine,
    params: TimelineParams<ThreadSubscribeParams>,
) -> Result<(serde_json::Value, ThreadFollow), RpcError> {
    let (timeline, follow) = read_thread(engine, params)?;
    Ok((
        serde_json::to_value(timeline).map_err(RpcError::internal)?,
        follow,
    ))
}

pub(crate) fn read_thread(
    engine: &Engine,
    params: TimelineParams<ThreadSubscribeParams>,
) -> Result<(ThreadSubscription, ThreadFollow), RpcError> {
    let id = &params.read.thread_id;
    let reads = Reads::from(&params);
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
                Some((after, mut events)) => {
                    events.retain(|(_, event)| event.item().is_none_or(|item| reads.item(item)));
                    (
                        ThreadSubscription::Catchup { from_seq: after },
                        after,
                        events,
                    )
                }
                None => {
                    let compact = params.compact_commands;
                    let limit = if compact {
                        HistoryWindow::RECENT.items
                    } else {
                        SNAPSHOT_ITEMS
                    };
                    let (snapshot_seq, items, has_more) =
                        if params.lead_outline && reader.is_lead(id)? {
                            reader.lead_snapshot(id)?
                        } else {
                            reader.snapshot_page(id, limit, compact)?
                        };
                    let items = reads.only(items);
                    let turns = reader.snapshot_turns(id, &items)?;
                    let git_action_progress = reader.git_progress_through(id, snapshot_seq)?;
                    (
                        ThreadSubscription::Snapshot {
                            snapshot_seq,
                            items,
                            turns,
                            has_more,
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
    Ok((
        timeline,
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
    store: Arc<Store>,
    thread: ThreadId,
    ordinals: HashMap<String, u64>,
    compact: bool,
    combine: bool,
    reads: Reads,
    pending: Option<EventFrame>,
    count: usize,
}

impl ThreadOutput {
    pub(super) fn new(
        out: mpsc::Sender<StreamPacket>,
        lagged: Arc<Notify>,
        store: Arc<Store>,
        params: &TimelineParams<ThreadSubscribeParams>,
    ) -> Self {
        Self {
            out,
            lagged,
            store,
            thread: params.read.thread_id.clone(),
            ordinals: HashMap::new(),
            compact: params.compact_commands,
            combine: params.coalesce_events,
            reads: Reads::from(params),
            pending: None,
            count: 0,
        }
    }

    async fn push(&mut self, frame: EventFrame) -> bool {
        if !self.reads.frame(&frame) {
            return true;
        }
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
        self.place(&mut frame).await;
        self.out.send(StreamPacket::Event(frame)).await.is_ok()
    }

    async fn place(&mut self, frame: &mut EventFrame) {
        let Some(item) = frame
            .event
            .get_mut("item")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return;
        };
        if item.get("ordinal").is_some_and(serde_json::Value::is_u64) {
            return;
        }
        let Some(id) = item
            .get("item_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        let ordinal = match self.ordinals.get(&id) {
            Some(ordinal) => Some(*ordinal),
            None => self.look_up(&id).await,
        };
        if let Some(ordinal) = ordinal {
            item.insert("ordinal".into(), ordinal.into());
            self.ordinals.insert(id, ordinal);
        }
    }

    async fn look_up(&self, id: &str) -> Option<u64> {
        let (store, thread, item) = (self.store.clone(), self.thread.clone(), id.to_owned());
        match crate::engine::blocking(move || store.item_ordinal(&thread, &item)).await {
            Ok(Ok(ordinal)) => ordinal,
            Ok(Err(error)) => {
                tracing::error!(thread = %self.thread, item = id, %error, "reading item position failed");
                None
            }
            Err(error) => {
                tracing::error!(thread = %self.thread, item = id, %error, "item position worker failed");
                None
            }
        }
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
            Ok(frame) if frame.seq == 0 => {
                if !out.push(frame).await {
                    return;
                }
            }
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
    use s1_protocol::{ItemId, ItemStatus, TurnId};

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
            lead_outline: true,
            project_asks: true,
            project_cards: true,
            project_news: true,
        };
        let store = Arc::new(Store::open_in_memory().unwrap());
        let output = ThreadOutput::new(tx, Arc::default(), store.clone(), &params);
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

    #[tokio::test]
    async fn live_items_carry_the_position_of_their_first_event() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 1)
            .unwrap();
        let id = thread.thread_id;
        let turn = TurnId::new();
        let mut plan = Item::new(
            turn.clone(),
            ItemStatus::Running,
            ItemBody::Plan { entries: vec![] },
            2,
        );
        let placed = store
            .append(&id, &ThreadEvent::for_item(plan.clone()), 2)
            .unwrap();
        let answer = Item::new(
            turn,
            ItemStatus::Completed,
            ItemBody::AgentMsg {
                text: "done".into(),
            },
            3,
        );
        let cursor = store
            .append(&id, &ThreadEvent::for_item(answer), 3)
            .unwrap();
        plan.status = ItemStatus::Completed;
        let settled = store
            .append(&id, &ThreadEvent::for_item(plan.clone()), 4)
            .unwrap();
        let (source, live) = broadcast::channel(4);
        let (tx, mut received) = mpsc::channel(4);
        let params = TimelineParams {
            read: ThreadSubscribeParams {
                thread_id: id.clone(),
                after_seq: Some(cursor),
            },
            compact_commands: true,
            coalesce_events: true,
            lead_outline: true,
            project_asks: true,
            project_cards: true,
            project_news: true,
        };
        let output = ThreadOutput::new(tx, Arc::default(), store.clone(), &params);
        let forwarding = tokio::spawn(forward_thread(
            store,
            id.clone(),
            live,
            cursor,
            vec![],
            output,
        ));
        source
            .send(EventFrame::thread(
                id,
                settled,
                &ThreadEvent::for_item(plan),
            ))
            .unwrap();
        drop(source);
        forwarding.await.unwrap();
        let StreamPacket::Event(frame) = received.recv().await.unwrap() else {
            panic!("missing plan")
        };
        assert_eq!(frame.event["item"]["ordinal"], placed);
    }
}
