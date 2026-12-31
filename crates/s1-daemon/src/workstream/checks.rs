use s1_protocol::ids::{ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::pull_request::{PullRequestIdentity, PullRequestState, visible_pull_requests};
use s1_protocol::wake::{child_place, heading};

use crate::engine::Engine;
use crate::store::{DelegatedTask, StoreResult};

pub(crate) const REPAIRS: u32 = 3;

fn unwatched(chat: &ThreadSummary) -> Vec<PullRequestIdentity> {
    visible_pull_requests(chat)
        .into_iter()
        .filter(|link| link.watch.is_none())
        .filter(|link| {
            link.snapshot
                .as_ref()
                .is_none_or(|snapshot| snapshot.state == PullRequestState::Open)
        })
        .map(|link| link.identity)
        .collect()
}

pub(crate) fn follow(engine: &Engine, task: &DelegatedTask) -> StoreResult<()> {
    let store = engine.store();
    let Some(child) = &task.child_thread_id else {
        return Ok(());
    };
    if store.thread(&task.parent_thread_id)?.workstream.is_none() {
        return Ok(());
    }
    for identity in unwatched(&store.thread(child)?) {
        if let Err(error) = engine.repair_failed_checks(child, identity) {
            tracing::warn!(%child, ?error, "a chat's pull request could not be watched");
        }
    }
    Ok(())
}

pub(crate) fn give_up(
    engine: &Engine,
    child: &ThreadId,
    pull_request: &PullRequestIdentity,
    failed: &str,
) -> StoreResult<()> {
    let Some(task) = engine.store().task_for_child(child)? else {
        return Ok(());
    };
    let text = format!(
        "{}:\nPull request #{} ({}) still fails after {REPAIRS} repairs by this chat. s1code stopped asking it.\n{failed}",
        heading(
            &task.task_id,
            &task.title,
            &child_place(child),
            DelegationStatus::Failed
        ),
        pull_request.key.number,
        pull_request.url,
    );
    let at = now_ms();
    let key = format!("{WAKE_CLIENT_PREFIX}checks:{child}:{at}");
    super::tell_lead(engine, &task.parent_thread_id, &key, &text, at)
}
