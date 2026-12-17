use std::sync::Arc;

use s1_protocol::browser::{
    Action, Appearance, Command, CommandResult, MouseButton, Navigation, Point, PointerPhase,
    Viewport, ZOOM_LEVELS, web_url,
};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use url::Url;

use super::tab::{Actor, Tab};
use crate::sync::LockExt;

const TITLE: &str = r#"(()=>{
    if (window!==window.top) return;
    let previous;
    const update = () => {
        const title=document.title.slice(0,256);
        if (title===previous) return;
        previous=title;
        globalThis.s1TabTitle(JSON.stringify([location.href,title]));
    };
    document.addEventListener("DOMContentLoaded",()=>{
        if (document.head) new MutationObserver(update).observe(document.head,{subtree:true,childList:true,characterData:true});
        update();
    },{once:true});
})()"#;

impl Tab {
    pub(super) async fn initialize(self: &Arc<Self>, url: Option<Url>) -> Result<(), RpcError> {
        let page = self.snapshot();
        let (tree, ..) = tokio::try_join!(
            self.session.call("Page.getFrameTree", json!({})),
            self.session.call("Page.enable", json!({})),
            self.session.call("Runtime.enable", json!({})),
            self.session.call("Runtime.addBinding",json!({"name":"s1TabTitle","executionContextName":"s1code-browser"})),
            self.session.call("Page.addScriptToEvaluateOnNewDocument",json!({"source":TITLE,"worldName":"s1code-browser"})),
            self.session.call("Network.enable", json!({"maxTotalBufferSize":0,"maxResourceBufferSize":0})),
            self.session.call("Network.setBlockedURLs",json!({"urls":["file:*","*://169.254.169.254/*","*://metadata.google.internal/*","*://[fd00:ec2::254]/*"]})),
        )?;
        let frame = tree["frameTree"]["frame"]["id"]
            .as_str()
            .ok_or(ErrorCode::BrowserFailed)?;
        *self.main_frame.locked() = frame.to_owned();
        tokio::try_join!(
            self.resize(
                page.viewport,
                page.width,
                page.height,
                page.zoom,
                page.pixel_ratio
            ),
            self.set_appearance(page.appearance),
        )?;
        if let Some(url) = url {
            self.begin_navigation(&url);
            let tab = self.clone();
            tokio::spawn(async move {
                if let Err(error) = tab.navigate(url).await {
                    tracing::debug!(tab=%tab.id, %error, "browser navigation interrupted");
                }
            });
        }
        Ok(())
    }

    fn begin_navigation(&self, url: &Url) {
        self.update(|s| {
            s.page.loading = true;
            s.dom_ready = false;
            s.page.url = url.to_string();
            s.page.failure = None;
        });
    }

    pub(super) async fn navigate(self: &Arc<Self>, url: Url) -> Result<(), RpcError> {
        self.begin_navigation(&url);
        let reply = self
            .session
            .call("Page.navigate", json!({"url":url.as_str()}))
            .await;
        let failure = match &reply {
            Ok(params) => params["errorText"]
                .as_str()
                .filter(|s| *s != "net::ERR_ABORTED"),
            Err(error) => Some(error.code.as_str()),
        };
        if let Some(failure) = failure {
            self.update(|s| {
                if s.page.url == url.as_str() {
                    s.page.loading = false;
                    s.page.failure = Some(failure.to_owned());
                }
            });
        }
        reply.map(|_| ())
    }

    pub(super) async fn resize(
        &self,
        viewport: Viewport,
        width: u32,
        height: u32,
        zoom: u16,
        pixel_ratio: u32,
    ) -> Result<(), RpcError> {
        if !ZOOM_LEVELS.contains(&zoom) || !(1..=2).contains(&pixel_ratio) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let _viewport = self.viewport.lock().await;
        let (w, h) = viewport.size(width, height);
        let scale = f64::from(zoom) / 100.;
        let density = f64::from(pixel_ratio)
            .min(3840. / f64::from(w))
            .min(2160. / f64::from(h));
        let width = (f64::from(w) / scale).round() as u32;
        let height = (f64::from(h) / scale).round() as u32;
        self.session
            .call(
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width":width, "height":height, "deviceScaleFactor":scale*density, "mobile":false,
                    "screenWidth":width,"screenHeight":height
                }),
            )
            .await?;
        self.update(|s| {
            let p = &mut s.page;
            if (p.width, p.height, p.zoom, p.viewport, p.pixel_ratio)
                != (width, height, zoom, viewport, pixel_ratio)
            {
                p.width = width;
                p.height = height;
                p.viewport = viewport;
                p.zoom = zoom;
                p.pixel_ratio = pixel_ratio;
                if !p.url.is_empty() {
                    p.document += 1;
                }
            }
        });
        Ok(())
    }

    pub(super) async fn set_appearance(&self, appearance: Appearance) -> Result<(), RpcError> {
        let features = match appearance {
            Appearance::System => json!([]),
            Appearance::Dark | Appearance::Light => {
                json!([{"name":"prefers-color-scheme","value":appearance.as_str()}])
            }
        };
        self.session
            .call("Emulation.setEmulatedMedia", json!({"features":features}))
            .await?;
        self.update(|s| s.page.appearance = appearance);
        Ok(())
    }

    pub(super) async fn history(&self, action: Navigation) -> Result<(), RpcError> {
        let (back, forward) = *self.history.locked();
        let (method, data) = match action {
            Navigation::Back | Navigation::Forward => {
                let entry = if action == Navigation::Back {
                    back
                } else {
                    forward
                };
                (
                    "Page.navigateToHistoryEntry",
                    json!({"entryId":entry.ok_or(ErrorCode::BrowserStale)?}),
                )
            }
            Navigation::Reload | Navigation::HardReload => (
                "Page.reload",
                json!({"ignoreCache":action==Navigation::HardReload}),
            ),
            Navigation::Stop => ("Page.stopLoading", json!({})),
        };
        self.session.call(method, data).await?;
        Ok(())
    }

    fn check_input(&self, viewer: uuid::Uuid, cmd: &Command) -> Result<(), RpcError> {
        self.available()?;
        let state = self.state.borrow();
        if state.page.generation != cmd.generation {
            return Err(ErrorCode::BrowserStale.into());
        }
        if matches!(cmd.action, Action::TakeControl) {
            if state.holder.is_some_and(|id| id != viewer) {
                return Err(ErrorCode::BrowserControlled.into());
            }
            return Ok(());
        }
        if !state.permits(Actor::Viewer(viewer)) {
            return Err(ErrorCode::BrowserControlled.into());
        }
        if state.page.document != cmd.document
            && !matches!(
                cmd.action,
                Action::Release
                    | Action::History {
                        action: Navigation::Stop
                    }
                    | Action::Record { start: false }
            )
        {
            return Err(ErrorCode::BrowserStale.into());
        }
        Ok(())
    }

    pub(crate) async fn act(
        self: &Arc<Self>,
        viewer: uuid::Uuid,
        cmd: Command,
        engine: &crate::engine::Engine,
    ) -> Result<CommandResult, RpcError> {
        let _guard = self.operation.lock().await;
        self.check_input(viewer, &cmd)?;
        let page = self.snapshot();
        let actor = Actor::Viewer(viewer);
        let mut result = CommandResult::default();
        match cmd.action {
            Action::Navigate { address } => {
                self.navigate(
                    engine
                        .settings()
                        .browser
                        .address(&address)
                        .ok_or(ErrorCode::BrowserBlocked)?,
                )
                .await?
            }
            Action::History { action } => self.history(action).await?,
            Action::Resize {
                viewport,
                width,
                height,
                zoom,
                pixel_ratio,
            } => {
                self.resize(viewport, width, height, zoom, pixel_ratio)
                    .await?;
                let page = self.snapshot();
                if !page.url.is_empty() && page.title.is_empty() {
                    self.refresh_history();
                }
            }
            Action::Appearance { appearance } => self.set_appearance(appearance).await?,
            Action::Release => self.give_up(actor),
            Action::TakeControl => {
                self.update(|s| s.give(Some(actor)));
                self.pointer.send_replace(None);
            }
            Action::Dialog { accept, text } => {
                self.session
                    .call(
                        "Page.handleJavaScriptDialog",
                        json!({"accept":accept,"promptText":text.unwrap_or_default()}),
                    )
                    .await?;
            }
            Action::Copy { cut } => {
                let selection = self
                    .page_tool(page.document, json!({"action":"copy","cut":cut}))
                    .await?;
                result.clipboard = selection
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            Action::Choose { token, index } => {
                if self
                    .page_tool(
                        page.document,
                        json!({"action":"choose","token":token,"index":index}),
                    )
                    .await?
                    != true
                {
                    return Err(ErrorCode::BrowserStale.into());
                }
            }
            Action::Press { key, modifiers } => self.press(&key, modifiers).await?,
            Action::Record { start } => {
                result.recording_path = self
                    .record(start, &engine.settings().browser, &engine.home())
                    .await?
            }
            input @ (Action::Pointer { .. }
            | Action::Wheel { .. }
            | Action::Key { .. }
            | Action::Text { .. }) => {
                result.choices = self.viewer_input(page.document, &input).await?;
            }
        }
        Ok(result)
    }

    pub(super) async fn page_tool(&self, document: u64, data: Value) -> Result<Value, RpcError> {
        self.isolated(document, "globalThis.s1Preview", data).await
    }

    async fn viewer_input(
        &self,
        document: u64,
        input: &Action,
    ) -> Result<Option<s1_protocol::browser::Choices>, RpcError> {
        let armed = if let Action::Pointer {
            point,
            phase: PointerPhase::Down,
            button: MouseButton::Left,
            ..
        } = input
        {
            self.check_point(*point)?;
            self.page_tool(document, json!({"action":"guardSelect","point":point}))
                .await?
                == true
        } else {
            false
        };
        self.input(input).await?;
        if !armed {
            return Ok(None);
        }
        let value = self
            .page_tool(document, json!({"action":"choices"}))
            .await?;
        serde_json::from_value(value).map_err(RpcError::internal)
    }

    pub(super) fn check_point(&self, point: Point) -> Result<(), RpcError> {
        let s = self.state.borrow();
        if !(0.0..f64::from(s.page.width)).contains(&point.x)
            || !(0.0..f64::from(s.page.height)).contains(&point.y)
        {
            return Err(ErrorCode::BrowserStale.into());
        }
        Ok(())
    }

    pub(super) async fn input(&self, input: &Action) -> Result<(), RpcError> {
        let (method, params) = match input {
            Action::Pointer {
                phase,
                point,
                button,
                buttons,
                count,
                modifiers,
            } => {
                self.check_point(*point)?;
                let event = match phase {
                    PointerPhase::Move => "mouseMoved",
                    PointerPhase::Down => "mousePressed",
                    PointerPhase::Up => "mouseReleased",
                };
                (
                    "Input.dispatchMouseEvent",
                    json!({"type":event,"x":point.x,"y":point.y,"button":button.as_str(),
                    "buttons":buttons,"clickCount":count,"modifiers":modifiers}),
                )
            }
            Action::Wheel {
                point,
                dx,
                dy,
                modifiers,
            } => {
                self.check_point(*point)?;
                (
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseWheel","x":point.x,"y":point.y,
                    "deltaX":dx,"deltaY":dy,"modifiers":modifiers}),
                )
            }
            Action::Text { text } if text.len() <= 256 * 1024 => {
                ("Input.insertText", json!({"text":text}))
            }
            Action::Key {
                key,
                code,
                down,
                modifiers,
            } if key.len() <= 64 && code.len() <= 64 => (
                "Input.dispatchKeyEvent",
                key_event(key, code, *down, *modifiers),
            ),
            _other => return Err(ErrorCode::InvalidParams.into()),
        };
        self.record_input(input).await;
        let _viewport = if matches!(input, Action::Pointer { .. } | Action::Wheel { .. }) {
            Some(self.viewport.lock().await)
        } else {
            None
        };
        let mut state = self.state.subscribe();
        tokio::select! {
            biased;
            _=state.wait_for(|s|s.page.dialog.is_some()||s.page.closed)=>self.available(),
            result=self.session.call(method,params)=>result.map(|_|()),
        }
    }

    pub(super) async fn press(&self, key: &str, modifiers: u8) -> Result<(), RpcError> {
        let code = if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() {
            format!("Key{}", key.to_ascii_uppercase())
        } else {
            key.to_owned()
        };
        for down in [true, false] {
            self.input(&Action::Key {
                key: key.to_owned(),
                code: code.clone(),
                modifiers,
                down,
            })
            .await?;
        }
        Ok(())
    }

    pub(super) async fn click(&self, point: Point) -> Result<(), RpcError> {
        for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
            self.input(&Action::Pointer {
                point,
                phase,
                button: MouseButton::Left,
                buttons,
                count: 1,
                modifiers: 0,
            })
            .await?;
        }
        Ok(())
    }
}

fn key_event(key: &str, code: &str, down: bool, modifiers: u8) -> Value {
    let vk = match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Shift" => 16,
        "Control" => 17,
        "Alt" => 18,
        "Escape" => 27,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Insert" => 45,
        "Delete" => 46,
        "Meta" => 91,
        s if s.len() == 1 => u32::from(s.as_bytes()[0].to_ascii_uppercase()),
        _other => 0,
    };
    let text = match key {
        "Enter" => "\r",
        s if s.chars().count() == 1 && modifiers & 7 == 0 => s,
        _other => "",
    };
    let kind = if !down {
        "keyUp"
    } else if text.is_empty() {
        "rawKeyDown"
    } else {
        "keyDown"
    };
    let mut event =
        json!({"type":kind,"key":key,"code":code,"modifiers":modifiers,"windowsVirtualKeyCode":vk});
    if down {
        event["text"] = text.into();
        if modifiers & 6 != 0
            && let Some(command) = match vk {
                65 => Some("selectAll"),
                90 if modifiers & 8 != 0 => Some("redo"),
                90 => Some("undo"),
                _other => None,
            }
        {
            event["commands"] = json!([command]);
        }
    }
    event
}

pub(super) fn agent_url(address: &str) -> Result<Url, RpcError> {
    web_url(address).ok_or_else(|| ErrorCode::BrowserBlocked.into())
}
