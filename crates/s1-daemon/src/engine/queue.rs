use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId};
use s1_protocol::ops::{QueueAction, QueueUpdateParams};
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::mcp::wake::is_wake;
use crate::store::background::maintenance_command;
use crate::store::{QueueMutation, QueuedMessage, RemovedMessage, StoreResult};
use crate::sync::LockExt;

const KEPT_REMOVALS: usize = 8;

#[derive(Default)]
pub(super) struct Removals(Mutex<HashMap<ThreadId, VecDeque<RemovedMessage>>>);

impl Removals {
    fn keep(&self, removed: RemovedMessage) {
        let mut threads = self.0.locked();
        let kept = threads.entry(removed.entry.thread_id.clone()).or_default();
        kept.truncate(KEPT_REMOVALS - 1);
        kept.push_front(removed);
    }

    fn take(&self, thread: &ThreadId, item: &ItemId) -> Option<RemovedMessage> {
        let mut threads = self.0.locked();
        let kept = threads.get_mut(thread)?;
        let index = kept
            .iter()
            .position(|removed| removed.entry.item_id == *item)?;
        kept.remove(index)
    }

    pub(super) fn forget(&self, thread: &ThreadId) {
        self.0.locked().remove(thread);
    }
}

pub(crate) fn editable(entry: &QueuedMessage) -> bool {
    entry.is_user_authored()
        && entry.client_msg_id.as_ref() != Some(&ClientMsgId::initial(&entry.thread_id))
}

impl Engine {
    pub(crate) fn mutate_queue(
        &self,
        thread: &ThreadId,
        mutation: QueueMutation<'_>,
    ) -> StoreResult<usize> {
        let (count, update) = self.store().mutate_queue(thread, mutation)?;
        for (seq, event) in update {
            self.hub().publish_thread(thread, seq, &event);
        }
        Ok(count)
    }

    pub(super) fn discard_queue(&self, thread: &ThreadId) -> StoreResult<()> {
        self.removals.forget(thread);
        self.mutate_queue(thread, QueueMutation::Clear)?;
        Ok(())
    }

    pub(super) fn discard_queued_messages(&self, thread: &ThreadId) -> StoreResult<()> {
        self.removals.forget(thread);
        for entry in self.store().queued(thread)? {
            if !is_wake(&entry) {
                self.mutate_queue(thread, QueueMutation::Remove(&entry.queue_id))?;
            }
        }
        Ok(())
    }

    pub async fn update_queued(
        self: &Arc<Self>,
        update: QueueUpdateParams,
    ) -> Result<(), RpcError> {
        let thread = &update.thread_id;
        if self.store().thread(thread)?.archived {
            return Err(ErrorCode::ThreadBusy.into());
        }
        match update.action {
            QueueAction::Edit => {
                let text = update
                    .text
                    .as_deref()
                    .filter(|text| {
                        !text.trim().is_empty()
                            && text.chars().count() <= 100_000
                            && !maintenance_command(text)
                    })
                    .ok_or(ErrorCode::InvalidParams)?;
                let entry = self.editable_message(&update)?;
                self.change_queue(thread, QueueMutation::Edit(&entry, text))
            }
            QueueAction::Remove => {
                let removed = self.store().removable(self.editable_message(&update)?)?;
                self.change_queue(thread, QueueMutation::Remove(&removed.entry.queue_id))?;
                self.removals.keep(removed);
                Ok(())
            }
            QueueAction::Restore => self.restore_queued(&update),
            QueueAction::Send => {
                if self.store().thread(thread)?.awaiting_slot {
                    return Ok(crate::workstream::start_now(self, thread).await?);
                }
                let entry = self.editable_message(&update)?;
                if self.store().open_turn(thread)?.is_some() {
                    return Err(ErrorCode::ThreadBusy.into());
                }
                if !self.store().dispatch_current(thread, &entry.item_id)? {
                    return Err(ErrorCode::ThreadChanged.into());
                }
                self.change_queue(thread, QueueMutation::Resume(&entry.queue_id))?;
                self.wake(thread);
                Ok(())
            }
            QueueAction::Steer => self.runtime(thread).steer_into(update).await,
        }
    }

    fn editable_message(&self, update: &QueueUpdateParams) -> Result<QueuedMessage, RpcError> {
        self.store()
            .queued(&update.thread_id)?
            .into_iter()
            .find(|entry| entry.item_id == update.item_id && editable(entry))
            .ok_or_else(|| ErrorCode::AlreadyResolved.into())
    }

    fn restore_queued(&self, update: &QueueUpdateParams) -> Result<(), RpcError> {
        let thread = &update.thread_id;
        let kept = self
            .removals
            .take(thread, &update.item_id)
            .ok_or(ErrorCode::AlreadyResolved)?;
        let running = self.store().open_turn(thread)?.is_some();
        let removed = RemovedMessage {
            held: kept.held || !running,
            ..kept
        };
        let restored = self.change_queue(thread, QueueMutation::Restore(&removed));
        if restored.is_err() {
            self.removals.keep(removed);
        } else if running {
            self.wake(thread);
        }
        restored
    }

    fn change_queue(&self, thread: &ThreadId, mutation: QueueMutation<'_>) -> Result<(), RpcError> {
        if self.mutate_queue(thread, mutation)? == 0 {
            return Err(ErrorCode::AlreadyResolved.into());
        }
        Ok(())
    }
}
