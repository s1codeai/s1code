use s1_protocol::ids::{ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::pull_request::{
    PullRequestIdentity, PullRequestState, ThreadPullRequestKey, visible_pull_requests,
};
use s1_protocol::wake::{child_place, heading};
use s1_protocol::workstream::task::TaskStage;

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
    watch(engine, &store.thread(child)?);
    Ok(())
}

pub(crate) fn watch(engine: &Engine, chat: &ThreadSummary) {
    for identity in unwatched(chat) {
        if let Err(error) = engine.repair_failed_checks(&chat.thread_id, identity) {
            tracing::warn!(chat = %chat.thread_id, ?error, "a chat's pull request could not be watched");
        }
    }
}

pub(crate) fn hears_remarks(engine: &Engine, chat: &ThreadId) -> bool {
    let store = engine.store();
    let works = || -> StoreResult<bool> {
        let (Some(run), Some(project)) = (store.run_of_chat(chat)?, store.workstream_root(chat)?)
        else {
            return Ok(false);
        };
        Ok(!run.review
            && store
                .task_row(&project, &run.task_id)?
                .is_some_and(|row| match row.stage {
                    TaskStage::Work | TaskStage::Review | TaskStage::Ready => true,
                    TaskStage::Idea | TaskStage::Queue | TaskStage::Done => false,
                }))
    };
    works().unwrap_or_else(|error| {
        tracing::warn!(%chat, %error, "the task of a chat could not be read");
        false
    })
}

pub(crate) fn repaired_by_a_chat(
    engine: &Engine,
    project: &ThreadId,
    pull_request: &ThreadPullRequestKey,
) -> bool {
    let store = engine.store();
    let repaired = || -> StoreResult<bool> {
        if store.thread(project)?.workstream.is_none() {
            return Ok(false);
        }
        for chat in store.project_chats(project)? {
            let chat = store.thread(&chat)?;
            let busy = chat.status.is_busy();
            if visible_pull_requests(&chat).iter().any(|link| {
                link.identity.key.matches(pull_request)
                    && (busy
                        || link
                            .watch
                            .as_ref()
                            .is_some_and(|watch| watch.repairs.is_some()))
            }) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    repaired().unwrap_or_else(|error| {
        tracing::warn!(%project, %error, "a project's chats could not be read");
        false
    })
}

pub(crate) fn give_up(
    engine: &Engine,
    child: &ThreadId,
    pull_request: &PullRequestIdentity,
    failed: &str,
) -> StoreResult<()> {
    let store = engine.store();
    let Some(task) = store.task_for_child(child)? else {
        return Ok(());
    };
    if store.run_of_chat(child)?.is_some() {
        return Ok(());
    }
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
