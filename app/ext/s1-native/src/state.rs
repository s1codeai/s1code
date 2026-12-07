use crate::live::Live;
use s1_client_core::ClientStore;
use std::{cell::RefCell, collections::BTreeMap};

pub const LOCAL: &str = "local";

#[derive(Default)]
pub struct State {
    pub slots: BTreeMap<String, Live>,
    serial: u64,
}

thread_local! {pub static STATE:RefCell<State>=RefCell::new(State::default());}

pub fn known(id: &str) -> bool {
    id == LOCAL || STATE.with_borrow(|s| s.slots.contains_key(id))
}

pub fn with_store<T>(id: &str, f: impl FnOnce(&ClientStore) -> T) -> Option<T> {
    STATE.with_borrow(|s| s.slots.get(id).map(|live| f(&live.store)))
}

pub fn replace(id: &str, mut live: Live) -> u64 {
    STATE.with_borrow_mut(|s| {
        s.serial += 1;
        live.generation = s.serial;
        s.slots.insert(id.into(), live);
        s.serial
    })
}
