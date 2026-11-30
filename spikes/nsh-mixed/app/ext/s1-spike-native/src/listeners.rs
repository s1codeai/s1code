use nsh_core::element::CallbackArgs;
use nsh_core::prelude::*;

pub struct Listeners<T> {
    next: u64,
    items: Vec<(u64, Callback<T>)>,
}

impl<T> Default for Listeners<T> {
    fn default() -> Self {
        Listeners { next: 0, items: Vec::new() }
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

    pub fn len(&self) -> usize {
        self.items.len()
    }
}
