use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use s1_protocol::browser::{
    Action, Appearance, MouseButton, Navigation, Owner, Page, Point, PointerPhase, Viewport,
    web_url,
};
use s1_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::MutexGuard;
use tokio::time::{Instant, timeout, timeout_at};

use super::{Actor, Tab, actions};

static NEXT_REF: AtomicU64 = AtomicU64::new(1);

pub(crate) fn available() -> bool {
    super::runtime::available()
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Step {
    Click {
        locator: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Hover {
        locator: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Fill {
        locator: String,
        text: String,
    },
    Type {
        locator: Option<String>,
        text: String,
    },
    Select {
        locator: String,
        text: String,
    },
    Press {
        locator: Option<String>,
        key: String,
    },
    Scroll {
        locator: Option<String>,
        #[serde(default)]
        delta_x: f64,
        #[serde(default)]
        delta_y: f64,
    },
    Wait(Wait),
    Resize {
        width: u32,
        height: u32,
    },
    Appearance {
        text: Appearance,
    },
    Dialog {
        accept: bool,
        text: Option<String>,
    },
    Back,
    Forward,
    Reload,
    Release,
    Close,
}

impl Step {
    pub(crate) fn passive(&self) -> bool {
        matches!(
            self,
            Self::Scroll { .. }
                | Self::Wait(_)
                | Self::Resize { .. }
                | Self::Appearance { .. }
                | Self::Release
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Wait {
    pub locator: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    pub timeout_ms: Option<u64>,
}

pub(crate) struct Session<'a> {
    tab: &'a Arc<Tab>,
    generation: u64,
    _guard: MutexGuard<'a, ()>,
}

fn failure(reason: &str) -> RpcError {
    RpcError::new(ErrorCode::BrowserFailed).with("reason", reason.to_owned())
}

pub(crate) fn status(page: &Page) -> Value {
    let mut result = json!({"tabId":page.tab_id, "owner":page.owner});
    if page.owner == Owner::Viewer {
        return result;
    }
    let url = web_url(&page.url).map(|mut url| {
        url.set_query(None);
        url.set_fragment(None);
        String::from(url)
    });
    result["url"] = json!(url);
    result["title"] = json!(page.title);
    result["profile"] = json!(page.profile);
    result["loading"] = json!(page.loading);
    result["viewport"] = json!({"width":page.width,"height":page.height});
    if let Some(dialog) = &page.dialog {
        result["dialog"] = json!(dialog);
        result["prompt"] = json!(page.prompt.is_some());
    }
    if let Some(error) = &page.failure {
        result["failure"] = json!(error);
    }
    result
}

impl<'a> Session<'a> {
    pub(crate) async fn claim(tab: &'a Arc<Tab>) -> Result<Self, RpcError> {
        let guard = tab.automation.try_lock().map_err(|_| failure("tab_busy"))?;
        let _order = tab.operation.lock().await;
        tab.control(Actor::Agent)?;
        tab.update(|s| {
            if s.page.owner == Owner::Available {
                s.give(Some(Actor::Agent))
            }
        });
        Ok(Self {
            tab,
            generation: tab.state.borrow().page.generation,
            _guard: guard,
        })
    }

    fn check(&self) -> Result<Page, RpcError> {
        let page = self.tab.snapshot();
        if page.closed {
            return Err(ErrorCode::BrowserClosed.into());
        }
        if page.generation != self.generation || page.owner != Owner::Agent {
            return Err(ErrorCode::BrowserControlled.into());
        }
        Ok(page)
    }

    pub(crate) async fn controlled<T>(
        &self,
        work: impl Future<Output = Result<T, RpcError>>,
    ) -> Result<T, RpcError> {
        let mut current = self.tab.state.subscribe();
        tokio::select! {
            biased;
            _ = current.wait_for(|s| s.page.closed || s.page.generation != self.generation || s.page.owner != Owner::Agent) => {
                Err(ErrorCode::BrowserControlled.into())
            }
            result = work => result,
        }
    }

    async fn ready(&self) -> Result<Page, RpcError> {
        let mut state = self.tab.state.subscribe();
        timeout(
            Duration::from_secs(10),
            state.wait_for(|s| {
                s.dom_ready
                    || !s.page.loading
                    || s.page.dialog.is_some()
                    || s.page.failure.is_some()
            }),
        )
        .await
        .map_err(|_| ErrorCode::BrowserTimeout)?
        .map_err(|_| ErrorCode::BrowserClosed)?;
        self.check()
    }

    async fn script(&self, page: &Page, mut data: Value) -> Result<Value, RpcError> {
        self.check()?;
        data["epoch"] = json!(format!("{}:{}", page.document, self.generation));
        let result = self.tab.page_tool(page.document, data).await?;
        self.check()?;
        if let Some(reason) = result["error"].as_str() {
            return Err(failure(reason));
        }
        Ok(result)
    }

    pub(crate) async fn view(
        &self,
        full: bool,
        image: bool,
        logs: bool,
    ) -> Result<Value, RpcError> {
        let page = self.ready().await?;
        let mut state = status(&page);
        if page.failure.is_none() && page.dialog.is_none() {
            let start = NEXT_REF.fetch_add(128, Ordering::Relaxed);
            let mut snapshot = self
                .script(
                    &page,
                    json!({"action":"snapshot","start":start,"fullPage":full}),
                )
                .await?;
            for key in ["title", "accessibilityTree", "scroll"] {
                state[key] = snapshot[key].take();
            }
            if image {
                let png = self.tab.screenshot().await?;
                self.tab.check_document(page.document)?;
                state["image"] = Value::String(png);
            }
        }
        if logs {
            let mut recent = self.tab.logs();
            let offset = recent.len().saturating_sub(32);
            state["logs"] = json!(recent.split_off(offset));
        }
        self.check()?;
        Ok(state)
    }

    pub(crate) async fn navigate(&self, url: &str) -> Result<(), RpcError> {
        self.check()?;
        self.tab.navigate(actions::agent_url(url)?).await
    }

    pub(crate) async fn wait(&self, condition: &Wait) -> Result<(), RpcError> {
        let ms = condition.timeout_ms.unwrap_or(5000);
        if !(1..=10000).contains(&ms) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let until = Instant::now() + Duration::from_millis(ms);
        if let Some(url) = &condition.url {
            let mut state = self.tab.state.subscribe();
            timeout_at(until, state.wait_for(|s| s.page.url.contains(url)))
                .await
                .map_err(|_| ErrorCode::BrowserTimeout)?
                .map_err(|_| ErrorCode::BrowserClosed)?;
        }
        if condition.locator.is_none() && condition.text.is_none() && condition.url.is_none() {
            return Err(ErrorCode::InvalidParams.into());
        }
        let page = timeout_at(until, self.ready())
            .await
            .map_err(|_| ErrorCode::BrowserTimeout)??;
        if condition.locator.is_some() || condition.text.is_some() {
            let remaining = until.saturating_duration_since(Instant::now()).as_millis();
            self.script(
                &page,
                json!({"action":"wait","text":condition.text,"locator":condition.locator,
                "hidden":condition.hidden,"timeoutMs":remaining}),
            )
            .await?;
        }
        Ok(())
    }

    async fn pointer(&self, page: &Page, step: &Step) -> Result<(), RpcError> {
        let (locator, x, y) = match step {
            Step::Click { locator, x, y } | Step::Hover { locator, x, y } => (locator, *x, *y),
            _other => return Err(ErrorCode::InvalidParams.into()),
        };
        let point = match (locator, x, y) {
            (Some(_), None, None) => self.resolve_point(page, step).await?,
            (None, Some(x), Some(y)) => Point { x, y },
            _other => return Err(ErrorCode::InvalidParams.into()),
        };
        self.tab.check_point(point)?;
        self.tab.pointer.send_replace(Some(point));
        self.tab
            .input(&Action::Pointer {
                point,
                phase: PointerPhase::Move,
                button: MouseButton::None,
                buttons: 0,
                count: 0,
                modifiers: 0,
            })
            .await?;
        if matches!(step, Step::Click { .. }) {
            if locator.is_some() && self.resolve_point(page, step).await? != point {
                return Err(failure("target_moved"));
            }
            self.tab.check_document(page.document)?;
            self.check()?;
            self.tab.click(point).await?;
        }
        Ok(())
    }

    async fn resolve_point(&self, page: &Page, step: &Step) -> Result<Point, RpcError> {
        let mut result = self.script(page, json!(step)).await?;
        serde_json::from_value(result["point"].take()).map_err(|_| failure("not_visible"))
    }

    pub(crate) async fn step(&self, step: &Step) -> Result<(), RpcError> {
        let page = self.ready().await?;
        if page.dialog.is_some()
            && !matches!(step, Step::Dialog { .. } | Step::Release | Step::Close)
        {
            return Err(failure("dialog_open"));
        }
        let tab = self.tab;
        match step {
            Step::Click { .. } | Step::Hover { .. } => self.pointer(&page, step).await?,
            Step::Fill { text, .. } | Step::Type { text, .. } => {
                self.script(&page, json!(step)).await?;
                if text.is_empty() && matches!(step, Step::Fill { .. }) {
                    tab.press("Backspace", 0).await?;
                } else {
                    tab.input(&Action::Text { text: text.clone() }).await?;
                }
            }
            Step::Select { .. } => {
                self.script(&page, json!(step)).await?;
            }
            Step::Press { key, .. } => {
                let (key, modifiers) = shortcut(key)?;
                self.script(&page, json!(step)).await?;
                tab.press(key, modifiers).await?;
            }
            Step::Scroll {
                delta_x,
                delta_y,
                locator,
            } => {
                self.script(
                    &page,
                    json!({"action":"scroll","locator":locator,"dx":delta_x,"dy":delta_y}),
                )
                .await?;
            }
            Step::Wait(condition) => self.wait(condition).await?,
            Step::Back => tab.history(Navigation::Back).await?,
            Step::Forward => tab.history(Navigation::Forward).await?,
            Step::Reload => tab.history(Navigation::Reload).await?,
            Step::Resize { width, height } => {
                tab.resize(Viewport::Fill, *width, *height, 100, page.pixel_ratio)
                    .await?
            }
            Step::Appearance { text } => tab.set_appearance(*text).await?,
            Step::Dialog { accept, text } => {
                if page.dialog.is_none() {
                    return Err(failure("no_dialog"));
                }
                tab.session
                    .call(
                        "Page.handleJavaScriptDialog",
                        json!({"accept":accept,"promptText":text.as_deref().unwrap_or_default()}),
                    )
                    .await?;
            }
            Step::Release | Step::Close => return Err(ErrorCode::InvalidParams.into()),
        }
        Ok(())
    }

    pub(crate) async fn close(&self) -> Result<(), RpcError> {
        self.check()?;
        let host = self.tab.host.upgrade().ok_or(ErrorCode::BrowserClosed)?;
        host.close(self.tab.clone(), Some(Actor::Agent)).await
    }
}

fn shortcut(input: &str) -> Result<(&str, u8), RpcError> {
    let mut modifiers = 0;
    let mut parts = input.split('+').peekable();
    while let Some(key) = parts.next() {
        if parts.peek().is_none() && !key.is_empty() && key.len() <= 64 {
            return Ok((key, modifiers));
        }
        modifiers |= match key {
            "Alt" => 1,
            "Control" | "Ctrl" => 2,
            "Meta" => 4,
            "ControlOrMeta" => {
                if cfg!(target_os = "macos") {
                    4
                } else {
                    2
                }
            }
            "Shift" => 8,
            _unknown => return Err(ErrorCode::InvalidParams.into()),
        };
    }
    Err(ErrorCode::InvalidParams.into())
}
