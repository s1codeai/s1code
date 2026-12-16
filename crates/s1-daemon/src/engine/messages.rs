use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::model::now_ms;
use s1_protocol::ops::{
    HtmlRenderContent, HtmlRenderParams, MessageAccepted, MessageSendParams, QuestionAnswerParams,
    SecretAnswerParams,
};
use s1_protocol::permission::Decision;
use s1_protocol::settings::FollowUp;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::store::{Enqueued, NewMessage, PermissionStatus};
use crate::worktree::recovery::RestoreRequest;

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
        self.stop_related(thread_id, outcome)
    }

    pub(crate) fn cancel_turn(
        &self,
        target: &s1_protocol::ops::CancelTurnParams,
    ) -> Result<(), RpcError> {
        if !self
            .store()
            .stop_if_current(&target.thread_id, &target.turn_id)?
        {
            return Ok(());
        }
        self.runtime(&target.thread_id)
            .send(crate::runtime::Command::Cancel(Some(
                target.turn_id.clone(),
            )));
        self.stop_related(
            &target.thread_id,
            s1_protocol::item::DelegationStatus::Interrupted,
        )
    }

    fn stop_related(
        &self,
        thread_id: &ThreadId,
        outcome: s1_protocol::item::DelegationStatus,
    ) -> Result<(), RpcError> {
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
        self.accept_once(params, None).await
    }

    pub(crate) async fn dispatch_message(
        self: &std::sync::Arc<Self>,
        params: s1_protocol::ops::MessageDispatchParams,
    ) -> Result<MessageAccepted, RpcError> {
        let message = &params.message;
        let _guard = self
            .reserve_request(&format!(
                "dispatch/{}/{}",
                message.thread_id, message.client_msg_id
            ))
            .await;
        let (digest, session) = self.command_digest(&message.client_msg_id, &params)?;
        self.accept_once(
            params.message,
            Some(crate::store::Dispatch {
                configuration: params.configuration,
                digest,
                session,
            }),
        )
        .await
    }

    async fn accept_once(
        self: &std::sync::Arc<Self>,
        params: MessageSendParams,
        dispatch: Option<crate::store::Dispatch>,
    ) -> Result<MessageAccepted, RpcError> {
        let thread = self.store().thread(&params.thread_id)?;
        let existing = match &dispatch {
            Some(receipt) => self.store().dispatch_replay(
                &params.thread_id,
                &params.client_msg_id,
                &receipt.digest,
            )?,
            None => self
                .store()
                .accepted_item(&params.thread_id, &params.client_msg_id)?,
        };
        if let Some(item_id) = existing {
            let queued = self
                .store()
                .queued(&params.thread_id)?
                .iter()
                .any(|e| e.item_id == item_id);
            return Ok(MessageAccepted {
                item_id,
                duplicate: true,
                queued,
            });
        }
        if dispatch.as_ref().is_some_and(|receipt| {
            thread.organization.configuration != receipt.configuration || thread.archived
        }) {
            return Err(ErrorCode::ThreadChanged.into());
        }
        if params.fresh_context
            && !self
                .store()
                .pending_transfers_into(&params.thread_id)?
                .is_empty()
        {
            return Err(RpcError::new(ErrorCode::ContextTransferPending)
                .with("thread_id", params.thread_id.to_string()));
        }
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
            dispatch,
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
        if accepted.duplicate {
            self.forget_claimed(&attachments);
            return Ok(accepted);
        }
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

    pub(crate) fn command_output(
        &self,
        params: &s1_protocol::ops::CommandOutputParams,
    ) -> Result<s1_protocol::item::CommandOutput, RpcError> {
        let Some(s1_protocol::item::Item {
            body: s1_protocol::item::ItemBody::ExecCommand { output, .. },
            ..
        }) = self.store().item(&params.thread_id, &params.item_id)?
        else {
            return Err(RpcError::not_found("command", &params.item_id));
        };
        Ok(output)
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
