use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::{EnvEvent, EnvEvent::ThreadUpserted};
use s1_protocol::model::{ThreadSummary, Timestamp, parse_timestamp};
use s1_protocol::pull_request::{PullRequestState, ThreadPullRequestLinkSource};
use s1_protocol::settings::Settings;
use tokio::sync::broadcast::error::RecvError;

use super::Engine;
use crate::store::StoreResult;
use crate::sync::LockExt;

const SWEEP: Duration = Duration::from_secs(120);

fn eligible(thread: &ThreadSummary) -> bool {
    !thread.archived
        && thread.parent_thread_id.is_none()
        && thread.organization.settled_override.is_none()
        && thread.organization.pinned_at.is_none()
        && !thread.status.is_busy()
        && thread.pending_request.is_none()
        && !crate::store::setup_in_progress(thread)
        && !thread
            .background
            .iter()
            .any(|task| task.holds() || task.pull_request_number.is_some())
        && !thread.pull_requests.iter().any(|link| link.watch.is_some())
}

fn merged(thread: &ThreadSummary, anchor: Timestamp) -> Option<bool> {
    let mut latest = None;
    let mut linked = false;
    let mut open = false;
    for link in &thread.pull_requests {
        if link.source == ThreadPullRequestLinkSource::StackDismissed {
            continue;
        }
        linked = true;
        let snapshot = link.snapshot.as_ref()?;
        match snapshot.state {
            PullRequestState::Open => open = true,
            PullRequestState::Closed => {}
            PullRequestState::Merged => {
                if let Some(at) = snapshot.merged_at.as_deref().and_then(parse_timestamp)
                    && parse_timestamp(&link.linked_at).is_some_and(|linked| at >= linked)
                {
                    latest = latest.max(Some(at));
                }
            }
        }
    }
    if !linked
        && let Some(pr) = crate::pull_requests::settlement_branch(thread)
        && pr.state == PullRequestState::Merged
    {
        latest = pr.merged_at.as_deref().and_then(parse_timestamp);
    }
    Some(!open && latest.is_some_and(|at| at >= anchor))
}

pub(super) fn due(
    thread: &ThreadSummary,
    settings: &Settings,
    activity: Timestamp,
    now: Timestamp,
) -> bool {
    let anchor = thread
        .created_at
        .max(thread.latest_user_message_at.unwrap_or_default());
    let Some(landed) = merged(thread, anchor) else {
        return false;
    };
    if settings.sidebar_auto_settle_on_merge && landed {
        return true;
    }
    let org = &thread.organization;
    let idle_since = activity
        .max(anchor)
        .max(org.last_snooze_wake_at.unwrap_or_default())
        .max(org.snoozed_until.unwrap_or_default());
    settings
        .sidebar_auto_settle_after_days
        .is_some_and(|days| now.saturating_sub(idle_since) > i64::from(days.get()) * 86_400_000)
}

impl Engine {
    pub(super) fn auto_settle(
        &self,
        thread: &ThreadSummary,
        settings: &Settings,
    ) -> StoreResult<bool> {
        if !eligible(thread) {
            return Ok(false);
        }
        let now = self.clock().now_ms();
        if !due(thread, settings, thread.created_at, now) {
            return Ok(false);
        }
        let id = &thread.thread_id;
        let run = self.store().latest_run(id, false)?;
        let activity = thread
            .created_at
            .max(thread.latest_user_message_at.unwrap_or_default())
            .max(run.and_then(|run| run.ended_at).unwrap_or_default());
        if !due(thread, settings, activity, now)
            || self.settle_blocker(thread)?.is_some()
            || self
                .terminals
                .list(id)
                .iter()
                .any(|term| term.process.is_some())
        {
            return Ok(false);
        }
        let _guard = self.settings_updates.locked();
        let mut settled = thread.organization.clone();
        settled.settle(now);
        if due(thread, &self.settings(), activity, now)
            && let Some(updated) = self
                .store()
                .auto_settle_if_idle(thread, &settled, activity)?
        {
            self.hub().thread_upserted(&updated);
            self.request_worktree_cleanup();
            return Ok(true);
        }
        Ok(false)
    }

    fn check_settlement(&self, thread: &ThreadSummary, settings: &Settings) -> bool {
        match self.auto_settle(thread, settings) {
            Ok(done) => done,
            Err(error) => {
                tracing::warn!(thread_id = %thread.thread_id, %error, "could not automatically settle thread");
                false
            }
        }
    }

    pub fn start_auto_settlement(self: &Arc<Self>) {
        let mut events = self.hub().subscribe_env();
        let mut closing = self.closing();
        let weak = Arc::downgrade(self);
        let mut settings = self.settings();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(SWEEP);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut refresh = tokio::task::JoinSet::new();
            loop {
                let enabled = settings.sidebar_auto_settle_after_days.is_some()
                    || settings.sidebar_auto_settle_on_merge;
                let event = tokio::select! {
                    _ = closing.changed() => return,
                    _ = interval.tick(), if enabled => None,
                    result = refresh.join_next(), if !refresh.is_empty() => {
                        if let Some(Err(error)) = result && !error.is_cancelled() {
                            tracing::warn!(%error, "could not refresh settlement pull requests");
                        }
                        continue;
                    }
                    event = events.recv() => match event {
                        Ok(frame) => frame.env_event(),
                        Err(RecvError::Closed) => return,
                        Err(RecvError::Lagged(_)) => None,
                    },
                };
                let Some(engine) = weak.upgrade() else { return };
                match event {
                    Some(EnvEvent::SettingsChanged { settings: next }) => {
                        if settings.sidebar_auto_settle_on_merge
                            != next.sidebar_auto_settle_on_merge
                            || settings.sidebar_auto_settle_after_days
                                != next.sidebar_auto_settle_after_days
                        {
                            settings = *next;
                            refresh.abort_all();
                            interval.reset_immediately();
                        }
                    }
                    Some(ThreadUpserted { thread }) if settings.sidebar_auto_settle_on_merge => {
                        engine.check_settlement(&thread, &settings);
                    }
                    Some(_) => {}
                    None => {
                        settings = engine.settings();
                        if !settings.sidebar_auto_settle_on_merge
                            && settings.sidebar_auto_settle_after_days.is_none()
                        {
                            continue;
                        }
                        let mut threads = match engine.store().listed_threads(None, false) {
                            Ok(threads) => threads,
                            Err(error) => {
                                tracing::warn!(%error, "could not load automatic settlement candidates");
                                continue;
                            }
                        };
                        threads.retain(|thread| !engine.check_settlement(thread, &settings));
                        if settings.sidebar_auto_settle_on_merge && refresh.is_empty() {
                            refresh.spawn(async move {
                                engine
                                    .refresh_settlement_pulls(threads.into_iter().filter(eligible))
                                    .await;
                            });
                        }
                    }
                }
            }
        });
    }
}
