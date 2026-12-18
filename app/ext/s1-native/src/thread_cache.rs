use s1_client_core::FrameChange;
#[cfg(target_arch = "wasm32")]
use s1_protocol::ids::ThreadId;

#[cfg(not(target_arch = "wasm32"))]
pub use disk::{forget_environment, open, remove, save};

#[cfg(target_arch = "wasm32")]
pub fn open(env_id: &str, id: ThreadId, subscribe: fn(&str, &ThreadId)) {
    subscribe(env_id, &id);
}

#[cfg(target_arch = "wasm32")]
pub fn save(_env_id: &str, _id: &ThreadId) {}

#[cfg(target_arch = "wasm32")]
pub fn remove(_env_id: &str, _ids: Vec<ThreadId>) {}

#[cfg(target_arch = "wasm32")]
pub fn forget_environment(_env_id: &str) {}

pub fn after_change(env_id: &str, change: &FrameChange) {
    for (id, thread) in &change.threads {
        if thread.turns_changed && crate::topics::is_watched(env_id, id.as_str()) {
            save(env_id, id);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use s1_client_core::net::remote::local_environment_id;
    use s1_client_core::thread_cache;
    use s1_protocol::ids::ThreadId;

    use crate::live::{self, remote::worker};
    use crate::state::LOCAL;
    use crate::topics;

    thread_local! {
        static LOADING: RefCell<HashSet<(String, ThreadId)>> = RefCell::default();
    }

    fn key(env_id: &str) -> Option<String> {
        if env_id == LOCAL {
            local_environment_id().ok().flatten()
        } else {
            Some(env_id.to_owned())
        }
    }

    fn background(job: impl FnOnce() + Send + 'static) {
        match worker() {
            Ok(runtime) => drop(runtime.spawn_blocking(job)),
            Err(error) => eprintln!("thread cache work could not start: {error:?}"),
        }
    }

    pub fn open(env_id: &str, id: ThreadId, subscribe: fn(&str, &ThreadId)) {
        let known = live::with_live(env_id, |live| {
            live.store.thread(&id).is_some_and(|t| t.last_seq > 0)
        })
        .unwrap_or(false);
        let Some(key) = (!known).then(|| key(env_id)).flatten() else {
            subscribe(env_id, &id);
            return;
        };
        let entry = (env_id.to_owned(), id.clone());
        if !LOADING.with_borrow_mut(|loading| loading.insert(entry.clone())) {
            return;
        }
        crate::background::run(async move {
            let thread = id.clone();
            let cached = live::remote::offload(async move {
                tokio::task::spawn_blocking(move || thread_cache::load(&key, &thread))
                    .await
                    .ok()
                    .flatten()
            })
            .await
            .flatten();
            LOADING.with_borrow_mut(|loading| loading.remove(&entry));
            let (env_id, id) = entry;
            if !topics::is_watched(&env_id, id.as_str()) {
                return;
            }
            if let Some(change) = cached
                .and_then(|cached| live::with_live(&env_id, |l| l.store.restore_cached(cached)))
                .flatten()
            {
                topics::publish(&env_id, &change);
            }
            subscribe(&env_id, &id);
        });
    }

    pub fn save(env_id: &str, id: &ThreadId) {
        let Some(key) = key(env_id) else {
            return;
        };
        let Some(cached) = live::with_live(env_id, |l| l.store.cached_thread(id)).flatten() else {
            return;
        };
        if let Some(ticket) = thread_cache::ticket(&key, id) {
            background(move || thread_cache::save(ticket, cached));
        }
    }

    pub fn remove(env_id: &str, ids: Vec<ThreadId>) {
        let Some(key) = key(env_id).filter(|_| !ids.is_empty()) else {
            return;
        };
        let tickets: Vec<_> = ids
            .iter()
            .filter_map(|id| thread_cache::ticket(&key, id))
            .collect();
        background(move || tickets.into_iter().for_each(thread_cache::remove));
    }

    pub fn forget_environment(env_id: &str) {
        if let Some(key) = key(env_id) {
            background(move || thread_cache::remove_environment(&key));
        }
    }
}
