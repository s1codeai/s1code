use s1_protocol::ids::ThreadId;
use s1_protocol::model::{
    Organization, SettleBlocker, SettledOverride, ThreadSummary, Timestamp, now_ms,
};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::mcp::tools::{active_run, pending_permissions_for};
use crate::mcp::wake::is_wake;
use crate::store::{StoreResult, UpdatedAt};

pub(crate) fn settled(mut organization: Organization, now: Timestamp) -> Organization {
    let keep = organization.settled() && organization.pinned_at.is_none();
    organization.settled_override = Some(SettledOverride::Settled);
    organization.settled_at = if keep {
        organization.settled_at.or(Some(now))
    } else {
        Some(now)
    };
    organization.pinned_at = None;
    organization.pin_order_key = None;
    organization.snoozed_until = None;
    organization.snoozed_at = None;
    organization.unsettled_at = None;
    organization
}

pub(crate) fn unsettle(organization: &mut Organization, now: Timestamp) -> bool {
    let already = organization.settled_override == Some(SettledOverride::Active);
    organization.settled_override = Some(SettledOverride::Active);
    organization.settled_at = None;
    if !already {
        organization.unsettled_at = Some(now);
    }
    !already
}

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

    pub(crate) fn settle_blocker(
        &self,
        thread: &ThreadSummary,
    ) -> StoreResult<Option<SettleBlocker>> {
        let id = &thread.thread_id;
        if thread.archived {
            return Ok(Some(SettleBlocker::Archived));
        }
        if self.has_pending_request(id)? {
            return Ok(Some(SettleBlocker::PendingRequest));
        }
        if active_run(self.store(), id)?.is_some() {
            return Ok(Some(SettleBlocker::Running));
        }
        if self.has_queued_user_message(id)? {
            return Ok(Some(SettleBlocker::QueuedMessage));
        }
        if thread
            .background
            .iter()
            .any(|work| work.pull_request_number.is_none() && work.holds())
        {
            return Ok(Some(SettleBlocker::BackgroundWork));
        }
        Ok(None)
    }

    pub(crate) fn settle(&self, thread: &ThreadSummary) -> Result<ThreadSummary, RpcError> {
        let id = &thread.thread_id;
        self.stop_pull_request_watches(id)?;
        let organization = &thread.organization;
        let updated_at = if organization.settled() && organization.snoozed_until.is_none() {
            UpdatedAt::Keep
        } else {
            UpdatedAt::Bump
        };
        let thread = self.store().set_organization(
            id,
            &settled(organization.clone(), self.clock().now_ms()),
            updated_at,
            now_ms(),
        )?;
        self.hub().thread_upserted(&thread);
        self.request_worktree_cleanup();
        Ok(thread)
    }

    pub(super) fn settle_change(
        &self,
        params: &ThreadUpdateParams,
        before: &ThreadSummary,
    ) -> Result<Option<bool>, RpcError> {
        let settled = before.organization.settled();
        let promoted = params.pinned == Some(true) && settled;
        match params.settled.or(promoted.then_some(false)) {
            Some(true) if !settled => match self.settle_blocker(before)? {
                Some(blocker) => Err(RpcError::new(ErrorCode::SettleBlocked)
                    .with("thread_id", before.thread_id.to_string())
                    .with("reason", blocker.as_str())),
                None => Ok(Some(true)),
            },
            Some(false) if settled => {
                if params.archived.unwrap_or(before.archived) {
                    return Err(ErrorCode::InvalidParams.into());
                }
                Ok(Some(false))
            }
            Some(_) | None => Ok(None),
        }
    }

    pub(super) fn write_settled(
        &self,
        thread: &ThreadSummary,
        settle: bool,
    ) -> Result<ThreadSummary, RpcError> {
        if settle {
            return self.settle(thread);
        }
        let mut organization = thread.organization.clone();
        unsettle(&mut organization, self.clock().now_ms());
        Ok(self.store().set_organization(
            &thread.thread_id,
            &organization,
            UpdatedAt::Bump,
            now_ms(),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settling_clears_pins_and_snoozes_like_t3() {
        let organization = Organization {
            pinned_at: Some(1),
            pin_order_key: Some("n".into()),
            snoozed_until: Some(10),
            snoozed_at: Some(2),
            ..Organization::default()
        };
        let settled = settled(organization, 5);
        assert!(settled.settled());
        assert_eq!(settled.settled_at, Some(5));
        assert_eq!(settled.pinned_at, None);
        assert_eq!(settled.snoozed_until, None);
    }

    #[test]
    fn putting_a_settled_thread_back_records_when_once() {
        let mut organization = settled(Organization::default(), 5);
        assert!(unsettle(&mut organization, 7));
        assert!(!organization.settled());
        assert_eq!(organization.settled_at, None);
        assert_eq!(organization.unsettled_at, Some(7));
        assert!(!unsettle(&mut organization, 9));
        assert_eq!(organization.unsettled_at, Some(7));
    }
}
