use std::collections::VecDeque;
use std::time::Duration;

const RETENTION: Duration = Duration::from_secs(300);

struct Entry<K, V> {
    key: K,
    value: V,
    verified: Duration,
    touched: Duration,
    weight: usize,
}

pub struct ReadCache<K, V> {
    entries: VecDeque<Entry<K, V>>,
    capacity: usize,
    budget: usize,
}

impl<K: PartialEq, V> ReadCache<K, V> {
    pub fn new(capacity: usize, budget: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity,
            budget,
        }
    }

    pub fn get(&mut self, key: &K, now: Duration, fresh_for: Duration) -> Option<(&V, bool)> {
        self.find(|candidate| candidate == key, now, fresh_for)
    }

    pub fn find(
        &mut self,
        matches: impl Fn(&K) -> bool,
        now: Duration,
        fresh_for: Duration,
    ) -> Option<(&V, bool)> {
        let index = self.entries.iter().position(|item| matches(&item.key))?;
        let mut entry = self.entries.remove(index)?;
        if now.checked_sub(entry.touched)? >= RETENTION {
            return None;
        }
        let fresh = now.checked_sub(entry.verified)? < fresh_for;
        entry.touched = now;
        self.entries.push_back(entry);
        self.entries.back().map(|entry| (&entry.value, fresh))
    }

    pub fn put(&mut self, key: K, value: V, now: Duration, weight: usize) {
        self.entries.retain(|entry| {
            entry.key != key
                && now
                    .checked_sub(entry.touched)
                    .is_some_and(|age| age < RETENTION)
        });
        if weight > self.budget || self.capacity == 0 {
            return;
        }
        let mut used: usize = self.entries.iter().map(|entry| entry.weight).sum();
        while self.entries.len() >= self.capacity || used > self.budget - weight {
            let Some(evicted) = self.entries.pop_front() else {
                break;
            };
            used -= evicted.weight;
        }
        self.entries.push_back(Entry {
            key,
            value,
            verified: now,
            touched: now,
            weight,
        });
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.entries.retain(|item| keep(&item.key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_extend_idle_retention_but_do_not_make_a_read_fresh() {
        let mut cache = ReadCache::new(2, 8);
        let secs = Duration::from_secs;
        cache.put("a", "", secs(0), 1);
        assert_eq!(cache.get(&"a", secs(29), secs(30)), Some((&"", true)));
        assert_eq!(cache.get(&"a", secs(30), secs(30)), Some((&"", false)));
        assert_eq!(cache.get(&"a", secs(320), secs(30)), Some((&"", false)));
        assert_eq!(cache.get(&"a", secs(620), secs(30)), None);
    }

    #[test]
    fn oversized_replacements_and_oldest_entries_leave_no_stale_copy() {
        let mut cache = ReadCache::new(2, 8);
        let now = Duration::ZERO;
        cache.put("a", 1, now, 3);
        cache.put("b", 2, now, 4);
        assert_eq!(cache.get(&"a", now, now), Some((&1, false)));
        cache.put("c", 3, now, 5);
        assert!(cache.get(&"b", now, now).is_none());
        cache.put("a", 4, now, 9);
        assert!(cache.get(&"a", now, now).is_none());
        cache.retain(|id| *id != "c");
        assert!(cache.get(&"c", now, now).is_none());
    }
}
