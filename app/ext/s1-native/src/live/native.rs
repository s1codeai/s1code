use std::path::PathBuf;

use nsh_core::prelude::*;
use s1_client_core::net::{self, DaemonLaunch, SessionConfig};
use s1_client_core::{ClientStore, Link};
use s1_protocol::RpcError;
use s1_protocol::ids::ClientMsgId;
use tokio::sync::mpsc;

use super::{Live, Session, install, watch};
use crate::actions;
use crate::bridge::ActionResult;
use crate::codes::FailureCode;
use crate::state::LOCAL;
use crate::state::STATE;
use crate::topics::watched_threads;

pub fn client_msg_id(_session: &Session) -> ClientMsgId {
    ClientMsgId::new()
}

pub fn history_failed(error: RpcError) -> ActionResult {
    actions::failed(error.into())
}

#[cfg(debug_assertions)]
fn dev_candidates(list: &mut Vec<PathBuf>, executable: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    list.push(root.join("target/debug").join(executable));
    list.push(root.join("target/release").join(executable));
}

#[cfg(not(debug_assertions))]
fn dev_candidates(_list: &mut Vec<PathBuf>, _executable: &str) {}

fn candidates(executable: &str) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        list.push(dir.join(executable));
    }
    dev_candidates(&mut list, executable);
    list
}

fn is_live() -> bool {
    STATE.with_borrow(|state| state.slots.contains_key(LOCAL))
}

pub fn start() -> ActionResult {
    if is_live() {
        return ActionResult::ok();
    }
    let Some(home) = net::application_home() else {
        return ActionResult::failed(FailureCode::HomeUnknown);
    };
    let socket = std::env::var_os("S1_SOCKET")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| net::default_socket_path(&home));
    let executable = format!("s1-daemon{}", std::env::consts::EXE_SUFFIX);
    let program = net::find_program(&candidates(&executable), &executable)
        .unwrap_or_else(|| PathBuf::from(executable));
    let config = SessionConfig {
        socket,
        launch: Some(DaemonLaunch::new(program, home)),
        client_name: "s1code".into(),
        client_version: s1_protocol::update::VERSION.into(),
    };
    let (session, inbox) = net::channel();
    let (tx, rx) = mpsc::channel(128);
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
    let generation = install(
        LOCAL,
        Live {
            remote: None,
            generation: 0,
            store: ClientStore::default(),
            link: Link::Connecting,
            session: Some(Session::Network(session)),
        },
    );
    for thread in watched_threads(LOCAL) {
        watch(LOCAL, &thread);
    }
    spawn(super::remote::pump(LOCAL.into(), generation, rx));
    ActionResult::ok()
}
