use std::sync::Arc;

use nsh_core::prelude::*;
use s1_client_core::attachment::{attachment_mime, data_url};
use s1_client_core::upload::is_local;
use s1_protocol::attachment::{Attachment, AttachmentKind, AttachmentRejection, check_upload};
use s1_protocol::ops::{AttachmentImageParams, AttachmentImageRead};

use crate::codes::{AttachmentReason, FailureCode};
use crate::rpc;
use crate::uploads::{self, Bytes};
use crate::{drafts, reads, workspace};

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachmentInput {
    pub name: String,
    pub mime: String,
    pub size: f64,
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RejectedAttachment {
    pub name: String,
    pub reason: AttachmentReason,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachOutcome {
    pub ids: Vec<Option<String>>,
    pub rejected: Vec<RejectedAttachment>,
    pub code: Option<FailureCode>,
}

struct Intake<'a> {
    env_id: &'a str,
    key: &'a str,
    allow_files: bool,
    outcome: AttachOutcome,
}

impl Intake<'_> {
    fn take(
        &mut self,
        name: String,
        mime: &str,
        size_bytes: u64,
        source: Option<Bytes>,
    ) -> Option<String> {
        let admitted = self.admit(&name, mime, size_bytes, source);
        let id = match admitted {
            Ok(id) => Some(id),
            Err(reason) => {
                self.refuse(name, reason);
                None
            }
        };
        self.outcome.ids.push(id.clone());
        id
    }

    fn refuse(&mut self, name: String, reason: AttachmentRejection) {
        self.outcome.rejected.push(RejectedAttachment {
            name,
            reason: reason.into(),
        });
    }

    fn admit(
        &self,
        name: &str,
        mime: &str,
        size_bytes: u64,
        source: Option<Bytes>,
    ) -> Result<String, AttachmentRejection> {
        let mime_type = attachment_mime(name, mime);
        let kind = check_upload(&mime_type, size_bytes)?;
        if kind == AttachmentKind::File && !self.allow_files {
            return Err(AttachmentRejection::UnsupportedByAgent);
        }
        let file = Attachment {
            kind,
            id: String::new(),
            name: name.to_owned(),
            mime_type,
            size_bytes,
            source: None,
        };
        drafts::admits(self.key, std::slice::from_ref(&file))?;
        uploads::admits(size_bytes)?;
        let file = uploads::add(self.env_id, file, source);
        let id = file.id.clone();
        drafts::add_attachment(self.key.to_owned(), file)?;
        Ok(id)
    }
}

fn intake<'a>(env_id: &'a str, key: &'a str, allow_files: bool) -> Intake<'a> {
    Intake {
        env_id,
        key,
        allow_files,
        outcome: AttachOutcome::default(),
    }
}

pub fn attach(
    env_id: &str,
    key: &str,
    inputs: Vec<AttachmentInput>,
    allow_files: bool,
) -> AttachOutcome {
    let mut intake = intake(env_id, key, allow_files);
    for AttachmentInput {
        name,
        mime,
        size,
        data,
    } in inputs
    {
        let size = data.as_ref().map_or(size as u64, |data| data.len() as u64);
        intake.take(name, &mime, size, data.map(Arc::new));
    }
    uploads::start(env_id);
    intake.outcome
}

pub fn supply(id: &str, data: Option<Vec<u8>>) {
    let read = data.ok_or(AttachmentRejection::Unreadable);
    uploads::supply(
        id,
        read.and_then(|bytes| {
            check_upload("application/octet-stream", bytes.len() as u64).map(|_| bytes)
        }),
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn attach_uris(env_id: &str, key: &str, uris: &[String], allow_files: bool) -> AttachOutcome {
    let mut intake = intake(env_id, key, allow_files);
    let paths = uris
        .iter()
        .filter_map(|uri| s1_client_core::attachment::path_from_uri(uri));
    for path in paths {
        let name = s1_client_core::attachment::file_name(&path.to_string_lossy());
        let size = match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => meta.len(),
            Ok(_) | Err(_) => {
                intake.refuse(name, AttachmentRejection::Unreadable);
                intake.outcome.ids.push(None);
                continue;
            }
        };
        if let Some(id) = intake.take(name, "", size, None) {
            crate::background::run(async move {
                let read = crate::live::remote::offload(async move {
                    tokio::task::spawn_blocking(move || std::fs::read(path).ok()).await
                });
                supply(&id, read.await.and_then(Result::ok).flatten());
            });
        }
    }
    intake.outcome
}

#[cfg(target_arch = "wasm32")]
pub fn attach_uris(
    _env_id: &str,
    _key: &str,
    _uris: &[String],
    _allow_files: bool,
) -> AttachOutcome {
    AttachOutcome {
        code: Some(FailureCode::Unsupported),
        ..AttachOutcome::default()
    }
}

pub fn recent_image(key: String, workspace: bool) -> Option<reads::RecentImage> {
    reads::image(key.clone(), workspace).or_else(|| {
        let value = local_image(reads::local_attachment(&key)?)?;
        reads::keep_image(None, key, value.clone());
        Some(reads::RecentImage { value, fresh: true })
    })
}

fn local_image(id: &str) -> Option<String> {
    let (mime_type, bytes) = uploads::source(id)?;
    Some(data_url(&mime_type, &bytes))
}

pub async fn read_image(
    env_id: &str,
    thread_id: Option<String>,
    attachment_id: String,
) -> Option<String> {
    let mut params = AttachmentImageParams {
        thread_id: thread_id.map(s1_protocol::ids::ThreadId::from_raw),
        attachment_id,
    };
    if is_local(&params.attachment_id) {
        params = AttachmentImageParams {
            thread_id: None,
            attachment_id: uploads::remote_id(&params.attachment_id)?,
        };
    }
    let content = rpc::call::<AttachmentImageRead>(env_id, &params)
        .await
        .ok()?;
    Some(workspace::image_src(content))
}

#[cfg(test)]
mod tests {
    use s1_protocol::attachment::MAX_IMAGE_BYTES;

    use super::*;

    fn files(count: usize) -> Vec<AttachmentInput> {
        let file = AttachmentInput {
            name: "notes.txt".into(),
            mime: "text/plain".into(),
            size: MAX_IMAGE_BYTES as f64,
            data: None,
        };
        vec![file; count]
    }

    #[test]
    fn files_waiting_for_the_host_take_a_bounded_amount_of_memory() {
        let key = "attachments-bounded";
        let room = (uploads::WAITING_BYTES / MAX_IMAGE_BYTES) as usize;
        let outcome = attach("nowhere", key, files(room + 2), true);
        let added: Vec<_> = outcome.ids.iter().flatten().cloned().collect();
        assert_eq!(added.len(), room);
        let reasons: Vec<_> = outcome.rejected.iter().map(|r| r.reason).collect();
        assert_eq!(reasons, [AttachmentReason::Backlog; 2]);

        supply(&added[0], None);
        let outcome = attach("nowhere", key, files(2), true);
        assert_eq!(outcome.ids.iter().flatten().count(), 1);

        drafts::edit_attachments(key.into(), Vec::new(), added);
        assert_eq!(attach("nowhere", key, files(2), true).rejected, []);
    }
}
