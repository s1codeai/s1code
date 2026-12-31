use crate::live::Live;
use s1_client_core::ClientStore;
use std::{cell::RefCell, collections::BTreeMap};

pub const LOCAL: &str = "local";

#[derive(Default)]
pub struct State {
    pub discovery_ready: bool,
    pub primary_expected: bool,
    pub local_pinned: bool,
    pub restore_error: Option<crate::codes::FailureCode>,
    pub primary_epoch: u64,
    pub primary: Option<s1_protocol::ops::HelloResult>,
    pub primary_mismatch: Option<s1_protocol::update::ProtocolMismatchData>,
    pub slots: BTreeMap<String, Live>,
    serial: u64,
}

thread_local! {pub static STATE:RefCell<State>=RefCell::new(State::default());}

pub fn primary_action(id: &str) -> Option<crate::bridge::ActionResult> {
    use crate::{bridge::ActionResult, codes::FailureCode};
    match primary_id() {
        Ok(primary) if primary.as_deref() == Some(id) => {
            Some(if crate::live::local_environment_enabled() {
                ActionResult::with_id(LOCAL.into())
            } else {
                ActionResult::failed(FailureCode::AlreadyExists)
            })
        }
        Ok(_) => None,
        Err(code) => Some(ActionResult::failed(code)),
    }
}

pub fn primary(hello: s1_protocol::ops::HelloResult) {
    if let Some(id) = &hello.environment_id
        && STATE.with_borrow(|s| s.slots.contains_key(id))
    {
        let previous = crate::topics::previous_threads(id);
        STATE.with_borrow_mut(|s| s.slots.remove(id));
        crate::topics::publish_reset(id, previous);
    }
    STATE.with_borrow_mut(|s| {
        s.primary_epoch += 1;
        s.primary = Some(hello);
        s.primary_mismatch = None;
    });
    crate::topics::post_environments();
}
pub fn primary_id() -> Result<Option<String>, crate::codes::FailureCode> {
    let primary = STATE.with_borrow(|s| s.primary.as_ref().and_then(|p| p.environment_id.clone()));
    #[cfg(not(target_arch = "wasm32"))]
    if primary.is_none() {
        return s1_client_core::net::remote::local_environment_id()
            .map_err(crate::live::remote::code);
    }
    Ok(primary)
}

pub fn begin_discovery(expects_primary: Option<bool>) -> Result<(), crate::codes::FailureCode> {
    let enabled = crate::live::local_enabled()?;
    STATE.with_borrow_mut(|s| {
        s.discovery_ready = true;
        s.primary_expected =
            enabled && expects_primary.unwrap_or(cfg!(not(target_arch = "wasm32")));
    });
    Ok(())
}

pub fn rename_access(id: &str) -> s1_client_core::net::remote::RenameAccess {
    use s1_client_core::{Link, net::remote::RenameAccess};
    STATE.with_borrow(|s| {
        let Some(live) = s.slots.get(id).filter(|l| l.link == Link::Online) else {
            return RenameAccess::NotConnected;
        };
        if let Some(remote) = &live.remote {
            return remote.status.rename_access();
        }
        s.primary
            .as_ref()
            .map_or(RenameAccess::NotConnected, RenameAccess::connected)
    })
}

pub fn machines() -> Vec<(String, bool)> {
    STATE.with_borrow(|s| {
        let mut machines: Vec<_> = s
            .slots
            .iter()
            .map(|(id, live)| (id.clone(), live.link == s1_client_core::Link::Online))
            .collect();
        machines.sort_by_key(|(id, _)| id != LOCAL);
        machines
    })
}

pub fn online_ids() -> Vec<String> {
    machines()
        .into_iter()
        .filter_map(|(id, online)| online.then_some(id))
        .collect()
}

pub fn known(id: &str) -> bool {
    if id == LOCAL {
        crate::live::local_environment_enabled()
    } else {
        STATE.with_borrow(|s| s.slots.contains_key(id))
    }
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
    fn the_primary_is_deduplicated_by_hello_identity() {
        let local = "fae55131-29bc-4927-b737-fff6dd256c77";
        let peer = "a0c56c0f-bb0b-455c-8587-bd448b2f6afa";
        for (id, link) in [(local, Link::Online), (peer, Link::Connecting)] {
            replace(
                id,
                Live {
                    store: ClientStore::default(),
                    session: None,
                    remote: None,
                    generation: 0,
                    link,
                },
            );
        }
        primary(s1_protocol::ops::HelloResult {
            session_access: None,
            machine_label: None,
            capabilities: Default::default(),
            forge_access: None,
            settings_write: false,
            update: Default::default(),
            update_outcome: None,
            environment_id: Some(local.into()),
            daemon_name: "Same machine".into(),
            daemon_version: "test".into(),
            version: s1_protocol::PROTOCOL_VERSION,
        });
        assert_eq!(primary_id().unwrap().as_deref(), Some(local));
        assert!(!known(local) && known(peer));
        assert!(online_ids().is_empty());
        STATE.with_borrow_mut(|s| *s = Default::default());
    }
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
