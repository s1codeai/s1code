use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::thread::LocalKey;
use std::time::Duration;

use futures::future::{FutureExt, LocalBoxFuture, Shared};
use nsh_core::prelude::*;
use s1_client_core::net::asset;
use s1_client_core::read_cache::ReadCache;
use s1_protocol::asset::{AssetLocation, AssetPurpose, AssetSubject, AssetUrlParams};
use s1_protocol::conditional::{Conditional, Params, Reply};
use s1_protocol::pull_request::panel::PullRequestPanel;

use crate::acp_registry::RegistryCatalogView;
use crate::clock::elapsed;
use crate::codes::{FailureCode, ForgeListKind};
use crate::forge_list::ForgeListView;
use crate::issues::IssueLoad;
use crate::peers::handoff::MoveOptions;
use crate::pr_panel::PullRequestPanelLoad;
use crate::review::{IssueTimelineLoad, PullRequestActivityLoad};
use crate::rpc::{self, Failure};
use crate::view::item::CommandOutputView;
use crate::workbench::{GitDiffView, WorkspaceCatalogView, WorkspaceEntriesView};
use crate::workspace::FileTextView;

const MIB: usize = 1024 * 1024;
const LOCAL_ATTACHMENT: &str = "attachment/";
const WORKSPACE_IMAGE: &str = "[\"workspace\"";

type Flight<T> = Shared<LocalBoxFuture<'static, T>>;

#[derive(Clone)]
struct Saved<T> {
    value: T,
    etag: Option<String>,
}

impl<T> Saved<T> {
    fn new(value: T) -> Rc<Self> {
        Rc::new(Self { value, etag: None })
    }

    fn verify<U>(
        prior: Option<Rc<Self>>,
        reply: Result<Reply<U>, Failure>,
        convert: impl FnOnce(Result<U, Failure>) -> T,
    ) -> Rc<Self> {
        match reply {
            Ok(Reply::Unchanged { not_modified }) => prior
                .filter(|saved| {
                    !not_modified.is_empty() && saved.etag.as_ref() == Some(&not_modified)
                })
                .unwrap_or_else(|| Self::new(convert(Err(FailureCode::InvalidParams.into())))),
            Ok(Reply::Fresh { etag, body }) if !etag.is_empty() => Rc::new(Self {
                value: convert(Ok(body)),
                etag: Some(etag),
            }),
            Ok(Reply::Fresh { .. }) => Self::new(convert(Err(FailureCode::InvalidParams.into()))),
            Ok(Reply::Legacy(body)) => Self::new(convert(Ok(body))),
            Err(error) => Self::new(convert(Err(error))),
        }
    }
}

#[derive(Clone, Eq, PartialEq, Hash)]
struct ReadKey {
    env: Option<String>,
    name: String,
    request: Option<String>,
}

impl ReadKey {
    fn same_source(&self, other: &Self) -> bool {
        self.env == other.env && self.request.is_some() && self.request == other.request
    }

    fn replaces(&self, other: &Self) -> bool {
        (self.env == other.env && self.name == other.name) || self.same_source(other)
    }
}

pub struct Reads<T> {
    entries: ReadCache<ReadKey, Rc<Saved<T>>>,
    flights: HashMap<ReadKey, Flight<Rc<Saved<T>>>>,
}

impl<T: Clone + 'static> Reads<T> {
    fn new(count: usize, weight: usize) -> Self {
        Self {
            entries: ReadCache::new(count, weight),
            flights: HashMap::new(),
        }
    }

    fn until_full(count: usize, weight: usize) -> Self {
        Self {
            entries: ReadCache::new(count, weight).until_full(),
            flights: HashMap::new(),
        }
    }

    fn get(&mut self, key: &str, seconds: u64) -> Option<(T, bool)> {
        self.entries
            .find(
                |candidate| candidate.name == key,
                elapsed(),
                Duration::from_secs(seconds),
            )
            .map(|(saved, fresh)| (saved.value.clone(), fresh))
    }
}

pub type Table<T> = LocalKey<RefCell<Reads<T>>>;

pub async fn load<T: Clone + 'static>(
    table: &'static Table<T>,
    env: Option<String>,
    key: Option<String>,
    fetch: impl Future<Output = T> + 'static,
    weight: impl FnOnce(&T) -> Option<usize>,
) -> T {
    let key = key.map(|name| ReadKey {
        env,
        name,
        request: None,
    });
    shared(
        table,
        key,
        async move { Saved::new(fetch.await) },
        weight,
        false,
    )
    .await
}

pub async fn checked<O, T>(
    table: &'static Table<T>,
    key: Option<String>,
    env: &str,
    read: O::Params,
    convert: impl FnOnce(Result<O::Output, Failure>) -> T + 'static,
    weight: impl FnOnce(&T) -> Option<usize>,
) -> T
where
    O: s1_protocol::Op + 'static,
    T: Clone + 'static,
{
    let Some(key) = key else {
        return convert(rpc::call::<O>(env, &read).await);
    };
    let env = env.to_owned();
    let request = match s1_protocol::conditional::digest(&(O::NAME, &read)) {
        Ok(tag) => tag,
        Err(error) => return convert(Err(error.into())),
    };
    let key = ReadKey {
        env: Some(env.clone()),
        name: key,
        request: Some(request),
    };
    let selected = key.clone();
    let fetch = async move {
        let prior = table.with_borrow_mut(|reads| {
            let (saved, _) = reads.entries.find(
                |prior| selected.same_source(prior),
                elapsed(),
                Duration::ZERO,
            )?;
            saved.etag.as_ref()?;
            Some(saved.clone())
        });
        let if_none_match = prior
            .as_ref()
            .and_then(|saved| saved.etag.clone())
            .unwrap_or_default();
        let result = rpc::call::<Conditional<O>>(
            &env,
            &Params {
                read,
                if_none_match,
            },
        )
        .await;
        Saved::verify(prior, result, convert)
    };
    shared(table, Some(key), fetch, weight, false).await
}

async fn shared<T: Clone + 'static>(
    table: &'static Table<T>,
    key: Option<ReadKey>,
    fetch: impl Future<Output = Rc<Saved<T>>> + 'static,
    weight: impl FnOnce(&T) -> Option<usize>,
    retain_on_error: bool,
) -> T {
    let Some(key) = key else {
        return Rc::unwrap_or_clone(fetch.await).value;
    };
    let pending = table.with_borrow_mut(|reads| {
        reads
            .flights
            .retain(|other, _| other == &key || !key.replaces(other));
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
            let size = weight(&value.value);
            if size.is_some() || !retain_on_error {
                reads.entries.retain(|old| !key.replaces(old));
            }
            if let Some(size) = size {
                reads.entries.put(key, value.clone(), elapsed(), size);
            }
        }
    });
    Rc::unwrap_or_clone(value).value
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
snapshot!(RecentOutput, OUTPUTS, CommandOutputView, 64, u64::MAX);
snapshot!(RecentRegistry, REGISTRIES, RegistryCatalogView, 4, 60);
snapshot!(RecentCatalog, CATALOGS, WorkspaceCatalogView, 16, 30);
snapshot!(RecentMove, MOVES, MoveOptions, 8, 0);

thread_local! {
    static DIFFS: RefCell<Reads<GitDiffView>> = RefCell::new(Reads::new(24, 32 * MIB));
}

pub fn diff(key: &str) -> Option<GitDiffView> {
    DIFFS.with_borrow_mut(|reads| reads.get(key, 0).map(|(value, _)| value))
}

pub async fn load_diff(
    env: String,
    key: String,
    fetch: impl Future<Output = GitDiffView> + 'static,
) -> GitDiffView {
    let key = ReadKey {
        env: Some(env),
        name: key,
        request: None,
    };
    shared(
        &DIFFS,
        Some(key),
        async move { Saved::new(fetch.await) },
        |view| {
            view.error
                .is_none()
                .then(|| view.patch.len() + view.files.len() * 128)
        },
        true,
    )
    .await
}

pub async fn load_moves(
    env: String,
    name: String,
    thread: String,
    fetch: impl Future<Output = MoveOptions> + 'static,
) -> MoveOptions {
    let key = ReadKey {
        env: Some(env),
        name,
        request: Some(thread),
    };
    shared(
        &MOVES,
        Some(key),
        async move { Saved::new(fetch.await) },
        |options| (options.error.is_none() && options.problem.is_none()).then_some(1),
        true,
    )
    .await
}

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

pub async fn load_panel<O: s1_protocol::Op<Output = Box<PullRequestPanel>> + 'static>(
    key: Option<String>,
    env: &str,
    params: O::Params,
) -> PullRequestPanelLoad {
    checked::<O, _>(
        &PANELS,
        key,
        env,
        params,
        PullRequestPanelLoad::result,
        |result| {
            let panel = result.panel.as_ref()?;
            let bytes = panel.patch.as_ref().map_or(0, String::len);
            Some(bytes.div_ceil(MIB / 2).max(1))
        },
    )
    .await
}

pub async fn load_list(
    options: crate::forge_list::ForgeListOptions,
    more: bool,
    key: String,
    progress: Callback<ForgeListView>,
) -> ForgeListView {
    let table = lists(options.kind);
    table.with_borrow_mut(|reads| {
        reads.entries.retain(|previous| previous.name == key);
        reads.flights.retain(|previous, _| previous.name == key);
    });
    load(
        table,
        None,
        Some(key),
        crate::forge_list::list(options, more, progress),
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
    pub static IMAGES: RefCell<Reads<Option<String>>> = RefCell::new(Reads::until_full(96, 32 * MIB));
    pub static PAGES: RefCell<Reads<Option<String>>> = RefCell::new(Reads::until_full(200, 16 * MIB));
    pub static FILES: RefCell<Reads<FileTextView>> = RefCell::new(Reads::new(64, 8 * MIB));
}

pub async fn catalog(
    env: String,
    key: Option<String>,
    fetch: impl Future<Output = WorkspaceCatalogView> + 'static,
) -> WorkspaceCatalogView {
    if let Some(key) = &key
        && let Some((view, true)) = CATALOGS.with_borrow_mut(|reads| reads.get(key, 30))
    {
        return view;
    }
    load(&CATALOGS, Some(env), key, fetch, |view| {
        view.error.is_none().then_some(1)
    })
    .await
}

pub fn forget_catalogs(env: &str) {
    clear(&CATALOGS, Some(env));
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

pub fn attachment_key(env_id: &str, thread_id: Option<&str>, id: &str) -> String {
    if s1_client_core::upload::is_local(id) {
        format!("{LOCAL_ATTACHMENT}{id}")
    } else {
        serde_json::json!(["attachment", env_id, thread_id, id]).to_string()
    }
}

pub fn local_attachment(key: &str) -> Option<&str> {
    key.strip_prefix(LOCAL_ATTACHMENT)
}

pub fn keep_image(env: Option<&str>, name: String, value: String) {
    let key = ReadKey {
        env: env.map(str::to_owned),
        name,
        request: None,
    };
    let size = value.len();
    IMAGES.with_borrow_mut(|reads| {
        reads
            .entries
            .put(key, Saved::new(Some(value)), elapsed(), size)
    });
}

pub fn claim_image(env_id: &str, thread_id: &str, claimed: &s1_client_core::outbox::Claimed) {
    let local = attachment_key(env_id, None, &claimed.local);
    if let Some(shown) = image(local, false) {
        let stored = attachment_key(env_id, Some(thread_id), &claimed.stored);
        keep_image(Some(env_id), stored, shown.value);
    }
}

pub async fn load_image(
    env: String,
    key: String,
    fetch: impl Future<Output = Option<String>> + 'static,
) -> Option<String> {
    load(&IMAGES, Some(env), Some(key), fetch, |value| {
        value.as_ref().map(String::len)
    })
    .await
}

pub fn html(key: &str) -> Option<String> {
    PAGES.with_borrow_mut(|reads| reads.get(key, 0)?.0)
}

#[derive(Clone)]
pub struct Asset {
    pub location: AssetLocation,
    pub url: String,
}

impl Asset {
    fn still_serves(&self, latest: &Self) -> bool {
        self.location.revision.is_some()
            && self.location.revision == latest.location.revision
            && asset::refresh_at(&self.location) > unix_ms()
            && asset::same_port(&self.url, &latest.url)
    }
}

const FILE_CHECKED_SECONDS: u64 = 5;

thread_local! {
    static ASSETS: RefCell<Reads<Result<Asset, FailureCode>>> = RefCell::new(Reads::until_full(512, 2 * MIB));
}

fn unix_ms() -> i64 {
    nsh_core::time::unix_ms() as i64
}

pub fn recent_asset(env: &str, params: &AssetUrlParams) -> Option<(Asset, bool)> {
    let key = asset::cache_key(env, params).ok()?;
    let (saved, checked) = ASSETS.with_borrow_mut(|reads| {
        let changes = matches!(params.subject, AssetSubject::Workspace { .. });
        let versioned =
            matches!(reads.get(&key, 0), Some((Ok(asset), _)) if asset.location.revision.is_some());
        reads.get(
            &key,
            if changes && versioned {
                FILE_CHECKED_SECONDS
            } else {
                u64::MAX
            },
        )
    })?;
    let saved = saved.ok()?;
    let now = unix_ms();
    let fresh = checked && asset::refresh_at(&saved.location) > now;
    (saved.location.expires_at > now).then_some((saved, fresh))
}

pub async fn asset(env: &str, params: AssetUrlParams, renew: bool) -> Result<Asset, FailureCode> {
    let held = if renew {
        None
    } else {
        match recent_asset(env, &params) {
            Some((asset, true)) => return Ok(asset),
            held => held.map(|(asset, _)| asset),
        }
    };
    let key = asset::cache_key(env, &params)?;
    let env = env.to_owned();
    let fetch = {
        let env = env.clone();
        async move {
            let answer = match params.purpose {
                AssetPurpose::View | AssetPurpose::Download => {
                    rpc::call::<s1_protocol::ops::AssetUrl>(&env, &params).await
                }
                AssetPurpose::Cover | AssetPurpose::DarkCover | AssetPurpose::Logo => {
                    rpc::call::<s1_protocol::ops::AssetCover>(&env, &params).await
                }
            };
            let location = match answer {
                Ok(location) => location,
                Err(failure) => {
                    let unanswered = matches!(
                        failure.code,
                        FailureCode::Disconnected | FailureCode::RequestTimeout
                    );
                    return held.filter(|_| unanswered).ok_or(failure.code);
                }
            };
            asset::address(&location)?;
            let latest = Asset {
                url: crate::assets::mapped(&env, &location).await?,
                location,
            };
            Ok(held
                .filter(|held| held.still_serves(&latest))
                .unwrap_or(latest))
        }
    };
    load(&ASSETS, Some(env), Some(key), fetch, |result| {
        result.as_ref().ok().map(|asset| asset.url.len() * 2)
    })
    .await
}

pub fn file(key: String) -> Option<FileTextView> {
    FILES.with_borrow_mut(|reads| Some(reads.get(&key, 0)?.0))
}

fn clear<T>(table: &'static Table<T>, env: Option<&str>) {
    table.with_borrow_mut(|reads| {
        let keep = |key: &ReadKey| env.is_some() && key.env.as_deref() != env;
        reads.entries.retain(keep);
        reads.flights.retain(|key, _| keep(key));
    });
}

pub fn invalidate(kind: ForgeListKind) {
    clear_forge(kind, None);
}

fn clear_forge(kind: ForgeListKind, env: Option<&str>) {
    clear(lists(kind), None);
    match kind {
        ForgeListKind::PullRequests => {
            clear(&PANELS, env);
            clear(&ACTIVITY, env);
        }
        ForgeListKind::Issues => {
            clear(&ISSUES, env);
            clear(&TIMELINES, env);
        }
    }
}

fn read_on(env: &str) -> impl Fn(&ReadKey) -> bool + Copy {
    move |key| key.env.as_deref() == Some(env)
}

fn expire<T>(table: &'static Table<T>, due: impl Fn(&ReadKey) -> bool) {
    table.with_borrow_mut(|reads| {
        reads.flights.retain(|key, _| !due(key));
        reads.entries.expire(due);
    });
}

pub fn recheck_registry(env: &str) {
    expire(&REGISTRIES, read_on(env));
}

pub fn recheck(env: &str) {
    let here = read_on(env);
    expire(&ASSETS, here);
    expire(&IMAGES, |key| {
        here(key) && key.name.starts_with(WORKSPACE_IMAGE)
    });
    expire(&CATALOGS, here);
    expire(&REGISTRIES, here);
    expire(&FILES, here);
    expire(&DIFFS, here);
    expire(&DIRECTORIES, here);
    expire(&PANELS, here);
    expire(&ACTIVITY, here);
    expire(&ISSUES, here);
    expire(&TIMELINES, here);
    expire(&MOVES, here);
    expire(&PULL_LIST, |_| true);
    expire(&ISSUE_LIST, |_| true);
    crate::forge_list::recheck(env);
}

pub fn reset(env: &str) {
    clear(&ASSETS, Some(env));
    clear(&IMAGES, Some(env));
    clear(&PAGES, Some(env));
    forget_catalogs(env);
    clear(&OUTPUTS, Some(env));
    clear(&FILES, Some(env));
    clear(&DIFFS, Some(env));
    clear(&DIRECTORIES, Some(env));
    clear(&REGISTRIES, Some(env));
    clear(&MOVES, Some(env));
    crate::forge_list::reset(env);
    clear_forge(ForgeListKind::PullRequests, Some(env));
    clear_forge(ForgeListKind::Issues, Some(env));
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{channel::oneshot, executor::block_on, pin_mut, poll};

    thread_local! {
        static VALUES: RefCell<Reads<u32>> = RefCell::new(Reads::new(4, 4));
    }

    #[test]
    fn failed_diff_revalidation_preserves_the_previous_comparison() {
        block_on(async {
            let read =
                |base: &str, view| load_diff("host".into(), base.to_owned(), async move { view });
            read(
                "topic",
                GitDiffView {
                    patch: "topic changes".into(),
                    ..Default::default()
                },
            )
            .await;
            read(
                "main",
                GitDiffView {
                    patch: "main changes".into(),
                    ..Default::default()
                },
            )
            .await;
            let failure = read(
                "topic",
                GitDiffView {
                    error: Some(FailureCode::RequestTimeout),
                    ..Default::default()
                },
            )
            .await;
            assert_eq!(failure.error, Some(FailureCode::RequestTimeout));
            assert_eq!(diff("topic").unwrap().patch, "topic changes");
            assert_eq!(diff("main").unwrap().patch, "main changes");
            reset("host");
            assert!(diff("main").is_none());
        });
    }

    #[test]
    fn only_an_exact_receipt_reuses_the_original_projection() {
        let convert = |value: Result<u32, Failure>| value.ok();
        let initial = Saved::verify(
            None,
            Ok(Reply::Fresh {
                etag: "a".into(),
                body: 9,
            }),
            convert,
        );
        let receipt = |tag: &str| {
            Ok(Reply::<u32>::Unchanged {
                not_modified: tag.into(),
            })
        };
        let reused = Saved::verify(Some(initial.clone()), receipt("a"), |_| {
            panic!("re-projected")
        });
        assert!(Rc::ptr_eq(&initial, &reused));
        assert!(Saved::verify(None, receipt("a"), convert).value.is_none());
        assert!(
            Saved::verify(Some(reused), receipt("b"), convert)
                .value
                .is_none()
        );
        let legacy = Saved::verify(Some(initial), Ok(Reply::Legacy(12)), convert);
        assert_eq!(legacy.value, Some(12));
        assert_eq!(legacy.etag, None);
        let denied = Saved::verify(
            Some(legacy),
            Err(FailureCode::InvalidParams.into()),
            convert,
        );
        assert!(denied.value.is_none());
    }

    fn granted(port: u16, grant: u32, revision: Option<&str>) -> Asset {
        let url = format!("http://127.0.0.1:{port}/api/assets/{grant}/shot.png");
        Asset {
            location: AssetLocation {
                url: url.clone(),
                kind: s1_protocol::asset::PreviewKind::Image,
                mime_type: "image/png".into(),
                size_bytes: 1,
                expires_at: 3_600_000,
                revision: revision.map(str::to_owned),
                local_path: None,
            },
            url,
        }
    }

    #[test]
    fn a_picture_keeps_its_address_until_the_file_or_the_server_changes() {
        let clock = nsh_core::time::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        let _guard = clock.enter();
        let held = granted(4100, 1, Some("a"));
        assert!(held.still_serves(&granted(4100, 2, Some("a"))));
        assert!(!held.still_serves(&granted(4100, 2, Some("b"))));
        assert!(!held.still_serves(&granted(4200, 2, Some("a"))));
        assert!(!granted(4100, 1, None).still_serves(&granted(4100, 2, None)));
        clock.advance_to(clock.now() + Duration::from_secs(3_590));
        assert!(!held.still_serves(&granted(4100, 2, Some("a"))));
    }

    #[test]
    fn a_reconnect_keeps_pictures_on_screen_and_asks_again_only_about_files() {
        let clock = nsh_core::time::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        let _guard = clock.enter();
        let env = || "machine".to_owned();
        let file = "[\"workspace\",\"shot.png\"]";
        let sent = "[\"attachment\",\"sent.png\"]";
        for key in [file, sent] {
            keep_image(Some("machine"), key.into(), "bytes".into());
        }
        let params = AssetUrlParams {
            subject: AssetSubject::Workspace {
                thread_id: "thr_1".into(),
                path: "shot.png".into(),
            },
            purpose: s1_protocol::asset::AssetPurpose::View,
        };
        let key = asset::cache_key("machine", &params).unwrap();
        let store = || {
            block_on(load(
                &ASSETS,
                Some(env()),
                Some(key.clone()),
                async { Ok(granted(4100, 1, Some("a"))) },
                |_| Some(1),
            ))
            .unwrap()
        };
        store();
        assert!(recent_asset("machine", &params).unwrap().1);
        clock.advance_to(clock.now() + Duration::from_secs(FILE_CHECKED_SECONDS));
        assert!(!recent_asset("machine", &params).unwrap().1);
        store();

        recheck("machine");
        assert!(!recent_asset("machine", &params).unwrap().1);
        assert!(!image(file.into(), true).unwrap().fresh);
        assert!(image(sent.into(), false).unwrap().fresh);

        clock.advance_to(clock.now() + Duration::from_secs(3_600));
        assert!(recent_asset("machine", &params).is_none());
        reset("machine");
        assert!(image(sent.into(), false).is_none());
    }

    #[test]
    fn images_revalidate_mutable_files_and_forget_missing_or_revoked_sources() {
        let clock = nsh_core::time::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
        let _guard = clock.enter();
        let read = |key: &str, value| {
            block_on(load_image(
                "host".into(),
                key.to_owned(),
                async move { value },
            ))
        };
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
        reset("host");
        assert!(image("attachment".into(), false).is_none());
    }

    #[test]
    fn a_read_from_before_a_reconnect_never_replaces_the_one_after_it() {
        block_on(async {
            let [held, other] = [
                "[\"workspace\",\"held.png\"]",
                "[\"workspace\",\"other.png\"]",
            ];
            load_image("two".into(), other.into(), async { Some("picture".into()) }).await;
            let (release, wait) = oneshot::channel();
            let lost = load_image("one".into(), held.into(), async { wait.await.unwrap() });
            pin_mut!(lost);
            assert!(poll!(&mut lost).is_pending());
            recheck("one");
            assert!(image(other.into(), true).unwrap().fresh);
            let again = load_image("one".into(), held.into(), async { Some("new".into()) });
            assert_eq!(again.await.as_deref(), Some("new"));
            release.send(Some("old".into())).unwrap();
            lost.await;
            assert_eq!(image(held.into(), true).unwrap().value, "new");
            reset("one");
            reset("two");
        });
    }

    #[test]
    fn dropping_one_machine_keeps_other_machines_cached_and_in_flight() {
        block_on(async {
            for host in ["one", "two"] {
                load_image(host.into(), format!("{host}/set"), async move {
                    Some(host.into())
                })
                .await;
            }
            let (release, wait) = oneshot::channel();
            let other = load_image("two".into(), "two/held".into(), async move {
                wait.await.unwrap()
            });
            pin_mut!(other);
            assert!(poll!(&mut other).is_pending());
            reset("one");
            assert!(image("one/set".into(), false).is_none());
            assert_eq!(image("two/set".into(), false).unwrap().value, "two");
            let shared = load_image("two".into(), "two/held".into(), async {
                panic!("duplicate read")
            });
            pin_mut!(shared);
            assert!(poll!(&mut shared).is_pending());
            release.send(Some("picture".into())).unwrap();
            assert_eq!(other.await, shared.await);
            reset("two");
            assert!(image("two/held".into(), false).is_none());
        });
    }

    #[test]
    fn a_new_view_revision_can_validate_old_data_but_only_the_newest_read_can_publish() {
        let key = |env: &str, name: &str, request: &str| ReadKey {
            env: Some(env.to_owned()),
            name: name.to_owned(),
            request: Some(request.to_owned()),
        };
        let previous = key("host", "view/a", "description");
        let next = key("host", "view/b", "description");
        assert!(previous.same_source(&next));
        assert!(!previous.same_source(&key("another", "view/b", "description")));
        assert!(!previous.same_source(&key("host", "view/b", "comments")));
        block_on(async {
            let (release, wait) = oneshot::channel();
            let old = shared(
                &VALUES,
                Some(previous),
                async move { Saved::new(wait.await.unwrap()) },
                |_| Some(1),
                false,
            );
            pin_mut!(old);
            assert!(poll!(&mut old).is_pending());
            assert_eq!(
                shared(
                    &VALUES,
                    Some(next),
                    async { Saved::new(2) },
                    |_| Some(1),
                    false
                )
                .await,
                2
            );
            release.send(1).unwrap();
            assert_eq!(old.await, 1);
            VALUES.with_borrow_mut(|reads| {
                assert!(reads.get("view/a", 30).is_none());
                assert_eq!(reads.get("view/b", 30), Some((2, true)));
            });
        });
    }

    #[test]
    fn concurrent_readers_share_one_read_and_a_reset_rejects_late_completion() {
        block_on(async {
            let key = || Some("machine-a/item".to_string());
            let (send, receive) = oneshot::channel();
            let first = load(
                &VALUES,
                Some("machine-a".into()),
                key(),
                async { receive.await.unwrap() },
                |_| Some(1),
            );
            let joined = load(
                &VALUES,
                Some("machine-a".into()),
                key(),
                async { 2 },
                |_| Some(1),
            );
            pin_mut!(first, joined);
            assert!(poll!(&mut first).is_pending());
            assert!(poll!(&mut joined).is_pending());
            clear(&VALUES, Some("machine-a"));
            assert_eq!(
                load(
                    &VALUES,
                    Some("machine-a".into()),
                    key(),
                    async { 3 },
                    |_| Some(1)
                )
                .await,
                3
            );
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
