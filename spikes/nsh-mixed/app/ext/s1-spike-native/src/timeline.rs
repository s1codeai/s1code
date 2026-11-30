use std::cell::RefCell;

use nsh_core::prelude::*;

use crate::listeners::Listeners;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TimelineState {
    pub ids: Vec<i32>,
    pub oldest: i32,
    pub exhausted: bool,
    pub loads: u32,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TimelineRow {
    pub id: i32,
    pub kind: String,
    pub text: String,
    pub live: bool,
}

thread_local! {
    static STATE: RefCell<TimelineState> = RefCell::new(initial_state());
    static LISTENERS: RefCell<Listeners<TimelineState>> = RefCell::new(Listeners::default());
}

#[module]
pub struct Timeline;

fn initial_state() -> TimelineState {
    let mut ids = demo_core::initial_ids();
    ids.push(demo_core::LIVE_ROW_ID);
    TimelineState { ids, oldest: 0, exhausted: false, loads: 0 }
}

fn publish() {
    let state = STATE.with(|s| s.borrow().clone());
    LISTENERS.with(|l| l.borrow().post(&state));
}

#[module]
impl Timeline {
    pub fn snapshot() -> TimelineState {
        STATE.with(|s| s.borrow().clone())
    }

    pub fn on_change(#[args(state)] listener: Callback<TimelineState>) -> Stop {
        let id = LISTENERS.with(|l| l.borrow_mut().add(listener));
        Stop::new(move || LISTENERS.with(|l| l.borrow_mut().remove(id)))
    }

    pub fn row(id: i32) -> TimelineRow {
        if id == demo_core::LIVE_ROW_ID {
            return TimelineRow { id, kind: "agent".into(), text: String::new(), live: true };
        }
        let row = demo_core::row(id);
        TimelineRow { id: row.id, kind: row.kind.code().into(), text: row.text, live: false }
    }

    pub fn load_older() -> u32 {
        let added = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let older = demo_core::older_ids(s.oldest, demo_core::OLDER_PAGE);
            let added = older.len() as u32;
            if let Some(first) = older.first().copied() {
                s.oldest = first;
                s.ids.splice(0..0, older);
                s.loads += 1;
            }
            s.exhausted = s.oldest <= demo_core::OLDEST_ROW_ID;
            added
        });
        publish();
        added
    }

    pub fn reset() {
        STATE.with(|s| *s.borrow_mut() = initial_state());
        publish();
    }
}
