#[cfg(target_arch = "wasm32")]
mod browser;
pub mod browser_host;

pub fn configure(system: nsh_core::prelude::System) {
    #[cfg(target_arch = "wasm32")]
    browser::initialize(system);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = system;
}
use s1_client_core::net::remote::Sending;
use s1_client_core::upload::{Fault, Partial};
use s1_client_core::{ClientStore, Link, OfflineReason};
use s1_protocol::attachment::Attachment;
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    HistoryWindow, ThreadHistory, ThreadHistoryParams, ThreadTurn, ThreadTurnParams,
};
use s1_protocol::ops::{Timeline, TimelineParams};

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
pub use native::{
    client_msg_id, connect_local, local_enabled, retry_local, set_local_enabled,
    stop_local_for_quit,
};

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
pub use web::{client_msg_id, closed, name_page, opened, receive};

#[cfg(not(target_arch = "wasm32"))]
use native::history_failed;
#[cfg(target_arch = "wasm32")]
use web::history_failed;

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
    pub fn upload_lanes(&self) -> usize {
        match self {
            Self::Network(s) => s.upload_lanes(),
            #[cfg(target_arch = "wasm32")]
            Self::Dev(_) => 1,
        }
    }
    pub async fn upload(
        &self,
        sending: Sending,
        report: impl FnMut(&Partial),
    ) -> Result<Attachment, Fault> {
        match self {
            Self::Network(s) => s.upload(sending, report).await,
            #[cfg(target_arch = "wasm32")]
            Self::Dev(s) => s.upload(sending).await,
        }
    }
    pub fn discard_uploads(&self, ids: &[String]) -> bool {
        match self {
            Self::Network(s) => s.discard_uploads(ids),
            #[cfg(target_arch = "wasm32")]
            Self::Dev(_) => true,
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

impl Live {
    pub fn enabled(&self) -> bool {
        self.remote
            .as_ref()
            .is_none_or(|entry| entry.status.preferences.enabled)
    }

    pub fn returning(&self) -> bool {
        match &self.remote {
            Some(entry) => entry.returning(),
            None => matches!(
                self.link,
                Link::Online | Link::Connecting | Link::Offline(OfflineReason::Disconnected)
            ),
        }
    }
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

pub fn resume(env_id: &str) {
    crate::browser::reattach(env_id);
    crate::terminal::reattach(env_id);
    crate::uploads::start(env_id);
    crate::actions::resume_messages(env_id);
}

pub fn watch(env_id: &str, thread_id: &str) {
    crate::thread_cache::open(env_id, ThreadId::from_raw(thread_id), subscribe);
}

fn subscribe(env_id: &str, id: &ThreadId) {
    let resume = with_live(env_id, |live| {
        if let Some(outbox) = live.store.pending(id) {
            outbox.expect_snapshot();
        }
        let after = live
            .store
            .thread(id)
            .map(|t| t.last_seq)
            .filter(|seq| *seq > 0);
        (live.session.clone(), after)
    });
    if let Some((Some(session), after)) = resume {
        session.watch(id.clone(), after);
    }
}

pub fn unwatch(env_id: &str, thread_id: &str) {
    let id = ThreadId::from_raw(thread_id);
    crate::thread_cache::save(env_id, &id);
    if let Some(session) = session(env_id) {
        session.unwatch(id.clone());
    }
    let watched = crate::topics::watched_threads(env_id);
    let change = with_live(env_id, |live| {
        let change = live.store.leave(&id);
        live.store
            .forget_oldest_timelines(|id| watched.iter().any(|open| open == id.as_str()));
        change
    });
    if let Some(change) = change {
        publish(env_id, &change);
    }
}

pub fn has_more(env_id: &str, thread_id: &str) -> bool {
    with_live(env_id, |live| {
        live.store
            .thread(&ThreadId::from_raw(thread_id))
            .is_some_and(|t| t.has_earlier())
    })
    .unwrap_or(false)
}

pub async fn load_turn(env_id: &str, thread_id: String, turn_id: String) -> ActionResult {
    let Some(session) = session(env_id) else {
        return ActionResult::failed(s1_protocol::ErrorCode::Disconnected);
    };
    let generation = with_live(env_id, |live| live.generation);
    let params = ThreadTurnParams {
        thread_id: ThreadId::from_raw(thread_id),
        turn_id: s1_protocol::ids::TurnId::from_raw(turn_id),
        project_asks: true,
        project_cards: true,
        project_news: true,
    };
    match session.request::<ThreadTurn>(&params).await {
        Ok(_) if with_live(env_id, |live| live.generation) != generation => {
            ActionResult::failed(s1_protocol::ErrorCode::Disconnected)
        }
        Ok(turn) => {
            let change = with_live(env_id, |live| {
                live.store.insert_turn(&params.thread_id, turn.items)
            });
            if let Some(change) = change.flatten() {
                publish(env_id, &change);
            }
            ActionResult::ok()
        }
        Err(error) => history_failed(error),
    }
}

pub async fn load_older(env_id: &str, thread_id: String) -> ActionResult {
    let id = ThreadId::from_raw(thread_id);
    if let Some(change) = with_live(env_id, |live| live.store.reveal_earlier(&id)).flatten() {
        publish(env_id, &change);
        return ActionResult::ok();
    }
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
    let Some(session) = session(env_id) else {
        return ActionResult::failed(s1_protocol::ErrorCode::Disconnected);
    };
    let params = TimelineParams {
        read: ThreadHistoryParams {
            thread_id: id.clone(),
            before_item,
            limit: HistoryWindow::EARLIER.items,
        },
        compact_commands: true,
        coalesce_events: false,
        lead_outline: true,
        project_asks: true,
        project_cards: true,
        project_news: true,
    };
    match session.request::<Timeline<ThreadHistory>>(&params).await {
        Ok(page) => {
            if with_live(env_id, |live| live.generation) != generation {
                return ActionResult::failed(s1_protocol::ErrorCode::Disconnected);
            }
            if let Some(change) = with_live(env_id, |live| {
                live.store.prepend_history(&params.read, page)
            }) {
                match change {
                    Ok(change) => publish(env_id, &change),
                    Err(code) => return ActionResult::failed(code),
                }
            }
            ActionResult::ok()
        }
        Err(error) => history_failed(error),
    }
}
