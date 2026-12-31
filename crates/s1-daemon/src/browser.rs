mod actions;
pub(crate) mod automation;
mod cdp;
mod events;
mod inspect;
mod runtime;
mod tab;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use s1_protocol::browser::{
    BrowserSettings, BrowserSource, INCOGNITO, OpenParams, Page, PreviewNotice,
};
use s1_protocol::ids::BrowserId;
use s1_protocol::{ErrorCode, ProjectId, RpcError, ThreadId};
use tokio::sync::broadcast;

use self::cdp::{Browser, ProfileDir};
pub(crate) use self::tab::Tab;
use crate::engine::Engine;
use crate::sync::LockExt;

const MAX_THREAD_TABS: usize = 24;
const MAX_PROCESSES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProfileKey {
    project: ProjectId,
    profile: String,
    source: BrowserSource,
    value: String,
    private: Option<ThreadId>,
}

fn profile_root(home: &Path, id: &str) -> PathBuf {
    home.join("browser")
        .join("profiles")
        .join(s1_protocol::remote::token_digest(id.as_bytes()))
}

impl ProfileKey {
    fn value(settings: &BrowserSettings) -> &str {
        match settings.source {
            BrowserSource::Connected => &settings.endpoint,
            BrowserSource::Executable => &settings.executable,
            BrowserSource::Automatic | BrowserSource::Managed | BrowserSource::Disabled => "",
        }
    }

    fn matches(&self, settings: &BrowserSettings) -> bool {
        settings.allows_agent(&self.project)
            && self.source == settings.source
            && self.value == Self::value(settings)
    }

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

#[derive(Default)]
pub(crate) struct Browsers {
    runtime: tokio::sync::Mutex<()>,
    processes: tokio::sync::Mutex<HashMap<ProfileKey, Browser>>,
    tabs: Mutex<BTreeMap<BrowserId, Arc<Tab>>>,
    watchers: Mutex<HashMap<ThreadId, broadcast::Sender<PreviewNotice>>>,
}

impl Browsers {
    pub(crate) fn notify(&self, thread: &ThreadId, notice: PreviewNotice) {
        if let Some(sender) = self.watchers.locked().get(thread) {
            let _ = sender.send(notice);
        }
    }

    pub(crate) fn subscribe(&self, thread: &ThreadId) -> broadcast::Receiver<PreviewNotice> {
        let mut watchers = self.watchers.locked();
        watchers.retain(|_, tx| tx.receiver_count() > 0);
        watchers
            .entry(thread.clone())
            .or_insert_with(|| broadcast::channel(32).0)
            .subscribe()
    }

    pub(crate) fn pages(&self, thread: &ThreadId) -> Vec<Page> {
        self.matching(|tab| &tab.thread == thread)
            .into_iter()
            .map(|tab| tab.snapshot())
            .filter(|page| !page.closed)
            .collect()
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

    fn matching(&self, predicate: impl Fn(&Tab) -> bool) -> Vec<Arc<Tab>> {
        self.tabs
            .locked()
            .values()
            .filter(|tab| predicate(tab))
            .cloned()
            .collect()
    }

    pub(crate) fn release_agent(&self, thread: &ThreadId) {
        for tab in self.matching(|t| &t.thread == thread) {
            tab.cancel.send_replace(());
        }
    }

    pub(crate) fn apply_settings(self: &Arc<Self>, settings: &BrowserSettings) {
        self.close_matching(|tab| !tab.key.matches(settings));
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
        self.close_matching(|tab| &tab.thread == thread);
    }

    fn close_matching(self: &Arc<Self>, matches: impl Fn(&Tab) -> bool) {
        for tab in self.matching(matches) {
            tab.invalidate();
            let host = self.clone();
            tokio::spawn(async move {
                if let Err(error) = host.close(tab.clone()).await {
                    tracing::warn!(tab=%tab.id, %error,"browser close failed");
                }
            });
        }
    }

    pub(crate) async fn close(&self, tab: Arc<Tab>) -> Result<(), RpcError> {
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
            if tab.key.source == BrowserSource::Connected
                && let Err(error) = tab.session.close().await
            {
                tracing::warn!(tab=%tab.id, %error, "could not close attached browser tab");
            }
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
    ) -> Result<(ProfileKey, BrowserSettings, Option<url::Url>), RpcError> {
        let thread = self.store().thread(&params.thread_id)?;
        if thread.archived {
            return Err(ErrorCode::ThreadChanged.into());
        }
        let settings = self.settings().browser;
        if !settings.allows_agent(&thread.project_id) {
            return Err(ErrorCode::BrowserBlocked.into());
        }
        let url = match params.address.trim() {
            "" => None,
            text => Some(actions::agent_url(text)?),
        };
        let profile = if settings.source == BrowserSource::Connected {
            if params.profile.is_some() {
                return Err(ErrorCode::BrowserBlocked.into());
            }
            INCOGNITO.into()
        } else {
            params
                .profile
                .clone()
                .unwrap_or_else(|| settings.default_profile.clone())
        };
        if !settings.has_profile(&profile) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let key = ProfileKey {
            source: settings.source,
            value: ProfileKey::value(&settings).into(),
            project: thread.project_id,
            private: (profile == INCOGNITO).then(|| thread.thread_id.clone()),
            profile,
        };
        Ok((key, settings, url))
    }

    pub(crate) async fn open_browser(&self, params: OpenParams) -> Result<Page, RpcError> {
        let host = &self.browsers;
        let home = self.home();
        self.browser_target(&params)?;
        let (_, _reservation) = self.reserve_thread(&params.thread_id).await?;
        let mut processes = host.processes.lock().await;
        let (key, settings, url) = self.browser_target(&params)?;
        if host.matching(|tab| tab.thread == params.thread_id).len() >= MAX_THREAD_TABS {
            return Err(ErrorCode::ServerBusy.into());
        }
        processes.retain(|_, browser| browser.live());
        if !processes.contains_key(&key) {
            if processes.len() >= MAX_PROCESSES {
                return Err(ErrorCode::ServerBusy.into());
            }
            let browser = runtime::start(&key, &settings, &home).await?;
            processes.insert(key.clone(), browser);
        }
        let browser = processes.get(&key).ok_or(ErrorCode::BrowserClosed)?;
        let opened = async {
            if !key.matches(&self.settings().browser) {
                return Err(ErrorCode::BrowserBlocked.into());
            }
            let session = browser.new_page().await?;
            let tab = Tab::new(host, session, key.clone(), params, &settings);
            let ready = tab.initialize().await.and_then(|()| {
                let mut tabs = host.tabs.locked();
                if !key.matches(&self.settings().browser) {
                    return Err(ErrorCode::BrowserBlocked.into());
                }
                tab.available()?;
                tabs.insert(tab.id.clone(), tab.clone());
                Ok(())
            });
            if let Err(error) = ready {
                if let Err(cleanup) = tab.session.close().await {
                    tracing::debug!(%cleanup,"browser initialization cleanup failed");
                }
                return Err(error);
            }
            if let Some(url) = url {
                tab.start_navigation(url);
            }
            Ok(tab.snapshot())
        }
        .await;
        if opened.is_err()
            && !host.tabs.locked().values().any(|t| t.key == key)
            && let Some(browser) = processes.remove(&key)
        {
            browser.shutdown().await;
        }
        opened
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
        let tab = Tab::new(&host, session, self.key.clone(), params, &settings);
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
        tokio::try_join!(biased; tab.initialize(),tab.session.resume())?;
        {
            let mut tabs = host.tabs.locked();
            tab.available()?;
            self.available()?;
            if !tabs.contains_key(&self.id) {
                return Err(ErrorCode::BrowserClosed.into());
            }
            tabs.insert(tab.id.clone(), tab.clone());
        }
        tab.refresh_history();
        Ok(())
    }
}
