use std::sync::Arc;
use std::sync::atomic::Ordering;

use s1_protocol::browser::{LogKind, LogLine, Point, web_url};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::sync::LockExt;

use super::cdp::EventSink;
use super::tab::{Paint, Tab};

const MAX_LOGS: usize = 160;
const MAX_LINE: usize = 768;
const MAX_JPEG: usize = 8 * 1024 * 1024;

fn clean_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect()
}

impl EventSink for Tab {
    fn event(self: Arc<Self>, method: &str, params: Value) {
        match method {
            "Page.screencastFrame" => self.screencast_frame(params),
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                if let Some(id) = params["frame"]["id"].as_str() {
                    *self.main_frame.locked() = id.to_owned();
                }
                self.navigated(&params["frame"]["url"], true);
                if !self.state.borrow().page.loading {
                    self.refresh_history();
                }
            }
            "Page.navigatedWithinDocument" if self.main(&params) => {
                self.navigated(&params["url"], false);
                self.refresh_history();
            }
            "Page.frameStartedLoading" if self.main(&params) => {
                self.update(|s| {
                    s.page.loading = true;
                    s.dom_ready = false;
                    s.page.failure = None;
                });
            }
            "Page.frameStoppedLoading" if self.main(&params) => {
                self.update(|s| s.page.loading = false);
                self.refresh_history();
            }
            "Page.domContentEventFired" => self.update(|s| s.dom_ready = true),
            "Page.loadEventFired" => self.refresh_history(),
            "Page.javascriptDialogOpening" => self.dialog_opened(&params),
            "Page.javascriptDialogClosed" => self.update(|s| {
                s.page.dialog = None;
                s.page.prompt = None;
            }),
            "Network.responseReceived" => self.response_log(&params["response"]),
            "Network.requestWillBeSent" if params["type"] == "Document" && self.main(&params) => {
                let id = params["requestId"].as_str().map(str::to_owned);
                let mut prior = self.navigation.locked();
                if *prior != id {
                    self.logs.locked().clear();
                    *prior = id;
                }
            }
            "Network.loadingFailed"
                if params["type"] == "Document" && params["canceled"] != true =>
            {
                self.document_error(&params);
            }
            "Runtime.bindingCalled" if params["name"] == "s1TabTitle" => {
                if let Some(value) = params["payload"].as_str()
                    && let Ok([url, title]) = serde_json::from_str::<[String; 2]>(value)
                {
                    self.title_changed(&url, &title);
                }
            }
            "Runtime.consoleAPICalled" => self.console_log(&params),
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                self.log(
                    LogKind::Error,
                    details["exception"]["description"]
                        .as_str()
                        .or_else(|| details["text"].as_str())
                        .unwrap_or_default(),
                );
            }
            "Target.targetInfoChanged" => {
                let info = &params["targetInfo"];
                if let (Some(url), Some(title)) = (info["url"].as_str(), info["title"].as_str())
                    && !title.is_empty()
                    && title != url
                {
                    self.title_changed(url, title);
                }
            }
            "Target.attachedToTarget" => {
                if let (Some(id), Some(target)) = (
                    params["sessionId"].as_str(),
                    params["targetInfo"]["targetId"].as_str(),
                ) {
                    let session = self.session.popup(target.into(), id.into());
                    tokio::spawn(async move {
                        self.adopt(session).await;
                    });
                }
            }
            _unobserved => (),
        }
    }

    fn target(&self) -> &str {
        self.session.target()
    }

    fn disconnected(&self) {
        self.invalidate();
        if let Some(host) = self.host.upgrade() {
            let id = self.id.clone();
            tokio::spawn(async move { host.forget(&id).await });
        }
    }
}

impl Tab {
    fn screencast_frame(&self, mut params: Value) {
        if let Err(error) = self.session.post(
            "Page.screencastFrameAck",
            json!({"sessionId":params["sessionId"]}),
        ) {
            tracing::debug!(tab=%self.id, %error, "browser frame acknowledgement failed");
        }
        if let Value::String(jpeg) = params["data"].take() {
            let meta = &params["metadata"];
            let scroll = meta["scrollOffsetX"]
                .as_f64()
                .zip(meta["scrollOffsetY"].as_f64())
                .map(|(x, y)| Point { x, y });
            self.paint(jpeg, false, scroll);
        }
    }

    fn dialog_opened(&self, params: &Value) {
        let bounded = |field: &str, length| {
            params[field]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(length)
                .collect()
        };
        self.update(|s| {
            s.page.dialog = Some(bounded("message", 512));
            s.page.prompt = (params["type"] == "prompt").then(|| bounded("defaultPrompt", 2048));
        });
    }

    fn title_changed(&self, url: &str, title: &str) {
        self.update(|s| {
            if s.page.url == url {
                s.page.title = clean_title(title)
            }
        });
    }

    fn document_error(&self, params: &Value) {
        let Some(id) = params["requestId"].as_str() else {
            return;
        };
        if self.navigation.locked().as_deref() == Some(id)
            && let Some(reason) = params["errorText"].as_str()
        {
            self.update(|s| s.page.failure = Some(reason.chars().take(120).collect()));
        }
    }

    fn main(&self, params: &Value) -> bool {
        params["frameId"].as_str() == Some(self.main_frame.locked().as_str())
    }

    fn navigated(&self, url: &Value, new_document: bool) {
        let url = url.as_str().unwrap_or_default();
        self.update(|s| {
            s.page.document += 1;
            if new_document {
                s.page.title.clear();
            }
            if web_url(url).is_some() {
                s.page.url = url.to_owned();
            }
        });
        self.pointer.send_replace(None);
    }

    pub(super) fn refresh_history(self: &Arc<Self>) {
        if self.refreshing.swap(true, Ordering::AcqRel) {
            return;
        }
        let tab = self.clone();
        tokio::spawn(async move {
            tab.refreshing.store(false, Ordering::Release);
            let page = tab.snapshot();
            match tab
                .session
                .call("Page.getNavigationHistory", json!({}))
                .await
            {
                Ok(history) => tab.history_changed(page.document, &history),
                Err(error) => tracing::debug!(%error, tab=%tab.id, "browser history unavailable"),
            }
        });
    }

    pub(super) fn history_changed(&self, document: u64, history: &Value) {
        let Some(entries) = history["entries"].as_array() else {
            return;
        };
        let Some(index) = history["currentIndex"].as_u64().map(|n| n as usize) else {
            return;
        };
        let Some(current) = entries.get(index) else {
            return;
        };
        let visit = |entry: &Value| {
            entry["url"].as_str().and_then(web_url)?;
            entry["id"].as_i64()
        };
        let back = entries[..index].iter().rev().find_map(visit);
        let forward = entries[index + 1..].iter().find_map(visit);
        self.update(|s| {
            if s.page.document != document {
                return;
            }
            *self.history.locked() = (back, forward);
            s.page.can_go_back = back.is_some();
            s.page.can_go_forward = forward.is_some();
            if let Some(url) = current["url"].as_str().and_then(web_url) {
                s.page.url = url.into();
            }
            if let Some(title) = current["title"].as_str().filter(|title| !title.is_empty()) {
                s.page.title = clean_title(title);
            }
        });
    }

    fn log(&self, kind: LogKind, text: &str) {
        let mut logs = self.logs.locked();
        if logs.len() == MAX_LOGS {
            logs.pop_front();
        }
        logs.push_back(LogLine {
            kind,
            text: text.chars().take(MAX_LINE).collect(),
        });
    }

    fn response_log(&self, response: &Value) {
        let Some(mut url) = response["url"].as_str().and_then(web_url) else {
            return;
        };
        url.set_query(None);
        url.set_fragment(None);
        if let Some(status) = response["status"].as_u64() {
            self.log(LogKind::Network, &format!("{status}  {url}"));
        }
    }

    fn console_log(&self, params: &Value) {
        let Some(args) = params["args"].as_array() else {
            return;
        };
        let text = args
            .iter()
            .take(16)
            .filter_map(|arg| {
                arg["value"]
                    .as_str()
                    .or_else(|| arg["description"].as_str())
                    .or_else(|| arg["type"].as_str())
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.log(
            match params["type"].as_str() {
                Some("error" | "assert") => LogKind::Error,
                Some("warning") => LogKind::Warning,
                _level => LogKind::Console,
            },
            &text,
        );
    }

    fn paint(&self, jpeg: String, still: bool, scroll: Option<Point>) {
        if jpeg.len() > MAX_JPEG || self.paint.receiver_count() == 0 {
            return;
        }
        let s = self.state.borrow();
        let page = &s.page;
        if page.closed || page.url.is_empty() || (!still && !s.dom_ready && page.loading) {
            return;
        }
        let changed = self.paint.send_if_modified(|prior| {
            let previous = prior.as_ref().filter(|p| p.document == page.document);
            let scroll = scroll.or_else(|| previous.and_then(|p| p.scroll));
            if previous.is_some_and(|p| p.scroll == scroll && p.jpeg == jpeg) {
                return false;
            }
            *prior = Some(Arc::new(Paint {
                frame_id: self.next_frame.fetch_add(1, Ordering::Relaxed),
                width: page.width,
                height: page.height,
                document: page.document,
                scroll,
                jpeg,
            }));
            true
        });
        if !still && changed && page.pixel_ratio > 1 {
            self.motion.send_modify(|n| *n += 1);
        }
    }

    pub(super) async fn ensure_paint(&self) -> Result<(), RpcError> {
        self.available()?;
        let document = self.state.borrow().page.document;
        if self.paint.receiver_count() == 0
            || self
                .paint
                .borrow()
                .as_ref()
                .is_some_and(|pic| pic.document == document)
        {
            return Ok(());
        }
        self.still(document).await
    }

    async fn still(&self, document: u64) -> Result<(), RpcError> {
        let activity = *self.motion.borrow();
        let jpeg = self
            .capture(json!({"format":"jpeg","quality":92,"fromSurface":true}))
            .await?;
        let unchanged =
            self.state.borrow().page.document == document && *self.motion.borrow() == activity;
        if unchanged {
            self.paint(jpeg, true, None);
        }
        Ok(())
    }

    async fn start_paint(&self) -> Result<bool, RpcError> {
        let mut active = self.screen.lock().await;
        if *active || self.paint.receiver_count() == 0 {
            return Ok(false);
        }
        let mut pages = self.state.subscribe();
        tokio::select! {
            result = pages.wait_for(|s| s.page.closed || (!s.page.url.is_empty() && (s.dom_ready || !s.page.loading))) => {
                result.map_err(|_|ErrorCode::BrowserClosed)?;
            }
            _ = self.paint.closed() => return Ok(false),
        }
        self.available()?;
        self.session.call("Page.bringToFront", json!({})).await?;
        self.session
            .call(
                "Page.startScreencast",
                json!({"format":"jpeg","quality":86,"everyNthFrame":1}),
            )
            .await?;
        *active = true;
        Ok(true)
    }

    async fn stop_paint(&self) -> bool {
        let mut active = self.screen.lock().await;
        if self.paint.receiver_count() > 0 {
            return false;
        }
        *active = false;
        self.paint.send_replace(None);
        if self.available().is_ok()
            && let Err(error) = self.session.call("Page.stopScreencast", json!({})).await
        {
            tracing::debug!(tab=%self.id,%error,"stopping browser stream failed");
        }
        true
    }

    pub(crate) fn observe(self: &Arc<Self>) -> watch::Receiver<Option<Arc<Paint>>> {
        let receiver = self.paint.subscribe();
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            let Some(tab) = weak.upgrade() else { return };
            match tab.start_paint().await {
                Ok(false) => return,
                Ok(true) => (),
                Err(error) => {
                    if tab.available().is_ok() {
                        tracing::warn!(tab=%tab.id, ?error, "browser stream failed");
                        tab.update(|s| {
                            s.page.failure = Some(ErrorCode::BrowserFailed.as_str().into())
                        });
                    }
                    return;
                }
            }
            let mut pages = tab.state.subscribe();
            pages.mark_changed();
            let mut epoch = 0;
            let mut motion = tab.motion.subscribe();
            let mut sharpen = None;
            loop {
                tokio::select! {
                    ()=tab.paint.closed()=>if tab.stop_paint().await {break},
                    changed=motion.changed()=>{
                        if changed.is_err() {break}
                        sharpen=Some(tokio::time::Instant::now()+std::time::Duration::from_millis(150));
                    },
                    ()=async {
                        if let Some(when)=sharpen { tokio::time::sleep_until(when).await }
                        else {std::future::pending::<()>().await}
                    }=>{
                        sharpen=None;
                        let page=tab.snapshot();
                        if page.pixel_ratio>1 && !page.closed && page.dialog.is_none()
                            && let Err(error)=tab.still(page.document).await{
                            tracing::debug!(tab=%tab.id,%error,"browser detail refresh failed");
                        }
                    },
                    change=pages.changed()=>{
                        if change.is_err(){break}
                        let state = pages.borrow_and_update().clone();
                        let page=state.page;
                        if page.closed {break}
                        if (state.dom_ready || !page.loading) && page.dialog.is_none() && epoch!=page.document {
                            epoch=page.document;
                            if let Err(error)=tab.ensure_paint().await {
                                tracing::debug!(tab=%tab.id,%error,"viewport refresh failed");
                            }
                        }
                    }
                }
            }
        });
        receiver
    }
}
