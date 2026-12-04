use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{WorkspaceFileParams, WorkspaceFileRead, WorkspaceImageRead};

use crate::failure::FailureCode;
use crate::session;
use crate::views::FileTextView;

fn failed_text(path: String, code: FailureCode) -> FileTextView {
    FileTextView {
        path,
        error: Some(code),
        ..FileTextView::default()
    }
}

pub async fn read(thread_id: String, path: String) -> FileTextView {
    let Some(session) = session::current() else {
        return failed_text(path, FailureCode::Disconnected);
    };
    let params = WorkspaceFileParams {
        thread_id: ThreadId::from_raw(thread_id),
        path: path.clone(),
    };
    match session.request::<WorkspaceFileRead>(&params).await {
        Ok(content) => FileTextView {
            path: content.path,
            text: content.text,
            size_bytes: content.size_bytes as f64,
            binary: content.binary,
            truncated: content.truncated,
            error: None,
        },
        Err(error) => failed_text(path, error.code.into()),
    }
}

pub async fn read_image(thread_id: String, path: String) -> Option<String> {
    let session = session::current()?;
    let content = session
        .request::<WorkspaceImageRead>(&WorkspaceFileParams {
            thread_id: ThreadId::from_raw(thread_id),
            path,
        })
        .await
        .ok()?;
    Some(format!(
        "data:{};base64,{}",
        content.mime_type, content.data_base64
    ))
}
