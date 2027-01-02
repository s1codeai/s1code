use std::sync::Arc;
use std::time::Duration;

use s1_client_core::pull_requests::{MergeWaitStep, merge_wait_step};
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::panel::{
    PullRequestPanelActionResult, PullRequestPanelTab, PullRequestPanelTarget,
};
use s1_protocol::pull_request::{
    PullRequestMergeStop, PullRequestMergeWait, PullRequestState, ThreadPullRequestKey,
    ThreadPullRequestLinkSource, ThreadPullRequestSnapshot, upsert_pull_request,
    visible_pull_requests,
};
use s1_protocol::{ProjectId, RpcError, ThreadId};

use super::store_snapshot;
use super::sweep::{Cooldowns, Failed, Poller, Sweep, folded};
use crate::engine::Engine;
use crate::forge::{Error, pull_requests::Repository};
use crate::store::StoreResult;

const EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct MergeWaits(Poller);

pub(crate) fn spawn(engine: &Arc<Engine>) {
    engine.merge_waits.0.spawn::<MergeSweep>(engine);
}

#[cfg(all(test, unix))]
pub(crate) async fn poll_once(engine: &Arc<Engine>) -> StoreResult<()> {
    MergeSweep::default().poll(engine).await.map(|_| ())
}

struct MergeSweep {
    cooldowns: Cooldowns,
}

impl Default for MergeSweep {
    fn default() -> Self {
        Self {
            cooldowns: Cooldowns::new(EVERY),
        }
    }
}

struct Target {
    thread: ThreadId,
    project: ProjectId,
    key: ThreadPullRequestKey,
    wait: PullRequestMergeWait,
}

impl Sweep for MergeSweep {
    const EVERY: Duration = EVERY;
    const SUBJECT: &'static str = "merge waits";

    async fn poll(&mut self, engine: &Arc<Engine>) -> StoreResult<bool> {
        let targets = targets(engine)?;
        self.cooldowns
            .retain(|key| targets.iter().any(|target| &folded(&target.key) == key));
        for target in &targets {
            let key = folded(&target.key);
            if self.cooldowns.cooling(&key) {
                continue;
            }
            match settle(engine, target).await {
                Ok(()) => self.cooldowns.clear(&key),
                Err(error) => {
                    tracing::debug!(thread_id = %target.thread, reason = %error.reason(), "a waiting merge could not be checked");
                    match self.cooldowns.failed(engine, key, error) {
                        Failed::Retry(_) => {}
                        Failed::GiveUp(_) => {
                            stop(engine, target, None, PullRequestMergeStop::Rejected);
                        }
                    }
                }
            }
        }
        Ok(!targets.is_empty())
    }
}

fn targets(engine: &Engine) -> StoreResult<Vec<Target>> {
    let threads = engine.store().threads()?.into_iter();
    Ok(threads
        .filter(|thread| !thread.archived)
        .flat_map(waiting)
        .collect())
}

fn waiting(thread: ThreadSummary) -> impl Iterator<Item = Target> {
    let (id, project) = (thread.thread_id, thread.project_id);
    thread.pull_requests.into_iter().filter_map(move |link| {
        let wait = link.merge_wait.filter(|wait| wait.stopped.is_none())?;
        (link.source != ThreadPullRequestLinkSource::StackDismissed).then(|| Target {
            thread: id.clone(),
            project: project.clone(),
            key: link.identity.key,
            wait,
        })
    })
}

async fn settle(engine: &Arc<Engine>, target: &Target) -> Result<(), Error> {
    let key = &target.key;
    let _write = engine
        .reserve_pull_request(&key.host, &key.repository, key.number)
        .await;
    let current = engine.store().thread(&target.thread);
    let still_waiting = current.is_ok_and(|thread| {
        !thread.archived
            && waiting(thread).any(|now| now.key.matches(key) && now.wait == target.wait)
    });
    if !still_waiting {
        return Ok(());
    }
    let repo = Repository::new(&key.host, &key.repository).ok_or(Error::Invalid)?;
    let panel = engine
        .forge()
        .pull_request_panel(&repo, key.number, PullRequestPanelTab::Checks, None)
        .await?;
    match merge_wait_step(&panel, &target.wait) {
        MergeWaitStep::Keep => {
            record(
                engine,
                target,
                Some(panel.snapshot),
                Some(target.wait.clone()),
            );
        }
        MergeWaitStep::Stop(reason) => stop(engine, target, Some(panel.snapshot), reason),
        MergeWaitStep::Finish => record(engine, target, Some(panel.snapshot), None),
        MergeWaitStep::Merge => {
            match engine
                .merge_reviewed(
                    &target.project,
                    &repo,
                    key.number,
                    &target.wait,
                    panel.version,
                )
                .await
            {
                Ok(result) => {
                    record(engine, target, Some(panel.snapshot), None);
                    engine.publish_pull_request_action(key, result, None);
                }
                Err(Error::Invalid | Error::Forbidden | Error::NotFound) => {
                    stop(
                        engine,
                        target,
                        Some(panel.snapshot),
                        PullRequestMergeStop::Rejected,
                    );
                }
                Err(
                    error @ (Error::Authentication
                    | Error::CliMissing
                    | Error::CliUnauthenticated
                    | Error::IssueStatusesUnavailable
                    | Error::RateLimited { .. }
                    | Error::Unreachable),
                ) => return Err(error),
            }
        }
    }
    Ok(())
}

fn stop(
    engine: &Engine,
    target: &Target,
    snapshot: Option<ThreadPullRequestSnapshot>,
    reason: PullRequestMergeStop,
) {
    let stopped = PullRequestMergeWait {
        stopped: Some(reason),
        ..target.wait.clone()
    };
    record(engine, target, snapshot, Some(stopped));
}

fn record(
    engine: &Engine,
    target: &Target,
    snapshot: Option<ThreadPullRequestSnapshot>,
    wait: Option<PullRequestMergeWait>,
) {
    let updated = engine
        .store()
        .update_pull_requests(&target.thread, |thread| {
            let Some(link) = thread.pull_requests.iter_mut().find(|link| {
                link.identity.key.matches(&target.key)
                    && link.merge_wait.as_ref() == Some(&target.wait)
            }) else {
                return;
            };
            link.merge_wait = wait;
            if let Some(snapshot) = snapshot {
                store_snapshot(thread, &target.key, snapshot);
            }
        });
    match updated {
        Ok(((), Some(thread))) => engine.pull_requests_changed(&thread),
        Ok(((), None)) => {}
        Err(error) => {
            tracing::warn!(thread_id = %target.thread, %error, "could not record a waiting merge");
        }
    }
}

impl Engine {
    pub(super) fn set_merge_wait(
        &self,
        target: &PullRequestPanelTarget,
        wait: Option<PullRequestMergeWait>,
    ) -> Result<PullRequestPanelActionResult, RpcError> {
        let key = &target.key;
        let missing = || RpcError::not_found("pull_request", key.number);
        let starts = wait.is_some();
        let (result, updated) = self
            .store()
            .update_pull_requests(&target.thread_id, |thread| {
                let link = visible_pull_requests(thread)
                    .into_iter()
                    .find(|link| link.identity.key.matches(key))?;
                let link = upsert_pull_request(thread, link);
                link.merge_wait = wait;
                let snapshot = link.snapshot.as_ref();
                Some(PullRequestPanelActionResult {
                    state: snapshot.map_or(PullRequestState::Open, |value| value.state),
                    is_draft: snapshot.is_some_and(|value| value.is_draft),
                })
            })?;
        if let Some(updated) = updated {
            self.hub().thread_upserted(&updated);
        }
        if starts {
            self.merge_waits.0.refresh();
        }
        result.ok_or_else(missing)
    }
}
