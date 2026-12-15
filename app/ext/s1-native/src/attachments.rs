use nsh_core::prelude::*;
use s1_client_core::attachment::{attachment_mime, upload_params};
use s1_protocol::attachment::{Attachment, AttachmentKind, AttachmentRejection};
use s1_protocol::ops::{AttachmentImageParams, AttachmentImageRead, AttachmentUpload};

use crate::codes::{AttachmentReason, FailureCode};
use crate::drafts;
use crate::rpc::{self, Failure};

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachmentInput {
    pub name: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RejectedAttachment {
    pub name: String,
    pub reason: AttachmentReason,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachOutcome {
    pub added: Vec<String>,
    pub rejected: Vec<RejectedAttachment>,
    pub code: Option<FailureCode>,
}

enum Refusal {
    Rejected(AttachmentRejection),
    Failed(FailureCode),
}

impl From<AttachmentRejection> for Refusal {
    fn from(reason: AttachmentRejection) -> Self {
        Self::Rejected(reason)
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        match failure.text("reason").and_then(AttachmentRejection::parse) {
            Some(reason) if failure.code == FailureCode::AttachmentRejected => {
                Self::Rejected(reason)
            }
            _ => Self::Failed(failure.code),
        }
    }
}

pub async fn attach(
    env_id: &str,
    key: &str,
    inputs: Vec<AttachmentInput>,
    allow_files: bool,
) -> AttachOutcome {
    let mut outcome = AttachOutcome::default();
    for input in inputs {
        let mime = attachment_mime(&input.name, &input.mime);
        let result = upload(env_id, key, &input.name, &mime, &input.data, allow_files).await;
        if !record(&mut outcome, input.name, result) {
            break;
        }
    }
    outcome
}

fn record(outcome: &mut AttachOutcome, name: String, result: Result<String, Refusal>) -> bool {
    match result {
        Ok(id) => outcome.added.push(id),
        Err(Refusal::Rejected(reason)) => outcome.rejected.push(RejectedAttachment {
            name,
            reason: reason.into(),
        }),
        Err(Refusal::Failed(code)) => {
            outcome.code = Some(code);
            return false;
        }
    }
    true
}

async fn upload(
    env_id: &str,
    key: &str,
    name: &str,
    mime_type: &str,
    data: &[u8],
    allow_files: bool,
) -> Result<String, Refusal> {
    let (kind, params) = upload_params(name, mime_type, data)?;
    if kind == AttachmentKind::File && !allow_files {
        return Err(AttachmentRejection::UnsupportedByAgent.into());
    }
    let provisional = Attachment {
        kind,
        id: String::new(),
        name: name.to_owned(),
        mime_type: params.mime_type.clone(),
        size_bytes: data.len() as u64,
        source: None,
    };
    drafts::admits(key, &[provisional])?;
    let attachment = rpc::call::<AttachmentUpload>(env_id, &params).await?;
    let id = attachment.id.clone();
    drafts::add_attachment(key.to_owned(), attachment)?;
    Ok(id)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn attach_paths(
    env_id: &str,
    key: &str,
    paths: Vec<std::path::PathBuf>,
    allow_files: bool,
) -> AttachOutcome {
    let mut outcome = AttachOutcome::default();
    for path in paths {
        let name = s1_client_core::attachment::file_name(&path.to_string_lossy());
        let mime = attachment_mime(&name, "");
        let read = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > s1_protocol::attachment::MAX_IMAGE_BYTES => {
                Err(AttachmentRejection::TooLarge)
            }
            Ok(_) => std::fs::read(&path).map_err(|_| AttachmentRejection::Unreadable),
            Err(_) => Err(AttachmentRejection::Unreadable),
        };
        let result = match read {
            Ok(data) => upload(env_id, key, &name, &mime, &data, allow_files).await,
            Err(reason) => Err(reason.into()),
        };
        if !record(&mut outcome, name, result) {
            break;
        }
    }
    outcome
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn attach_uris(
    env_id: &str,
    key: &str,
    uris: Vec<String>,
    allow_files: bool,
) -> AttachOutcome {
    let paths = uris
        .iter()
        .filter_map(|uri| s1_client_core::attachment::path_from_uri(uri))
        .collect();
    attach_paths(env_id, key, paths, allow_files).await
}

#[cfg(target_arch = "wasm32")]
fn unsupported() -> AttachOutcome {
    AttachOutcome {
        code: Some(FailureCode::Unsupported),
        ..AttachOutcome::default()
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn attach_uris(
    _env_id: &str,
    _key: &str,
    _uris: Vec<String>,
    _allow_files: bool,
) -> AttachOutcome {
    unsupported()
}

pub async fn read_image(
    env_id: &str,
    thread_id: Option<String>,
    attachment_id: String,
) -> Option<String> {
    let params = AttachmentImageParams {
        thread_id: thread_id.map(s1_protocol::ids::ThreadId::from_raw),
        attachment_id,
    };
    let content = rpc::call::<AttachmentImageRead>(env_id, &params)
        .await
        .ok()?;
    Some(crate::workspace::image_src(content))
}
