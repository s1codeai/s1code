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

#[cfg(test)]
mod tests {
    use super::*;
    use s1_client_core::Link;
    use s1_protocol::ops::EnvSnapshot;

    #[test]
    fn identical_project_ids_keep_their_own_environment_and_draft() {
        for id in ["fixture-a", "fixture-b"] {
            let snapshot:EnvSnapshot=serde_json::from_value(serde_json::json!({
                "env_seq":1,"threads":[],"permissions":[],"agents":[],
                "projects":[{"project_id":"same","name":id,"workspace_root":"/fixture","created_at":1,"updated_at":1}]
            })).unwrap();
            let mut store = ClientStore::default();
            store.reset_env(snapshot);
            replace(
                id,
                Live {
                    store,
                    session: None,
                    remote: None,
                    generation: 0,
                    link: Link::Online,
                },
            );
            crate::drafts::set_text(crate::drafts::key(id, "same"), id.into());
        }
        for id in ["fixture-a", "fixture-b"] {
            let row = crate::topics::project_list(id).remove(0);
            assert_eq!(
                (
                    row.env_id.as_str(),
                    row.project_id.as_str(),
                    row.name.as_str()
                ),
                (id, "same", id)
            );
            assert_eq!(crate::drafts::text(&crate::drafts::key(id, "same")), id);
            crate::drafts::forget(id);
            STATE.with_borrow_mut(|s| s.slots.remove(id));
        }
    }
}
