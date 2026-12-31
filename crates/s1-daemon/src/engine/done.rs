use s1_protocol::ids::ThreadId;
use s1_protocol::model::{DoneBlocker, ThreadSummary, now_ms};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::{ErrorCode, RpcError};

mod automatic;
mod retention;

use super::Engine;
use crate::mcp::tools::{active_run, pending_permissions_for};
use crate::mcp::wake::is_wake;
use crate::store::{StoreResult, UpdatedAt};

impl Engine {
    pub(crate) fn has_pending_request(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(!pending_permissions_for(self.store(), thread)?.is_empty())
    }

    pub(crate) fn has_queued_user_message(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(self
            .store()
            .queued(thread)?
            .iter()
            .any(|entry| !is_wake(entry)))
    }

    pub(crate) fn done_blocker(&self, thread: &ThreadSummary) -> StoreResult<Option<DoneBlocker>> {
        let id = &thread.thread_id;
        if thread.archived {
            return Ok(Some(DoneBlocker::Archived));
        }
        if self.has_pending_request(id)? {
            return Ok(Some(DoneBlocker::PendingRequest));
        }
        if active_run(self.store(), id)?.is_some() {
            return Ok(Some(DoneBlocker::Running));
        }
        if thread.background.iter().any(|work| work.blocks_done()) {
            return Ok(Some(DoneBlocker::BackgroundWork));
        }
        if self.has_queued_user_message(id)? {
            return Ok(Some(DoneBlocker::QueuedMessage));
        }
        Ok(None)
    }

    pub(crate) fn mark_done(&self, thread: &ThreadSummary) -> Result<ThreadSummary, RpcError> {
        let id = &thread.thread_id;
        self.stop_pull_request_watches(id)?;
        let organization = &thread.organization;
        let updated_at = if organization.is_done() && organization.snoozed_until.is_none() {
            UpdatedAt::Keep
        } else {
            UpdatedAt::Bump
        };
        let mut done = organization.clone();
        done.mark_done(self.clock().now_ms());
        let thread = self
            .store()
            .set_organization(id, &done, updated_at, now_ms())?;
        self.hub().thread_upserted(&thread);
        self.request_worktree_cleanup();
        Ok(thread)
    }

    pub(super) fn done_change(
        &self,
        params: &ThreadUpdateParams,
        before: &ThreadSummary,
    ) -> Result<Option<bool>, RpcError> {
        let done = before.organization.is_done();
        let promoted = params.pinned == Some(true) && done;
        let restored = params.archived == Some(false) && before.archived;
        match params.done.or((promoted || restored).then_some(false)) {
            Some(true) if !done => match self.done_blocker(before)? {
                None | Some(DoneBlocker::QueuedMessage) => Ok(Some(true)),
                Some(blocker) => Err(RpcError::new(ErrorCode::DoneBlocked)
                    .with("thread_id", before.thread_id.to_string())
                    .with("reason", blocker.as_str())),
            },
            Some(false) if done => {
                if params.archived.unwrap_or(before.archived) {
                    return Err(ErrorCode::InvalidParams.into());
                }
                Ok(Some(false))
            }
            Some(_) | None => Ok(None),
        }
    }

    pub(super) fn write_done(
        &self,
        thread: &ThreadSummary,
        done: bool,
    ) -> Result<ThreadSummary, RpcError> {
        if done {
            self.discard_queued_messages(&thread.thread_id)?;
            return self.mark_done(thread);
        }
        let mut organization = thread.organization.clone();
        organization.reopen(self.clock().now_ms());
        Ok(self.store().set_organization(
            &thread.thread_id,
            &organization,
            UpdatedAt::Bump,
            now_ms(),
        )?)
    }
}

#[cfg(test)]
mod tests;
