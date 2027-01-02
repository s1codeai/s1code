use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use s1_protocol::browser::BrowserSettings;
use s1_protocol::{ErrorCode, RpcError};
use serde_json::json;

use super::cdp::{Browser, Session};
use super::{Browsers, inspect, runtime};

const WIDTH: u32 = 720;
const HEIGHT: u32 = 480;
const DENSITY: f64 = 1.75;
const QUALITY: u32 = 82;
const SHOT_LIMIT: Duration = Duration::from_secs(15);
const IDLE: Duration = Duration::from_secs(20);

const SETTLED: &str = include_str!("settled.js");
const FRAME: &str = include_str!("frame.js");

#[derive(Default)]
pub(super) struct Camera {
    browser: tokio::sync::Mutex<Option<Browser>>,
    uses: AtomicU64,
}

impl Camera {
    async fn page(&self, settings: &BrowserSettings, home: &Path) -> Result<Session, RpcError> {
        self.uses.fetch_add(1, Ordering::Relaxed);
        let mut held = self.browser.lock().await;
        if let Some(browser) = held.as_ref().filter(|browser| browser.live()) {
            return browser.new_window().await;
        }
        let browser = held.insert(runtime::camera(settings, home).await?);
        browser.new_window().await
    }

    async fn take(
        &self,
        settings: &BrowserSettings,
        home: &Path,
        url: &str,
        scene: Scene,
    ) -> Result<Vec<u8>, RpcError> {
        let session = self.page(settings, home).await?;
        let taken = tokio::time::timeout(SHOT_LIMIT, scene.take(&session, url))
            .await
            .unwrap_or_else(|_| Err(ErrorCode::BrowserTimeout.into()));
        if let Err(error) = session.close().await {
            tracing::debug!(%error, "cover page close failed");
        }
        taken
    }

    pub(super) async fn close(&self) {
        if let Some(browser) = self.browser.lock().await.take() {
            browser.shutdown().await;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    Page { dark: bool },
    Video,
}

impl Scene {
    async fn take(self, session: &Session, url: &str) -> Result<Vec<u8>, RpcError> {
        let data = match self {
            Self::Page { dark } => page(session, url, dark).await?,
            Self::Video => frame(session, url).await?,
        };
        STANDARD
            .decode(data)
            .map_err(|_| ErrorCode::BrowserFailed.into())
    }
}

async fn page(session: &Session, url: &str, dark: bool) -> Result<String, RpcError> {
    let scheme = if dark { "dark" } else { "light" };
    session
        .call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":WIDTH,"height":HEIGHT,"deviceScaleFactor":DENSITY,"mobile":false}),
        )
        .await?;
    session
        .call(
            "Emulation.setEmulatedMedia",
            json!({"features":[
                {"name":"prefers-color-scheme","value":scheme},
                {"name":"prefers-reduced-motion","value":"reduce"}
            ]}),
        )
        .await?;
    let opened = session.call("Page.navigate", json!({"url":url})).await?;
    if opened["errorText"].is_string() {
        return Err(ErrorCode::BrowserFailed.into());
    }
    session.evaluate(SETTLED, None).await?;
    inspect::shot(session, json!({"format":"jpeg","quality":QUALITY})).await
}

async fn frame(session: &Session, url: &str) -> Result<String, RpcError> {
    let width = f64::from(WIDTH) * DENSITY;
    let quality = f64::from(QUALITY) / 100.0;
    let picture = session
        .evaluate(
            &format!("({FRAME})({},{width},{quality})", json!(url)),
            None,
        )
        .await?;
    picture
        .as_str()
        .and_then(|data| data.split_once(','))
        .map(|(_, data)| data.to_owned())
        .ok_or_else(|| ErrorCode::BrowserFailed.into())
}

impl Browsers {
    pub(crate) async fn picture(
        self: &Arc<Self>,
        settings: &BrowserSettings,
        home: &Path,
        url: &str,
        scene: Scene,
    ) -> Result<Vec<u8>, RpcError> {
        let taken = self.camera.take(settings, home, url, scene).await;
        self.rest();
        taken
    }

    fn rest(self: &Arc<Self>) {
        let last = self.camera.uses.fetch_add(1, Ordering::Relaxed) + 1;
        let host = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(IDLE).await;
            if let Some(host) = host.upgrade()
                && host.camera.uses.load(Ordering::Relaxed) == last
            {
                host.camera.close().await;
            }
        });
    }
}
