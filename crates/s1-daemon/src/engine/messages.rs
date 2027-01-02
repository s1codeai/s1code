use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::model::{Actor, now_ms};
use s1_protocol::ops::{
    HtmlRenderContent, HtmlRenderParams, MessageAccepted, MessageSendParams, QuestionAnswerParams,
    QuestionDismissParams, SecretAnswerParams, ThreadUpdateParams,
};
use s1_protocol::permission::Decision;
use s1_protocol::settings::FollowUp;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::store::{Enqueued, NewMessage, PermissionStatus};
use crate::worktree::recovery::RestoreRequest;

impl Engine {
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

    fn relayed(&self, thread: &s1_protocol::model::ThreadSummary) -> bool {
        thread
            .parent_thread_id
            .as_ref()
            .is_some_and(|parent| self.mcp().rosters.relays(parent, &thread.thread_id))
    }

    pub(crate) fn can_stop(&self, thread: &s1_protocol::model::ThreadSummary) -> bool {
        !self.relayed(thread)
            || self
                .launcher()
                .capabilities(&thread.agent_id)
                .is_some_and(|caps| caps.stop_subagent)
    }

    fn ensure_stoppable(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        if self.can_stop(&self.store().thread(thread_id)?) {
            Ok(())
        } else {
            Err(ErrorCode::StopUnsupported.into())
        }
    }

    pub fn stop_run(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        self.ensure_stoppable(thread_id)?;
        let outcome = if self.store().open_turn(thread_id)?.is_some() {
            s1_protocol::item::DelegationStatus::Interrupted
        } else {
            s1_protocol::item::DelegationStatus::Cancelled
        };
        if crate::workstream::stop_queued(self, thread_id)? {
            return Ok(());
        }
        self.interrupt(thread_id);
        self.stop_related(thread_id, outcome)
    }

    pub(crate) fn cancel_turn(
        &self,
        target: &s1_protocol::ops::CancelTurnParams,
    ) -> Result<(), RpcError> {
        self.ensure_stoppable(&target.thread_id)?;
        match self
            .store()
            .stop_if_current(&target.thread_id, &target.turn_id)
        {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(error) => {
                tracing::error!(thread = %target.thread_id, %error, "stop request save failed");
            }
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
        if self.store().thread(thread_id)?.workstream.is_some() {
            return Ok(());
        }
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
        self.accept_once(params, None, None).await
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
            params.transition,
            Some(crate::store::Dispatch {
                configuration: params.configuration,
                digest,
                session,
            }),
        )
        .await
    }

    pub(crate) fn prepare_selection(
        &self,
        thread: &s1_protocol::model::ThreadSummary,
        mut to: s1_protocol::model_selection::ModelSelection,
    ) -> Result<Box<crate::store::QueuedTransition>, RpcError> {
        if thread.parent_thread_id.is_some()
            && thread.agent_id != to.agent_id
            && self.store().workstream_root(&thread.thread_id)?.is_none()
        {
            return Err(ErrorCode::InvalidParams.into());
        }
        if self.launcher().capabilities(&to.agent_id).is_none() {
            return Err(RpcError::new(ErrorCode::AgentNotFound));
        }
        if !self.launcher().is_enabled(&to.agent_id) {
            return Err(ErrorCode::AgentDisabled.into());
        }
        to.options.service_tier =
            self.valid_service_tier(&to.agent_id, Some(&to.model_id), to.options.service_tier);
        Ok(Box::new(crate::store::QueuedTransition {
            automatic: false,
            handoff: s1_protocol::item::ModelHandoff {
                from: thread.into(),
                to,
            },
        }))
    }

    fn follow_up_target(
        &self,
        thread: &s1_protocol::model::ThreadSummary,
        params: &MessageSendParams,
    ) -> Result<Option<s1_protocol::ids::TurnId>, RpcError> {
        let mode = if crate::workstream::opening::runs(self.store(), &thread.thread_id)? {
            FollowUp::Steer
        } else {
            params
                .follow_up
                .unwrap_or_else(|| self.settings().project_follow_up(&thread.project_id))
        };
        if params.fresh_context
            || (params.attachments.is_empty()
                && s1_protocol::shell::is_compact_command(&params.text))
            || mode != FollowUp::Steer
            || self.relayed(thread)
            || !self
                .launcher()
                .capabilities(&thread.agent_id)
                .is_some_and(|caps| caps.steer)
        {
            return Ok(None);
        }
        Ok(self.store().steerable_turn(&params.thread_id)?)
    }

    fn route_follow_up(
        &self,
        thread: &s1_protocol::model::ThreadSummary,
        entry: &crate::store::QueuedMessage,
        steered: Option<&s1_protocol::ids::TurnId>,
    ) {
        if let Some(target) = steered {
            self.steer_queued(&thread.thread_id, &entry.turn_id, target);
            return;
        }
        if s1_protocol::shell::is_compact_command(&entry.text) {
            return;
        }
        if let Err(error) = crate::mcp::delegation::follow_up(self, thread, entry, None) {
            tracing::error!(thread = %thread.thread_id, %error, "follow-up task save failed");
        }
    }

    async fn accept_once(
        self: &std::sync::Arc<Self>,
        mut params: MessageSendParams,
        transition: Option<s1_protocol::ops::ModelTransition>,
        dispatch: Option<crate::store::Dispatch>,
    ) -> Result<MessageAccepted, RpcError> {
        let mut thread = self.store().thread(&params.thread_id)?;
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
        if dispatch
            .as_ref()
            .is_some_and(|receipt| thread.organization.configuration != receipt.configuration)
        {
            return Err(ErrorCode::ThreadChanged.into());
        }
        if thread.archived {
            thread = self
                .update_thread(&ThreadUpdateParams {
                    archived: Some(false),
                    ..ThreadUpdateParams::new(params.thread_id.clone())
                })
                .await?;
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
        let transition = match transition {
            Some(change) => Some(self.prepare_selection(&thread, change.selection)?),
            None => crate::workstream::fallback::way_back(self, &thread)?,
        };
        let another_agent = transition
            .as_ref()
            .is_some_and(|change| change.handoff.to.agent_id != thread.agent_id);
        let target = if another_agent {
            None
        } else {
            self.follow_up_target(&thread, &params)?
        };
        let (attachments, claimed) =
            self.claim_attachments(&params.thread_id, &params.attachments)?;
        params.replace_attachments(attachments);
        let message = NewMessage {
            transition,
            dispatch,
            own_turn: true,
            show_pending: target.is_none(),
            fresh_context: params.fresh_context,
            context: params.context,
            attachments: params.attachments,
            ..NewMessage::text(params.text)
        };
        let accepted = self
            .enqueue_for_delivery(&params.thread_id, &params.client_msg_id, message)
            .await;
        let (accepted, entry) = accepted.inspect_err(|_| self.forget_claimed(&claimed))?;
        if accepted.duplicate {
            self.forget_claimed(&claimed);
            return Ok(accepted);
        }
        if let Some(entry) = &entry {
            self.route_follow_up(&thread, entry, target.as_ref());
            crate::workstream::feed::note_said(self, &thread, entry);
            crate::workstream::opening::user_wrote(self, &thread, entry);
        }
        if thread.awaiting_slot {
            crate::workstream::start_now(self, &params.thread_id).await?;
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

    pub(crate) fn turn_items(
        &self,
        params: &s1_protocol::ops::ThreadTurnParams,
    ) -> Result<s1_protocol::ops::HistoryPage, RpcError> {
        Ok(self.store().read_timeline(|reader| {
            let reads = crate::rpc::server::timeline::Reads {
                asks: params.project_asks,
                cards: params.project_cards,
                news: params.project_news,
            };
            let items = reads.only(reader.turn_items(&params.thread_id, &params.turn_id)?);
            let turns = reader.turns_for(&params.thread_id, &items)?;
            Ok(s1_protocol::ops::HistoryPage {
                items,
                turns,
                has_more: false,
            })
        })?)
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
        self.stop_run(thread_id)
    }

    pub(crate) async fn answer_client_question(
        &self,
        params: QuestionAnswerParams,
    ) -> Result<(), RpcError> {
        self.store().thread(&params.thread_id)?;
        self.answer_question(
            &params.thread_id,
            params.request_id,
            params.answers,
            Actor::User,
        )
        .await
    }

    pub(crate) async fn dismiss_client_question(
        &self,
        params: QuestionDismissParams,
    ) -> Result<(), RpcError> {
        self.store().thread(&params.thread_id)?;
        self.runtime(&params.thread_id)
            .dismiss_question(params.request_id)
            .await
    }

    pub async fn answer_secret(&self, params: SecretAnswerParams) -> Result<(), RpcError> {
        self.store().thread(&params.thread_id)?;
        self.runtime(&params.thread_id)
            .answer_secret(params.item_id, params.answer)
            .await
    }
}
