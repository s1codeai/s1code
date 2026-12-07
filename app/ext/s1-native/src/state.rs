use std::cell::RefCell;

use s1_client_core::{ClientStore, Link};

use crate::live::Live;

pub const LOCAL: &str = "local";

pub struct State {
    pub live: Option<Box<Live>>,
    pub generation: u64,
}

thread_local! {
    pub static STATE: RefCell<State> = const {
        RefCell::new(State {
            live: None,
            generation: 0,
        })
    };
}

pub fn local(env_id: &str) -> bool {
    env_id == LOCAL
}

pub fn with_store<T>(f: impl FnOnce(&ClientStore) -> T) -> Option<T> {
    STATE.with_borrow(|state| state.live.as_deref().map(|live| f(&live.store)))
}

pub fn replace(live: Live) -> u64 {
    STATE.with_borrow_mut(|state| {
        state.generation += 1;
        state.live = Some(Box::new(live));
        state.generation
    })
}

pub fn link() -> Link {
    STATE.with_borrow(|state| {
        state
            .live
            .as_deref()
            .map_or(Link::Connecting, |live| live.link.clone())
    })
}
