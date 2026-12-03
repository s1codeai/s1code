use std::path::PathBuf;

use nsh_core::prelude::*;
use s1_client_core::net::{self, DaemonLaunch, Link, SessionConfig, SessionHandle, Update};
use s1_client_core::{ClientStore, FrameChange};
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{ThreadHistory, ThreadHistoryParams};
use tokio::sync::mpsc;

use crate::action::failed;
use crate::failure::{ActionResult, FailureCode};
use crate::publish::{post_environments, previous_threads, publish, publish_reset};
use crate::state::{STATE, SUBSCRIBERS, Source, replace};

const HISTORY_PAGE: u32 = 50;

pub struct Live {
    pub store: ClientStore,
    pub session: SessionHandle,
    pub link: Link,
}

#[cfg(debug_assertions)]
fn dev_candidates(list: &mut Vec<PathBuf>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    list.push(root.join("target/debug/s1-daemon"));
    list.push(root.join("target/release/s1-daemon"));
}

#[cfg(not(debug_assertions))]
fn dev_candidates(_list: &mut Vec<PathBuf>) {}

fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        list.push(dir.join("s1-daemon"));
    }
    dev_candidates(&mut list);
    list
}

fn is_online() -> bool {
    STATE.with(|s| matches!(&s.borrow().source, Source::Live(live) if live.link == Link::Online))
}

pub fn is_live() -> bool {
    STATE.with(|s| matches!(s.borrow().source, Source::Live(_)))
}

pub fn start() -> ActionResult {
    if is_live() {
        return ActionResult::ok();
    }
    let Some(home) = net::default_home() else {
        return ActionResult::failed(FailureCode::HomeUnknown);
    };
    let socket = std::env::var_os("S1_SOCKET")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| net::default_socket_path(&home));
    let program =
        net::find_program(&candidates(), "s1-daemon").unwrap_or_else(|| PathBuf::from("s1-daemon"));
    let config = SessionConfig {
        socket,
        launch: Some(DaemonLaunch::new(program, home)),
        client_name: "s1code".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
    };
    let (session, inbox) = net::channel();
    let (tx, rx) = mpsc::unbounded_channel();
    let thread = std::thread::Builder::new()
        .name("s1-session".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(net::run(config, inbox, tx));
        });
    if thread.is_err() {
        return ActionResult::failed(FailureCode::SessionStartFailed);
    }
    let previous = previous_threads();
    let generation = replace(Source::Live(Box::new(Live {
        store: ClientStore::default(),
        session,
        link: Link::Connecting,
    })));
    publish_reset(previous);
    let watched: Vec<String> = SUBSCRIBERS.with(|s| {
        s.borrow()
            .items
            .keys()
            .map(|(_, thread)| thread.clone())
            .collect()
    });
    for thread in watched {
        watch(&thread);
    }
    spawn(pump(generation, rx));
    ActionResult::ok()
}

async fn pump(generation: u64, mut rx: mpsc::UnboundedReceiver<Update>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while let Ok(more) = rx.try_recv() {
            batch.push(more);
        }
        let Some((change, link_changed)) = apply(generation, batch) else {
            break;
        };
        if link_changed {
            post_environments();
            if is_online() {
                crate::terminal::reattach();
            }
        }
        publish(&change);
    }
}

fn apply(generation: u64, batch: Vec<Update>) -> Option<(FrameChange, bool)> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.generation != generation {
            return None;
        }
        let Source::Live(live) = &mut s.source else {
            return None;
        };
        let mut change = FrameChange::default();
        let mut link_changed = false;
        for update in batch {
            let next = match update {
                Update::Link(link) => {
                    link_changed |= live.link != link;
                    live.link = link;
                    continue;
                }
                Update::Snapshot(snapshot) => live.store.reset_env(snapshot),
                Update::Event(frame) => {
                    crate::terminal::on_frame(&frame);
                    live.store.apply_frame(&frame)
                }
                Update::Subscribed(thread, subscription) => {
                    live.store.apply_subscription(thread, subscription)
                }
                Update::SubscribeFailed(..) => continue,
            };
            change.merge(next);
        }
        Some((change, link_changed))
    })
}

fn with_live<T>(f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    STATE.with(|s| match &mut s.borrow_mut().source {
        Source::Live(live) => Some(f(live)),
        _ => None,
    })
}

pub fn session() -> Option<SessionHandle> {
    with_live(|live| live.session.clone())
}

pub fn watch(thread_id: &str) {
    with_live(|live| {
        let id = ThreadId::from_raw(thread_id);
        let after = live
            .store
            .thread(&id)
            .map(|t| t.last_seq)
            .filter(|seq| *seq > 0);
        live.session.watch(id, after);
    });
}

pub fn unwatch(thread_id: &str) {
    with_live(|live| live.session.unwatch(ThreadId::from_raw(thread_id)));
}

pub async fn load_older(session: SessionHandle, thread_id: String) -> ActionResult {
    let id = ThreadId::from_raw(thread_id);
    let before = with_live(|live| {
        live.store
            .thread(&id)
            .filter(|t| t.has_more_before)
            .and_then(|t| t.item_ids().first().cloned())
    })
    .flatten();
    let Some(before_item) = before else {
        return ActionResult::ok();
    };
    let params = ThreadHistoryParams {
        thread_id: id.clone(),
        before_item,
        limit: HISTORY_PAGE,
    };
    match session.request::<ThreadHistory>(&params).await {
        Ok(page) => {
            let change = with_live(|live| {
                live.store
                    .prepend_history(&id, page.items, page.turns, page.has_more)
            });
            if let Some(change) = change {
                publish(&change);
            }
            ActionResult::ok()
        }
        Err(error) => failed(error),
    }
}

pub fn has_more(thread_id: &str) -> bool {
    with_live(|live| {
        live.store
            .thread(&ThreadId::from_raw(thread_id))
            .is_some_and(|t| t.has_more_before)
    })
    .unwrap_or(false)
}
