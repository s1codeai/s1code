use s1_client_core::{ClientStore, Link};
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{ThreadHistory, ThreadHistoryParams};

use crate::bridge::ActionResult;
use crate::state::{STATE, replace};
use crate::topics::{previous_threads, publish, publish_reset};

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use native::{Session, client_msg_id, start};
#[cfg(target_arch = "wasm32")]
pub use web::{Session, client_msg_id, closed, opened, receive};

#[cfg(not(target_arch = "wasm32"))]
use native::history_failed;
#[cfg(target_arch = "wasm32")]
use web::history_failed;

const HISTORY_PAGE: u32 = 50;

pub struct Live {
    pub store: ClientStore,
    pub link: Link,
    pub session: Option<Session>,
}

pub fn with_live<T>(f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    STATE.with_borrow_mut(|state| state.live.as_deref_mut().map(f))
}

pub fn session() -> Option<Session> {
    with_live(|live| live.session.clone()).flatten()
}

fn install(live: Live) -> u64 {
    let previous = previous_threads();
    let generation = replace(live);
    publish_reset(previous);
    generation
}

pub fn watch(thread_id: &str) {
    let id = ThreadId::from_raw(thread_id);
    let resume = with_live(|live| {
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

pub fn unwatch(thread_id: &str) {
    if let Some(session) = session() {
        session.unwatch(ThreadId::from_raw(thread_id));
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

pub async fn load_older(session: Session, thread_id: String) -> ActionResult {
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
        Err(error) => history_failed(error),
    }
}
