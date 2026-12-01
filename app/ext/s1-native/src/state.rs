use std::cell::RefCell;

use s1_client_core::{ClientStore, Replay};

use crate::listeners::{Keyed, Listeners};
use crate::views::{
    AgentView, ApprovalView, EnvironmentView, ItemUpdate, ProjectView, SceneView, SettingsView,
    ThreadView, TurnView,
};

pub const LOCAL: &str = "local";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Live,
    Manual,
    Final,
}

impl Mode {
    pub fn parse(value: &str) -> Self {
        match value {
            "manual" => Mode::Manual,
            "final" => Mode::Final,
            _ => Mode::Live,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Live => "live",
            Mode::Manual => "manual",
            Mode::Final => "final",
        }
    }
}

pub struct Scene {
    pub replay: Replay,
    pub name: String,
    pub mode: Mode,
    pub held: bool,
}

pub enum Source {
    Idle,
    Scene(Box<Scene>),
    #[cfg(not(target_arch = "wasm32"))]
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
    pub scene: Listeners<SceneView>,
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
        #[cfg(not(target_arch = "wasm32"))]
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

pub fn connection() -> (&'static str, Option<String>) {
    STATE.with(|s| match &s.borrow().source {
        Source::Idle => ("connecting", None),
        Source::Scene(_) => ("online", None),
        #[cfg(not(target_arch = "wasm32"))]
        Source::Live(live) => match &live.link {
            s1_client_core::net::Link::Connecting => ("connecting", None),
            s1_client_core::net::Link::Online => ("online", None),
            s1_client_core::net::Link::Offline(reason) => {
                ("offline", Some(reason.as_str().to_owned()))
            }
        },
    })
}
