use std::collections::HashMap;
use std::hash::Hash;

use nsh_core::element::CallbackArgs;
use nsh_core::prelude::*;

pub struct Listeners<T> {
    next: u64,
    items: Vec<(u64, Callback<T>)>,
}

impl<T> Default for Listeners<T> {
    fn default() -> Self {
        Listeners {
            next: 0,
            items: Vec::new(),
        }
    }
}

impl<T: CallbackArgs + Clone + 'static> Listeners<T> {
    pub fn add(&mut self, listener: Callback<T>) -> u64 {
        self.next += 1;
        self.items.push((self.next, listener));
        self.next
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|(key, _)| *key != id);
    }

    pub fn post(&self, value: &T) {
        for (_, listener) in &self.items {
            listener.post(value.clone());
        }
    }
}

pub struct Keyed<K, T> {
    next: u64,
    items: HashMap<K, Vec<(u64, Callback<T>)>>,
}

impl<K, T> Default for Keyed<K, T> {
    fn default() -> Self {
        Keyed {
            next: 0,
            items: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone, T: CallbackArgs + Clone + 'static> Keyed<K, T> {
    pub fn add(&mut self, key: K, listener: Callback<T>) -> u64 {
        self.next += 1;
        self.items
            .entry(key)
            .or_default()
            .push((self.next, listener));
        self.next
    }

    pub fn remove(&mut self, key: &K, id: u64) {
        if let Some(list) = self.items.get_mut(key) {
            list.retain(|(entry, _)| *entry != id);
            if list.is_empty() {
                self.items.remove(key);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.items.keys()
    }

    pub fn has(&self, key: &K) -> bool {
        self.items.contains_key(key)
    }

    pub fn post(&self, key: &K, value: &T) {
        if let Some(list) = self.items.get(key) {
            for (_, listener) in list {
                listener.post(value.clone());
            }
        }
    }
}
