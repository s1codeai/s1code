use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    WorkspaceFile, WorkspaceFileList, WorkspaceFileParams, WorkspaceFileRead, WorkspaceFiles,
    WorkspaceFilesParams,
};

use crate::failure::FailureCode;
use crate::session;
use crate::views::{FileEntryView, FileListView, FileTextView};

fn entries(files: Vec<WorkspaceFile>) -> Vec<FileEntryView> {
    files
        .into_iter()
        .map(|file| FileEntryView {
            path: file.path,
            size_bytes: file.size_bytes.map(|size| size as f64).unwrap_or(0.0),
            binary: file.binary,
        })
        .collect()
}

fn failed_list(code: FailureCode) -> FileListView {
    FileListView {
        error: Some(code),
        ..FileListView::default()
    }
}

fn failed_text(path: String, code: FailureCode) -> FileTextView {
    FileTextView {
        path,
        error: Some(code),
        ..FileTextView::default()
    }
}

pub async fn list(thread_id: String) -> FileListView {
    let Some(session) = session::current() else {
        return failed_list(FailureCode::Disconnected);
    };
    let params = WorkspaceFilesParams {
        thread_id: ThreadId::from_raw(thread_id),
    };
    match session.request::<WorkspaceFiles>(&params).await {
        Ok(WorkspaceFileList {
            root,
            files,
            truncated,
        }) => FileListView {
            root,
            files: entries(files),
            truncated,
            error: None,
        },
        Err(error) => failed_list(error.code.into()),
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
