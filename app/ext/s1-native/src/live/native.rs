use std::path::PathBuf;

use nsh_core::prelude::*;
use s1_client_core::net::{self, DaemonLaunch, SessionConfig, Update};
use s1_client_core::{ClientStore, FrameChange, Link};
use s1_protocol::RpcError;
use s1_protocol::ids::ClientMsgId;
use tokio::sync::mpsc;

use super::{Live, install, watch};
use crate::actions;
use crate::bridge::ActionResult;
use crate::codes::FailureCode;
use crate::state::STATE;
use crate::topics::{post_environments, publish, watched_threads};

pub use s1_client_core::net::SessionHandle as Session;

pub fn client_msg_id(_session: &Session) -> ClientMsgId {
    ClientMsgId::new()
}

pub fn history_failed(error: RpcError) -> ActionResult {
    actions::failed(error.into())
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

fn is_live() -> bool {
    STATE.with_borrow(|state| state.live.is_some())
}

pub fn start() -> ActionResult {
    if is_live() {
        return ActionResult::ok();
    }
    let with_fake = option_env!("S1_MACOS_PACKAGE") == Some("demo");
    let Some(home) = net::default_home(with_fake) else {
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
    let generation = install(Live {
        store: ClientStore::default(),
        link: Link::Connecting,
        session: Some(session),
    });
    for thread in watched_threads() {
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
        }
        publish(&change);
    }
}

fn apply(generation: u64, batch: Vec<Update>) -> Option<(FrameChange, bool)> {
    STATE.with_borrow_mut(|state| {
        if state.generation != generation {
            return None;
        }
        let live = state.live.as_deref_mut()?;
        let mut change = FrameChange::default();
        let mut link_changed = false;
        for update in batch {
            let next = match update {
                Update::Link(link) => {
                    link_changed |= live.link != link;
                    live.link = link;
                    continue;
                }
                Update::Snapshot(snapshot) => live.store.reset_env(*snapshot),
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
