use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::StopReason;
use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::item::{DelegationStatus, ItemBody, SystemCode};
use s1_protocol::model::{CLOUD_AGENTS_PAGE, ThreadStatus, Timestamp, now_ms};
use s1_protocol::task::{CompletionDelivery, Isolation};
use s1_protocol::wake::{child_place, heading, remote_place};

use super::notices::Notice;
use crate::cloud_files;
use crate::engine::Engine;
use crate::store::{DelegatedTask, QueuedMessage, RunRow, Store, StoreResult, TaskUpdate};

pub use s1_protocol::ids::WAKE_CLIENT_PREFIX;
const CUT_CHARS: usize = 40;
const INLINE_RESULT_BYTES: usize = 16_000;
pub(crate) const LEAD_RESULT_CHARS: usize = 3_000;
pub(crate) const LEAD_RESULTS_CHARS: usize = 12_000;
pub(crate) const GATHER_MS: u64 = 8_000;

pub fn spawn(engine: Arc<Engine>) {
    let Some(mut notices) = engine.notices().take_receiver() else {
        tracing::warn!("orchestration wakes already running");
        return;
    };
    tokio::spawn(async move {
        if let Err(err) = deliver_pending(&engine).await {
            tracing::warn!("delivering pending completion wakes failed: {err}");
        }
        if let Err(err) = crate::workstream::resume(&engine).await {
            tracing::warn!("starting queued project chats failed: {err}");
        }
        while let Some(notice) = notices.recv().await {
            let result = match &notice {
                Notice::TurnEnded { thread, stop } => {
                    crate::remote::peer::handoff::turn_ended(&engine, thread);
                    if let Err(error) = crate::workstream::turn_ended(&engine, thread, *stop) {
                        tracing::warn!(%thread, %error, "project follow-up failed");
                    }
                    if let Err(error) =
                        crate::workstream::tasks::turn_ended(&engine, thread, *stop).await
                    {
                        tracing::warn!(%thread, %error, "a task's turn was not read");
                    }
                    on_turn_ended(&engine, thread, *stop)
                }
                Notice::QuestionAsked { thread, request_id } => {
                    on_question(&engine, thread, request_id).await
                }
                Notice::QuestionSettled { thread, request_id } => {
                    withdraw_question(&engine, thread, request_id)
                }
                Notice::SlotsChanged { parent } => {
                    crate::workstream::slots_changed(&engine, parent).await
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

pub(crate) fn run_result(
    store: &Store,
    thread: &ThreadId,
    run: &RunRow,
) -> StoreResult<Option<String>> {
    let said = store
        .latest_agent_message(thread, &run.turn_id)?
        .and_then(|item| match item.body {
            ItemBody::AgentMsg { text } => Some(text),
            _ => None,
        });
    let failure = if run.stop_reason == Some(StopReason::Failed) {
        store.latest_system_item(thread, &run.turn_id)?
    } else {
        None
    };
    let parts: Vec<_> = said
        .into_iter()
        .chain(failure.and_then(|item| item.body.notice()))
        .collect();
    Ok((!parts.is_empty()).then(|| parts.join("\n\n")))
}

pub(crate) fn last_words(engine: &Engine, child: &ThreadId) -> StoreResult<Option<String>> {
    final_result(engine, child)
}

fn final_result(engine: &Engine, child: &ThreadId) -> StoreResult<Option<String>> {
    match super::tools::last_finished_run(engine.store(), child)? {
        Some(run) => run_result(engine.store(), child, &run),
        None => Ok(None),
    }
}

pub(crate) fn publish_result(engine: &Engine, task: &DelegatedTask) -> StoreResult<()> {
    engine.publish_background(&task.parent_thread_id);
    if task.remote_child.is_some() {
        engine.refresh_remote_item(&task.parent_thread_id, &task.task_id)?;
    }
    if let Some(child) = &task.child_thread_id {
        engine.hub().thread_upserted(&engine.store().thread(child)?);
    }
    Ok(())
}

fn on_turn_ended(engine: &Engine, thread: &ThreadId, stop: StopReason) -> StoreResult<()> {
    let result = settle_child(engine, thread, stop);
    engine.notices().status_changed();
    result
}

fn settle_child(engine: &Engine, thread: &ThreadId, stop: StopReason) -> StoreResult<()> {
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
            summary: final_result(engine, thread)?,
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
    engine.notices().slots_changed(&task.parent_thread_id);
    crate::workstream::checks::follow(engine, &task)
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

pub(crate) fn result_of(engine: &Engine, task: &DelegatedTask) -> Option<String> {
    let mut result = task.summary.clone()?;
    if let Some(child) = &task.child_thread_id
        && let Some(copies) = cloud_files::kept(&engine.home(), child)
    {
        let copies = copies.display();
        result.push_str(&format!(
            "\n\nFiles it wrote or viewed on the cloud machine are copied to {copies}, at the same paths below that folder."
        ));
    }
    if task.isolation == Isolation::Cloud
        && task.status == DelegationStatus::Failed
        && let Some(child) = &task.child_thread_id
        && let Ok(true) = never_reached_the_cloud(engine.store(), child)
    {
        result.push_str(&format!(
            "\n\nNo cloud agent runs. Fix this and call delegate_task again, or tell the user the reason. Do not start it from a shell or a browser instead. Only the user can sign in or change the plan, repository access and spend limit, at {CLOUD_AGENTS_PAGE}."
        ));
    }
    Some(result)
}

fn never_reached_the_cloud(store: &Store, child: &ThreadId) -> StoreResult<bool> {
    let started = store
        .thread(child)?
        .cloud
        .is_none_or(|run| run.url.is_some());
    let Some(run) = super::tools::last_finished_run(store, child)?.filter(|_| !started) else {
        return Ok(false);
    };
    Ok(store
        .latest_system_item(child, &run.turn_id)?
        .is_some_and(|item| {
            matches!(
                item.body,
                ItemBody::System {
                    code: SystemCode::CloudAgentNotStarted | SystemCode::AgentAuthRequired,
                    ..
                }
            )
        }))
}

fn place_of(task: &DelegatedTask) -> String {
    match (&task.child_thread_id, &task.remote_child) {
        (Some(child), _) => child_place(child),
        (None, Some(child)) => remote_place(&child.thread_id, &child.environment_id),
        (None, None) => String::new(),
    }
}

fn labelled(task: &DelegatedTask, result: Option<&str>) -> String {
    let label = heading(&task.task_id, &task.title, &place_of(task), task.status);
    match result {
        Some(result) => format!("{label}:\n{result}"),
        None => format!(
            "{label}. Use task_status with taskId {} to read the result.",
            task.task_id
        ),
    }
}

pub fn wake_text(tasks: &[DelegatedTask]) -> String {
    let mut remaining = INLINE_RESULT_BYTES;
    let parts: Vec<_> = tasks
        .iter()
        .map(|task| {
            let told = labelled(task, task.summary.as_deref());
            if task.summary.is_some() && told.len() <= remaining {
                remaining -= told.len();
                return told;
            }
            labelled(task, None)
        })
        .collect();
    parts.join("\n\n")
}

pub(crate) fn clipped(text: &str, chars: usize, how: &str) -> String {
    let length = text.chars().count();
    if length <= chars {
        return text.to_owned();
    }
    let chars = chars.saturating_sub(how.len() + CUT_CHARS);
    let at = |count: usize| {
        text.char_indices()
            .nth(count)
            .map_or(text.len(), |(at, _)| at)
    };
    let head = chars / 3;
    format!(
        "{}\n[… {} characters left out, {how} …]\n{}",
        &text[..at(head)],
        length - chars,
        &text[at(length - (chars - head))..]
    )
}

pub(crate) fn lead_text(tasks: &[DelegatedTask]) -> String {
    let each = LEAD_RESULT_CHARS.min(LEAD_RESULTS_CHARS / tasks.len().max(1));
    let parts: Vec<_> = tasks
        .iter()
        .map(|task| {
            let result = task
                .summary
                .as_deref()
                .map(|text| clipped(text, each, "s1_thread_read shows them"));
            labelled(task, result.as_deref())
        })
        .collect();
    parts.join("\n\n")
}

enum Pace {
    Now,
    In(Duration),
    Hold,
}

pub(crate) fn more_to_come(engine: &Engine, tasks: &[DelegatedTask]) -> StoreResult<bool> {
    for task in tasks {
        if task.status.is_terminal() || task.is_queued() {
            continue;
        }
        let waits_for_user = match &task.child_thread_id {
            Some(child) => engine.store().thread(child)?.status == ThreadStatus::WaitingApproval,
            None => false,
        };
        if !waits_for_user {
            return Ok(true);
        }
    }
    Ok(false)
}

fn pace(
    tasks: &[DelegatedTask],
    due: &[DelegatedTask],
    more_to_come: bool,
    gather: Duration,
    now: Timestamp,
) -> Pace {
    if due
        .iter()
        .any(|task| task.status != DelegationStatus::Completed)
    {
        return Pace::Now;
    }
    let (feeding, news): (Vec<_>, Vec<_>) = due
        .iter()
        .partition(|task| tasks.iter().any(|next| next.awaits(task)));
    if news.is_empty() && !feeding.is_empty() {
        return Pace::Hold;
    }
    if !more_to_come {
        return Pace::Now;
    }
    let oldest = news.iter().filter_map(|task| task.completed_at).min();
    let waited = oldest.map_or(Duration::MAX, |at| {
        Duration::from_millis(u64::try_from(now - at).unwrap_or_default())
    });
    match gather.checked_sub(waited) {
        Some(left) if !left.is_zero() => Pace::In(left),
        _ => Pace::Now,
    }
}

pub(crate) fn deliver_later(engine: &Engine, parent: &ThreadId, wait: Duration) {
    let mcp = engine.mcp().clone();
    let parent = parent.clone();
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        mcp.notices.slots_changed(&parent);
    });
}

fn take_back_unread(engine: &Engine, parent: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    let tasks = store.tasks_for_parent(parent)?;
    if !tasks.iter().any(DelegatedTask::awaits_wake) {
        return Ok(());
    }
    for entry in store.queued(parent)?.iter().filter(|entry| is_wake(entry)) {
        let Some(told) = entry
            .client_msg_id
            .as_ref()
            .and_then(|id| id.as_str().strip_prefix(WAKE_CLIENT_PREFIX))
        else {
            continue;
        };
        let told: Vec<_> = tasks
            .iter()
            .filter(|task| told.split(',').any(|id| id == task.task_id.as_str()))
            .collect();
        if told.is_empty() {
            continue;
        }
        let mark = |delivery| {
            told.iter().try_for_each(|task| {
                store.update_task(&task.task_id, TaskUpdate::delivery(delivery), now_ms())
            })
        };
        mark(CompletionDelivery::Pending)?;
        let removed = engine.mutate_queue(
            &entry.thread_id,
            crate::store::QueueMutation::Remove(&entry.queue_id),
        )?;
        if removed == 0 {
            mark(CompletionDelivery::Delivered)?;
        }
    }
    Ok(())
}

pub async fn deliver(engine: &Engine, parent: &ThreadId) -> StoreResult<()> {
    let (_, _reservation) = engine.reserve_thread(parent).await?;
    let thread = engine.store().thread(parent)?;
    if thread.worktree_removed {
        return Ok(());
    }
    let leads = thread.workstream.is_some();
    if leads {
        take_back_unread(engine, parent)?;
    }
    let tasks = engine.store().tasks_for_parent(parent)?;
    let due: Vec<DelegatedTask> = tasks
        .iter()
        .filter(|task| task.awaits_wake())
        .map(|task| DelegatedTask {
            summary: result_of(engine, task),
            ..task.clone()
        })
        .collect();
    if due.is_empty() {
        return Ok(());
    }
    if leads {
        let more = more_to_come(engine, &tasks)?;
        match pace(&tasks, &due, more, engine.gather(), now_ms()) {
            Pace::Now => (),
            Pace::In(wait) => {
                deliver_later(engine, parent, wait);
                return Ok(());
            }
            Pace::Hold => return Ok(()),
        }
    }
    let key = due
        .iter()
        .map(|task| task.task_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    engine.store().enqueue_message(
        parent,
        &ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{key}")),
        &if leads {
            lead_text(&due)
        } else {
            wake_text(&due)
        },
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
            after: Vec::new(),
            work: None,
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
    fn wake_text_respects_the_inline_budget() {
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
    fn stop_reasons_settle_as_delegation_statuses() {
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
