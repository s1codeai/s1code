use s1_protocol::item::ItemBody;
use s1_protocol::permission::PermissionMode;
use serde::{Deserialize, Serialize};

use super::Context;
use crate::engine::configured_home;
use crate::html_render::{self, RenderError};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};

const SHOWN: &str = "Shown to the reader above your reply. Don't mention or describe the page; reply with only what it doesn't already say.";

#[derive(Debug, Deserialize)]
pub struct HtmlRenderArgs {
    path: Option<String>,
    html: Option<String>,
    title: String,
    height: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HtmlRenderReference {
    attachment_id: String,
    title: String,
    height: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HtmlRendered {
    html_render: HtmlRenderReference,
    message: &'static str,
}

enum Source {
    Html(String),
    Path(String),
}

fn failure(error: RenderError) -> ToolError {
    ToolError::new(error.code(), error.message())
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

impl HtmlRenderArgs {
    fn validate(self, local_images: bool) -> ToolResult<(Source, String, i64)> {
        if self
            .html
            .as_deref()
            .is_some_and(|html| !(1..=html_render::MAX_HTML_LENGTH).contains(&utf16_len(html)))
        {
            return Err(ToolError::invalid(format!(
                "html must be 1 to {} characters long.",
                html_render::MAX_HTML_LENGTH
            )));
        }
        if !(1..=html_render::MAX_TITLE_LENGTH).contains(&utf16_len(&self.title)) {
            return Err(ToolError::invalid(format!(
                "title must be 1 to {} characters long.",
                html_render::MAX_TITLE_LENGTH
            )));
        }
        let source = match (self.html, self.path) {
            (Some(html), None) => Source::Html(html),
            (None, Some(_)) if !local_images => {
                return Err(ToolError::new(
                    FailureCode::CapabilityDenied,
                    "Pass html instead of path: only full-access threads may pass a path.",
                ));
            }
            (None, Some(path)) => Source::Path(path),
            (Some(_), Some(_)) | (None, None) => {
                return Err(ToolError::invalid("Pass exactly one of html or path."));
            }
        };
        Ok((source, self.title, self.height))
    }
}

pub async fn render(cx: &Context<'_>, args: HtmlRenderArgs) -> ToolResult<HtmlRendered> {
    let caller = cx.caller()?;
    let local_images = caller.permission_mode == PermissionMode::FullAccess;
    let (source, title, height) = args.validate(local_images)?;
    let dir = cx.engine.mcp().attachments.dir();
    let internal: Vec<_> = configured_home(&cx.engine.home())
        .map(std::path::Path::to_path_buf)
        .into_iter()
        .chain([dir.clone()])
        .collect();
    let thread = caller.thread_id.clone();
    let stored_dir = dir.clone();
    let (attachment_id, kept) = tokio::task::spawn_blocking(move || {
        let html = match source {
            Source::Html(html) => html,
            Source::Path(path) => html_render::read_page_file(&path, &internal)?,
        };
        let page = html_render::prepare(&html, local_images)?;
        html_render::store(&stored_dir, &thread, &page).map(|id| (id, page))
    })
    .await
    .map_err(|_| failure(RenderError::Store))?
    .map_err(failure)?;
    let reference = HtmlRenderReference {
        attachment_id,
        title: html_render::title(&title),
        height: html_render::clamp_height(height),
    };
    let shown = cx
        .engine
        .runtime(&caller.thread_id)
        .show(ItemBody::HtmlRender {
            attachment_id: reference.attachment_id.clone(),
            title: reference.title.clone(),
            height: reference.height,
        })
        .await;
    if shown.is_err() {
        html_render::remove(&dir, &reference.attachment_id);
        return Err(ToolError::new(
            FailureCode::ParentNotActive,
            "The calling provider no longer owns an active thread run.",
        ));
    }
    super::workstream::keep_page(cx, &caller.thread_id, &reference.title, &kept).await;
    Ok(HtmlRendered {
        html_render: reference,
        message: SHOWN,
    })
}
