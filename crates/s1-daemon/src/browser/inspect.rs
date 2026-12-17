use s1_protocol::browser::{InspectParams, Inspection, Point, Rect};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use uuid::Uuid;

use super::tab::{Actor, Tab};
use crate::sync::LockExt;

const PICK: &str = r#"({x,y,levels})=>{
    let node = document.elementFromPoint(x,y);
    while (node && node.shadowRoot) {
        const next = node.shadowRoot.elementFromPoint(x,y);
        if (!next || next === node) break;
        node = next;
    }
    if (!node) return null;
    const parent = el => el.parentElement ?? el.getRootNode().host;
    let ancestor = 0;
    while (ancestor < levels && parent(node) && parent(node) !== document.documentElement) {
        node = parent(node);
        ancestor++;
    }
    const rect = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    let fixed = false, left = rect.left, top = rect.top, right = rect.right, bottom = rect.bottom;
    for (let el=node; el; el=parent(el)) {
        const css = getComputedStyle(el);
        if (el !== node && el !== document.body && el !== document.documentElement &&
            (css.overflowX !== "visible" || css.overflowY !== "visible")) {
            const bounds = el.getBoundingClientRect();
            if (css.overflowX !== "visible") {
                left = Math.max(left, bounds.left + el.clientLeft);
                right = Math.min(right, bounds.left + el.clientLeft + el.clientWidth);
            }
            if (css.overflowY !== "visible") {
                top = Math.max(top, bounds.top + el.clientTop);
                bottom = Math.min(bottom, bounds.top + el.clientTop + el.clientHeight);
            }
        }
        if (css.position === "fixed") {fixed=true;break}
    }
    const privateNode = node.matches('input,textarea,select,iframe') || node.isContentEditable;
    const tag = node.localName;
    const name = (node.getAttribute('aria-label') || node.getAttribute('alt') ||
        (privateNode ? '' : node.innerText) || '').trim().replace(/\s+/g,' ').slice(0,120);
    const classes = Array.from(node.classList).slice(0,3).map(c=>'.'+CSS.escape(c)).join('');
    const selector = node.id ? '#'+CSS.escape(node.id) : tag+classes;
    const styles = ['font-size','font-weight','line-height','color','background-color','padding','margin']
        .map(key=>key+': '+style.getPropertyValue(key)).join('; ');
    return {tag:tag.slice(0,48),name,selector:selector.slice(0,160),styles:styles.slice(0,500),
        rect:{x:left,y:top,width:right-left,height:bottom-top},scroll_x:scrollX,scroll_y:scrollY,fixed,ancestor};
}"#;

impl Tab {
    pub(super) async fn world(&self, document: u64) -> Result<i64, RpcError> {
        let mut world = self.world.lock().await;
        if let Some((epoch, id)) = *world
            && epoch == document
        {
            return Ok(id);
        }
        let frame = self.main_frame.locked().clone();
        let value = self
            .session
            .call(
                "Page.createIsolatedWorld",
                json!({
                    "frameId":frame, "worldName":"s1code-browser"
                }),
            )
            .await?;
        let id = value["executionContextId"]
            .as_i64()
            .ok_or(ErrorCode::BrowserStale)?;
        self.session
            .evaluate(include_str!("automation.js"), Some(id))
            .await?;
        self.check_document(document)?;
        *world = Some((document, id));
        Ok(id)
    }

    pub(super) fn check_document(&self, document: u64) -> Result<(), RpcError> {
        self.available()?;
        if self.state.borrow().page.document != document {
            return Err(ErrorCode::BrowserStale.into());
        }
        Ok(())
    }

    pub(super) async fn isolated(
        &self,
        document: u64,
        script: &str,
        data: Value,
    ) -> Result<Value, RpcError> {
        let context = self.world(document).await?;
        let result = self
            .session
            .evaluate(&format!("({script})({data})"), Some(context))
            .await;
        self.check_document(document)?;
        if result.is_err() {
            let mut world = self.world.lock().await;
            if *world == Some((document, context)) {
                *world = None;
            }
        }
        result
    }

    pub(crate) async fn inspect(
        &self,
        p: &InspectParams,
        viewer: Uuid,
    ) -> Result<Inspection, RpcError> {
        self.control(Actor::Viewer(viewer))?;
        self.check_document(p.document)?;
        let page = self.snapshot();
        let width = f64::from(page.width);
        let height = f64::from(page.height);
        let mut hit: Inspection = match (p.point, p.region) {
            (Some(point), None) => {
                self.check_point(point)?;
                let pick = json!({"x":point.x, "y":point.y, "levels":p.ancestor.min(32)});
                let result = self.isolated(p.document, PICK, pick).await?;
                serde_json::from_value(result).map_err(|_| ErrorCode::BrowserStale)?
            }
            (None, region) => {
                let offset = self
                    .isolated(p.document, "()=>({x:scrollX,y:scrollY})", Value::Null)
                    .await?;
                let pos: Point = serde_json::from_value(offset).map_err(RpcError::internal)?;
                Inspection {
                    rect: region.unwrap_or(Rect {
                        x: 0.,
                        y: 0.,
                        width,
                        height,
                    }),
                    tag: if region.is_some() {
                        "region"
                    } else {
                        "viewport"
                    }
                    .into(),
                    name: String::new(),
                    selector: String::new(),
                    styles: String::new(),
                    scroll_x: pos.x,
                    scroll_y: pos.y,
                    fixed: false,
                    ancestor: 0,
                    png: None,
                }
            }
            (Some(_), Some(_)) => return Err(ErrorCode::InvalidParams.into()),
        };
        hit.rect = bounded(hit.rect, width, height, 0.)?;
        if p.capture {
            let clip = bounded(hit.rect, width, height, 4.)?;
            let data = self.screenshot().await?;
            hit.png = Some(if p.point.is_some() || p.region.is_some() {
                crate::engine::blocking(move || crop(&data, clip, width, height)).await??
            } else {
                data
            });
            self.check_document(p.document)?;
        }
        self.control(Actor::Viewer(viewer))?;
        Ok(hit)
    }

    pub(super) async fn capture(&self, params: Value) -> Result<String, RpcError> {
        let _viewport = self.viewport.lock().await;
        let mut value = self.session.call("Page.captureScreenshot", params).await?;
        match value["data"].take() {
            Value::String(data) => Ok(data),
            _other => Err(ErrorCode::BrowserFailed.into()),
        }
    }

    pub(super) async fn screenshot(&self) -> Result<String, RpcError> {
        let data = self
            .capture(json!({"format":"png","fromSurface":true}))
            .await?;
        if data.len() > 12 * 1024 * 1024 {
            return Err(ErrorCode::AttachmentRejected.into());
        }
        Ok(data)
    }
}

fn crop(data: &str, rect: Rect, width: f64, height: f64) -> Result<String, RpcError> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let bytes = STANDARD.decode(data).map_err(RpcError::internal)?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(RpcError::internal)?;
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= 64 * 1024 * 1024)
        .ok_or(ErrorCode::AttachmentRejected)?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(RpcError::internal)?;
    let sx = f64::from(info.width) / width;
    let sy = f64::from(info.height) / height;
    let left = (rect.x * sx).floor() as usize;
    let top = (rect.y * sy).floor() as usize;
    let right = (((rect.x + rect.width) * sx).ceil() as usize).min(info.width as usize);
    let bottom = (((rect.y + rect.height) * sy).ceil() as usize).min(info.height as usize);
    if left >= right || top >= bottom {
        return Err(ErrorCode::BrowserStale.into());
    }
    let stride = info.color_type.samples();
    let row_size = (right - left) * stride;
    for row in top..bottom {
        let first = row * info.line_size + left * stride;
        pixels.copy_within(first..first + row_size, (row - top) * row_size);
    }
    let mut cropped = Vec::new();
    let mut encoder = png::Encoder::new(&mut cropped, (right - left) as u32, (bottom - top) as u32);
    encoder.set_color(info.color_type);
    encoder.set_depth(info.bit_depth);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .map_err(RpcError::internal)?
        .write_image_data(&pixels[..row_size * (bottom - top)])
        .map_err(RpcError::internal)?;
    Ok(STANDARD.encode(cropped))
}

fn bounded(rect: Rect, width: f64, height: f64, padding: f64) -> Result<Rect, RpcError> {
    let x = (rect.x - padding).max(0.);
    let y = (rect.y - padding).max(0.);
    let w = (rect.x + rect.width + padding).min(width) - x;
    let h = (rect.y + rect.height + padding).min(height) - y;
    if w < 1. || h < 1. {
        return Err(ErrorCode::InvalidParams.into());
    }
    Ok(Rect {
        x,
        y,
        width: w,
        height: h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires an installed Chromium browser"]
    async fn captures_preserve_input_coordinates_and_viewport_changes() {
        use crate::browser::{Browser, Browsers, ProfileDir, ProfileKey};
        use s1_protocol::browser::{BrowserSettings, INCOGNITO, OpenParams, Viewport};

        let dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let host = std::sync::Arc::new(Browsers::default());
        let binary = host.runtime.prepare(home.path()).await.unwrap();
        let browser = Browser::launch(ProfileDir::Private(dir), &binary)
            .await
            .unwrap();
        let params = OpenParams {
            thread_id: "test".into(),
            profile: Some(INCOGNITO.into()),
            address: String::new(),
            width: 691,
            height: 839,
            pixel_ratio: 2,
        };
        let key = ProfileKey {
            project: "project".into(),
            profile: INCOGNITO.into(),
            private: Some(params.thread_id.clone()),
        };
        let tab = Tab::new(
            &host,
            browser.new_page().await.unwrap(),
            key,
            params,
            &BrowserSettings::default(),
            false,
        );
        tab.initialize(None).await.unwrap();
        let viewport = || tab.session.evaluate("[innerWidth,innerHeight]", None);
        assert_eq!(viewport().await.unwrap(), json!([691, 839]));
        tab.session
            .evaluate(
                "addEventListener('click', e => window.hit = [e.clientX, e.clientY])",
                None,
            )
            .await
            .unwrap();
        let (captured, clicked) = tokio::join!(biased;
            tab.screenshot(),
            tab.click(Point { x: 60., y: 170. }),
        );
        captured.unwrap();
        clicked.unwrap();
        let hit = tab.session.evaluate("window.hit", None).await.unwrap();
        let (captured, resized) = tokio::join!(biased;
            tab.screenshot(),
            tab.resize(Viewport::Fill, 390, 755, 100, 1),
        );
        captured.unwrap();
        resized.unwrap();
        let current = viewport().await.unwrap();
        tab.session.close().await.unwrap();
        browser.shutdown().await;
        assert_eq!(hit, json!([60, 170]));
        assert_eq!(current, json!([390, 755]));
    }

    #[test]
    fn clip_does_not_cross_the_viewport_edges() {
        let rect = Rect {
            x: -50.,
            y: 12.,
            width: 500.,
            height: 70.,
        };
        assert_eq!(
            bounded(rect, 390., 800., 4.).unwrap(),
            Rect {
                x: 0.,
                y: 8.,
                width: 390.,
                height: 78.
            }
        );
        assert!(bounded(rect, 390., 5., 0.).is_err());
    }
}
