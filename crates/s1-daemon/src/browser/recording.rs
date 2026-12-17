use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use s1_protocol::browser::{Action, BrowserSettings, PointerPhase};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::{oneshot, watch};

use super::cdp::Session;
use super::tab::{Paint, Tab};
use crate::sync::LockExt;

const START: &str = r##"({width,height,fps})=>{
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d", {alpha:false});
    const stream = canvas.captureStream(fps);
    const recorder = new MediaRecorder(stream, {mimeType:"video/webm;codecs=vp8",videoBitsPerSecond:4500000});
    const parts = [];
    let size = 0, image, click, key, encoded;
    const started = new Promise(resolve=>{encoded = resolve});
    recorder.ondataavailable = e => {
        size += e.data.size;
        if (size > 64*1024*1024 && recorder.state !== "inactive") recorder.stop();
        parts.push(e.data);
        if (size) encoded();
    };
    const stopped = new Promise((resolve,reject)=>{
        recorder.onstop = () => {globalThis.video = new Blob(parts); resolve(video.size)};
        recorder.onerror = () => reject(new Error("encoder"));
    });
    globalThis.finish = async () => {
        if (recorder.state !== "inactive" && !size && image) {
            const flush = setInterval(()=>context.drawImage(canvas,0,0), 1000/fps);
            try { await Promise.race([started,stopped]) } finally { clearInterval(flush) }
        }
        if (recorder.state !== "inactive") recorder.stop();
        return stopped;
    };
    globalThis.paint = async (jpeg,mark) => {
        if (jpeg) {
            const next = new Image();
            next.src = "data:image/jpeg;base64," + jpeg;
            await next.decode();
            image = next;
        }
        if (!image || recorder.state==="inactive") return false;
        const now = performance.now();
        if (mark?.point) click = {...mark.point, at:now};
        if (mark?.key) key = {...mark, at:now};
        context.drawImage(image,0,0,width,height);
        if (click && now-click.at<450) {
            context.beginPath();
            context.arc(width*click.x,height*click.y,16,0,Math.PI*2);
            context.fillStyle = "#2563eb77"; context.fill();
            context.lineWidth = 2; context.strokeStyle = "white"; context.stroke();
        }
        if (key && now-key.at<1000) {
            context.font = "bold 16px system-ui";
            const w = context.measureText(key.key).width + 32;
            context.fillStyle = "#000b"; context.beginPath();
            context.roundRect((width-w)/2,height-66,w,40,10); context.fill();
            context.fillStyle = "white"; context.textAlign="center";
            context.fillText(key.key,width/2,height-40);
        }
        return true;
    };
    globalThis.chunk = async at => {
        const reader = new FileReader();
        const ready = new Promise((ok,err)=>{reader.onload=()=>ok(reader.result.split(",")[1]);reader.onerror=err});
        reader.readAsDataURL(video.slice(at,at+524288));
        return ready;
    };
    recorder.start(100);
    return true;
}"##;

pub(super) struct Recording {
    mark: watch::Sender<Value>,
    clicks: bool,
    keys: bool,
    stop: oneshot::Sender<()>,
    result: tokio::task::JoinHandle<Result<String, RpcError>>,
}

impl Tab {
    pub(super) async fn record(
        self: &Arc<Self>,
        start: bool,
        settings: &BrowserSettings,
        home: &Path,
    ) -> Result<Option<String>, RpcError> {
        if !start {
            let active = self
                .recording
                .locked()
                .take()
                .ok_or(ErrorCode::BrowserStale)?;
            let _ = active.stop.send(());
            let result = active.result.await.map_err(RpcError::internal)?;
            self.update(|s| s.page.recording = false);
            return result.map(Some);
        }
        if self.recording.locked().is_some() || home.as_os_str().is_empty() {
            return Err(ErrorCode::BrowserFailed.into());
        }
        let page = self.snapshot();
        let fps = settings.recording_fps.fps();
        let config = json!({"width":page.width.min(2560),"height":page.height.min(1440),"fps":fps});
        let recorder = self.session.companion().await?;
        if let Err(error) = recorder
            .evaluate(&format!("({START})({config})"), None)
            .await
        {
            if let Err(cleanup) = recorder.close().await {
                tracing::debug!(%cleanup,"recorder cleanup failed");
            }
            return Err(error);
        }
        self.session.call("Page.bringToFront", json!({})).await?;
        let frames = self.observe();
        self.ensure_paint().await?;
        let (stop, signal) = oneshot::channel();
        let (mark, marks) = watch::channel(Value::Null);
        let directory = home.join("browser").join("recordings");
        let tab = Arc::downgrade(self);
        let result = tokio::spawn(async move {
            let result = capture(&recorder, frames, marks, signal, fps, &directory).await;
            if let Err(error) = recorder.close().await {
                tracing::debug!(%error,"recorder target closed");
            }
            if let Some(tab) = tab.upgrade() {
                tab.update(|s| s.page.recording = false);
                if let Err(error) = &result {
                    tracing::warn!(tab=%tab.id, %error,"browser recording failed");
                }
            }
            result
        });
        *self.recording.locked() = Some(Recording {
            stop,
            result,
            mark,
            clicks: settings.show_clicks,
            keys: settings.show_keys,
        });
        self.update(|s| s.page.recording = true);
        Ok(None)
    }

    async fn mark_key(&self, mark: &watch::Sender<Value>, key: &str, modifiers: u8) {
        if self
            .page_tool(self.snapshot().document, json!({"action":"canShowKey"}))
            .await
            .is_ok_and(|v| v == true)
        {
            let mut label = String::new();
            for (bit, name) in [(2, "Ctrl+"), (4, "⌘"), (1, "Alt+"), (8, "Shift+")] {
                if modifiers & bit != 0 {
                    label.push_str(name)
                }
            }
            label.push_str(if key == " " { "Space" } else { key });
            mark.send_replace(json!({"key":label}));
        }
    }

    pub(super) async fn record_input(&self, input: &Action) {
        let Some((clicks, keys, mark)) = self
            .recording
            .locked()
            .as_ref()
            .map(|r| (r.clicks, r.keys, r.mark.clone()))
        else {
            return;
        };
        match input {
            Action::Pointer {
                point,
                phase: PointerPhase::Down,
                ..
            } if clicks => {
                let page = self.state.borrow();
                mark.send_replace(json!({"point":{"x":point.x/f64::from(page.page.width),"y":point.y/f64::from(page.page.height)}}));
            }
            Action::Key {
                key,
                modifiers,
                down: true,
                ..
            } if keys => self.mark_key(&mark, key, *modifiers).await,
            Action::Text { text } if keys && text.chars().count() == 1 => {
                self.mark_key(&mark, text, 0).await
            }
            _other => (),
        }
    }
}

async fn capture(
    session: &Session,
    mut frames: watch::Receiver<Option<Arc<Paint>>>,
    mut marks: watch::Receiver<Value>,
    mut stop: oneshot::Receiver<()>,
    fps: u32,
    directory: &Path,
) -> Result<String, RpcError> {
    let initial = frames
        .borrow_and_update()
        .clone()
        .ok_or(ErrorCode::BrowserFailed)?;
    session
        .evaluate(&format!("paint('{}',null)", initial.jpeg), None)
        .await?;
    drop(initial);
    let mut tick = tokio::time::interval(Duration::from_secs_f64(1. / f64::from(fps)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut overlay = 0;
    loop {
        tokio::select! {
            biased;
            end = &mut stop => {
                if end.is_err() {return Err(ErrorCode::BrowserClosed.into());}
                break
            },
            _ = tick.tick() => {}
        }
        let next = frames.has_changed().unwrap_or(false);
        let mark = if marks.has_changed().unwrap_or(false) {
            overlay = fps + 1;
            marks.borrow_and_update().clone()
        } else {
            Value::Null
        };
        if !next && overlay == 0 {
            continue;
        }
        overlay = overlay.saturating_sub(1);
        let image = if next {
            frames.borrow_and_update().clone()
        } else {
            None
        };
        let jpeg = image
            .as_ref()
            .map(|image| image.jpeg.as_str())
            .unwrap_or_default();
        if session
            .evaluate(&format!("paint('{jpeg}',{mark})"), None)
            .await?
            != true
        {
            break;
        }
    }
    let size = session
        .evaluate("finish()", None)
        .await?
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or(ErrorCode::BrowserFailed)?;
    if size > 80 * 1024 * 1024 {
        return Err(ErrorCode::BrowserFailed.into());
    }
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(RpcError::internal)?;
    let file = tempfile::Builder::new()
        .prefix("capture-")
        .suffix(".webm")
        .tempfile_in(directory)
        .map_err(RpcError::internal)?;
    let mut sink = tokio::fs::File::from_std(file.reopen().map_err(RpcError::internal)?);
    let mut written = 0;
    while written < size {
        let encoded = session.evaluate(&format!("chunk({written})"), None).await?;
        let bytes = STANDARD
            .decode(encoded.as_str().ok_or(ErrorCode::BrowserFailed)?)
            .map_err(RpcError::internal)?;
        if bytes.is_empty() || bytes.len() > 524288 {
            return Err(ErrorCode::BrowserFailed.into());
        }
        sink.write_all(&bytes).await.map_err(RpcError::internal)?;
        written += bytes.len() as u64;
    }
    sink.flush().await.map_err(RpcError::internal)?;
    let (_, path) = file.keep().map_err(RpcError::internal)?;
    Ok(path.to_string_lossy().into_owned())
}
