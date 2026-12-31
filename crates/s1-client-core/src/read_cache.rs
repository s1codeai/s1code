use std::collections::VecDeque;
use std::time::Duration;

const IDLE: Duration = Duration::from_secs(300);

struct Entry<K, V> {
    key: K,
    value: V,
    verified: Option<Duration>,
    touched: Duration,
    weight: usize,
}

pub struct ReadCache<K, V> {
    entries: VecDeque<Entry<K, V>>,
    capacity: usize,
    budget: usize,
    idle: Option<Duration>,
}

impl<K: PartialEq, V> ReadCache<K, V> {
    pub fn new(capacity: usize, budget: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity,
            budget,
            idle: Some(IDLE),
        }
    }

    pub fn until_full(self) -> Self {
        Self { idle: None, ..self }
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
        if self
            .idle
            .is_some_and(|idle| now.saturating_sub(entry.touched) >= idle)
        {
            return None;
        }
        let fresh = entry
            .verified
            .is_some_and(|at| now.saturating_sub(at) < fresh_for);
        entry.touched = now;
        self.entries.push_back(entry);
        self.entries.back().map(|entry| (&entry.value, fresh))
    }

    pub fn put(&mut self, key: K, value: V, now: Duration, weight: usize) {
        let idle = self.idle;
        self.entries.retain(|entry| {
            entry.key != key && idle.is_none_or(|idle| now.saturating_sub(entry.touched) < idle)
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
            verified: Some(now),
            touched: now,
            weight,
        });
    }

    pub fn expire(&mut self, stale: impl Fn(&K) -> bool) {
        for entry in self.entries.iter_mut().filter(|entry| stale(&entry.key)) {
            entry.verified = None;
        }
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
    fn a_cache_kept_until_full_forgets_by_size_and_not_by_age() {
        let mut cache = ReadCache::new(8, 8).until_full();
        let day = Duration::from_secs(86_400);
        cache.put("a", 1, Duration::ZERO, 4);
        assert_eq!(cache.get(&"a", day, Duration::MAX), Some((&1, true)));
        cache.expire(|key| *key == "a");
        assert_eq!(cache.get(&"a", day, Duration::MAX), Some((&1, false)));
        cache.put("b", 2, day, 4);
        assert_eq!(cache.get(&"a", day * 2, day), Some((&1, false)));
        cache.put("c", 3, day * 2, 4);
        assert_eq!(cache.get(&"b", day * 2, day), None);
        assert_eq!(cache.get(&"a", day * 2, day), Some((&1, false)));
    }

    #[test]
    fn an_expired_read_is_still_shown_until_it_is_read_again() {
        let mut cache = ReadCache::new(2, 8);
        let now = Duration::ZERO;
        let half_minute = Duration::from_secs(30);
        cache.put("a", 1, now, 1);
        cache.put("b", 2, now, 1);
        cache.expire(|key| *key == "a");
        assert_eq!(cache.get(&"a", now, half_minute), Some((&1, false)));
        assert_eq!(cache.get(&"b", now, half_minute), Some((&2, true)));
        cache.put("a", 3, now, 1);
        assert_eq!(cache.get(&"a", now, half_minute), Some((&3, true)));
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
