use std::cell::RefCell;
use std::collections::HashMap;
use std::thread::LocalKey;
use std::time::Duration;

use futures::future::{FutureExt, LocalBoxFuture, Shared};
use nsh_core::prelude::*;
use s1_client_core::read_cache::ReadCache;

use crate::codes::ForgeListKind;
use crate::forge_list::ForgeListView;
use crate::issues::IssueLoad;
use crate::pr_panel::PullRequestPanelLoad;
use crate::review::{IssueTimelineLoad, PullRequestActivityLoad};
use crate::workbench::WorkspaceEntriesView;
use crate::workspace::FileTextView;

const MIB: usize = 1024 * 1024;
thread_local! {
    static ORIGIN: nsh_core::time::Instant = nsh_core::time::now();
}

fn now() -> Duration {
    ORIGIN.with(|origin| nsh_core::time::now().saturating_duration_since(*origin))
}

type Flight<T> = Shared<LocalBoxFuture<'static, T>>;

pub struct Reads<T> {
    entries: ReadCache<String, T>,
    flights: HashMap<String, Flight<T>>,
}

impl<T: Clone + 'static> Reads<T> {
    fn new(count: usize, weight: usize) -> Self {
        Self {
            entries: ReadCache::new(count, weight),
            flights: HashMap::new(),
        }
    }

    fn get(&mut self, key: &String, seconds: u64) -> Option<(T, bool)> {
        self.entries
            .get(key, now(), Duration::from_secs(seconds))
            .map(|(value, fresh)| (value.clone(), fresh))
    }
}

pub type Table<T> = LocalKey<RefCell<Reads<T>>>;

pub async fn load<T: Clone + 'static>(
    table: &'static Table<T>,
    key: Option<String>,
    fetch: impl Future<Output = T> + 'static,
    weight: impl FnOnce(&T) -> Option<usize>,
) -> T {
    let Some(key) = key else { return fetch.await };
    let pending = table.with_borrow_mut(|reads| {
        reads
            .flights
            .entry(key.clone())
            .or_insert_with(|| fetch.boxed_local().shared())
            .clone()
    });
    let value = pending.clone().await;
    table.with_borrow_mut(|reads| {
        if reads
            .flights
            .get(&key)
            .is_some_and(|current| current.ptr_eq(&pending))
        {
            reads.flights.remove(&key);
            if let Some(size) = weight(&value) {
                reads.entries.put(key, value.clone(), now(), size);
            } else {
                reads.entries.retain(|old| old != &key);
            }
        }
    });
    value
}

macro_rules! snapshot {
    ($name:ident, $slot:ident, $view:ty, $count:expr, $seconds:expr) => {
        thread_local! {
            pub static $slot: RefCell<Reads<$view>> = RefCell::new(Reads::new($count, $count));
        }
        #[derive(Debug, Clone, PartialEq, JsObject)]
        pub struct $name {
            pub value: $view,
            pub fresh: bool,
        }
        impl $name {
            pub fn get(key: String) -> Option<Self> {
                $slot
                    .with_borrow_mut(|reads| reads.get(&key, $seconds))
                    .map(|(value, fresh)| Self { value, fresh })
            }
        }
    };
}

snapshot!(RecentPanel, PANELS, PullRequestPanelLoad, 32, 60);
snapshot!(RecentIssue, ISSUES, IssueLoad, 48, 30);
snapshot!(RecentDirectory, DIRECTORIES, WorkspaceEntriesView, 48, 30);
snapshot!(RecentActivity, ACTIVITY, PullRequestActivityLoad, 12, 60);
snapshot!(RecentTimeline, TIMELINES, IssueTimelineLoad, 24, 30);
thread_local! {
    static PULL_LIST: RefCell<Reads<ForgeListView>> = RefCell::new(Reads::new(1, 1));
    static ISSUE_LIST: RefCell<Reads<ForgeListView>> = RefCell::new(Reads::new(1, 1));
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RecentList {
    pub value: ForgeListView,
    pub fresh: bool,
}

pub fn listing(kind: ForgeListKind, key: String) -> Option<RecentList> {
    lists(kind)
        .with_borrow_mut(|reads| reads.get(&key, 30))
        .map(|(value, fresh)| RecentList { value, fresh })
}

pub async fn load_list(
    options: crate::forge_list::ForgeListOptions,
    more: bool,
    key: String,
) -> ForgeListView {
    let table = lists(options.kind);
    table.with_borrow_mut(|reads| {
        reads.entries.retain(|previous| previous == &key);
        reads.flights.retain(|previous, _| previous == &key);
    });
    load(
        table,
        Some(key),
        crate::forge_list::list(options, more),
        |page| (page.error.is_none() && page.failures.is_empty()).then_some(1),
    )
    .await
}

pub fn lists(kind: ForgeListKind) -> &'static Table<ForgeListView> {
    match kind {
        ForgeListKind::PullRequests => &PULL_LIST,
        ForgeListKind::Issues => &ISSUE_LIST,
    }
}

thread_local! {
    static IMAGES: RefCell<Reads<Option<String>>> = RefCell::new(Reads::new(96, 32 * MIB));
    pub static PAGES: RefCell<Reads<Option<String>>> = RefCell::new(Reads::new(200, 16 * MIB));
    pub static FILES: RefCell<Reads<FileTextView>> = RefCell::new(Reads::new(64, 8 * MIB));
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RecentImage {
    pub value: String,
    pub fresh: bool,
}

pub fn image(key: String, workspace: bool) -> Option<RecentImage> {
    IMAGES.with_borrow_mut(|reads| {
        let (value, fresh) = reads.get(&key, if workspace { 30 } else { u64::MAX })?;
        Some(RecentImage {
            value: value?,
            fresh,
        })
    })
}

pub async fn load_image(
    key: String,
    fetch: impl Future<Output = Option<String>> + 'static,
) -> Option<String> {
    load(&IMAGES, Some(key), fetch, |value| {
        value.as_ref().map(String::len)
    })
    .await
}

pub fn html(key: String) -> Option<String> {
    PAGES.with_borrow_mut(|reads| reads.get(&key, 0)?.0)
}

pub fn file(key: String) -> Option<FileTextView> {
    FILES.with_borrow_mut(|reads| Some(reads.get(&key, 0)?.0))
}

fn clear<T>(table: &'static Table<T>) {
    table.with_borrow_mut(|reads| {
        reads.entries.retain(|_| false);
        reads.flights.clear();
    });
}

pub fn invalidate(kind: ForgeListKind) {
    clear(lists(kind));
    match kind {
        ForgeListKind::PullRequests => {
            clear(&PANELS);
            clear(&ACTIVITY);
        }
        ForgeListKind::Issues => {
            clear(&ISSUES);
            clear(&TIMELINES);
        }
    }
}

pub fn reset() {
    clear(&PAGES);
    clear(&IMAGES);
    clear(&FILES);
    clear(&DIRECTORIES);
    crate::forge_list::reset();
    invalidate(ForgeListKind::PullRequests);
    invalidate(ForgeListKind::Issues);
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{channel::oneshot, executor::block_on, pin_mut, poll};

    thread_local! {
        static VALUES: RefCell<Reads<u32>> = RefCell::new(Reads::new(4, 4));
    }

    #[test]
    fn images_revalidate_mutable_files_and_forget_missing_or_revoked_sources() {
        let clock = nsh_core::time::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        let _guard = clock.enter();
        let read = |key: &str, value| block_on(load_image(key.to_owned(), async move { value }));
        read("file", Some("first".to_owned()));
        read("attachment", Some("fixed".to_owned()));
        assert!(image("file".into(), true).unwrap().fresh);
        clock.advance_to(clock.now() + Duration::from_secs(30));
        let prior = image("file".into(), true).unwrap();
        assert_eq!(prior.value, "first");
        assert!(!prior.fresh);
        assert!(image("attachment".into(), false).unwrap().fresh);
        read("file", None);
        assert!(image("file".into(), true).is_none());
        reset();
        assert!(image("attachment".into(), false).is_none());
    }

    #[test]
    fn concurrent_readers_share_one_read_and_a_reset_rejects_late_completion() {
        block_on(async {
            let key = || Some("machine-a/item".to_string());
            let (send, receive) = oneshot::channel();
            let first = load(&VALUES, key(), async { receive.await.unwrap() }, |_| {
                Some(1)
            });
            let joined = load(&VALUES, key(), async { 2 }, |_| Some(1));
            pin_mut!(first, joined);
            assert!(poll!(&mut first).is_pending());
            assert!(poll!(&mut joined).is_pending());
            clear(&VALUES);
            assert_eq!(load(&VALUES, key(), async { 3 }, |_| Some(1)).await, 3);
            send.send(1).unwrap();
            assert_eq!(first.await, 1);
            assert_eq!(joined.await, 1);
            VALUES.with_borrow_mut(|reads| {
                assert_eq!(reads.get(&key().unwrap(), 30), Some((3, true)));
                assert!(reads.flights.is_empty());
            });
        });
    }
}
