use s1_protocol::attachment::{
    Attachment, AttachmentKind, AttachmentSource, MAX_FILE_BYTES, MAX_IMAGE_BYTES,
    NATIVE_IMAGE_MIME_TYPES, limit_error,
};
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId, TurnId};
use s1_protocol::item::{DelegatedFrom, ItemBody};
use s1_protocol::model::{ThreadStatus, ThreadSummary};
use serde::{Deserialize, Serialize};

use super::Context;
use super::messaging::active_run;
use super::threads::Status;
use crate::attachments::{self, ClaimError, Upload, is_pending};
use crate::mcp::args::Text;
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::store::NewMessage;

const MAX_MESSAGE_CHARS: usize = 120_000;
const MAX_ATTACHMENTS_PER_CALL: usize = 8;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUpload {
    #[serde(rename = "type")]
    kind: Option<AttachmentKind>,
    name: Text<255>,
    mime_type: String,
    size_bytes: u64,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "RawUpload")]
pub struct UploadArg(Upload);

impl TryFrom<RawUpload> for UploadArg {
    type Error = String;

    fn try_from(raw: RawUpload) -> Result<Self, String> {
        let kind = raw.kind.unwrap_or(AttachmentKind::Image);
        let (mime_ok, max) = match kind {
            AttachmentKind::Image => (
                NATIVE_IMAGE_MIME_TYPES.contains(&raw.mime_type.as_str()),
                MAX_IMAGE_BYTES,
            ),
            AttachmentKind::File => {
                let trimmed = raw.mime_type.trim();
                (!trimmed.is_empty() && trimmed.len() <= 100, MAX_FILE_BYTES)
            }
        };
        if !mime_ok {
            return Err(match kind {
                AttachmentKind::Image => format!(
                    "mimeType must be one of {}",
                    NATIVE_IMAGE_MIME_TYPES.join(", ")
                ),
                AttachmentKind::File => {
                    "mimeType must be a non-empty string of at most 100 characters".to_owned()
                }
            });
        }
        if !(1..=max).contains(&raw.size_bytes) {
            return Err(format!("sizeBytes must be between 1 and {max}"));
        }
        Ok(Self(Upload {
            kind,
            name: raw.name.into_string(),
            mime_type: match kind {
                AttachmentKind::Image => raw.mime_type,
                AttachmentKind::File => raw.mime_type.trim().to_owned(),
            },
            size_bytes: raw.size_bytes,
        }))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareArgs {
    upload: UploadArg,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    attachment_id: String,
    relative_url: String,
    expires_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    upload_url: Option<String>,
}

pub fn prepare_upload(cx: &Context<'_>, args: PrepareArgs) -> ToolResult<Prepared> {
    let caller = cx.live_caller()?;
    let prepared = cx
        .engine
        .mcp()
        .attachments
        .prepare(caller.thread_id.as_str(), args.upload.0);
    let upload_url = cx
        .engine
        .mcp()
        .origin()
        .map(|origin| format!("{origin}{}", prepared.relative_url));
    Ok(Prepared {
        attachment_id: prepared.attachment_id,
        relative_url: prepared.relative_url,
        expires_at: prepared.expires_at,
        upload_url,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscardArgs {
    attachment_id: Text<256>,
}

#[derive(Debug, Serialize)]
pub struct Discarded {}

pub fn discard(cx: &Context<'_>, args: DiscardArgs) -> ToolResult<Discarded> {
    let caller = cx.live_caller()?;
    cx.engine
        .mcp()
        .attachments
        .discard(caller.thread_id.as_str(), args.attachment_id.as_str())
        .map_err(|err| ToolError::invalid(err.to_string()))?;
    Ok(Discarded {})
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAttachment {
    #[serde(rename = "type")]
    kind: AttachmentKind,
    id: Text<128>,
    name: Text<255>,
    mime_type: Text<100>,
    size_bytes: u64,
    source: Option<AttachmentSource>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawAttachment")]
pub struct AttachmentInput(Attachment);

impl TryFrom<RawAttachment> for AttachmentInput {
    type Error = String;

    fn try_from(raw: RawAttachment) -> Result<Self, String> {
        if !raw
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("id must match ^[a-z0-9_-]+$".to_owned());
        }
        let in_range = match raw.kind {
            AttachmentKind::Image => {
                if !raw.mime_type.to_ascii_lowercase().starts_with("image/") {
                    return Err("an image mimeType must start with image/".to_owned());
                }
                if raw.source.is_some() {
                    return Err("an image takes no source".to_owned());
                }
                raw.size_bytes <= MAX_IMAGE_BYTES
            }
            AttachmentKind::File => (1..=MAX_FILE_BYTES).contains(&raw.size_bytes),
        };
        if !in_range {
            return Err("sizeBytes is out of range".to_owned());
        }
        Ok(Self(Attachment {
            kind: raw.kind,
            id: raw.id.into_string(),
            name: raw.name.into_string(),
            mime_type: raw.mime_type.into_string(),
            size_bytes: raw.size_bytes,
            source: raw.source,
        }))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "Vec<AttachmentInput>")]
pub struct AttachmentList(Vec<Attachment>);

impl TryFrom<Vec<AttachmentInput>> for AttachmentList {
    type Error = String;

    fn try_from(items: Vec<AttachmentInput>) -> Result<Self, String> {
        if items.len() > MAX_ATTACHMENTS_PER_CALL {
            return Err(format!(
                "attachments takes at most {MAX_ATTACHMENTS_PER_CALL} items"
            ));
        }
        Ok(Self(items.into_iter().map(|item| item.0).collect()))
    }
}

impl AttachmentList {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn as_slice(&self) -> &[Attachment] {
        &self.0
    }
}

pub fn claim_error(error: ClaimError) -> ToolError {
    ToolError::new(FailureCode::OrchestrationError, error.to_string())
}

pub fn claim_pending(
    cx: &Context<'_>,
    thread: &ThreadId,
    attachments: &[Attachment],
) -> ToolResult<Vec<Attachment>> {
    if let Some(problem) = limit_error(attachments) {
        return Err(ToolError::new(FailureCode::OrchestrationError, problem));
    }
    attachments::claim(&cx.engine.mcp().attachments.dir(), thread, attachments).map_err(claim_error)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AttachmentDelivery {
    #[default]
    Auto,
    Queue,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendArgs {
    #[serde(default)]
    mode: AttachmentDelivery,
    thread_id: Option<ThreadId>,
    #[serde(default)]
    message: MessageText,
    attachments: AttachmentList,
}

#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "String")]
pub struct MessageText(String);

impl TryFrom<String> for MessageText {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text.chars().count() > MAX_MESSAGE_CHARS {
            return Err(format!(
                "message takes at most {MAX_MESSAGE_CHARS} characters"
            ));
        }
        Ok(Self(text))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    thread_id: ThreadId,
    message_id: ItemId,
    run_id: TurnId,
    status: Status,
}

fn stored_attachments(cx: &Context<'_>, thread: &ThreadId) -> ToolResult<Vec<Attachment>> {
    Ok(cx
        .store()
        .timeline(thread)?
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::UserMsg { attachments, .. } => Some(attachments),
            _ => None,
        })
        .flatten()
        .collect())
}

fn resolve(
    cx: &Context<'_>,
    target: &ThreadSummary,
    requested: &[Attachment],
) -> ToolResult<(Vec<Attachment>, Vec<usize>)> {
    let stored = stored_attachments(cx, &target.thread_id)?;
    let mut resolved = Vec::with_capacity(requested.len());
    let mut pending = Vec::new();
    for (index, attachment) in requested.iter().enumerate() {
        if is_pending(&attachment.id) {
            pending.push(index);
            resolved.push(attachment.clone());
        } else if let Some(existing) = stored
            .iter()
            .find(|candidate| candidate.id == attachment.id)
        {
            resolved.push(existing.clone());
        } else {
            return Err(ToolError::invalid(
                "Attachments must be pending uploads or already belong to the target thread.",
            ));
        }
    }
    Ok((resolved, pending))
}

pub async fn send_attachments(cx: &Context<'_>, args: SendArgs) -> ToolResult<Sent> {
    let reservation = cx.engine.try_reserve_checkout()?;
    let caller = cx.live_caller()?;
    if args.attachments.is_empty() {
        return Err(ToolError::invalid("attachments needs at least one item."));
    }
    let target = match &args.thread_id {
        Some(id) => cx.thread(id, &format!("Thread {id} was not found."))?,
        None => caller.clone(),
    };
    cx.within_limits(&caller, &target)?;
    if target.archived {
        return Err(ToolError::invalid(
            "Unarchive the target thread before sending attachments.",
        ));
    }
    cx.engine
        .reconcile_worktree(&target.thread_id, &reservation)
        .await?;
    let (mut resolved, pending) = resolve(cx, &target, args.attachments.as_slice())?;
    if let Some(problem) = limit_error(&resolved) {
        return Err(ToolError::new(FailureCode::OrchestrationError, problem));
    }
    let caps = cx
        .engine
        .launcher()
        .capabilities(&target.agent_id)
        .ok_or_else(|| ToolError::invalid("Unknown provider instance."))?;
    if resolved
        .iter()
        .any(|item| !caps.attachments.contains(&item.kind))
    {
        return Err(ToolError::invalid(
            "The selected provider does not support this attachment type.",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if !resolved
        .iter()
        .all(|attachment| seen.insert(attachment.id.clone()))
    {
        return Err(claim_error(ClaimError::Duplicate));
    }
    let to_claim: Vec<Attachment> = pending
        .iter()
        .map(|&index| resolved[index].clone())
        .collect();
    let claimed = claim_pending(cx, &target.thread_id, &to_claim)?;
    for (&index, attachment) in pending.iter().zip(claimed.iter()) {
        resolved[index] = attachment.clone();
    }
    let steerable = active_run(cx.engine, &target)?
        .filter(|_| {
            args.mode == AttachmentDelivery::Auto
                && caps.steer
                && target.status == ThreadStatus::Running
        })
        .map(|run| run.turn_id);
    let accepted = cx.engine.send_reserved(
        &target.thread_id,
        &ClientMsgId::from_raw(format!("mcp:{}", uuid::Uuid::new_v4())),
        NewMessage {
            delegated_from: Some(DelegatedFrom {
                parent_thread_id: caller.thread_id.clone(),
                agent_id: caller.agent_id.clone(),
            }),
            own_turn: args.mode == AttachmentDelivery::Queue,
            attachments: resolved,
            ..NewMessage::text(args.message.0)
        },
        &reservation,
    );
    let accepted = match accepted {
        Ok(accepted) => accepted,
        Err(err) => {
            let dir = cx.engine.mcp().attachments.dir();
            for attachment in &claimed {
                if let Some(path) = attachments::path_of(&dir, attachment) {
                    let _ = std::fs::remove_file(path);
                }
            }
            return Err(err.into());
        }
    };
    let queued = cx
        .store()
        .queued(&target.thread_id)?
        .into_iter()
        .find(|entry| entry.item_id == accepted.item_id)
        .map(|entry| entry.turn_id);
    let (run_id, status) = match steerable {
        Some(run) => {
            if let Some(queued) = &queued {
                cx.engine.steer_queued(&target.thread_id, queued);
            }
            (run, Status::Running)
        }
        None if accepted.queued => (queued.unwrap_or_default(), Status::Queued),
        None => (queued.unwrap_or_default(), Status::Starting),
    };
    Ok(Sent {
        thread_id: target.thread_id,
        message_id: accepted.item_id,
        run_id,
        status,
    })
}
