use std::cell::RefCell;
use std::collections::HashSet;

use s1_client_core::thread_cache::CachedThread;
use s1_client_core::{FrameChange, ThreadState};
use s1_protocol::ids::ThreadId;

use crate::live;
use crate::topics;

#[cfg(target_arch = "wasm32")]
use browser as storage;
#[cfg(not(target_arch = "wasm32"))]
use disk as storage;

pub use storage::forget_environment;

thread_local! {
    static LOADING: RefCell<HashSet<(String, ThreadId)>> = RefCell::default();
}

pub fn after_change(env_id: &str, change: &FrameChange) {
    if !change.env.removed_threads.is_empty() {
        storage::remove(env_id, &change.env.removed_threads);
    }
    if change.env.listed
        && let Some(listed) = live::with_live(env_id, |live| {
            let rows = live.store.env().threads();
            rows.map(|row| row.thread_id.clone()).collect::<Vec<_>>()
        })
    {
        storage::keep(env_id, &listed);
    }
    for (id, thread) in &change.threads {
        if thread.turns_from.is_some() && topics::is_watched(env_id, id.as_str()) {
            save(env_id, id);
        }
    }
}

pub fn open(env_id: &str, id: ThreadId, subscribe: fn(&str, &ThreadId)) {
    let known = live::with_live(env_id, |live| {
        live.store.thread(&id).is_some_and(ThreadState::is_read)
    })
    .unwrap_or(false);
    let Some(key) = (!known).then(|| storage::key(env_id)).flatten() else {
        subscribe(env_id, &id);
        return;
    };
    let entry = (env_id.to_owned(), id);
    if !LOADING.with_borrow_mut(|loading| loading.insert(entry.clone())) {
        return;
    }
    crate::background::run(async move {
        let (env_id, id) = &entry;
        let cached = storage::load::<CachedThread>(key, id).await;
        LOADING.with_borrow_mut(|loading| loading.remove(&entry));
        if !topics::is_watched(env_id, id.as_str()) {
            return;
        }
        if let Some(change) = cached
            .and_then(|cached| live::with_live(env_id, |l| l.store.restore_cached(cached)))
            .flatten()
        {
            topics::publish(env_id, &change);
        }
        subscribe(env_id, id);
    });
}

pub fn save(env_id: &str, id: &ThreadId) {
    if let Some(cached) = live::with_live(env_id, |l| l.store.cached_thread(id)).flatten() {
        storage::save(env_id, id, cached);
    }
}

pub fn save_project(env_id: &str, id: &ThreadId) {
    if let Some(book) = live::with_live(env_id, |l| l.store.workstreams.cached(id)).flatten() {
        storage::save(env_id, id, book);
    }
}

pub async fn restore_project(env_id: &str, id: &ThreadId) -> bool {
    let opened = live::with_live(env_id, |l| l.store.workstreams.opened(id)).unwrap_or(true);
    let Some(key) = (!opened).then(|| storage::key(env_id)).flatten() else {
        return false;
    };
    let Some(book) = storage::load(key, id).await else {
        return false;
    };
    live::with_live(env_id, |l| l.store.workstreams.restore(book)).unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use s1_client_core::net::remote::local_environment_id;
    use s1_client_core::thread_cache::{self, Cached};
    use s1_protocol::ids::ThreadId;

    use crate::live::remote::{offload, worker};
    use crate::state::LOCAL;

    pub fn key(env_id: &str) -> Option<String> {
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

    pub async fn load<T: Cached + Send + 'static>(key: String, id: &ThreadId) -> Option<T> {
        let id = id.clone();
        offload(async move {
            tokio::task::spawn_blocking(move || thread_cache::load(&key, &id))
                .await
                .ok()
                .flatten()
        })
        .await
        .flatten()
    }

    pub fn save<T: Cached + Send + 'static>(env_id: &str, id: &ThreadId, page: T) {
        if let Some(ticket) = key(env_id).and_then(|key| thread_cache::ticket::<T>(&key, id)) {
            background(move || thread_cache::save(ticket, page));
        }
    }

    pub fn remove(env_id: &str, ids: &[ThreadId]) {
        let Some(key) = key(env_id) else {
            return;
        };
        let tickets: Vec<_> = ids
            .iter()
            .flat_map(|id| thread_cache::removals(&key, id))
            .collect();
        background(move || tickets.into_iter().for_each(thread_cache::remove));
    }

    pub fn keep(env_id: &str, listed: &[ThreadId]) {
        if let Some(listing) = key(env_id).and_then(|key| thread_cache::listing(&key, listed)) {
            background(move || thread_cache::remove_unlisted(&listing));
        }
    }

    pub fn forget_environment(env_id: &str) {
        if let Some(key) = key(env_id) {
            background(move || thread_cache::remove_environment(&key));
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;

    use s1_client_core::net::remote;
    use s1_client_core::thread_cache::{Cached, name, names};
    use s1_protocol::ids::ThreadId;

    use crate::live::browser_host::{self, BrowserOperation};

    const SETTLE: Duration = Duration::from_millis(500);

    thread_local! {
        static LATEST: RefCell<HashMap<String, u64>> = RefCell::default();
    }

    pub fn key(env_id: &str) -> Option<String> {
        Some(format!("{env_id}/"))
    }

    fn page_key(env_id: &str, page: &str) -> String {
        format!("{env_id}/{page}")
    }

    fn ticket(key: &str) -> u64 {
        LATEST.with_borrow_mut(|latest| {
            let serial = latest.entry(key.to_owned()).or_default();
            *serial += 1;
            *serial
        })
    }

    async fn write(key: String, text: String) {
        let operation = BrowserOperation::WritePage;
        if let Err(error) = browser_host::call(operation, key.clone(), text, None).await {
            eprintln!("thread cache {key} could not be written: {error:?}");
        }
    }

    pub async fn load<T: Cached>(mut key: String, id: &ThreadId) -> Option<T> {
        key.push_str(&name::<T>(id)?);
        let operation = BrowserOperation::ReadPage;
        let text = match browser_host::call(operation, key.clone(), String::new(), None).await {
            Ok(text) => text,
            Err(error) => {
                eprintln!("thread cache {key} could not be read: {error:?}");
                return None;
            }
        };
        if text.is_empty() {
            return None;
        }
        match T::decode(text.as_bytes(), id) {
            Ok(page) => Some(page),
            Err(reason) => {
                eprintln!("thread cache {key} was discarded: {reason:?}");
                ticket(&key);
                write(key, String::new()).await;
                None
            }
        }
    }

    pub fn save<T: Cached + 'static>(env_id: &str, id: &ThreadId, page: T) {
        let Some(key) = name::<T>(id).map(|name| page_key(env_id, &name)) else {
            return;
        };
        let serial = ticket(&key);
        crate::background::run(async move {
            remote::pause(SETTLE).await;
            if LATEST.with_borrow(|latest| latest.get(&key) != Some(&serial)) {
                return;
            }
            let text = page
                .encode()
                .and_then(|bytes| String::from_utf8(bytes).ok());
            write(key, text.unwrap_or_default()).await;
        });
    }

    pub fn remove(env_id: &str, ids: &[ThreadId]) {
        for page in ids.iter().flat_map(names) {
            let key = page_key(env_id, &page);
            ticket(&key);
            crate::background::run(write(key, String::new()));
        }
    }

    pub fn keep(env_id: &str, listed: &[ThreadId]) {
        forget(env_id, &listed.iter().flat_map(names).collect());
    }

    pub fn forget_environment(env_id: &str) {
        forget(env_id, &HashSet::new());
    }

    fn forget(env_id: &str, kept: &HashSet<String>) {
        let prefix = page_key(env_id, "");
        LATEST.with_borrow_mut(|latest| {
            for (key, serial) in latest.iter_mut() {
                if key
                    .strip_prefix(&prefix)
                    .is_some_and(|page| !kept.contains(page))
                {
                    *serial += 1;
                }
            }
        });
        let Ok(kept) = serde_json::to_string(kept) else {
            return;
        };
        crate::background::run(async move {
            let operation = BrowserOperation::ForgetPages;
            if let Err(error) = browser_host::call(operation, prefix, kept, None).await {
                eprintln!("thread caches could not be removed: {error:?}");
            }
        });
    }
}
