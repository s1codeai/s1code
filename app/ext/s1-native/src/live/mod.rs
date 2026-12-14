#[cfg(target_arch = "wasm32")]
mod browser;
pub mod browser_host;

pub fn configure(system: nsh_core::prelude::System) {
    #[cfg(target_arch = "wasm32")]
    browser::initialize(system);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = system;
}
use s1_client_core::{ClientStore, Link};
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{ThreadHistory, ThreadHistoryParams};

use crate::bridge::ActionResult;
use crate::state::{STATE, replace};
use s1_protocol::{Op, RpcError};
pub mod remote;
use crate::topics::{previous_threads, publish, publish_reset};

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use native::{client_msg_id, connect_local, local_enabled, set_local_enabled};

#[cfg(target_arch = "wasm32")]
pub fn local_enabled() -> Result<bool, crate::codes::FailureCode> {
    Ok(true)
}

#[cfg(target_arch = "wasm32")]
pub async fn set_local_enabled(_enabled: bool) -> ActionResult {
    ActionResult::failed(crate::codes::FailureCode::Unsupported)
}

pub fn local_environment_enabled() -> bool {
    local_enabled().unwrap_or_else(|code| {
        eprintln!("could not read local environment setting: {code:?}");
        false
    })
}
#[cfg(target_arch = "wasm32")]
pub use web::{client_msg_id, closed, opened, receive};

#[cfg(not(target_arch = "wasm32"))]
use native::history_failed;
#[cfg(target_arch = "wasm32")]
use web::history_failed;

const HISTORY_PAGE: u32 = 50;

#[derive(Clone)]
pub enum Session {
    Network(s1_client_core::net::SessionHandle),
    #[cfg(target_arch = "wasm32")]
    Dev(web::DevSession),
}

impl Session {
    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        match self {
            Self::Network(s) => s.request::<O>(params).await,
            #[cfg(target_arch = "wasm32")]
            Self::Dev(s) => s.request::<O>(params).await,
        }
    }
    pub async fn request_resilient<O: Op>(
        &self,
        params: &O::Params,
    ) -> Result<O::Output, RpcError> {
        match self {
            Self::Network(s) => s.request_resilient::<O>(params).await,
            #[cfg(target_arch = "wasm32")]
            Self::Dev(s) => s.request::<O>(params).await,
        }
    }
    pub fn watch(&self, id: ThreadId, after: Option<u64>) {
        match self {
            Self::Network(s) => s.watch(id, after),
            #[cfg(target_arch = "wasm32")]
            Self::Dev(s) => s.watch(id, after),
        }
    }
    pub fn unwatch(&self, id: ThreadId) {
        match self {
            Self::Network(s) => s.unwatch(id),
            #[cfg(target_arch = "wasm32")]
            Self::Dev(s) => s.unwatch(id),
        }
    }
}

pub struct Live {
    pub remote: Option<remote::Entry>,
    pub generation: u64,
    pub store: ClientStore,
    pub link: Link,
    pub session: Option<Session>,
}

pub fn with_live<T>(env_id: &str, f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    STATE.with_borrow_mut(|state| state.slots.get_mut(env_id).map(f))
}

pub fn session(env_id: &str) -> Option<Session> {
    with_live(env_id, |live| live.session.clone()).flatten()
}

fn install(env_id: &str, live: Live) -> u64 {
    let previous = previous_threads(env_id);
    let generation = replace(env_id, live);
    publish_reset(env_id, previous);
    generation
}

pub fn watch(env_id: &str, thread_id: &str) {
    let id = ThreadId::from_raw(thread_id);
    let resume = with_live(env_id, |live| {
        let after = live
            .store
            .thread(&id)
            .map(|t| t.last_seq)
            .filter(|seq| *seq > 0);
        (live.session.clone(), after)
    });
    if let Some((Some(session), after)) = resume {
        session.watch(id, after);
    }
}

pub fn unwatch(env_id: &str, thread_id: &str) {
    if let Some(session) = session(env_id) {
        session.unwatch(ThreadId::from_raw(thread_id));
    }
}

pub fn has_more(env_id: &str, thread_id: &str) -> bool {
    with_live(env_id, |live| {
        live.store
            .thread(&ThreadId::from_raw(thread_id))
            .is_some_and(|t| t.has_more_before)
    })
    .unwrap_or(false)
}

pub async fn load_older(env_id: &str, session: Session, thread_id: String) -> ActionResult {
    let id = ThreadId::from_raw(thread_id);
    let generation = with_live(env_id, |live| live.generation);
    let before = with_live(env_id, |live| {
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
            if with_live(env_id, |live| live.generation) != generation {
                return ActionResult::failed(s1_protocol::ErrorCode::Disconnected);
            }
            let change = with_live(env_id, |live| {
                live.store
                    .prepend_history(&id, page.items, page.turns, page.has_more)
            });
            if let Some(change) = change {
                publish(env_id, &change);
            }
            ActionResult::ok()
        }
        Err(error) => history_failed(error),
    }
}
