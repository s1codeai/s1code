use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, Weak};

use s1_protocol::browser::{BrowserSettings, LogLine, OpenParams, Owner, Page, Point};
use s1_protocol::ids::BrowserId;
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::watch;
use uuid::Uuid;

use super::cdp::Session;
use super::{Browsers, ProfileKey};
use crate::sync::LockExt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Actor {
    Agent,
    Viewer(Uuid),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub page: Page,
    pub holder: Option<Uuid>,
    pub dom_ready: bool,
}

impl State {
    pub(crate) fn for_viewer(&self, viewer: Uuid) -> Page {
        let mut page = self.page.clone();
        if self.holder == Some(viewer) {
            page.owner = Owner::You;
        } else if self.holder.is_some() {
            page.title.clear();
            page.url.clear();
            page.dialog = None;
            page.prompt = None;
            page.failure = None;
        }
        page
    }

    pub fn permits(&self, actor: Actor) -> bool {
        match (self.holder, actor) {
            (Some(owner), Actor::Viewer(id)) => owner == id,
            (Some(_), Actor::Agent) => false,
            (None, Actor::Agent) => true,
            (None, Actor::Viewer(_)) => self.page.owner == Owner::Available,
        }
    }

    pub fn give(&mut self, actor: Option<Actor>) {
        self.page.generation += 1;
        self.holder = match actor {
            Some(Actor::Viewer(id)) => Some(id),
            Some(Actor::Agent) | None => None,
        };
        self.page.owner = match actor {
            Some(Actor::Agent) => Owner::Agent,
            Some(Actor::Viewer(_)) => Owner::Viewer,
            None => Owner::Available,
        };
    }
}

pub(crate) struct Paint {
    pub frame_id: u64,
    pub jpeg: String,
    pub scroll: Option<Point>,
    pub document: u64,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct Tab {
    pub id: BrowserId,
    pub thread: s1_protocol::ThreadId,
    pub(super) key: ProfileKey,
    pub(super) host: Weak<Browsers>,
    pub(super) session: Session,
    pub(crate) state: watch::Sender<State>,
    pub(super) paint: watch::Sender<Option<Arc<Paint>>>,
    pub(super) next_frame: AtomicU64,
    pub(crate) pointer: watch::Sender<Option<Point>>,
    pub(super) recording: Mutex<Option<super::recording::Recording>>,
    pub(super) logs: Mutex<VecDeque<LogLine>>,
    pub(super) operation: tokio::sync::Mutex<()>,
    pub(super) automation: tokio::sync::Mutex<()>,
    pub(super) created_by_agent: bool,
    pub(super) screen: tokio::sync::Mutex<bool>,
    pub(super) viewport: tokio::sync::Mutex<()>,
    pub(super) motion: watch::Sender<u64>,
    pub(super) refreshing: AtomicBool,
    pub(super) history: Mutex<(Option<i64>, Option<i64>)>,
    pub(super) main_frame: Mutex<String>,
    pub(super) navigation: Mutex<Option<String>>,
    pub(super) world: tokio::sync::Mutex<Option<(u64, i64)>>,
}

impl Tab {
    pub(super) fn new(
        host: &Arc<Browsers>,
        session: Session,
        key: ProfileKey,
        params: OpenParams,
        settings: &BrowserSettings,
        agent: bool,
    ) -> Arc<Self> {
        let (width, height) = settings.viewport.size(params.width, params.height);
        let id = BrowserId::new();
        let page = Page {
            thread_id: params.thread_id,
            tab_id: id.clone(),
            profile: key.profile.clone(),
            title: String::new(),
            url: String::new(),
            loading: !params.address.is_empty(),
            failure: None,
            can_go_back: false,
            can_go_forward: false,
            width,
            height,
            zoom: settings.zoom,
            pixel_ratio: params.pixel_ratio,
            viewport: settings.viewport,
            appearance: settings.appearance,
            owner: if agent {
                Owner::Agent
            } else {
                Owner::Available
            },
            generation: 1,
            document: 1,
            recording: false,
            dialog: None,
            prompt: None,
            closed: false,
        };
        let tab = Arc::new(Self {
            id,
            key,
            thread: page.thread_id.clone(),
            host: Arc::downgrade(host),
            session,
            state: watch::channel(State {
                dom_ready: !page.loading,
                page,
                holder: None,
            })
            .0,
            paint: watch::channel(None).0,
            next_frame: AtomicU64::new(1),
            pointer: watch::channel(None).0,
            recording: Mutex::default(),
            logs: Mutex::default(),
            operation: tokio::sync::Mutex::const_new(()),
            automation: tokio::sync::Mutex::const_new(()),
            created_by_agent: agent,
            screen: tokio::sync::Mutex::const_new(false),
            viewport: tokio::sync::Mutex::const_new(()),
            motion: watch::channel(0).0,
            refreshing: AtomicBool::new(false),
            history: Mutex::default(),
            main_frame: Mutex::default(),
            navigation: Mutex::default(),
            world: tokio::sync::Mutex::const_new(None),
        });
        tab.session.listen(tab.clone());
        tab
    }

    pub fn page(&self, viewer: Uuid) -> Page {
        self.state.borrow().for_viewer(viewer)
    }

    pub(super) fn snapshot(&self) -> Page {
        self.state.borrow().page.clone()
    }

    pub fn available(&self) -> Result<(), RpcError> {
        if self.state.borrow().page.closed {
            return Err(ErrorCode::BrowserClosed.into());
        }
        Ok(())
    }

    pub(super) fn update(&self, edit: impl FnOnce(&mut State)) {
        let changed = self.state.send_if_modified(|state| {
            let before = state.clone();
            edit(state);
            *state != before
        });
        if changed && let Some(host) = self.host.upgrade() {
            let thread = self.state.borrow().page.thread_id.clone();
            host.notify(&thread, None);
        }
    }

    pub fn give_up(&self, actor: Actor) {
        self.update(|s| {
            if match actor {
                Actor::Viewer(id) => s.holder == Some(id),
                Actor::Agent => s.page.owner == Owner::Agent,
            } {
                s.give(None);
            }
        });
        self.pointer.send_replace(None);
    }

    pub fn control(&self, actor: Actor) -> Result<(), RpcError> {
        self.available()?;
        if !self.state.borrow().permits(actor) {
            return Err(ErrorCode::BrowserControlled.into());
        }
        Ok(())
    }

    pub fn may_view(&self, viewer: Uuid) -> Result<(), RpcError> {
        if self.state.borrow().holder.is_some_and(|id| id != viewer) {
            return Err(ErrorCode::BrowserControlled.into());
        }
        self.available()
    }

    pub fn logs(&self) -> Vec<LogLine> {
        self.logs.locked().iter().cloned().collect()
    }

    pub(super) fn invalidate(&self) {
        self.update(|s| {
            s.page.closed = true;
            s.page.loading = false;
            s.page.generation += 1;
        });
        self.paint.send_replace(None);
        self.recording.locked().take();
    }
}
