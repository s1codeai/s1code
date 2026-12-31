use nsh_core::prelude::*;
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::ops::{
    HtmlRenderParams, HtmlRenderRead, ToolOutputImageParams, ToolOutputImageRead,
    WorkspaceFileContent, WorkspaceFileParams, WorkspaceFileRead, WorkspaceImageContent,
    WorkspaceImageRead,
};

use crate::bridge::view_from;
use crate::codes::FailureCode;
use crate::rpc;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct FileTextView {
    pub path: String,
    pub text: String,
    pub size_bytes: f64,
    pub binary: bool,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

view_from!(WorkspaceFileContent => FileTextView {
    path,
    text,
    size_bytes,
    binary,
    truncated,
    ..Default::default()
});

pub async fn read(
    env_id: &str,
    thread_id: String,
    path: String,
    key: Option<String>,
) -> FileTextView {
    let params = WorkspaceFileParams {
        thread_id: ThreadId::from_raw(thread_id),
        path: path.clone(),
    };
    crate::reads::checked::<WorkspaceFileRead, _>(
        &crate::reads::FILES,
        key,
        env_id,
        params,
        move |result| match result {
            Ok(content) => content.into(),
            Err(failure) => FileTextView {
                path,
                error: Some(failure.code),
                ..FileTextView::default()
            },
        },
        |file| (file.error.is_none() && !file.binary).then_some(file.text.len()),
    )
    .await
}

pub async fn read_image(
    env_id: &str,
    thread_id: String,
    path: String,
    key: String,
) -> Option<String> {
    let params = WorkspaceFileParams {
        thread_id: ThreadId::from_raw(thread_id),
        path,
    };
    crate::reads::checked::<WorkspaceImageRead, _>(
        &crate::reads::IMAGES,
        Some(key),
        env_id,
        params,
        |result| result.ok().map(image_src),
        |value| value.as_ref().map(String::len),
    )
    .await
}

pub async fn read_tool_image(
    env_id: &str,
    thread_id: String,
    item_id: String,
    index: u32,
) -> Option<String> {
    let params = ToolOutputImageParams {
        thread_id: ThreadId::from_raw(thread_id),
        item_id: ItemId::from_raw(item_id),
        index,
    };
    let content = rpc::call::<ToolOutputImageRead>(env_id, &params)
        .await
        .ok()?;
    Some(image_src(content))
}

pub async fn read_html_render(
    env_id: &str,
    thread_id: String,
    attachment_id: String,
) -> Option<String> {
    let thread_id = ThreadId::from_raw(thread_id);
    let mut html = String::new();
    let mut offset = 0;
    loop {
        let params = HtmlRenderParams {
            thread_id: thread_id.clone(),
            attachment_id: attachment_id.clone(),
            offset,
        };
        let content = rpc::call::<HtmlRenderRead>(env_id, &params).await.ok()?;
        html.push_str(&content.html);
        match content.next_offset {
            None => return Some(html),
            Some(next) if next > offset => offset = next,
            Some(_) => return None,
        }
    }
}

pub fn image_src(content: WorkspaceImageContent) -> String {
    format!("data:{};base64,{}", content.mime_type, content.data_base64)
}
