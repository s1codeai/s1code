use s1_protocol::peer::Access;
use s1_protocol::remote::{AccessSnapshot, PairOptions, SessionRevocation};

use super::*;
use crate::store::remote::{GrantSource, Issue, Requested};

const LAPTOP: &str = "0f1b2c3d-0000-4000-8000-000000000001";
const LONG: i64 = 1_000_000;

struct Host {
    store: Store,
    turn: std::cell::Cell<i64>,
}

impl Host {
    fn new() -> Self {
        Self {
            store: Store::open_in_memory().unwrap(),
            turn: std::cell::Cell::new(10),
        }
    }

    fn now(&self) -> i64 {
        self.turn.set(self.turn.get() + 1);
        self.turn.get()
    }

    fn join(&self, source: Option<&str>, name: &str, ask: bool) -> Result<String, AuthError> {
        let machine = (source != Some("phone")).then_some(LAPTOP);
        self.join_from(source, name, ask, machine)
    }

    fn join_from(
        &self,
        source: Option<&str>,
        name: &str,
        ask: bool,
        machine: Option<&str>,
    ) -> Result<String, AuthError> {
        let now = self.now();
        let code = format!("code-{now}");
        let grants = Grants::owner();
        let kind = source.map(|key| GrantSource::Connect(&code, key, false));
        let options = PairOptions::default();
        self.store
            .grant(&code, &options, &grants, now, LONG, kind)
            .unwrap();
        let proof = Proof {
            key: source.unwrap_or("laptop").into(),
            jti: code.clone(),
            expires: LONG,
        };
        let session = self.store.exchange_session(Issue {
            code: &code,
            label: name,
            digest: &code,
            proof: Some(&proof),
            requested: None,
            machine,
            ask,
            now,
            expires: LONG,
        })?;
        Ok(session.id)
    }

    fn invite(&self, key: &str, grants: &Grants) {
        let now = self.now();
        let options = PairOptions::default();
        self.store
            .grant(key, &options, grants, now, LONG, None)
            .unwrap();
        let proof = Proof {
            key: key.into(),
            jti: key.into(),
            expires: LONG,
        };
        let issue = Issue {
            code: key,
            label: key,
            digest: key,
            proof: Some(&proof),
            requested: None,
            machine: Some(LAPTOP),
            ask: false,
            now,
            expires: LONG,
        };
        self.store.exchange_session(issue).unwrap();
    }

    fn link_agents(&self) -> String {
        let now = self.now();
        let code = format!("agents-{now}");
        let grants = Access::ApprovalRequired.grants();
        self.store
            .grant(&code, &PairOptions::default(), &grants, now, LONG, None)
            .unwrap();
        let issue = Issue {
            code: &code,
            label: "s1code · Laptop",
            digest: &format!("peer-session:{code}"),
            proof: None,
            requested: Some(Requested::Peer(Access::ApprovalRequired)),
            machine: Some(LAPTOP),
            ask: false,
            now,
            expires: LONG,
        };
        self.store.exchange_session(issue).unwrap().id
    }

    fn view(&self) -> AccessSnapshot {
        let now = self.now();
        self.store
            .access_snapshot(None, &Grants::standard(), now, &|_| false)
            .unwrap()
    }

    fn devices(&self) -> Vec<AccessDevice> {
        self.view().devices.unwrap()
    }

    fn live(&self, session: &str) -> bool {
        let now = self.now();
        self.store
            .live_until(session, &Grants::read_only(), now)
            .unwrap()
            .is_some()
    }
}

#[test]
fn a_device_keeps_one_row_whichever_way_it_comes_in() {
    let host = Host::new();
    host.join(Some("laptop"), "S1 Connect", false).unwrap();
    assert_eq!(host.devices()[0].name, "");
    host.join(None, "Laptop", false).unwrap();
    host.join(Some("laptop"), "S1 Connect", false).unwrap();
    host.join(Some("phone"), "Phone", false).unwrap();
    let devices = host.devices();
    let rows: Vec<_> = devices
        .iter()
        .map(|device| (device.name.as_str(), device.account))
        .collect();
    assert_eq!(rows, [("Laptop", true), ("Phone", true)]);
}

#[test]
fn a_reinstalled_app_takes_the_place_of_the_one_it_replaces() {
    let host = Host::new();
    let before = host.join(Some("laptop"), "Laptop", false).unwrap();
    let agents = host.link_agents();
    host.store.connect_policy(true).unwrap();
    assert!(matches!(
        host.join(Some("again"), "Laptop", false),
        Err(AuthError::ApprovalPending)
    ));
    assert!(host.live(&before));
    host.store
        .decide_connect("again", true, host.now())
        .unwrap();
    let after = host.join(Some("again"), "Laptop", false).unwrap();
    assert!(!host.live(&before) && host.live(&after) && host.live(&agents));
    assert_eq!(host.devices().len(), 1);
}

#[test]
fn removing_a_device_ends_its_agents_too_and_only_an_invitation_or_a_request_brings_it_back() {
    let host = Host::new();
    let session = host.join(Some("laptop"), "Laptop", false).unwrap();
    let agents = host.link_agents();
    let phone = host.join(Some("phone"), "Phone", false).unwrap();
    let laptop = host.devices().remove(0).id;
    let now = host.now();
    assert!(matches!(
        host.store.remove_device(Some(&session), &laptop, now),
        Err(AuthError::Scope)
    ));
    host.store
        .remove_device(Some(&phone), &laptop, now)
        .unwrap();
    assert!(!host.live(&session) && !host.live(&agents) && host.live(&phone));
    assert_eq!(host.devices().len(), 1);
    assert!(matches!(
        host.join(Some("laptop"), "Laptop", false),
        Err(AuthError::Removed)
    ));
    host.join(None, "Laptop", false).unwrap();
    host.join(Some("laptop"), "Laptop", false).unwrap();
    assert_eq!(host.devices().len(), 2);
}

#[test]
fn a_removed_computer_does_not_come_back_under_a_new_key() {
    let host = Host::new();
    host.join(Some("laptop"), "Laptop", false).unwrap();
    let laptop = host.devices().remove(0).id;
    let now = host.now();
    host.store.remove_device(None, &laptop, now).unwrap();
    host.invite("invited", &Grants::owner());
    host.join(Some("invited"), "Laptop", false).unwrap();
    let invited = host.devices().remove(0).id;
    let now = host.now();
    host.store.remove_device(None, &invited, now).unwrap();
    assert!(matches!(
        host.join(Some("again"), "Laptop", false),
        Err(AuthError::Removed)
    ));
    assert!(matches!(
        host.join(Some("again"), "Laptop", true),
        Err(AuthError::ApprovalPending)
    ));
    let now = host.now();
    host.store.decide_connect("again", true, now).unwrap();
    host.join(Some("again"), "Laptop", false).unwrap();
    host.join(Some("third"), "Laptop", false).unwrap();
    assert_eq!(host.devices().len(), 1);
}

#[test]
fn a_guest_that_may_only_read_never_takes_the_place_of_another_device() {
    let host = Host::new();
    let owner = host.join(Some("laptop"), "Laptop", false).unwrap();
    host.invite("guest", &Grants::read_only());
    assert!(host.live(&owner));
    assert_eq!(host.devices().len(), 2);
}

#[test]
fn a_denied_device_is_not_asked_about_again_until_it_asks() {
    let host = Host::new();
    host.store.connect_policy(true).unwrap();
    let join = |ask| host.join(Some("laptop"), "Laptop", ask);
    assert!(matches!(join(false), Err(AuthError::ApprovalPending)));
    host.store
        .decide_connect("laptop", false, host.now())
        .unwrap();
    assert!(matches!(join(false), Err(AuthError::Denied)));
    host.store.connect_policy(false).unwrap();
    assert!(matches!(join(false), Err(AuthError::Denied)));
    assert!(matches!(join(true), Err(AuthError::ApprovalPending)));
    assert!(matches!(join(false), Err(AuthError::ApprovalPending)));
    host.store
        .decide_connect("laptop", true, host.now())
        .unwrap();
    join(false).unwrap();
}

#[test]
fn removing_every_other_device_keeps_the_one_in_use() {
    let host = Host::new();
    let mine = host.join(Some("laptop"), "Laptop", false).unwrap();
    let agents = host.link_agents();
    let phone = host.join(Some("phone"), "Phone", false).unwrap();
    host.store
        .revoke_sessions(Some(&mine), None, host.now())
        .unwrap();
    assert!(host.live(&mine) && !host.live(&phone) && !host.live(&agents));
    assert!(matches!(
        host.join(Some("phone"), "Phone", false),
        Err(AuthError::Removed)
    ));
}

#[test]
fn a_level_set_for_a_device_outlives_its_sessions() {
    let host = Host::new();
    let session = host.join(Some("laptop"), "Laptop", false).unwrap();
    let id = host.devices().remove(0).id;
    let level = || Grants::from_scopes(&host.devices()[0].scopes);
    let set = |grants: &Grants| host.store.device_access(None, &id, grants, host.now());
    set(&Grants::read_only()).unwrap();
    assert_eq!(level(), Grants::read_only());
    let live = host
        .store
        .live_until(&session, &Grants::owner(), 50)
        .unwrap();
    assert_eq!(live.unwrap().grants, Grants::read_only());
    host.join(Some("laptop"), "Laptop", false).unwrap();
    assert_eq!(level(), Grants::read_only());
    set(&Grants::standard()).unwrap();
    host.join(Some("laptop"), "Laptop", false).unwrap();
    assert_eq!(level(), Grants::owner());
}

#[test]
fn another_account_starts_without_the_devices_of_the_last_one() {
    let host = Host::new();
    host.store.connect_account("one@relay", host.now()).unwrap();
    let session = host.join(Some("laptop"), "Laptop", false).unwrap();
    host.store.withdraw_connect(host.now()).unwrap();
    host.store.connect_account("one@relay", host.now()).unwrap();
    assert!(host.live(&session));
    host.store.connect_account("two@relay", host.now()).unwrap();
    assert!(!host.live(&session));
    assert_eq!(host.devices(), []);
}

#[test]
fn linking_agents_again_replaces_the_link_of_the_same_machine() {
    let host = Host::new();
    let first = host.link_agents();
    let second = host.link_agents();
    assert!(!host.live(&first) && host.live(&second));
    let clients = host.view().clients;
    let active: Vec<_> = clients
        .iter()
        .filter(|client| client.revoked_at.is_none())
        .map(|client| client.machine_id.as_deref())
        .collect();
    assert_eq!(active, [Some(LAPTOP)]);
    assert_eq!(host.devices(), []);
    let single = SessionRevocation::Session {
        session_id: second.clone(),
    };
    host.store
        .revoke_sessions(None, Some(&single), host.now())
        .unwrap();
    assert!(!host.live(&second));
}

#[test]
fn closing_the_computer_ends_sockets_without_forgetting_anyone() {
    let host = Host::new();
    let session = host.join(Some("laptop"), "Laptop", false).unwrap();
    let share = |enabled| host.store.configure_sharing(enabled, None).unwrap();
    share(Some(false));
    assert!(!host.live(&session) && host.devices().len() == 1);
    share(Some(true));
    assert!(host.live(&session));
    host.store
        .configure_sharing(None, Some(AgentPolicy::Never))
        .unwrap();
    let sharing = host.store.sharing().unwrap();
    assert!(sharing.enabled && sharing.agents == AgentPolicy::Never);
}
