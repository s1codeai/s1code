use base64::Engine as _;
use s1_protocol::attachment::{Attachment, AttachmentRejection, limit_error};
use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::model::now_ms;
use s1_protocol::ops::{
    AttachmentImageParams, AttachmentUploadParams, HtmlRenderContent, HtmlRenderParams,
    MessageAccepted, MessageSendParams, QuestionAnswerParams, SecretAnswerParams,
    WorkspaceImageContent,
};
use s1_protocol::permission::Decision;
use s1_protocol::settings::FollowUp;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::store::{Enqueued, NewMessage, PermissionStatus};
use crate::worktree::recovery::RestoreRequest;

fn rejected(reason: AttachmentRejection) -> RpcError {
    RpcError::new(ErrorCode::AttachmentRejected).with("reason", reason.as_str())
}

impl Engine {
    pub(crate) fn mutate_queue(
        &self,
        thread: &ThreadId,
        mutation: crate::store::QueueMutation<'_>,
    ) -> crate::store::StoreResult<usize> {
        let (count, update) = self.store().mutate_queue(thread, mutation)?;
        for (seq, event) in update {
            self.hub().publish_thread(thread, seq, &event);
        }
        Ok(count)
    }

    pub fn send_message(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<MessageAccepted, RpcError> {
        let (accepted, _) = self.enqueue_message(thread_id, client_msg_id, message)?;
        self.wake(thread_id);
        Ok(accepted)
    }

    pub(crate) async fn enqueue_for_delivery(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let path = self.shared.checkout_path(thread_id)?;
        let guard = self.checkout_lock(&path).try_lock_owned().ok();
        let thread = self.store().thread(thread_id)?;
        if guard.is_some()
            && thread.worktree_setup.is_none()
            && crate::runtime::checkout_missing(&thread, &path)
        {
            if let Some(item_id) = self.store().accepted_item(thread_id, client_msg_id)? {
                return Ok((
                    MessageAccepted {
                        item_id,
                        queued: false,
                        duplicate: true,
                    },
                    None,
                ));
            }
            self.restore_reserved_worktree(thread_id, RestoreRequest::Automatic)
                .await?;
        }
        self.enqueue_reserved(thread_id, client_msg_id, message, guard)
    }

    pub(crate) fn enqueue_message(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let guard = self
            .checkout_lock(&self.shared.checkout_path(thread_id)?)
            .try_lock_owned()
            .ok();
        self.enqueue_reserved(thread_id, client_msg_id, message, guard)
    }

    fn enqueue_reserved(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        mut message: NewMessage,
        guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let thread = self.store().thread(thread_id)?;
        if guard.is_some() && thread.worktree_setup.is_none() {
            self.verify_worktree_present(&thread)?;
        }
        let busy = guard.is_none()
            || thread.worktree_setup.is_some()
            || thread.status.is_busy()
            || self.store().queue_len(thread_id)? > 0;
        message.show_pending &= busy;
        let accepted = match self
            .store()
            .enqueue(thread_id, client_msg_id, message, now_ms())?
        {
            Enqueued::New(entry, seq) => {
                if entry.is_user_authored() {
                    self.hub().thread_upserted(&self.store().thread(thread_id)?);
                }
                if let Some(seq) = seq {
                    self.hub()
                        .publish_thread(thread_id, seq, &entry.pending_event());
                }
                (
                    MessageAccepted {
                        item_id: entry.item_id.clone(),
                        queued: busy,
                        duplicate: false,
                    },
                    Some(entry),
                )
            }
            Enqueued::Duplicate(item_id) => (
                MessageAccepted {
                    item_id,
                    queued: false,
                    duplicate: true,
                },
                None,
            ),
        };
        Ok(accepted)
    }

    pub fn stop_run(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        let outcome = if self.store().open_turn(thread_id)?.is_some() {
            s1_protocol::item::DelegationStatus::Interrupted
        } else {
            s1_protocol::item::DelegationStatus::Cancelled
        };
        self.interrupt(thread_id);
        self.stop_pull_request_watches(thread_id)?;
        crate::mcp::delegation::stop_children(self, thread_id, outcome).map_err(|err| {
            tracing::warn!(thread = %thread_id, "stopping delegated tasks failed: {err}");
            RpcError::new(ErrorCode::ChildStopFailed).with("thread_id", thread_id.to_string())
        })
    }

    pub async fn resolve_permission(
        &self,
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
    ) -> Result<(), RpcError> {
        let (permission, status) = self.store().permission(&request_id)?;
        if status != PermissionStatus::Pending {
            return Err(RpcError::new(ErrorCode::AlreadyResolved));
        }
        self.runtime(&permission.thread_id)
            .resolve(request_id, decision, by)
            .await
    }

    pub(crate) async fn accept_message(
        self: &std::sync::Arc<Self>,
        params: MessageSendParams,
    ) -> Result<MessageAccepted, RpcError> {
        if params.fresh_context
            && !self
                .store()
                .pending_transfers_into(&params.thread_id)?
                .is_empty()
        {
            return Err(RpcError::new(ErrorCode::ContextTransferPending)
                .with("thread_id", params.thread_id.to_string()));
        }
        let thread = self.store().thread(&params.thread_id)?;
        let mode = params
            .follow_up
            .unwrap_or_else(|| self.settings().project_follow_up(&thread.project_id));
        let target = if !params.fresh_context
            && mode == FollowUp::Steer
            && self
                .launcher()
                .capabilities(&thread.agent_id)
                .is_some_and(|caps| caps.steer)
        {
            self.store()
                .open_turn(&params.thread_id)?
                .filter(|turn| !turn.stop_requested)
                .map(|turn| turn.id)
        } else {
            None
        };
        let attachments = self.claim_attachments(&params.thread_id, &params.attachments)?;
        let message = NewMessage {
            own_turn: true,
            show_pending: target.is_none(),
            fresh_context: params.fresh_context,
            context: params.context,
            attachments: attachments.clone(),
            ..NewMessage::text(params.text)
        };
        let accepted = self
            .enqueue_for_delivery(&params.thread_id, &params.client_msg_id, message)
            .await;
        let (accepted, entry) = accepted.inspect_err(|_| self.forget_claimed(&attachments))?;
        if let (Some(entry), Some(target)) = (&entry, target) {
            self.steer_queued(&params.thread_id, &entry.turn_id, &target);
        }
        if let (Some(entry), Some(seed)) = (entry, params.title_seed) {
            self.start_initial_title(
                &params.thread_id,
                &params.client_msg_id,
                &seed,
                &entry.text,
                &entry.attachments,
            );
        }
        self.wake(&params.thread_id);
        Ok(accepted)
    }

    pub(crate) fn upload_attachment(
        &self,
        params: AttachmentUploadParams,
    ) -> Result<Attachment, RpcError> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(params.data_base64.as_bytes())
            .map_err(|_| rejected(AttachmentRejection::Unreadable))?;
        crate::attachments::store_pending_upload(
            &self.mcp().attachments.dir(),
            &params.name,
            &params.mime_type,
            &bytes,
        )
        .map_err(rejected)
    }

    pub(crate) fn read_attachment_image(
        &self,
        params: &AttachmentImageParams,
    ) -> Result<WorkspaceImageContent, RpcError> {
        if let Some(thread_id) = &params.thread_id {
            self.store().thread(thread_id)?;
        }
        let missing = || RpcError::not_found("attachment", &params.attachment_id);
        if !crate::attachments::readable_by(&params.attachment_id, params.thread_id.as_ref()) {
            return Err(missing());
        }
        let path =
            crate::attachments::path_by_id(&self.mcp().attachments.dir(), &params.attachment_id)
                .ok_or_else(missing)?;
        let mime_type = s1_protocol::attachment::workspace_image_mime(&path.to_string_lossy())
            .filter(|mime| s1_protocol::attachment::is_native_image_mime(mime))
            .ok_or_else(missing)?;
        let bytes = std::fs::read(&path).map_err(|_| missing())?;
        Ok(WorkspaceImageContent {
            mime_type: mime_type.to_owned(),
            data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }

    pub fn read_html_render(
        &self,
        params: &HtmlRenderParams,
    ) -> Result<HtmlRenderContent, RpcError> {
        self.store().thread(&params.thread_id)?;
        crate::html_render::read(
            &self.mcp().attachments.dir(),
            &params.thread_id,
            &params.attachment_id,
            params.offset,
        )
        .map(|chunk| HtmlRenderContent {
            html: chunk.html,
            next_offset: chunk.next_offset,
        })
        .ok_or_else(|| RpcError::not_found("html_render", &params.attachment_id))
    }

    fn claim_attachments(
        &self,
        thread_id: &ThreadId,
        attachments: &[Attachment],
    ) -> Result<Vec<Attachment>, RpcError> {
        if attachments.is_empty() {
            return Ok(Vec::new());
        }
        if limit_error(attachments).is_some() {
            return Err(rejected(AttachmentRejection::Limit));
        }
        let thread = self.store().thread(thread_id)?;
        let supported = self
            .launcher()
            .capabilities(&thread.agent_id)
            .is_some_and(|caps| {
                attachments
                    .iter()
                    .all(|item| caps.attachments.contains(&item.kind))
            });
        if !supported {
            return Err(rejected(AttachmentRejection::UnsupportedByAgent));
        }
        crate::attachments::claim(&self.mcp().attachments.dir(), thread_id, attachments)
            .map_err(|_| rejected(AttachmentRejection::Unavailable))
    }

    fn forget_claimed(&self, attachments: &[Attachment]) {
        let dir = self.mcp().attachments.dir();
        for attachment in attachments {
            if let Some(path) = crate::attachments::path_of(&dir, attachment) {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub(crate) fn cancel_run(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        self.store().thread(thread_id)?;
        self.stop_run(thread_id)
    }

    pub(crate) async fn answer_client_question(
        &self,
        params: QuestionAnswerParams,
    ) -> Result<(), RpcError> {
        self.store().thread(&params.thread_id)?;
        self.answer_question(&params.thread_id, params.request_id, params.answers)
            .await
    }

    pub async fn answer_secret(&self, params: SecretAnswerParams) -> Result<(), RpcError> {
        self.store().thread(&params.thread_id)?;
        self.runtime(&params.thread_id)
            .answer_secret(params.item_id, params.answer)
            .await
    }
}
