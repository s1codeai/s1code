use std::cell::RefCell;

use s1_client_core::{ClientStore, Replay};

use crate::codes::{Connection, OfflineReason, SceneMode};
use crate::failure::FailureCode;
use crate::listeners::{Keyed, Listeners};
use crate::views::{
    AgentView, ApprovalView, EnvironmentView, ItemUpdate, ProjectView, SettingsView, ThreadView,
    TurnView,
};

pub const LOCAL: &str = "local";

pub struct Scene {
    pub replay: Replay,
    pub mode: SceneMode,
    pub legacy_approval: bool,
}

pub enum Source {
    Idle,
    Scene(Box<Scene>),
    Live(Box<crate::live::Live>),
}

pub struct State {
    pub source: Source,
    pub generation: u64,
}

pub type ThreadKey = (String, String);

#[derive(Default)]
pub struct Subscribers {
    pub environments: Listeners<Vec<EnvironmentView>>,
    pub projects: Keyed<String, Vec<ProjectView>>,
    pub threads: Keyed<String, Vec<ThreadView>>,
    pub agents: Keyed<String, Vec<AgentView>>,
    pub settings: Keyed<String, SettingsView>,
    pub approvals: Listeners<Vec<ApprovalView>>,
    pub items: Keyed<ThreadKey, Vec<String>>,
    pub turns: Keyed<ThreadKey, Vec<TurnView>>,
    pub item: Keyed<ThreadKey, ItemUpdate>,
}

thread_local! {
    pub static STATE: RefCell<State> = const {
        RefCell::new(State {
            source: Source::Idle,
            generation: 0,
        })
    };
    pub static SUBSCRIBERS: RefCell<Subscribers> = RefCell::new(Subscribers::default());
}

pub fn local(env_id: &str) -> bool {
    env_id == LOCAL
}

pub fn with_store<T>(f: impl FnOnce(&ClientStore) -> T) -> Option<T> {
    STATE.with(|s| match &s.borrow().source {
        Source::Idle => None,
        Source::Scene(scene) => Some(f(scene.replay.store())),
        Source::Live(live) => Some(f(&live.store)),
    })
}

pub fn with_scene<T>(f: impl FnOnce(&mut Scene) -> T) -> Option<T> {
    STATE.with(|s| match &mut s.borrow_mut().source {
        Source::Scene(scene) => Some(f(scene)),
        _ => None,
    })
}

pub fn is_scene() -> bool {
    STATE.with(|s| matches!(s.borrow().source, Source::Scene(_)))
}

pub fn generation() -> u64 {
    STATE.with(|s| s.borrow().generation)
}

pub fn replace(source: Source) -> u64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation += 1;
        s.source = source;
        s.generation
    })
}

#[derive(Clone)]
pub struct Link {
    pub connection: Connection,
    pub error: Option<OfflineReason>,
    pub rejection: Option<FailureCode>,
}

impl Link {
    pub const fn plain(connection: Connection) -> Self {
        Self {
            connection,
            error: None,
            rejection: None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&s1_client_core::net::Link> for Link {
    fn from(link: &s1_client_core::net::Link) -> Self {
        use s1_client_core::net::{self, OfflineReason as Reason};
        let reason = match link {
            net::Link::Connecting => return Self::plain(Connection::Connecting),
            net::Link::Online => return Self::plain(Connection::Online),
            net::Link::Offline(reason) => *reason,
        };
        let (error, rejection) = match reason {
            Reason::DaemonUnreachable => (OfflineReason::DaemonUnreachable, None),
            Reason::DaemonMissing => (OfflineReason::DaemonMissing, None),
            Reason::DaemonStartFailed => (OfflineReason::DaemonStartFailed, None),
            Reason::DaemonStartTimeout => (OfflineReason::DaemonStartTimeout, None),
            Reason::Disconnected => (OfflineReason::Disconnected, None),
            Reason::Rejected(code) => (OfflineReason::Rejected, Some(code.into())),
        };
        Self {
            connection: Connection::Offline,
            error: Some(error),
            rejection,
        }
    }
}

pub fn link() -> Link {
    STATE.with(|s| match &s.borrow().source {
        Source::Idle => Link::plain(Connection::Connecting),
        Source::Scene(_) => Link::plain(Connection::Online),
        #[cfg(not(target_arch = "wasm32"))]
        Source::Live(live) => Link::from(&live.link),
        #[cfg(target_arch = "wasm32")]
        Source::Live(live) => live.link.clone(),
    })
}
