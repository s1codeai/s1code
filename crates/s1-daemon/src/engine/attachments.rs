use std::sync::Arc;

use base64::Engine as _;
use s1_protocol::attachment::{
    Attachment, AttachmentRejection, MAX_IMAGE_BYTES, UploadGrant, limit_error,
};
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    AttachmentDiscardParams, AttachmentImageParams, AttachmentPrepareParams, AttachmentStoreParams,
    AttachmentUploadParams, WorkspaceImageContent,
};
use s1_protocol::{ErrorCode, RpcError};

use super::{Engine, blocking};

pub(crate) fn rejected_attachment(reason: AttachmentRejection) -> RpcError {
    RpcError::new(ErrorCode::AttachmentRejected).with("reason", reason.as_str())
}

impl Engine {
    pub(crate) async fn upload_attachment(
        self: &Arc<Self>,
        params: AttachmentUploadParams,
    ) -> Result<Attachment, RpcError> {
        let session = self.caller()?.session;
        let (attachment, bytes) = blocking(move || {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(params.data_base64.as_bytes())
                .map_err(|_| AttachmentRejection::Unreadable)?;
            let size = bytes.len() as u64;
            crate::attachments::pending_attachment(&params.name, &params.mime_type, size)
                .map(|attachment| (attachment, bytes))
        })
        .await?
        .map_err(rejected_attachment)?;
        if let Some(session) = &session {
            crate::remote::upload::reserve(self, session, &attachment, None).await?;
        }
        let id = attachment.id.clone();
        let dir = self.mcp().attachments.dir();
        let stored = blocking(move || {
            crate::attachments::store_pending(&dir, &attachment, &bytes).map(|()| attachment)
        })
        .await
        .and_then(|stored| stored.map_err(rejected_attachment));
        if session.is_some() {
            if stored.is_ok() {
                self.store().finish_upload(&id, self.clock().now_ms())?;
            } else {
                self.store().discard_upload(&id, None)?;
            }
        }
        stored
    }

    pub(crate) async fn prepare_attachment(
        self: &Arc<Self>,
        params: AttachmentPrepareParams,
    ) -> Result<UploadGrant, RpcError> {
        match self.caller()?.session {
            Some(session) => crate::remote::upload::prepare(self, &session, params).await,
            None => crate::remote::upload::hand_over(self, params).await,
        }
    }

    pub(crate) async fn store_attachment(
        self: &Arc<Self>,
        params: AttachmentStoreParams,
    ) -> Result<Attachment, RpcError> {
        if self.caller()?.session.is_some() {
            return Err(ErrorCode::LocalOwnerRequired.into());
        }
        let dir = self.mcp().attachments.dir();
        blocking(move || {
            crate::attachments::accept_partial(&dir, &params.attachment).map(|()| params.attachment)
        })
        .await?
        .map_err(rejected_attachment)
    }

    pub(crate) async fn discard_attachments(
        &self,
        params: AttachmentDiscardParams,
    ) -> Result<(), RpcError> {
        let caller = self.caller()?;
        crate::remote::upload::discard(self, caller.session.as_deref(), &params.attachment_ids)
            .await
    }

    pub(crate) fn attachment_path(
        &self,
        params: &AttachmentImageParams,
    ) -> Result<std::path::PathBuf, RpcError> {
        if let Some(thread_id) = &params.thread_id {
            self.store().thread(thread_id)?;
        }
        let missing = || RpcError::not_found("attachment", &params.attachment_id);
        if !crate::attachments::readable_by(&params.attachment_id, params.thread_id.as_ref()) {
            return Err(missing());
        }
        crate::attachments::path_by_id(&self.mcp().attachments.dir(), &params.attachment_id)
            .ok_or_else(missing)
    }

    pub(crate) fn read_attachment_image(
        &self,
        params: &AttachmentImageParams,
    ) -> Result<WorkspaceImageContent, RpcError> {
        let missing = || RpcError::not_found("attachment", &params.attachment_id);
        let path = self.attachment_path(params)?;
        let mime_type = s1_protocol::attachment::workspace_image_mime(&path.to_string_lossy())
            .filter(|mime| s1_protocol::attachment::is_native_image_mime(mime))
            .ok_or_else(missing)?;
        if !std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_IMAGE_BYTES) {
            return Err(missing());
        }
        let bytes = std::fs::read(&path).map_err(|_| missing())?;
        Ok(WorkspaceImageContent {
            mime_type: mime_type.to_owned(),
            data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }

    pub(super) fn claim_attachments(
        &self,
        thread_id: &ThreadId,
        attachments: &[Attachment],
    ) -> Result<(Vec<Attachment>, Vec<Attachment>), RpcError> {
        if attachments.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut resolved = crate::attachments::resolve(self.store(), thread_id, attachments)?
            .ok_or_else(|| rejected_attachment(AttachmentRejection::Unavailable))?;
        if limit_error(&resolved).is_some() {
            return Err(rejected_attachment(AttachmentRejection::Limit));
        }
        let thread = self.store().thread(thread_id)?;
        let supported = self
            .launcher()
            .capabilities(&thread.agent_id)
            .is_some_and(|caps| {
                resolved
                    .iter()
                    .all(|item| caps.attachments.contains(&item.kind))
            });
        if !supported {
            return Err(rejected_attachment(AttachmentRejection::UnsupportedByAgent));
        }
        let caller = self.caller()?;
        for attachment in resolved
            .iter()
            .filter(|file| crate::attachments::is_pending(&file.id))
        {
            if !self
                .store()
                .may_claim(&attachment.id, caller.session.as_deref())?
            {
                return Err(rejected_attachment(AttachmentRejection::Unavailable));
            }
        }
        let claimed =
            crate::attachments::claim_new(&self.mcp().attachments.dir(), thread_id, &mut resolved)
                .map_err(|_| rejected_attachment(AttachmentRejection::Unavailable))?;
        Ok((resolved, claimed))
    }

    pub(super) fn forget_claimed(&self, attachments: &[Attachment]) {
        let dir = self.mcp().attachments.dir();
        for attachment in attachments {
            crate::attachments::forget(&dir, attachment);
        }
    }
}
