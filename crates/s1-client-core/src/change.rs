use std::collections::HashSet;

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
    pub t_ms: u64,
    pub frames: usize,
    pub env: EnvChange,
    pub threads: Vec<(ThreadId, ThreadChange)>,
    pub deltas: Vec<ItemDelta>,
}

impl FrameChange {
    pub fn is_empty(&self) -> bool {
        self.env == EnvChange::default() && self.threads.iter().all(|(_, c)| c.is_empty())
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadChange> {
        self.threads.iter().find(|(t, _)| t == id).map(|(_, c)| c)
    }

    pub fn delta(&self, id: &ItemId) -> Option<&str> {
        self.deltas
            .iter()
            .find(|d| &d.item_id == id)
            .map(|d| d.text.as_str())
    }

    pub fn merge(&mut self, other: FrameChange) {
        self.t_ms = self.t_ms.max(other.t_ms);
        self.frames += other.frames;
        let touched: HashSet<ItemId> = self
            .threads
            .iter()
            .flat_map(|(_, c)| c.items.iter().cloned())
            .collect();
        for (_, change) in &other.threads {
            for item in &change.items {
                let own = self.deltas.iter().position(|d| &d.item_id == item);
                match (touched.contains(item), own, other.delta(item)) {
                    (true, Some(i), Some(text)) => self.deltas[i].text.push_str(text),
                    (true, Some(i), None) => {
                        self.deltas.remove(i);
                    }
                    (false, _, Some(text)) => self.deltas.push(ItemDelta {
                        item_id: item.clone(),
                        text: text.to_owned(),
                    }),
                    _ => {}
                }
            }
        }
        merge_env(&mut self.env, other.env);
        for (id, change) in other.threads {
            match self.threads.iter_mut().find(|(t, _)| *t == id) {
                Some((_, existing)) => existing.merge(change),
                None => self.threads.push((id, change)),
            }
        }
    }
}

fn merge_env(into: &mut EnvChange, other: EnvChange) {
    into.projects |= other.projects;
    into.thread_list |= other.thread_list;
    into.permissions |= other.permissions;
    into.agents |= other.agents;
    into.settings |= other.settings;
    into.worktrees |= other.worktrees;
    into.disk_pressure |= other.disk_pressure;
    for id in other.threads {
        if !into.threads.contains(&id) {
            into.threads.push(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(thread: &str, item: &str, added: bool, delta: Option<&str>) -> FrameChange {
        FrameChange {
            frames: 1,
            threads: vec![(
                ThreadId::from_raw(thread),
                ThreadChange {
                    list_changed: added,
                    items: vec![ItemId::from_raw(item)],
                    ..ThreadChange::default()
                },
            )],
            deltas: delta
                .map(|text| ItemDelta {
                    item_id: ItemId::from_raw(item),
                    text: text.into(),
                })
                .into_iter()
                .collect(),
            ..FrameChange::default()
        }
    }

    #[test]
    fn consecutive_appends_concatenate() {
        let mut merged = FrameChange::default();
        merged.merge(touch("thr_1", "itm_a", false, Some("Hel")));
        merged.merge(touch("thr_1", "itm_a", false, Some("lo")));
        assert_eq!(merged.delta(&ItemId::from_raw("itm_a")), Some("Hello"));
        assert_eq!(merged.frames, 2);
    }

    #[test]
    fn an_item_created_or_replaced_in_the_batch_is_sent_whole() {
        let mut created = FrameChange::default();
        created.merge(touch("thr_1", "itm_a", true, None));
        created.merge(touch("thr_1", "itm_a", false, Some("more")));
        assert_eq!(created.delta(&ItemId::from_raw("itm_a")), None);

        let mut replaced = FrameChange::default();
        replaced.merge(touch("thr_1", "itm_a", false, Some("par")));
        replaced.merge(touch("thr_1", "itm_a", false, None));
        assert_eq!(replaced.delta(&ItemId::from_raw("itm_a")), None);
        assert_eq!(replaced.threads[0].1.items.len(), 1);
    }
}
