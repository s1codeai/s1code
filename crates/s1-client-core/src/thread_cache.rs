use std::collections::HashSet;
use std::io::{self, Write};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::item::Item;
use s1_protocol::ops::{ThreadSubscription, TurnSummary};

use crate::workstream::CachedBook;

pub const VERSION: u32 = 3;
const MAX_BYTES: usize = if cfg!(target_arch = "wasm32") {
    1024 * 1024
} else {
    4 * 1024 * 1024
};

pub trait Cached: Sized {
    const SUFFIX: &'static str;
    fn encode(self) -> Option<Vec<u8>>;
    fn decode(bytes: &[u8], thread_id: &ThreadId) -> Result<Self, Rejected>;
}

const SUFFIXES: [&str; 2] = [CachedThread::SUFFIX, CachedBook::SUFFIX];

fn named(thread: &ThreadId, suffix: &str) -> Option<String> {
    let id = thread.as_str();
    let plain = !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    plain.then(|| format!("{id}{suffix}"))
}

pub fn name<T: Cached>(thread: &ThreadId) -> Option<String> {
    named(thread, T::SUFFIX)
}

pub fn names(thread: &ThreadId) -> impl Iterator<Item = String> {
    SUFFIXES
        .into_iter()
        .filter_map(|suffix| named(thread, suffix))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedThread {
    pub version: u32,
    pub thread_id: ThreadId,
    pub last_seq: u64,
    pub has_more_before: bool,
    pub items: Vec<Arc<Item>>,
    pub turns: Vec<TurnSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejected {
    Malformed,
    Version,
    OtherThread,
    DuplicateItem,
}

struct LimitedJson {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for LimitedJson {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl LimitedJson {
    fn encode(&mut self, value: &impl Serialize) -> serde_json::Result<usize> {
        self.bytes.clear();
        serde_json::to_writer(&mut *self, value)?;
        Ok(self.bytes.len())
    }
}

pub(crate) fn encode_whole(page: &impl Serialize) -> Option<Vec<u8>> {
    let mut writer = LimitedJson {
        bytes: Vec::new(),
        limit: MAX_BYTES,
    };
    writer.encode(page).ok()?;
    Some(writer.bytes)
}

impl Cached for CachedThread {
    const SUFFIX: &'static str = "";

    fn encode(self) -> Option<Vec<u8>> {
        self.encode_within(MAX_BYTES)
    }

    fn decode(bytes: &[u8], thread_id: &ThreadId) -> Result<Self, Rejected> {
        let cached: Self = serde_json::from_slice(bytes).map_err(|_| Rejected::Malformed)?;
        if cached.version != VERSION {
            return Err(Rejected::Version);
        }
        if cached.thread_id != *thread_id {
            return Err(Rejected::OtherThread);
        }
        let mut seen = HashSet::new();
        if !cached.items.iter().all(|item| seen.insert(&item.item_id)) {
            return Err(Rejected::DuplicateItem);
        }
        Ok(cached)
    }
}

impl CachedThread {
    fn encode_within(mut self, max: usize) -> Option<Vec<u8>> {
        let mut writer = LimitedJson {
            bytes: Vec::new(),
            limit: max,
        };
        match writer.encode(&self) {
            Ok(_) => return Some(writer.bytes),
            Err(error) if error.io_error_kind() == Some(io::ErrorKind::FileTooLarge) => {}
            Err(_) => return None,
        }
        let mut items = std::mem::take(&mut self.items);
        let mut kept = writer.encode(&self).ok()?.saturating_sub(1);
        let mut start = items.len();
        'turns: while start > 0 {
            let turn = &items[start - 1].turn_id;
            let mut first = start;
            while first > 0 && items[first - 1].turn_id == *turn {
                first -= 1;
                let len = match writer.encode(&items[first]) {
                    Ok(len) => len,
                    Err(error) if error.io_error_kind() == Some(io::ErrorKind::FileTooLarge) => {
                        break 'turns;
                    }
                    Err(_) => return None,
                };
                kept += len + 1;
                if kept > max {
                    break 'turns;
                }
            }
            start = first;
        }
        if start == items.len() {
            return None;
        }
        self.items = items.split_off(start);
        self.has_more_before = true;
        let turns: HashSet<&TurnId> = self.items.iter().map(|item| &item.turn_id).collect();
        self.turns.retain(|turn| turns.contains(&turn.turn_id));
        writer.encode(&self).ok()?;
        Some(writer.bytes)
    }

    pub(crate) fn into_subscription(self) -> ThreadSubscription {
        ThreadSubscription::Snapshot {
            snapshot_seq: self.last_seq,
            items: self.items.into_iter().map(Arc::unwrap_or_clone).collect(),
            turns: self.turns,
            has_more: self.has_more_before,
            git_action_progress: Vec::new(),
        }
    }
}

#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub use disk::{
    Listing, Ticket, environment_ticket, listing, load, load_environment, removals, remove,
    remove_environment, remove_unlisted, save, save_environment, ticket,
};

#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
mod disk {
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    use s1_protocol::ids::ThreadId;

    use super::Cached;

    const ENVIRONMENT_BUDGET: u64 = 64 * 1024 * 1024;

    static NEXT: AtomicU64 = AtomicU64::new(1);
    static LATEST: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);

    #[derive(Debug)]
    pub struct Ticket {
        path: PathBuf,
        serial: u64,
    }

    fn directory(environment: &str) -> Option<PathBuf> {
        uuid::Uuid::parse_str(environment).ok()?;
        Some(
            crate::net::application_home()?
                .join("cache")
                .join("threads")
                .join(environment),
        )
    }

    fn file(environment: &str, name: &str) -> Option<PathBuf> {
        directory(environment).map(|dir| dir.join(format!("{name}.json")))
    }

    pub fn ticket<T: Cached>(environment: &str, thread: &ThreadId) -> Option<Ticket> {
        file(environment, &super::name::<T>(thread)?).map(ticket_for)
    }

    pub fn removals(environment: &str, thread: &ThreadId) -> Vec<Ticket> {
        super::names(thread)
            .filter_map(|name| file(environment, &name).map(ticket_for))
            .collect()
    }

    #[derive(Debug)]
    pub struct Listing {
        dir: PathBuf,
        pages: HashSet<PathBuf>,
        serial: u64,
    }

    pub fn listing(environment: &str, threads: &[ThreadId]) -> Option<Listing> {
        let dir = directory(environment)?;
        let pages = threads
            .iter()
            .flat_map(super::names)
            .map(|name| dir.join(format!("{name}.json")))
            .collect();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        Some(Listing { dir, pages, serial })
    }

    pub fn environment_ticket(environment: &str) -> Option<Ticket> {
        environment_file(environment).map(ticket_for)
    }

    fn environment_file(environment: &str) -> Option<PathBuf> {
        directory(environment).map(|dir| dir.join("environment.snapshot"))
    }

    fn ticket_for(path: PathBuf) -> Ticket {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        latest
            .get_or_insert_with(HashMap::new)
            .insert(path.clone(), serial);
        Ticket { path, serial }
    }

    fn while_latest(ticket: &Ticket, write: impl FnOnce(&Path) -> io::Result<()>) {
        let latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        let current = latest
            .as_ref()
            .and_then(|map| map.get(&ticket.path))
            .is_some_and(|serial| *serial == ticket.serial);
        if !current {
            return;
        }
        if let Err(error) = write(&ticket.path) {
            eprintln!(
                "thread cache {} could not be written: {error}",
                ticket.path.display()
            );
        }
    }

    pub fn save(ticket: Ticket, page: impl Cached) {
        let encoded = page.encode();
        while_latest(&ticket, |path| match encoded {
            Some(bytes) => prune(replace(path, &bytes)?, path),
            None => remove_file(path),
        });
    }

    fn replace<'a>(path: &'a Path, bytes: &[u8]) -> io::Result<&'a Path> {
        let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(dir)
    }

    pub fn save_environment(ticket: Ticket, text: &str) {
        while_latest(&ticket, |path| replace(path, text.as_bytes()).map(drop));
    }

    pub fn load_environment(environment: &str) -> Option<String> {
        match fs::read_to_string(environment_file(environment)?) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                eprintln!("list of {environment} could not be read: {error}");
                None
            }
        }
    }

    pub fn remove(ticket: Ticket) {
        while_latest(&ticket, remove_file);
    }

    pub fn load<T: Cached>(environment: &str, thread: &ThreadId) -> Option<T> {
        let path = file(environment, &super::name::<T>(thread)?)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                eprintln!("thread cache {thread} could not be read: {error}");
                return None;
            }
        };
        match T::decode(&bytes, thread) {
            Ok(cached) => Some(cached),
            Err(reason) => {
                eprintln!("thread cache {thread} was discarded: {reason:?}");
                remove(ticket_for(path));
                None
            }
        }
    }

    pub fn remove_environment(environment: &str) {
        let Some(dir) = directory(environment) else {
            return;
        };
        let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = latest.as_mut() {
            map.retain(|path, _| !path.starts_with(&dir));
        }
        match fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("thread caches of {environment} could not be removed: {error}"),
        }
    }

    pub fn remove_unlisted(listing: &Listing) {
        if let Err(error) = try_remove_unlisted(listing) {
            eprintln!(
                "thread caches in {} could not be tidied: {error}",
                listing.dir.display()
            );
        }
    }

    fn try_remove_unlisted(listing: &Listing) -> io::Result<()> {
        let entries = match fs::read_dir(&listing.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let path = entry?.path();
            if !is_page(&path) || listing.pages.contains(&path) {
                continue;
            }
            let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
            let written = latest
                .get_or_insert_with(HashMap::new)
                .entry(path.clone())
                .or_default();
            if *written < listing.serial {
                *written = listing.serial;
                remove_file(&path)?;
            }
        }
        Ok(())
    }

    fn is_page(path: &Path) -> bool {
        path.extension().is_some_and(|ext| ext == "json")
    }

    fn remove_file(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn prune(dir: &Path, written: &Path) -> io::Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !is_page(&path) {
                continue;
            }
            let meta = entry.metadata()?;
            files.push((meta.modified()?, meta.len(), path));
        }
        files.sort_by_key(|file| std::cmp::Reverse(file.0));
        let mut used = 0;
        for (_, len, path) in files {
            used += len;
            if used > ENVIRONMENT_BUDGET && path != written {
                remove_file(&path)?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use s1_protocol::ids::ThreadId;

        use super::super::{CachedThread, VERSION};
        use super::{
            Ticket, environment_ticket, listing, load_environment, removals, remove,
            remove_environment, remove_unlisted, save, save_environment,
        };
        use crate::net::with_application_home;
        use crate::workstream::CachedBook;

        const ENV: &str = "6f1c1f0e-8a52-4a8a-9c39-0d2a3f7e1b11";

        fn load(environment: &str, thread: &ThreadId) -> Option<CachedThread> {
            super::load(environment, thread)
        }

        fn ticket(environment: &str, thread: &ThreadId) -> Option<Ticket> {
            super::ticket::<CachedThread>(environment, thread)
        }

        fn cached(thread: &ThreadId, last_seq: u64) -> CachedThread {
            CachedThread {
                version: VERSION,
                thread_id: thread.clone(),
                last_seq,
                has_more_before: false,
                items: Vec::new(),
                turns: Vec::new(),
            }
        }

        #[tokio::test]
        async fn a_later_ticket_wins_and_removal_supersedes_a_pending_save() {
            let home = tempfile::tempdir().unwrap();
            with_application_home(home.path().into(), async {
                let thread = ThreadId::from_raw("thr_cache");
                let older = ticket(ENV, &thread).unwrap();
                let newer = ticket(ENV, &thread).unwrap();
                save(newer, cached(&thread, 7));
                save(older, cached(&thread, 3));
                assert_eq!(load(ENV, &thread).unwrap().last_seq, 7);

                let pending = ticket(ENV, &thread).unwrap();
                remove(ticket(ENV, &thread).unwrap());
                save(pending, cached(&thread, 9));
                assert!(load(ENV, &thread).is_none());

                save(ticket(ENV, &thread).unwrap(), cached(&thread, 11));
                remove_environment(ENV);
                assert!(load(ENV, &thread).is_none());
            })
            .await;
        }

        #[tokio::test]
        async fn a_project_is_kept_beside_its_chat_and_leaves_with_it() {
            let home = tempfile::tempdir().unwrap();
            with_application_home(home.path().into(), async {
                let thread = ThreadId::from_raw("thr_cache");
                let book = CachedBook::empty(&thread);
                save(ticket(ENV, &thread).unwrap(), cached(&thread, 7));
                save(
                    super::ticket::<CachedBook>(ENV, &thread).unwrap(),
                    book.clone(),
                );
                assert_eq!(load(ENV, &thread).unwrap().last_seq, 7);
                assert_eq!(super::load(ENV, &thread), Some(book));

                removals(ENV, &thread).into_iter().for_each(remove);
                assert!(load(ENV, &thread).is_none());
                assert!(super::load::<CachedBook>(ENV, &thread).is_none());
            })
            .await;
        }

        #[tokio::test]
        async fn a_full_list_takes_the_pages_of_chats_it_no_longer_names() {
            let home = tempfile::tempdir().unwrap();
            with_application_home(home.path().into(), async {
                let [kept, gone, fresh] =
                    ["thr_kept", "thr_gone", "thr_fresh"].map(ThreadId::from_raw);
                let book = CachedBook::empty(&gone);
                save(super::ticket::<CachedBook>(ENV, &gone).unwrap(), book);
                save_environment(environment_ticket(ENV).unwrap(), "the list");
                for thread in [&kept, &gone] {
                    save(ticket(ENV, thread).unwrap(), cached(thread, 7));
                }
                let late = ticket(ENV, &gone).unwrap();
                let listing = listing(ENV, std::slice::from_ref(&kept)).unwrap();
                save(ticket(ENV, &fresh).unwrap(), cached(&fresh, 1));

                remove_unlisted(&listing);
                save(late, cached(&gone, 8));
                assert!(load(ENV, &gone).is_none());
                assert!(super::load::<CachedBook>(ENV, &gone).is_none());
                assert_eq!(load(ENV, &kept).unwrap().last_seq, 7);
                assert_eq!(load(ENV, &fresh).unwrap().last_seq, 1);
                assert_eq!(load_environment(ENV).as_deref(), Some("the list"));
            })
            .await;
        }

        #[tokio::test]
        async fn unsafe_names_and_foreign_or_corrupt_files_never_load() {
            let home = tempfile::tempdir().unwrap();
            with_application_home(home.path().into(), async {
                let thread = ThreadId::from_raw("thr_cache");
                assert!(ticket("local", &thread).is_none());
                assert!(ticket(ENV, &ThreadId::from_raw("../escape")).is_none());

                save(
                    ticket(ENV, &thread).unwrap(),
                    cached(&ThreadId::from_raw("thr_other"), 4),
                );
                assert!(load(ENV, &thread).is_none());
                let path = home
                    .path()
                    .join("cache/threads")
                    .join(ENV)
                    .join("thr_cache.json");
                assert!(!path.exists());

                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, b"{not json").unwrap();
                assert!(load(ENV, &thread).is_none());
                assert!(!path.exists());
            })
            .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::{ItemId, ThreadId, TurnId};
    use s1_protocol::item::{Item, ItemBody, ItemStatus};
    use s1_protocol::ops::TurnSummary;

    use super::{Cached, CachedThread, Rejected, VERSION};

    fn item(id: &str, turn: &str, text: &str) -> Item {
        Item {
            item_id: ItemId::from_raw(id),
            turn_id: TurnId::from_raw(turn),
            status: ItemStatus::Completed,
            body: ItemBody::AgentMsg { text: text.into() },
            created_at: 0,
            updated_at: 0,
            ordinal: None,
            phase: None,
            omits_steps: false,
        }
    }

    fn turn(id: &str) -> TurnSummary {
        TurnSummary {
            turn_id: TurnId::from_raw(id),
            stop_reason: None,
            trigger: TurnTrigger::User,
            started_at: 0,
            ended_at: Some(1),
            context_tokens: None,
            context_window: None,
            output_tokens: None,
            stream_ms: None,
            stream_tokens: None,
            model_id: None,
            checkpoint_files: None,
        }
    }

    fn thread(turns: usize, per_turn: usize, text: &str) -> CachedThread {
        let mut items = Vec::new();
        for t in 0..turns {
            for n in 0..per_turn {
                items.push(std::sync::Arc::new(item(
                    &format!("m{t}-{n}"),
                    &format!("t{t}"),
                    text,
                )));
            }
        }
        CachedThread {
            version: VERSION,
            thread_id: ThreadId::from_raw("thr_a"),
            last_seq: 42,
            has_more_before: false,
            items,
            turns: (0..turns).map(|t| turn(&format!("t{t}"))).collect(),
        }
    }

    #[test]
    fn a_cache_over_budget_drops_whole_oldest_turns_and_marks_earlier_history() {
        let whole = thread(6, 4, &"x".repeat(200));
        let full = serde_json::to_vec(&whole).unwrap().len();
        let thread_id = whole.thread_id.clone();
        let bytes = whole.clone().encode_within(full / 2).unwrap();
        assert!(bytes.len() <= full / 2);
        let trimmed = CachedThread::decode(&bytes, &thread_id).unwrap();
        assert!(trimmed.has_more_before);
        assert!(trimmed.items.len() < whole.items.len());
        assert_eq!(trimmed.items.len() % 4, 0);
        assert_eq!(trimmed.items.last(), whole.items.last());
        assert_eq!(
            trimmed.turns.first().map(|t| &t.turn_id),
            trimmed.items.first().map(|i| &i.turn_id)
        );
        assert_eq!(whole.clone().encode_within(full).unwrap().len(), full);
        let one_turn = thread(1, 4, &"x".repeat(200));
        assert!(one_turn.encode_within(100).is_none());
    }

    #[test]
    fn oversized_older_messages_do_not_discard_newer_turns_or_change_the_disk_format() {
        let mut cached = thread(3, 2, "hello\n文");
        let last = cached.items[4..].to_vec();
        cached.items[1] = std::sync::Arc::new(item("oversize", "t0", &"x".repeat(16_000)));
        cached.items[2] = std::sync::Arc::new(item("oversize2", "t1", &"y".repeat(16_000)));
        let id = cached.thread_id.clone();
        let encoded = cached.clone().encode_within(2048).unwrap();
        let decoded = CachedThread::decode(&encoded, &id).unwrap();
        assert_eq!(decoded.items, last);
        assert_eq!(decoded.turns, [turn("t2")]);
        assert!(decoded.has_more_before);
        assert_eq!(
            cached.clone().encode().unwrap(),
            serde_json::to_vec(&cached).unwrap()
        );
        cached.items.reverse();
        assert!(cached.encode_within(2048).is_none());
    }

    #[test]
    fn a_cache_from_another_version_thread_or_with_repeated_items_is_rejected() {
        let good = thread(1, 2, "hi");
        let id = good.thread_id.clone();
        let mut old = good.clone();
        old.version = VERSION + 1;
        let mut repeated = good.clone();
        repeated.items.push(repeated.items[0].clone());
        let encode = |cached: &CachedThread| serde_json::to_vec(cached).unwrap();
        assert_eq!(CachedThread::decode(&encode(&good), &id), Ok(good.clone()));
        assert_eq!(
            CachedThread::decode(&encode(&old), &id),
            Err(Rejected::Version)
        );
        assert_eq!(
            CachedThread::decode(&encode(&good), &ThreadId::from_raw("thr_b")),
            Err(Rejected::OtherThread)
        );
        assert_eq!(
            CachedThread::decode(&encode(&repeated), &id),
            Err(Rejected::DuplicateItem)
        );
        assert_eq!(CachedThread::decode(b"{", &id), Err(Rejected::Malformed));
    }
}
