use std::collections::HashSet;
use std::hash::Hash;

use s1_protocol::ids::{ItemId, ThreadId};

use crate::env::EnvChange;
use crate::thread::ThreadChange;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDelta {
    pub item_id: ItemId,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameChange {
    pub env: EnvChange,
    pub threads: Vec<(ThreadId, ThreadChange)>,
}

impl FrameChange {
    pub fn of_thread(id: ThreadId, change: ThreadChange) -> Self {
        Self {
            threads: vec![(id, change)],
            ..Self::default()
        }
    }

    pub fn of_row(id: ThreadId) -> Self {
        Self {
            env: EnvChange {
                threads: vec![id],
                ..EnvChange::default()
            },
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.env == EnvChange::default() && self.threads.iter().all(|(_, c)| c.is_empty())
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadChange> {
        self.threads.iter().find(|(t, _)| t == id).map(|(_, c)| c)
    }

    pub fn merge(&mut self, other: FrameChange) {
        self.env.merge(other.env);
        for (id, change) in other.threads {
            match self.threads.iter_mut().find(|(t, _)| *t == id) {
                Some((_, existing)) => existing.merge(change),
                None => self.threads.push((id, change)),
            }
        }
    }
}

pub(crate) fn advance(cursor: &mut u64, seq: u64) -> bool {
    if seq == 0 {
        return true;
    }
    if seq <= *cursor {
        return false;
    }
    *cursor = seq;
    true
}

pub(crate) fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

pub(crate) fn merge_unique<T: Clone + Hash + Ord>(list: &mut Vec<T>, incoming: Vec<T>) {
    if incoming.len() <= 1 {
        for id in incoming {
            push_unique(list, id);
        }
    } else if list.is_empty() && incoming.is_sorted_by(|a, b| a < b) {
        *list = incoming;
    } else {
        let mut seen: HashSet<_> = list.iter().cloned().collect();
        list.extend(incoming.into_iter().filter(|id| seen.insert(id.clone())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(thread: &str, item: &str, added: bool, delta: Option<&str>) -> FrameChange {
        FrameChange::of_thread(
            ThreadId::from_raw(thread),
            ThreadChange {
                list_changed: added,
                items: vec![ItemId::from_raw(item)],
                deltas: delta
                    .map(|text| ItemDelta {
                        item_id: ItemId::from_raw(item),
                        text: text.into(),
                    })
                    .into_iter()
                    .collect(),
                ..ThreadChange::default()
            },
        )
    }

    fn append<'a>(frame: &'a FrameChange, thread: &str, item: &str) -> Option<&'a str> {
        frame
            .thread(&ThreadId::from_raw(thread))?
            .delta(&ItemId::from_raw(item))
    }

    #[test]
    fn consecutive_appends_concatenate() {
        let mut merged = FrameChange::default();
        merged.merge(touch("thr_1", "itm_a", false, Some("Hel")));
        merged.merge(touch("thr_1", "itm_a", false, Some("lo")));
        assert_eq!(append(&merged, "thr_1", "itm_a"), Some("Hello"));
    }

    #[test]
    fn equal_item_ids_in_distinct_threads_keep_their_own_appends() {
        let mut change = touch("thr_a", "itm_shared", false, Some("left"));
        change.merge(touch("thr_b", "itm_shared", false, Some("right")));
        assert_eq!(append(&change, "thr_a", "itm_shared"), Some("left"));
        assert_eq!(append(&change, "thr_b", "itm_shared"), Some("right"));
        change.merge(touch("thr_a", "itm_shared", false, None));
        assert_eq!(append(&change, "thr_a", "itm_shared"), None);
        assert_eq!(append(&change, "thr_b", "itm_shared"), Some("right"));
    }

    #[test]
    fn merging_batches_keeps_unrelated_appends_and_replacements_win() {
        let mut first = touch("thr_1", "itm_a", false, Some("a"));
        first.merge(touch("thr_2", "itm_b", false, Some("b")));
        first.merge(touch("thr_1", "itm_c", true, None));

        let mut next = touch("thr_1", "itm_a", false, Some("2"));
        next.merge(touch("thr_2", "itm_b", false, None));
        next.merge(touch("thr_1", "itm_c", false, Some("ignored")));
        next.merge(touch("thr_2", "itm_d", false, Some("d")));
        first.merge(next);
        first.merge(touch("thr_2", "itm_b", false, Some("ignored")));

        assert_eq!(append(&first, "thr_1", "itm_a"), Some("a2"));
        assert_eq!(append(&first, "thr_2", "itm_b"), None);
        assert_eq!(append(&first, "thr_1", "itm_c"), None);
        assert_eq!(append(&first, "thr_2", "itm_d"), Some("d"));
        assert_eq!(
            first.thread(&ThreadId::from_raw("thr_1")).unwrap().items,
            [ItemId::from_raw("itm_a"), ItemId::from_raw("itm_c")]
        );
        assert_eq!(
            first.thread(&ThreadId::from_raw("thr_2")).unwrap().items,
            [ItemId::from_raw("itm_b"), ItemId::from_raw("itm_d")]
        );
    }

    #[test]
    fn merging_snapshots_and_events_preserves_first_seen_order() {
        let a = ThreadId::from_raw("thr_a");
        let b = ThreadId::from_raw("thr_b");
        let c = ThreadId::from_raw("thr_c");
        let d = ThreadId::from_raw("thr_d");
        let mut change = EnvChange::default();
        change.merge(EnvChange::all(vec![a.clone(), c.clone()]));
        change.merge(EnvChange::all(vec![
            b.clone(),
            c.clone(),
            d.clone(),
            b.clone(),
        ]));
        change.merge(EnvChange::all(vec![a.clone()]));
        assert_eq!(change.threads, [a, c, b, d]);
        assert!(change.thread_list && change.projects);
    }

    #[test]
    fn an_item_created_or_replaced_in_the_batch_is_sent_whole() {
        let mut created = FrameChange::default();
        created.merge(touch("thr_1", "itm_a", true, None));
        created.merge(touch("thr_1", "itm_a", false, Some("more")));
        assert_eq!(append(&created, "thr_1", "itm_a"), None);

        let mut replaced = FrameChange::default();
        replaced.merge(touch("thr_1", "itm_a", false, Some("par")));
        replaced.merge(touch("thr_1", "itm_a", false, None));
        assert_eq!(append(&replaced, "thr_1", "itm_a"), None);
        assert_eq!(replaced.threads[0].1.items.len(), 1);
    }
}
