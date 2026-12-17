mod actions;
pub(crate) mod automation;
mod cdp;
mod events;
mod inspect;
mod recording;
mod runtime;
mod tab;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use s1_protocol::browser::{BrowserSettings, INCOGNITO, OpenParams, Page, PageList, Tab as Target};
use s1_protocol::ids::BrowserId;
use s1_protocol::{ErrorCode, ProjectId, RpcError, ThreadId};
use tokio::sync::watch;
use uuid::Uuid;

use self::cdp::{Browser, ProfileDir};
pub(crate) use self::tab::{Actor, Tab};
use crate::engine::Engine;
use crate::sync::LockExt;

const MAX_THREAD_TABS: usize = 24;
const MAX_PROCESSES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProfileKey {
    project: ProjectId,
    profile: String,
    private: Option<ThreadId>,
}

fn profile_root(home: &Path, id: &str) -> PathBuf {
    home.join("browser")
        .join("profiles")
        .join(s1_protocol::remote::token_digest(id.as_bytes()))
}

impl ProfileKey {
    fn dir(&self, home: &Path) -> Result<ProfileDir, RpcError> {
        if self.private.is_some() || home.as_os_str().is_empty() {
            return tempfile::Builder::new()
                .prefix("s1-browser-")
                .tempdir()
                .map(ProfileDir::Private)
                .map_err(RpcError::internal);
        }
        let dir = profile_root(home, &self.profile).join(s1_protocol::remote::token_digest(
            self.project.as_str().as_bytes(),
        ));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(&dir)
            .map_err(RpcError::internal)?;
        Ok(ProfileDir::Saved(dir))
    }
}

type Presentation = Option<(Uuid, BrowserId)>;

#[derive(Default)]
pub(crate) struct Browsers {
    runtime: runtime::Runtime,
    processes: tokio::sync::Mutex<HashMap<ProfileKey, Browser>>,
    tabs: Mutex<BTreeMap<BrowserId, Arc<Tab>>>,
    watchers: Mutex<HashMap<ThreadId, watch::Sender<Presentation>>>,
}

impl Browsers {
    fn notify(&self, thread: &ThreadId, show: Option<BrowserId>) {
        let mut watchers = self.watchers.locked();
        if let Some(sender) = watchers.get(thread) {
            if sender.receiver_count() == 0 {
                watchers.remove(thread);
            } else {
                sender.send_modify(|last| {
                    if let Some(id) = show {
                        *last = Some((Uuid::new_v4(), id));
                    }
                });
            }
        }
    }

    pub(crate) fn show(&self, tab: &Tab) {
        self.notify(&tab.thread, Some(tab.id.clone()));
    }

    pub(crate) fn watch(&self, thread: &ThreadId) -> watch::Receiver<Presentation> {
        let mut watchers = self.watchers.locked();
        watchers.retain(|_, tx| tx.receiver_count() > 0);
        watchers
            .entry(thread.clone())
            .or_insert_with(|| watch::channel(None).0)
            .subscribe()
    }

    pub(crate) fn pages(
        &self,
        thread: &ThreadId,
        viewer: Uuid,
        show: Option<BrowserId>,
    ) -> PageList {
        let tabs = self
            .tabs
            .locked()
            .values()
            .filter_map(|tab| {
                if &tab.thread != thread {
                    return None;
                }
                let page = tab.page(viewer);
                (!page.closed).then_some(page)
            })
            .collect();
        PageList { tabs, show }
    }

    pub(crate) fn get(&self, thread: &ThreadId, tab: &BrowserId) -> Result<Arc<Tab>, RpcError> {
        let handle = self
            .tabs
            .locked()
            .get(tab)
            .filter(|t| &t.thread == thread)
            .cloned()
            .ok_or(ErrorCode::BrowserClosed)?;
        handle.available()?;
        Ok(handle)
    }

    pub(crate) fn target(&self, params: &Target) -> Result<Arc<Tab>, RpcError> {
        self.get(&params.thread_id, &params.tab_id)
    }

    fn matching(&self, predicate: impl Fn(&Tab) -> bool) -> Vec<Arc<Tab>> {
        self.tabs
            .locked()
            .values()
            .filter(|tab| predicate(tab))
            .cloned()
            .collect()
    }

    pub(crate) fn release(&self, viewer: Uuid) {
        for tab in self.matching(|t| t.state.borrow().holder == Some(viewer)) {
            tab.give_up(Actor::Viewer(viewer));
        }
    }

    pub(crate) fn release_agent(&self, thread: &ThreadId) {
        for tab in self.matching(|t| {
            &t.thread == thread && t.state.borrow().page.owner == s1_protocol::browser::Owner::Agent
        }) {
            tab.give_up(Actor::Agent);
        }
    }

    pub(crate) fn apply_settings(&self, settings: &BrowserSettings) {
        for tab in self.matching(|t| !settings.allows_agent(&t.key.project)) {
            tab.give_up(Actor::Agent);
        }
    }

    pub(crate) async fn reserve_profile(&self, id: &str) -> Result<impl Drop + '_, RpcError> {
        let guard = self.processes.lock().await;
        if guard.keys().any(|key| key.profile == id) {
            return Err(ErrorCode::BrowserProfileInUse.into());
        }
        Ok(guard)
    }

    pub(crate) fn remove_profile_data(&self, home: &Path, id: &str) {
        if home.as_os_str().is_empty() {
            return;
        }
        let dir = profile_root(home, id);
        if let Err(err) = std::fs::remove_dir_all(&dir)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::error!(profile=id, %err, "browser profile cleanup failed");
        }
    }

    pub(crate) fn close_thread(self: &Arc<Self>, thread: &ThreadId) {
        for tab in self.matching(|tab| &tab.thread == thread) {
            tab.invalidate();
            let host = self.clone();
            tokio::spawn(async move {
                if let Err(error) = host.close(tab.clone(), None).await {
                    tracing::warn!(tab=%tab.id, %error,"browser close failed");
                }
            });
        }
    }

    pub(crate) async fn close(&self, tab: Arc<Tab>, actor: Option<Actor>) -> Result<(), RpcError> {
        let _order = tab.operation.lock().await;
        match actor {
            Some(Actor::Viewer(viewer)) => tab.may_view(viewer)?,
            Some(Actor::Agent) => {
                tab.control(Actor::Agent)?;
                let page = tab.snapshot();
                if !tab.created_by_agent
                    || page.recording
                    || page.owner != s1_protocol::browser::Owner::Agent
                {
                    return Err(ErrorCode::BrowserBlocked.into());
                }
            }
            None => (),
        }
        tab.invalidate();
        let result = tab.session.close().await;
        self.forget(&tab.id).await;
        result
    }

    async fn forget(&self, id: &BrowserId) {
        let mut processes = self.processes.lock().await;
        let Some(tab) = self.tabs.locked().remove(id) else {
            return;
        };
        self.notify(&tab.thread, None);
        if !self.tabs.locked().values().any(|t| t.key == tab.key)
            && let Some(browser) = processes.remove(&tab.key)
        {
            browser.shutdown().await;
        }
    }

    pub(crate) async fn shutdown(&self) {
        let processes = std::mem::take(&mut *self.processes.lock().await);
        let tabs = std::mem::take(&mut *self.tabs.locked());
        for tab in tabs.values() {
            tab.invalidate();
        }
        for browser in processes.into_values() {
            browser.shutdown().await;
        }
    }
}

impl Engine {
    fn browser_target(
        &self,
        params: &OpenParams,
        actor: Actor,
    ) -> Result<(ProfileKey, BrowserSettings, Option<url::Url>), RpcError> {
        let thread = self.store().thread(&params.thread_id)?;
        if thread.archived {
            return Err(ErrorCode::ThreadChanged.into());
        }
        let settings = self.settings().browser;
        let agent = actor == Actor::Agent;
        if agent && !settings.allows_agent(&thread.project_id) {
            return Err(ErrorCode::BrowserBlocked.into());
        }
        let url = match params.address.trim() {
            "" => None,
            text if agent => Some(actions::agent_url(text)?),
            text => Some(settings.address(text).ok_or(ErrorCode::BrowserBlocked)?),
        };
        let profile = params
            .profile
            .clone()
            .unwrap_or_else(|| settings.default_profile.clone());
        if !settings.has_profile(&profile) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let key = ProfileKey {
            project: thread.project_id,
            private: (profile == INCOGNITO).then(|| thread.thread_id.clone()),
            profile,
        };
        Ok((key, settings, url))
    }

    pub(crate) async fn open_browser(
        &self,
        params: OpenParams,
        actor: Actor,
    ) -> Result<Page, RpcError> {
        let host = &self.browsers;
        let home = self.home();
        self.browser_target(&params, actor)?;
        let binary = host.runtime.prepare(&home).await?;
        let (_, _reservation) = self.reserve_thread(&params.thread_id).await?;
        let mut processes = host.processes.lock().await;
        let (key, settings, url) = self.browser_target(&params, actor)?;
        let agent = actor == Actor::Agent;
        if host.matching(|tab| tab.thread == params.thread_id).len() >= MAX_THREAD_TABS {
            return Err(ErrorCode::ServerBusy.into());
        }
        processes.retain(|_, browser| browser.live());
        if !processes.contains_key(&key) {
            if processes.len() >= MAX_PROCESSES {
                return Err(ErrorCode::ServerBusy.into());
            }
            let browser = Browser::launch(key.dir(&home)?, &binary).await?;
            processes.insert(key.clone(), browser);
        }
        let browser = processes.get(&key).ok_or(ErrorCode::BrowserClosed)?;
        let opened = async {
            let session = browser.new_page().await?;
            let tab = Tab::new(host, session, key.clone(), params, &settings, agent);
            if let Err(error) = tab.initialize(url).await {
                if let Err(cleanup) = tab.session.close().await {
                    tracing::debug!(%cleanup,"browser initialization cleanup failed");
                }
                return Err(error);
            }
            tab.available()?;
            Ok(tab)
        }
        .await;
        if opened.is_err()
            && !host.tabs.locked().values().any(|t| t.key == key)
            && let Some(browser) = processes.remove(&key)
        {
            browser.shutdown().await;
        }
        let tab = opened?;
        let page = tab.snapshot();
        host.tabs.locked().insert(tab.id.clone(), tab);
        host.notify(&page.thread_id, None);
        Ok(page)
    }
}

impl Tab {
    async fn adopt(self: Arc<Self>, session: cdp::Session) {
        let Some(host) = self.host.upgrade() else {
            if let Err(error) = session.close().await {
                tracing::debug!(%error,"orphaned browser popup closed");
            }
            return;
        };
        let page = self.snapshot();
        let original = |size| (size * u32::from(page.zoom) + 50) / 100;
        let params = OpenParams {
            thread_id: self.thread.clone(),
            profile: Some(self.key.profile.clone()),
            address: String::new(),
            width: original(page.width),
            height: original(page.height),
            pixel_ratio: page.pixel_ratio,
        };
        let settings = BrowserSettings {
            viewport: page.viewport,
            zoom: page.zoom,
            appearance: page.appearance,
            ..BrowserSettings::default()
        };
        let tab = Tab::new(
            &host,
            session,
            self.key.clone(),
            params,
            &settings,
            page.owner == s1_protocol::browser::Owner::Agent,
        );
        if let Err(err) = self.admit_popup(&host, &tab).await {
            tracing::debug!(tab=%self.id, %err, "browser popup could not be attached");
            if let Err(error) = tab.session.close().await {
                tracing::debug!(%error,"browser popup cleanup failed");
            }
        }
    }

    async fn admit_popup(&self, host: &Browsers, tab: &Arc<Self>) -> Result<(), RpcError> {
        let _order = host.processes.lock().await;
        self.available()?;
        if host.matching(|t| t.thread == self.thread).len() >= MAX_THREAD_TABS {
            return Err(ErrorCode::ServerBusy.into());
        }
        tokio::try_join!(biased; tab.initialize(None),tab.session.resume())?;
        tab.available()?;
        self.available()?;
        {
            let mut tabs = host.tabs.locked();
            if !tabs.contains_key(&self.id) {
                return Err(ErrorCode::BrowserClosed.into());
            }
            let state = self.state.borrow();
            tab.update(|s| {
                s.holder = state.holder;
                s.page.owner = state.page.owner;
            });
            tabs.insert(tab.id.clone(), tab.clone());
        }
        tab.refresh_history();
        host.show(tab);
        Ok(())
    }
}
