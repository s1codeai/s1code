use std::collections::BTreeMap;

use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::item::Item;
use s1_protocol::ops::{EnvSnapshot, ThreadSubscription};
use s1_protocol::rpc::EventFrame;

use crate::change::{FrameChange, ItemDelta};
use crate::env::{EnvChange, EnvState};
use crate::thread::ThreadState;

#[derive(Clone, Debug, Default)]
pub struct ClientStore {
    env: EnvState,
    threads: BTreeMap<ThreadId, ThreadState>,
}

impl ClientStore {
    pub fn new(snapshot: EnvSnapshot) -> Self {
        Self {
            env: EnvState::from_snapshot(snapshot),
            threads: BTreeMap::new(),
        }
    }

    pub fn env(&self) -> &EnvState {
        &self.env
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadState> {
        self.threads.get(id)
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = &ThreadId> {
        self.threads.keys()
    }

    pub fn find_item(&self, id: &ItemId) -> Option<(&ThreadId, &Item)> {
        self.threads
            .iter()
            .find_map(|(thread, state)| state.item(id).map(|item| (thread, item)))
    }

    pub fn reset_env(&mut self, snapshot: EnvSnapshot) -> FrameChange {
        self.env = EnvState::from_snapshot(snapshot);
        FrameChange {
            frames: 1,
            env: EnvChange {
                projects: true,
                threads: self.env.threads().map(|t| t.thread_id.clone()).collect(),
                thread_list: true,
                permissions: true,
                agents: true,
                settings: true,
            },
            ..FrameChange::default()
        }
    }

    pub fn apply_frame(&mut self, frame: &EventFrame) -> FrameChange {
        let mut change = FrameChange {
            frames: 1,
            ..FrameChange::default()
        };
        if let Some(env_event) = frame.env_event() {
            change.env = self.env.apply(frame.seq, env_event);
        } else if let Some((thread_id, thread_event)) = frame.thread_event() {
            let state = self
                .threads
                .entry(thread_id.clone())
                .or_insert_with(|| ThreadState::new(thread_id.clone()));
            if let ThreadEvent::AgentDelta { item_id, text, .. } = &thread_event
                && frame.seq > state.last_seq
                && state.item(item_id).is_some()
            {
                change.deltas.push(ItemDelta {
                    item_id: item_id.clone(),
                    text: text.clone(),
                });
            }
            let thread_change = state.apply(frame.seq, thread_event);
            change.threads.push((thread_id, thread_change));
        }
        change
    }

    pub fn apply_subscription(
        &mut self,
        thread_id: ThreadId,
        subscription: ThreadSubscription,
    ) -> FrameChange {
        let state = self
            .threads
            .entry(thread_id.clone())
            .or_insert_with(|| ThreadState::new(thread_id.clone()));
        let thread_change = state.apply_subscription(subscription);
        FrameChange {
            frames: 1,
            threads: vec![(thread_id, thread_change)],
            ..FrameChange::default()
        }
    }

    pub fn prepend_history(
        &mut self,
        thread_id: &ThreadId,
        items: Vec<Item>,
        has_more: bool,
    ) -> FrameChange {
        let Some(state) = self.threads.get_mut(thread_id) else {
            return FrameChange::default();
        };
        let thread_change = state.prepend_history(items, has_more);
        FrameChange {
            frames: 1,
            threads: vec![(thread_id.clone(), thread_change)],
            ..FrameChange::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::DeltaChannel;
    use s1_protocol::ids::TurnId;
    use s1_protocol::item::{ItemBody, ItemStatus};

    fn delta(thread: &ThreadId, seq: u64, text: &str) -> EventFrame {
        EventFrame::thread(
            thread.clone(),
            seq,
            &ThreadEvent::AgentDelta {
                item_id: ItemId::from_raw("itm_a"),
                turn_id: TurnId::from_raw("trn_1"),
                channel: DeltaChannel::Message,
                text: text.into(),
            },
        )
    }

    #[test]
    fn snapshot_then_tail_reports_appends_only_for_known_items() {
        let mut store = ClientStore::default();
        let thread = ThreadId::from_raw("thr_1");
        let first = store.apply_frame(&delta(&thread, 1, "Hel"));
        assert!(first.deltas.is_empty());
        assert!(first.thread(&thread).unwrap().list_changed);
        let second = store.apply_frame(&delta(&thread, 2, "lo"));
        assert_eq!(second.delta(&ItemId::from_raw("itm_a")), Some("lo"));
        let stale = store.apply_frame(&delta(&thread, 2, "lo"));
        assert!(stale.deltas.is_empty());
        let (_, item) = store.find_item(&ItemId::from_raw("itm_a")).unwrap();
        assert!(matches!(&item.body, ItemBody::AgentMsg { text } if text == "Hello"));

        let replaced = store.apply_subscription(
            thread.clone(),
            ThreadSubscription::Snapshot {
                snapshot_seq: 9,
                items: vec![Item {
                    item_id: ItemId::from_raw("itm_b"),
                    turn_id: TurnId::from_raw("trn_1"),
                    status: ItemStatus::Completed,
                    body: ItemBody::AgentMsg { text: "b".into() },
                    created_at: 1,
                    updated_at: 1,
                }],
                turns: vec![],
                has_more: true,
            },
        );
        assert!(replaced.thread(&thread).unwrap().list_changed);
        assert_eq!(store.thread(&thread).unwrap().item_ids().len(), 1);
        assert_eq!(store.thread(&thread).unwrap().last_seq, 9);
    }
}
