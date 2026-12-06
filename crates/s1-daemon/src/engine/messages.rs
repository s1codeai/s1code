use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::model::now_ms;
use s1_protocol::ops::{MessageAccepted, MessageSendParams, QuestionAnswerParams};
use s1_protocol::permission::Decision;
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
        if let Some((seq, event)) = update {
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
            && thread.worktree_path.is_some()
            && (thread.worktree_removed || !path.join(".git").exists())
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
        message: NewMessage,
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
        let accepted = match self
            .store()
            .enqueue(thread_id, client_msg_id, message, now_ms())?
        {
            Enqueued::New(entry) => (
                MessageAccepted {
                    item_id: entry.item_id.clone(),
                    queued: busy,
                    duplicate: false,
                },
                Some(entry),
            ),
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
        self.interrupt(thread_id);
        crate::mcp::delegation::stop_children(
            self,
            thread_id,
            s1_protocol::item::DelegationStatus::Interrupted,
        )
        .map_err(|err| {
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
        &self,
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
        let message = NewMessage {
            fresh_context: params.fresh_context,
            context: params.context,
            ..NewMessage::text(params.text)
        };
        let (accepted, _) = self
            .enqueue_for_delivery(&params.thread_id, &params.client_msg_id, message)
            .await?;
        self.wake(&params.thread_id);
        Ok(accepted)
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
}
