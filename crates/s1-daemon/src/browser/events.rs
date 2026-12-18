use std::sync::Arc;
use std::sync::atomic::Ordering;

use s1_protocol::browser::{LogKind, LogLine, web_url};
use serde_json::{Value, json};

use crate::sync::LockExt;

use super::cdp::EventSink;
use super::tab::Tab;

const MAX_LOGS: usize = 160;
const MAX_LINE: usize = 768;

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
}
