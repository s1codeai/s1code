use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};

use s1_protocol::browser::{BrowserSettings, LogLine, OpenParams, Page};
use s1_protocol::ids::BrowserId;
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::watch;

use super::cdp::Session;
use super::{Browsers, ProfileKey};
use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub page: Page,
    pub dom_ready: bool,
}

pub(crate) struct Tab {
    pub id: BrowserId,
    pub thread: s1_protocol::ThreadId,
    pub(super) key: ProfileKey,
    pub(super) host: Weak<Browsers>,
    pub(super) session: Session,
    pub(crate) state: watch::Sender<State>,
    pub(super) logs: Mutex<VecDeque<LogLine>>,
    pub(super) automation: tokio::sync::Mutex<()>,
    pub(super) cancel: watch::Sender<()>,
    pub(super) viewport: tokio::sync::Mutex<()>,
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
    ) -> Arc<Self> {
        let (width, height) = settings.viewport.size(params.width, params.height);
        let id = BrowserId::new();
        let page = Page {
            thread_id: params.thread_id,
            tab_id: id.clone(),
            profile: (key.source != s1_protocol::browser::BrowserSource::Connected)
                .then(|| key.profile.clone()),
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
            document: 1,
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
            })
            .0,
            logs: Mutex::default(),
            viewport: tokio::sync::Mutex::const_new(()),
            automation: tokio::sync::Mutex::const_new(()),
            cancel: watch::channel(()).0,
            refreshing: AtomicBool::new(false),
            history: Mutex::default(),
            main_frame: Mutex::default(),
            navigation: Mutex::default(),
            world: tokio::sync::Mutex::const_new(None),
        });
        tab.session.listen(tab.clone());
        tab
    }

    pub(crate) fn snapshot(&self) -> Page {
        self.state.borrow().page.clone()
    }

    pub fn available(&self) -> Result<(), RpcError> {
        if self.state.borrow().page.closed {
            return Err(ErrorCode::BrowserClosed.into());
        }
        Ok(())
    }

    pub(super) fn update(&self, edit: impl FnOnce(&mut State)) {
        self.state.send_if_modified(|state| {
            let before = state.clone();
            edit(state);
            *state != before
        });
    }

    pub fn logs(&self) -> Vec<LogLine> {
        self.logs.locked().iter().cloned().collect()
    }

    pub(super) fn invalidate(&self) {
        self.update(|s| {
            s.page.closed = true;
            s.page.loading = false;
        });
        self.cancel.send_replace(());
    }
}
