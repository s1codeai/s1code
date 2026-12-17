use s1_protocol::browser::{InspectParams, Inspection, Point, Rect};
use s1_protocol::{ErrorCode, RpcError};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::tab::{Actor, Tab};
use crate::sync::LockExt;

#[derive(Deserialize)]
struct Hit {
    tag: String,
    name: String,
    selector: String,
    styles: String,
    rect: Rect,
    scroll_x: f64,
    scroll_y: f64,
}

const PICK: &str = r#"({x,y})=>{
    let node = document.elementFromPoint(x,y);
    while (node && node.shadowRoot) {
        const next = node.shadowRoot.elementFromPoint(x,y);
        if (!next || next === node) break;
        node = next;
    }
    if (!node) return null;
    const rect = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    const privateNode = node.matches('input,textarea,select,iframe') || node.isContentEditable;
    const tag = node.localName;
    const name = (node.getAttribute('aria-label') || node.getAttribute('alt') ||
        (privateNode ? '' : node.innerText) || '').trim().replace(/\s+/g,' ').slice(0,120);
    const classes = Array.from(node.classList).slice(0,3).map(c=>'.'+CSS.escape(c)).join('');
    const selector = node.id ? '#'+CSS.escape(node.id) : tag+classes;
    const styles = ['font-size','font-weight','line-height','color','background-color','padding','margin']
        .map(key=>key+': '+style.getPropertyValue(key)).join('; ');
    return {tag:tag.slice(0,48),name,selector:selector.slice(0,160),styles:styles.slice(0,500),
        rect:{x:rect.x,y:rect.y,width:rect.width,height:rect.height},scroll_x:scrollX,scroll_y:scrollY};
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
        let (tag, name, selector, styles, rect, scroll_x, scroll_y) = match (p.point, p.region) {
            (Some(point), None) => {
                self.check_point(point)?;
                let result = self.isolated(p.document, PICK, json!(point)).await?;
                let hit: Hit =
                    serde_json::from_value(result).map_err(|_| ErrorCode::BrowserStale)?;
                (
                    hit.tag,
                    hit.name,
                    hit.selector,
                    hit.styles,
                    hit.rect,
                    hit.scroll_x,
                    hit.scroll_y,
                )
            }
            (None, region) => {
                let offset = self
                    .isolated(p.document, "()=>({x:scrollX,y:scrollY})", Value::Null)
                    .await?;
                let pos: Point = serde_json::from_value(offset).map_err(RpcError::internal)?;
                let tag = if region.is_some() {
                    "region"
                } else {
                    "viewport"
                };
                (
                    tag.into(),
                    String::new(),
                    String::new(),
                    String::new(),
                    region.unwrap_or(Rect {
                        x: 0.,
                        y: 0.,
                        width,
                        height,
                    }),
                    pos.x,
                    pos.y,
                )
            }
            (Some(_), Some(_)) => return Err(ErrorCode::InvalidParams.into()),
        };
        let rect = bounded(rect, width, height, 0.)?;
        let png = if p.capture {
            let clip = bounded(rect, width, height, 4.)?;
            let data = self.screenshot().await?;
            let data = if p.point.is_some() || p.region.is_some() {
                crate::engine::blocking(move || crop(&data, clip, width, height)).await??
            } else {
                data
            };
            self.check_document(p.document)?;
            Some(data)
        } else {
            None
        };
        self.control(Actor::Viewer(viewer))?;
        Ok(Inspection {
            rect,
            tag,
            name,
            selector,
            styles,
            scroll_x,
            scroll_y,
            png,
        })
    }

    pub(super) async fn screenshot(&self) -> Result<String, RpcError> {
        let params = json!({"format":"png","fromSurface":true});
        let mut value = self.session.call("Page.captureScreenshot", params).await?;
        match value["data"].take() {
            Value::String(data) if data.len() <= 12 * 1024 * 1024 => Ok(data),
            _other => Err(ErrorCode::AttachmentRejected.into()),
        }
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
