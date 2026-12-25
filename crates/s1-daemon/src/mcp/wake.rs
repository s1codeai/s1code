use std::sync::Arc;

use s1_protocol::event::StopReason;
use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::item::{DelegationStatus, ItemBody};
use s1_protocol::model::now_ms;
use s1_protocol::task::CompletionDelivery;

use super::notices::Notice;
use crate::cloud_files;
use crate::engine::Engine;
use crate::store::{DelegatedTask, QueuedMessage, StoreResult, TaskUpdate};

pub use s1_protocol::ids::WAKE_CLIENT_PREFIX;
const INLINE_RESULT_BYTES: usize = 16_000;

pub fn spawn(engine: Arc<Engine>) {
    let Some(mut notices) = engine.notices().take_receiver() else {
        tracing::warn!("orchestration wakes already running");
        return;
    };
    tokio::spawn(async move {
        if let Err(err) = deliver_pending(&engine).await {
            tracing::warn!("delivering pending completion wakes failed: {err}");
        }
        while let Some(notice) = notices.recv().await {
            let result = match &notice {
                Notice::TurnEnded { thread, stop } => {
                    crate::remote::peer::handoff::turn_ended(&engine, thread);
                    on_turn_ended(&engine, thread, *stop).await
                }
                Notice::QuestionAsked { thread, request_id } => {
                    on_question(&engine, thread, request_id).await
                }
                Notice::QuestionSettled { thread, request_id } => {
                    withdraw_question(&engine, thread, request_id)
                }
            };
            if let Err(err) = result {
                tracing::warn!(?notice, "completion wake failed: {err}");
            }
        }
    });
}

fn settled_status(stop: StopReason) -> DelegationStatus {
    match stop {
        StopReason::Cancelled => DelegationStatus::Cancelled,
        StopReason::Failed => DelegationStatus::Failed,
        StopReason::EndTurn
        | StopReason::MaxTokens
        | StopReason::MaxTurnRequests
        | StopReason::Refusal => DelegationStatus::Completed,
    }
}

pub fn is_wake(entry: &QueuedMessage) -> bool {
    entry
        .client_msg_id
        .as_ref()
        .is_some_and(ClientMsgId::is_wake)
}

fn final_message(engine: &Engine, child: &ThreadId) -> StoreResult<Option<String>> {
    let Some(turn) = super::tools::last_finished_run(engine.store(), child)?.map(|run| run.turn_id)
    else {
        return Ok(None);
    };
    Ok(engine
        .store()
        .latest_agent_message(child, &turn)?
        .and_then(|item| {
            let ItemBody::AgentMsg { text } = item.body else {
                return None;
            };
            Some(text)
        }))
}

pub(super) fn publish_result(engine: &Engine, task: &DelegatedTask) -> StoreResult<()> {
    engine.publish_background(&task.parent_thread_id);
    if task.remote_child.is_some() {
        engine.refresh_remote_item(&task.parent_thread_id, &task.task_id)?;
    }
    if let Some(child) = &task.child_thread_id {
        engine.hub().thread_upserted(&engine.store().thread(child)?);
    }
    Ok(())
}

async fn on_turn_ended(engine: &Engine, thread: &ThreadId, stop: StopReason) -> StoreResult<()> {
    let result = settle_child(engine, thread, stop).await;
    engine.notices().status_changed();
    result
}

async fn settle_child(engine: &Engine, thread: &ThreadId, stop: StopReason) -> StoreResult<()> {
    let Some(task) = engine.store().task_for_child(thread)? else {
        return Ok(());
    };
    if task.status.is_terminal()
        || engine.store().queue_len(thread)? > 0
        || engine.store().open_turn(thread)?.is_some()
    {
        return Ok(());
    }
    let disposed = task.completion_delivery == Some(CompletionDelivery::Disposed);
    engine.store().update_task(
        &task.task_id,
        TaskUpdate {
            status: Some(settled_status(stop)),
            summary: final_message(engine, thread)?,
            completion_delivery: Some(if disposed {
                CompletionDelivery::Disposed
            } else {
                CompletionDelivery::Pending
            }),
            ..TaskUpdate::default()
        },
        now_ms(),
    )?;
    publish_result(engine, &task)?;
    deliver(engine, &task.parent_thread_id).await
}

pub fn question_text(task: &DelegatedTask, child: &ThreadId, request_id: &RequestId) -> String {
    format!(
        "Delegated task {} is blocked on a question and cannot continue until it is answered. Read it with s1_pending_request action read, threadId {child}, and requestId {request_id}. Answer it with action respond when the answer follows from the task or the user's instructions; otherwise ask the user, then answer it. If it is no longer pending, it was answered or dismissed.",
        task.task_id
    )
}

async fn on_question(
    engine: &Engine,
    thread: &ThreadId,
    request_id: &RequestId,
) -> StoreResult<()> {
    engine.notices().status_changed();
    let Some(task) = engine.store().task_for_child(thread)? else {
        return Ok(());
    };
    if task.status.is_terminal() || task.completion_delivery == Some(CompletionDelivery::Disposed) {
        return Ok(());
    }
    let (_, _reservation) = engine.reserve_thread(&task.parent_thread_id).await?;
    if engine
        .store()
        .thread(&task.parent_thread_id)?
        .worktree_removed
    {
        return Ok(());
    }
    engine.store().enqueue_message(
        &task.parent_thread_id,
        &ClientMsgId::from_raw(question_wake(request_id)),
        &question_text(&task, thread, request_id),
        now_ms(),
    )?;
    engine.wake(&task.parent_thread_id);
    engine.notices().status_changed();
    Ok(())
}

pub(crate) fn remote_question_key(
    task: &s1_protocol::ids::TaskId,
    request: &RequestId,
) -> ClientMsgId {
    ClientMsgId::from_raw(format!(
        "{WAKE_CLIENT_PREFIX}remote-question:{task}:{request}"
    ))
}

pub(crate) fn remote_question_text(
    task: &s1_protocol::ids::TaskId,
    child: &crate::store::RemoteChild,
    request: &RequestId,
) -> String {
    format!(
        "Remote task {task} needs an answer. Use s1_pending_request with environmentId {}, threadId {} and requestId {request}. Read the question first. Answer only when the user's instructions or task establish the answer. Otherwise ask the user.",
        child.environment_id, child.thread_id
    )
}

pub(crate) fn sync_remote_questions(
    engine: &Engine,
    task: &DelegatedTask,
    child: &crate::store::RemoteChild,
) -> StoreResult<()> {
    let Some(old) = &task.remote_child else {
        return Ok(());
    };
    if old.questions == child.questions {
        return Ok(());
    }
    for request in old
        .questions
        .iter()
        .filter(|id| !child.questions.contains(id))
    {
        let id = remote_question_key(&task.task_id, request);
        withdraw_wake(engine, &task.parent_thread_id, id.as_str())?;
    }
    if task.remote_stop.is_none() && child.questions.iter().any(|id| !old.questions.contains(id)) {
        engine.wake(&task.parent_thread_id);
    }
    Ok(())
}

fn question_wake(request_id: &RequestId) -> String {
    format!("{WAKE_CLIENT_PREFIX}question:{request_id}")
}

fn withdraw_question(
    engine: &Engine,
    thread: &ThreadId,
    request_id: &RequestId,
) -> StoreResult<()> {
    engine.notices().status_changed();
    let Some(task) = engine.store().task_for_child(thread)? else {
        return Ok(());
    };
    withdraw_wake(engine, &task.parent_thread_id, &question_wake(request_id))
}

fn withdraw_wake(engine: &Engine, parent: &ThreadId, wake: &str) -> StoreResult<()> {
    let mut withdrawn = false;
    for entry in engine.store().queued(parent)? {
        if entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| id.as_str() == wake)
        {
            withdrawn |= engine.mutate_queue(
                &entry.thread_id,
                crate::store::QueueMutation::Remove(&entry.queue_id),
            )? != 0;
        }
    }
    if withdrawn {
        engine.notices().status_changed();
    }
    Ok(())
}

pub(super) fn result_of(engine: &Engine, task: &DelegatedTask) -> Option<String> {
    let mut result = task.summary.clone()?;
    if let Some(child) = &task.child_thread_id
        && let Some(copies) = cloud_files::kept(&engine.home(), child)
    {
        let copies = copies.display();
        result.push_str(&format!(
            "\n\nFiles it wrote or viewed on the cloud machine are copied to {copies}, at the same paths below that folder."
        ));
    }
    Some(result)
}

pub fn wake_text(tasks: &[DelegatedTask]) -> String {
    let mut remaining = INLINE_RESULT_BYTES;
    tasks
        .iter()
        .map(|task| {
            let thread = task
                .child_thread_id
                .as_ref()
                .map(|child| format!(" in child thread {child}"))
                .or_else(|| {
                    task.remote_child.as_ref().map(|child| {
                        format!(
                            " in thread {} on environment {}",
                            child.thread_id, child.environment_id
                        )
                    })
                })
                .unwrap_or_default();
            let label = format!(
                "Delegated task {} ({}){thread} [{}]",
                task.task_id, task.title, task.status
            );
            if let Some(result) = &task.summary {
                let detail = format!("{label}:\n{result}");
                if detail.len() <= remaining {
                    remaining -= detail.len();
                    return detail;
                }
            }
            format!(
                "{label}. Use task_status with taskId {} to read the result.",
                task.task_id
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub async fn deliver(engine: &Engine, parent: &ThreadId) -> StoreResult<()> {
    let (_, _reservation) = engine.reserve_thread(parent).await?;
    if engine.store().thread(parent)?.worktree_removed {
        return Ok(());
    }
    let due: Vec<DelegatedTask> = engine
        .store()
        .tasks_for_parent(parent)?
        .into_iter()
        .filter(DelegatedTask::awaits_wake)
        .map(|task| DelegatedTask {
            summary: result_of(engine, &task),
            ..task
        })
        .collect();
    if due.is_empty() {
        return Ok(());
    }
    let key = due
        .iter()
        .map(|task| task.task_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    engine.store().enqueue_message(
        parent,
        &ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{key}")),
        &wake_text(&due),
        now_ms(),
    )?;
    let at = now_ms();
    for task in &due {
        engine.store().update_task(
            &task.task_id,
            TaskUpdate::delivery(CompletionDelivery::Delivered),
            at,
        )?;
    }
    engine.wake(parent);
    engine.notices().status_changed();
    Ok(())
}

async fn deliver_pending(engine: &Engine) -> StoreResult<()> {
    for parent in engine.store().parents_awaiting_wakes()? {
        deliver(engine, &parent).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::TaskId;
    use s1_protocol::permission::PermissionMode;
    use s1_protocol::task::{CompletionWake, DelegationMode, InteractionMode, Isolation};

    use super::*;

    fn task(id: &str, status: DelegationStatus, summary: Option<&str>) -> DelegatedTask {
        DelegatedTask {
            remote_child: None,
            remote_stop: None,
            task_id: TaskId::from_raw(id),
            parent_thread_id: ThreadId::from_raw("thr_p"),
            parent_run_id: None,
            child_thread_id: Some(ThreadId::from_raw(format!("thr_{id}"))),
            title: "Review auth".into(),
            task: "t".into(),
            role: None,
            isolation: Isolation::Shared,
            mode: DelegationMode::Async,
            provider_instance_id: "codex".into(),
            model: None,
            options: Vec::new(),
            runtime_mode: PermissionMode::FullAccess,
            interaction_mode: InteractionMode::Default,
            status,
            completion_wake: CompletionWake::Always,
            completion_delivery: Some(CompletionDelivery::Pending),
            summary: summary.map(str::to_owned),
            client_request_id: None,
            created_at: 0,
            updated_at: 0,
            completed_at: None,
        }
    }

    #[test]
    fn wake_text_matches_t3_and_respects_the_inline_budget() {
        let big = "x".repeat(INLINE_RESULT_BYTES);
        let text = wake_text(&[
            task("a", DelegationStatus::Completed, Some("All good")),
            task("b", DelegationStatus::Failed, Some(&big)),
        ]);
        assert_eq!(
            text,
            "Delegated task a (Review auth) in child thread thr_a [completed]:\nAll good\n\nDelegated task b (Review auth) in child thread thr_b [failed]. Use task_status with taskId b to read the result."
        );
    }

    #[test]
    fn interrupted_turns_settle_as_t3_statuses() {
        assert_eq!(
            settled_status(StopReason::Cancelled),
            DelegationStatus::Cancelled
        );
        assert_eq!(settled_status(StopReason::Failed), DelegationStatus::Failed);
        assert_eq!(
            settled_status(StopReason::MaxTokens),
            DelegationStatus::Completed
        );
    }
}
