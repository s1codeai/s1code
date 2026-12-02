use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    WorkspaceFile, WorkspaceFileList, WorkspaceFileParams, WorkspaceFileRead, WorkspaceFiles,
    WorkspaceFilesParams,
};

use crate::live;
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

pub async fn list(thread_id: String) -> Option<FileListView> {
    let session = live::session()?;
    let params = WorkspaceFilesParams {
        thread_id: ThreadId::from_raw(thread_id),
    };
    match session.request::<WorkspaceFiles>(&params).await {
        Ok(WorkspaceFileList {
            root,
            files,
            truncated,
        }) => Some(FileListView {
            root,
            files: entries(files),
            truncated,
        }),
        Err(_) => None,
    }
}

pub async fn read(thread_id: String, path: String) -> Option<FileTextView> {
    let session = live::session()?;
    let params = WorkspaceFileParams {
        thread_id: ThreadId::from_raw(thread_id),
        path,
    };
    match session.request::<WorkspaceFileRead>(&params).await {
        Ok(content) => Some(FileTextView {
            path: content.path,
            text: content.text,
            size_bytes: content.size_bytes as f64,
            binary: content.binary,
            truncated: content.truncated,
        }),
        Err(_) => None,
    }
}
