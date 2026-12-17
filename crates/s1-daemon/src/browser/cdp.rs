mod transport;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use crate::sync::LockExt;

pub(super) use transport::{ProfileDir, executable};
type Reply = Result<Value, RpcError>;
const COMMAND_LIMIT: Duration = Duration::from_secs(12);
const QUEUE: usize = 256;

pub(super) trait EventSink: Send + Sync {
    fn event(self: Arc<Self>, method: &str, params: Value);
    fn target(&self) -> &str;
    fn disconnected(&self);
}

struct Router {
    sessions: Mutex<HashMap<String, Weak<dyn EventSink>>>,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    opened: watch::Sender<HashMap<String, String>>,
    counter: AtomicU64,
}

struct Inflight<'a> {
    router: &'a Router,
    id: u64,
}

impl Drop for Inflight<'_> {
    fn drop(&mut self) {
        self.router.waiting.locked().remove(&self.id);
    }
}

impl Router {
    fn target(&self, id: &str) -> Option<Arc<dyn EventSink>> {
        self.sessions
            .locked()
            .values()
            .filter_map(Weak::upgrade)
            .find(|tab| tab.target() == id)
    }

    fn target_event(&self, method: &str, params: Value) {
        let info = &params["targetInfo"];
        let Some(target) = info["targetId"].as_str() else {
            return;
        };
        if method == "Target.targetInfoChanged" {
            if let Some(tab) = self.target(target) {
                tab.event(method, params);
            }
        } else if let Some(opener) = info["openerId"].as_str() {
            if let Some(tab) = self.target(opener) {
                tab.event(method, params);
            }
        } else if let Some(id) = params["sessionId"].as_str() {
            self.opened.send_modify(|map| {
                map.insert(target.to_owned(), id.to_owned());
            });
        }
    }

    fn receive(&self, data: &[u8]) -> std::io::Result<()> {
        let mut packet: Value = serde_json::from_slice(data)?;
        if let Some(id) = packet["id"].as_u64() {
            let Some(reply) = self.waiting.locked().remove(&id) else {
                return Ok(());
            };
            let result = if let Some(code) = packet["error"]["code"].as_i64() {
                tracing::debug!(code, message=?packet["error"]["message"],"browser protocol command failed");
                Err(RpcError::new(ErrorCode::BrowserFailed).with("cdp", code))
            } else {
                Ok(packet["result"].take())
            };
            let _ = reply.send(result);
            return Ok(());
        }
        let Some(method) = packet.get_mut("method").map(Value::take) else {
            return Ok(());
        };
        let Some(method) = method.as_str() else {
            return Ok(());
        };
        if matches!(
            method,
            "Target.attachedToTarget" | "Target.targetInfoChanged"
        ) {
            self.target_event(method, packet["params"].take());
            return Ok(());
        }
        let detached = matches!(
            method,
            "Target.detachedFromTarget" | "Inspector.detached" | "Inspector.targetCrashed"
        );
        let Some(session) = packet["sessionId"]
            .as_str()
            .or_else(|| packet["params"]["sessionId"].as_str())
        else {
            return Ok(());
        };
        let sink = self.sessions.locked().get(session).and_then(Weak::upgrade);
        if let Some(sink) = sink {
            if detached {
                self.sessions.locked().remove(session);
                sink.disconnected();
            } else {
                sink.event(method, packet["params"].take());
            }
        }
        Ok(())
    }

    fn shutdown(&self) {
        self.waiting.locked().clear();
        let sessions = std::mem::take(&mut *self.sessions.locked());
        for sink in sessions.into_values().filter_map(|s| s.upgrade()) {
            sink.disconnected();
        }
    }
}

#[derive(Clone)]
pub(super) struct Browser {
    router: Arc<Router>,
    send: mpsc::Sender<Vec<u8>>,
    stopped: watch::Receiver<bool>,
}

impl Browser {
    pub async fn launch(dir: ProfileDir, binary: &std::path::Path) -> Result<Self, RpcError> {
        let router = Arc::new(Router {
            sessions: Mutex::default(),
            waiting: Mutex::default(),
            counter: AtomicU64::default(),
            opened: watch::channel(HashMap::new()).0,
        });
        let (send, receive) = mpsc::channel(QUEUE);
        let (stop, stopped) = watch::channel(false);
        let transport = transport::start(&dir, binary).await.map_err(|err| {
            tracing::warn!(%err, "browser launch failed");
            ErrorCode::BrowserUnavailable
        })?;
        let driver = router.clone();
        tokio::spawn(async move {
            if let Err(err) = transport.serve(&driver, receive).await {
                tracing::debug!(%err, "browser transport ended");
            }
            driver.shutdown();
            drop(dir);
            stop.send_replace(true);
        });
        let this = Self {
            router,
            send,
            stopped,
        };
        this.call("Browser.getVersion", json!({})).await?;
        this.call("Browser.setDownloadBehavior", json!({"behavior":"deny"}))
            .await?;
        let pages = json!([{"type":"page","exclude":false},{"exclude":true}]);
        this.call(
            "Target.setDiscoverTargets",
            json!({"discover":true,"filter":pages}),
        )
        .await?;
        this.call(
            "Target.setAutoAttach",
            json!({
                "autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,
                "filter":pages
            }),
        )
        .await?;
        Ok(this)
    }

    pub fn live(&self) -> bool {
        !self.send.is_closed() && !*self.stopped.borrow()
    }

    pub async fn shutdown(&self) {
        let mut stopped = self.stopped.clone();
        if self.live() {
            let _ = self.post(None, "Browser.close", json!({}));
        }
        if timeout(Duration::from_secs(4), stopped.wait_for(|done| *done))
            .await
            .is_err()
        {
            tracing::warn!("browser took too long to exit");
        }
    }

    pub async fn new_page(&self) -> Result<Session, RpcError> {
        let page = self
            .call(
                "Target.createTarget",
                json!({"url":"about:blank","background":false}),
            )
            .await?;
        let target = page["targetId"].as_str().ok_or(ErrorCode::BrowserFailed)?;
        let mut opened = self.router.opened.subscribe();
        let attached = async {
            let id = opened
                .wait_for(|tabs| tabs.contains_key(target))
                .await
                .map_err(|_| ErrorCode::BrowserClosed)?
                .get(target)
                .cloned()
                .ok_or(ErrorCode::BrowserClosed)?;
            self.router.opened.send_modify(|tabs| {
                tabs.remove(target);
            });
            let session = Session {
                browser: self.clone(),
                id,
                target: target.to_owned(),
            };
            session.resume().await?;
            Ok(session)
        };
        let result = timeout(COMMAND_LIMIT, attached)
            .await
            .unwrap_or_else(|_| Err(ErrorCode::BrowserTimeout.into()));
        if result.is_err() {
            self.call("Target.closeTarget", json!({"targetId":target}))
                .await?;
        }
        result
    }

    fn encode(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<(u64, Vec<u8>), RpcError> {
        let id = self.router.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let mut message = json!({"id":id, "method":method});
        message["params"] = params;
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        Ok((
            id,
            serde_json::to_vec(&message).map_err(RpcError::internal)?,
        ))
    }

    fn post(&self, session: Option<&str>, method: &str, params: Value) -> Result<(), RpcError> {
        let (_, data) = self.encode(session, method, params)?;
        self.send.try_send(data).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => ErrorCode::ServerBusy.into(),
            mpsc::error::TrySendError::Closed(_) => ErrorCode::BrowserClosed.into(),
        })
    }

    pub async fn call(&self, method: &str, params: Value) -> Reply {
        self.command(None, method, params).await
    }

    async fn command(&self, session: Option<&str>, method: &str, params: Value) -> Reply {
        let (id, data) = self.encode(session, method, params)?;
        let (reply, response) = oneshot::channel();
        let _pending = Inflight {
            router: &self.router,
            id,
        };
        self.router.waiting.locked().insert(id, reply);
        let reply = timeout(COMMAND_LIMIT, async {
            self.send
                .send(data)
                .await
                .map_err(|_| ErrorCode::BrowserClosed)?;
            response.await.map_err(|_| ErrorCode::BrowserClosed)?
        })
        .await
        .map_err(|_| RpcError::new(ErrorCode::BrowserTimeout).with("method", method))?;
        reply.map_err(|e| e.with("method", method))
    }
}

pub(super) struct Session {
    browser: Browser,
    id: String,
    target: String,
}

impl Session {
    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn popup(&self, target: String, id: String) -> Self {
        Self {
            browser: self.browser.clone(),
            target,
            id,
        }
    }

    pub async fn resume(&self) -> Result<(), RpcError> {
        self.call("Runtime.runIfWaitingForDebugger", json!({}))
            .await?;
        Ok(())
    }

    pub async fn companion(&self) -> Result<Session, RpcError> {
        self.browser.new_page().await
    }

    pub fn listen(&self, sink: Arc<dyn EventSink>) {
        self.browser
            .router
            .sessions
            .locked()
            .insert(self.id.clone(), Arc::downgrade(&sink));
    }

    pub async fn call(&self, method: &str, params: Value) -> Reply {
        self.browser.command(Some(&self.id), method, params).await
    }

    pub fn post(&self, method: &str, params: Value) -> Result<(), RpcError> {
        self.browser.post(Some(&self.id), method, params)
    }

    pub async fn close(&self) -> Result<(), RpcError> {
        self.browser.router.sessions.locked().remove(&self.id);
        if self.browser.live() {
            self.browser
                .call("Target.closeTarget", json!({"targetId":self.target}))
                .await?;
        }
        Ok(())
    }

    pub async fn evaluate(&self, expression: &str, context: Option<i64>) -> Reply {
        let mut params = json!({"expression":expression, "returnByValue":true, "awaitPromise":true, "silent":true});
        if let Some(context) = context {
            params["contextId"] = context.into();
        }
        let mut result = self.call("Runtime.evaluate", params).await?;
        if !result["exceptionDetails"].is_null() {
            return Err(ErrorCode::BrowserFailed.into());
        }
        Ok(result["result"]["value"].take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires an installed Chromium browser"]
    async fn isolated_browser_has_private_pipe_and_live_page() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        let runtime = super::super::runtime::Runtime::default();
        let binary = runtime.prepare(&path).await.unwrap();
        let browser = Browser::launch(ProfileDir::Private(dir), &binary)
            .await
            .unwrap();
        let session = browser.new_page().await.unwrap();
        let value = session
            .evaluate("document.title='Hello'; document.title", None)
            .await
            .unwrap();
        assert_eq!(value, "Hello");
        session.close().await.unwrap();
        browser.shutdown().await;
        assert!(!browser.live());
        assert!(!path.exists());
    }
}
