use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, ItemId, TaskId, ThreadId, TurnId};
use s1_protocol::item::{DelegatedFrom, DelegationStatus};
use s1_protocol::model::{ThreadStatus, ThreadSummary, now_ms};
use s1_protocol::task::{CompletionDelivery, CompletionWake, DelegationMode, Isolation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Context;
use super::tasks::{RUNNING_TASK_NEXT, subagent_title};
use super::threads::Status;
use crate::engine::Engine;
use crate::mcp::args::{Prompt, RequestKey};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::store::{DelegatedTask, NewMessage, Placement, QueuedMessage, RunRow};

const OUTPUT_SCHEMA_MAX_CHARS: usize = 32_000;
const REJECTION_MAX_CHARS: usize = 2_000;
const DEFAULT_WAIT: Duration = Duration::from_millis(30_000);
const MAX_WAIT: Duration = Duration::from_millis(45_000);

fn is_provider_command(text: &str) -> bool {
    let command = text.trim().to_lowercase();
    command == "/compact"
        || command == "/logout"
        || command == "/goal"
        || command
            .strip_prefix("/goal")
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

pub fn output_request_problem(schema: &Value, text: &str) -> Option<&'static str> {
    if is_provider_command(text) {
        return Some("A command cannot be asked for a result. Ask for it in a message.");
    }
    if schema.to_string().chars().count() > OUTPUT_SCHEMA_MAX_CHARS {
        return Some("The output schema is larger than 32000 characters.");
    }
    if jsonschema::draft202012::new(schema).is_err() {
        return Some("The output schema is not a usable JSON Schema.");
    }
    None
}

fn command_id(cx: &Context<'_>, operation: &str, key: Option<&RequestKey>) -> String {
    let key = key.map_or_else(
        || uuid::Uuid::new_v4().to_string(),
        |key| key.as_str().to_owned(),
    );
    format!(
        "command:mcp:{}:{operation}:{}",
        urlencoding(&cx.scope.provider_session_id),
        urlencoding(&key)
    )
}

fn urlencoding(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => (byte as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

pub(super) fn active_run(engine: &Engine, thread: &ThreadSummary) -> ToolResult<Option<RunRow>> {
    Ok(engine
        .store()
        .runs(&thread.thread_id)?
        .pop()
        .filter(|run| run.ended_at.is_none()))
}

fn turn_status(thread: &ThreadSummary, run: &RunRow) -> Status {
    match (run.ended_at, thread.status) {
        (None, ThreadStatus::WaitingApproval) => Status::Waiting,
        _ => Status::of_run(run),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    #[default]
    Auto,
    Queue,
    Steer,
    Restart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Started,
    Queued,
    Steered,
    Restarted,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendArgs {
    environment_id: Option<String>,
    thread_id: ThreadId,
    message: Prompt,
    #[serde(default)]
    mode: SendMode,
    #[serde(default)]
    fresh_context: bool,
    output_schema: Option<Map<String, Value>>,
    client_request_id: Option<RequestKey>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    thread_id: ThreadId,
    link: String,
    message_id: ItemId,
    run_id: TurnId,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    task_id: Option<TaskId>,
    status: Status,
    delivery: Delivery,
}

enum Dispatch {
    Start,
    Queue,
    Steer(TurnId),
    Restart,
}

pub async fn send(cx: &Context<'_>, args: SendArgs) -> ToolResult<SendResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let target = cx.thread(
        &args.thread_id,
        &format!("Thread {} was not found.", args.thread_id),
    )?;
    cx.within_limits(&caller, &target)?;
    let command = command_id(cx, "thread-send", args.client_request_id.as_ref());
    let _request = cx.engine.reserve_request(&command).await;
    if let Some(stored) = cx.store().receipt(&command)? {
        return Ok(serde_json::from_value(stored)?);
    }
    let output_schema = args.output_schema.map(Value::Object);
    if let Some(problem) = output_schema
        .as_ref()
        .and_then(|schema| output_request_problem(schema, &args.message))
    {
        return Err(ToolError::invalid(problem));
    }
    if target.archived {
        return Err(ToolError::new(
            FailureCode::ThreadNotSendable,
            format!(
                "Thread {} is archived and cannot receive messages.",
                target.thread_id
            ),
        ));
    }
    let carries_request = args.fresh_context || output_schema.is_some();
    let mode = match args.mode {
        SendMode::Steer | SendMode::Restart if carries_request => SendMode::Queue,
        mode => mode,
    };
    let supports_steer = cx
        .engine
        .launcher()
        .capabilities(&target.agent_id)
        .is_some_and(|caps| caps.steer);
    if mode == SendMode::Steer && !supports_steer {
        return Err(ToolError::new(
            FailureCode::ThreadNotSendable,
            "The selected provider cannot steer a running turn.",
        ));
    }
    let active = active_run(cx.engine, &target)?;
    let steerable = active
        .as_ref()
        .filter(|_| target.status == ThreadStatus::Running)
        .map(|run| run.turn_id.clone());
    if matches!(mode, SendMode::Steer | SendMode::Restart) && steerable.is_none() {
        let verb = if mode == SendMode::Steer {
            "steered"
        } else {
            "restarted"
        };
        return Err(ToolError::new(
            FailureCode::ThreadNotSendable,
            format!(
                "Thread {} has no running turn that can be {verb}. Send with mode: \"auto\" or \"queue\" to start a new turn there.",
                target.thread_id
            ),
        ));
    }
    let queued = cx.store().queued(&target.thread_id)?;
    let sender_queued = queued.iter().any(|entry| {
        entry
            .delegated_from
            .as_ref()
            .is_some_and(|from| from.parent_thread_id == caller.thread_id)
    });
    let dispatch = match (mode, steerable) {
        (SendMode::Steer, Some(run)) => Dispatch::Steer(run),
        (SendMode::Restart, Some(_)) => Dispatch::Restart,
        (SendMode::Auto, Some(run)) if supports_steer && !carries_request && !sender_queued => {
            Dispatch::Steer(run)
        }
        _ if active.is_some() || !queued.is_empty() => Dispatch::Queue,
        _ => Dispatch::Start,
    };
    let (accepted, entry) = cx
        .engine
        .enqueue_for_delivery(
            &target.thread_id,
            &ClientMsgId::from_raw(format!("s1-send:{command}")),
            NewMessage {
                text: args.message.as_str().to_owned(),
                delegated_from: Some(DelegatedFrom {
                    parent_thread_id: caller.thread_id.clone(),
                    agent_id: caller.agent_id.clone(),
                }),
                fresh_context: args.fresh_context,
                output_schema,
                own_turn: matches!(dispatch, Dispatch::Queue | Dispatch::Restart),
                attachments: Vec::new(),
                context: None,
                placement: if matches!(dispatch, Dispatch::Restart) {
                    Placement::Front
                } else {
                    Placement::Back
                },
            },
        )
        .await?;
    let dispatch = if accepted.queued && matches!(dispatch, Dispatch::Start) {
        Dispatch::Queue
    } else {
        dispatch
    };
    let queued_run = entry.as_ref().map(|entry| entry.turn_id.clone());
    let (run_id, status, delivery) = match &dispatch {
        Dispatch::Steer(run) => {
            if let Some(queued) = &queued_run {
                cx.engine.steer_queued(&target.thread_id, queued);
            }
            (run.clone(), Status::Running, Delivery::Steered)
        }
        Dispatch::Restart => {
            cx.engine.interrupt(&target.thread_id);
            (
                queued_run.clone().unwrap_or_default(),
                Status::Queued,
                Delivery::Restarted,
            )
        }
        Dispatch::Queue => (
            queued_run.clone().unwrap_or_default(),
            Status::Queued,
            Delivery::Queued,
        ),
        Dispatch::Start => (
            queued_run.clone().unwrap_or_default(),
            Status::Starting,
            Delivery::Started,
        ),
    };
    cx.engine.wake(&target.thread_id);
    let task_id = match (&dispatch, entry.as_ref()) {
        (Dispatch::Steer(_), _) | (_, None) => None,
        (_, Some(entry)) => follow_up_task(cx, &caller, &target, entry)?,
    };
    let result = SendResult {
        thread_id: target.thread_id.clone(),
        link: thread_link(&target.thread_id, Some(&target.title)),
        message_id: accepted.item_id,
        run_id,
        task_id,
        status,
        delivery,
    };
    cx.store()
        .save_receipt(&command, &serde_json::to_value(&result)?, now_ms())?;
    Ok(result)
}

fn follow_up_task(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    child: &ThreadSummary,
    entry: &QueuedMessage,
) -> ToolResult<Option<TaskId>> {
    if child.parent_thread_id.is_none() || caller.thread_id == child.thread_id {
        return Ok(None);
    }
    let Some(original) = cx.store().task_for_child(&child.thread_id)? else {
        return Ok(None);
    };
    if !original.status.is_terminal() {
        return Ok(None);
    }
    let parent_run = cx
        .store()
        .runs(&original.parent_thread_id)?
        .pop()
        .map(|run| run.turn_id);
    let at = now_ms();
    let task = DelegatedTask {
        task_id: TaskId::from_raw(format!(
            "{}{}",
            TaskId::PREFIX,
            entry.turn_id.as_str().trim_start_matches(TurnId::PREFIX)
        )),
        parent_thread_id: original.parent_thread_id.clone(),
        parent_run_id: parent_run,
        child_thread_id: Some(child.thread_id.clone()),
        title: subagent_title(&child.title, None, &entry.text, 1),
        task: entry.text.clone(),
        role: None,
        isolation: Isolation::Shared,
        mode: DelegationMode::Async,
        provider_instance_id: child.agent_id.clone(),
        model: child.model_id.clone(),
        options: original.options.clone(),
        runtime_mode: child.permission_mode,
        interaction_mode: child.interaction_mode,
        status: DelegationStatus::Running,
        completion_wake: CompletionWake::Always,
        completion_delivery: None,
        summary: None,
        client_request_id: None,
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    cx.store().insert_task(&task)?;
    Ok(Some(task.task_id))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitArgs {
    environment_id: Option<String>,
    thread_id: ThreadId,
    run_id: Option<TurnId>,
    timeout_ms: Option<f64>,
    #[serde(default)]
    until_delegated_work_settled: bool,
    #[serde(default)]
    until_output: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultRun {
    run_id: TurnId,
    status: Status,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitResult {
    thread_id: ThreadId,
    run_id: Option<TurnId>,
    status: Status,
    timed_out: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result_run: Option<ResultRun>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<Value>,
}

struct Observed {
    run_id: Option<TurnId>,
    status: Status,
    settled: bool,
    result_run: Option<ResultRun>,
    output: Option<Value>,
}

fn observe(
    engine: &Engine,
    thread_id: &ThreadId,
    run_id: Option<&TurnId>,
    args: &WaitArgs,
) -> ToolResult<Observed> {
    let thread = engine.store().thread(thread_id).map_err(|_| {
        ToolError::new(
            FailureCode::ThreadNotFound,
            format!("Thread {thread_id} was not found."),
        )
    })?;
    let runs = engine.store().runs(thread_id)?;
    let queued = engine.store().queued(thread_id)?;
    let selected = match run_id {
        Some(id) => Some(id.clone()),
        None => queued
            .last()
            .map(|entry| entry.turn_id.clone())
            .or_else(|| runs.last().map(|run| run.turn_id.clone())),
    };
    let Some(selected) = selected else {
        return Ok(Observed {
            run_id: None,
            status: Status::Idle,
            settled: true,
            result_run: None,
            output: None,
        });
    };
    let Some(run) = runs.iter().find(|run| run.turn_id == selected) else {
        if queued.iter().any(|entry| entry.turn_id == selected) {
            return Ok(Observed {
                run_id: Some(selected),
                status: Status::Queued,
                settled: false,
                result_run: None,
                output: None,
            });
        }
        return Err(ToolError::new(
            FailureCode::RunNotFound,
            format!("Run {selected} does not belong to thread {thread_id}."),
        ));
    };
    let status = turn_status(&thread, run);
    let owes_output = args.until_output
        && status == Status::Completed
        && run.output_schema.is_some()
        && run.output.is_none();
    let mut settled = status.is_terminal() && !owes_output;
    let mut result_run = None;
    if settled && args.until_delegated_work_settled {
        let working = !queued.is_empty() || runs.iter().any(|run| run.ended_at.is_none());
        let children_pending = engine
            .store()
            .tasks_for_parent(thread_id)?
            .iter()
            .any(|task| {
                !task.status.is_terminal()
                    || matches!(
                        task.completion_delivery,
                        Some(CompletionDelivery::Pending | CompletionDelivery::Claimed)
                    )
            });
        settled = !working && !children_pending;
        if settled {
            result_run = runs.last().map(|last| ResultRun {
                run_id: last.turn_id.clone(),
                status: turn_status(&thread, last),
            });
        }
    }
    Ok(Observed {
        run_id: Some(selected),
        status,
        settled,
        result_run,
        output: run.output.clone(),
    })
}

fn wakes_caller(cx: &Context<'_>, target: &ThreadId) -> ToolResult<bool> {
    Ok(cx.store().task_for_child(target)?.is_some_and(|task| {
        task.parent_thread_id == cx.scope.thread_id
            && task.completion_delivery != Some(CompletionDelivery::Disposed)
            && !task.status.is_terminal()
    }))
}

pub async fn wait(cx: &Context<'_>, args: WaitArgs) -> ToolResult<WaitResult> {
    ensure_local(args.environment_id.as_deref())?;
    let target = cx.thread(
        &args.thread_id,
        &format!("Thread {} was not found.", args.thread_id),
    )?;
    let timeout = args
        .timeout_ms
        .filter(|ms| ms.is_finite())
        .map_or(DEFAULT_WAIT, |ms| Duration::from_millis(ms.max(1.0) as u64))
        .min(MAX_WAIT);
    let mut changes = cx.engine.notices().subscribe();
    let deadline = tokio::time::Instant::now() + timeout;
    changes.borrow_and_update();
    let first = observe(cx.engine, &target.thread_id, args.run_id.as_ref(), &args)?;
    let selected = first.run_id.clone();
    let mut observed = first;
    while !observed.settled {
        match tokio::time::timeout_at(deadline, changes.changed()).await {
            Ok(Ok(())) => {
                changes.borrow_and_update();
                observed = observe(cx.engine, &target.thread_id, selected.as_ref(), &args)?;
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }
    if !observed.settled {
        observed = observe(cx.engine, &target.thread_id, selected.as_ref(), &args)?;
    }
    let timed_out = !observed.settled;
    let next =
        (timed_out && observed.status != Status::Waiting && wakes_caller(cx, &target.thread_id)?)
            .then_some(RUNNING_TASK_NEXT);
    Ok(WaitResult {
        thread_id: target.thread_id,
        run_id: observed.run_id,
        status: observed.status,
        timed_out,
        next,
        result_run: observed.result_run,
        output: observed.output,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptArgs {
    environment_id: Option<String>,
    thread_id: ThreadId,
    run_id: Option<TurnId>,
    #[serde(default)]
    stop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InterruptOutcome {
    InterruptRequested,
    NoActiveRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum InterruptStatus {
    Outcome(InterruptOutcome),
    Settled(Status),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptResult {
    thread_id: ThreadId,
    run_id: Option<TurnId>,
    status: InterruptStatus,
}

pub fn interrupt(cx: &Context<'_>, args: InterruptArgs) -> ToolResult<InterruptResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let target = cx.thread(
        &args.thread_id,
        &format!("Thread {} was not found.", args.thread_id),
    )?;
    cx.within_limits(&caller, &target)?;
    let active = active_run(cx.engine, &target)?;
    let requested = |run_id: Option<TurnId>| InterruptResult {
        thread_id: target.thread_id.clone(),
        status: InterruptStatus::Outcome(match run_id {
            Some(_) => InterruptOutcome::InterruptRequested,
            None => InterruptOutcome::NoActiveRun,
        }),
        run_id,
    };
    if args.stop {
        cx.engine.stop_run(&target.thread_id)?;
        return Ok(requested(active.map(|run| run.turn_id)));
    }
    let Some(run_id) = args.run_id else {
        if active.is_some() {
            cx.engine.interrupt(&target.thread_id);
        }
        return Ok(requested(active.map(|run| run.turn_id)));
    };
    if let Some(entry) = cx.store().queued_run(&target.thread_id, &run_id)? {
        cx.engine.mutate_queue(
            &entry.thread_id,
            crate::store::QueueMutation::Remove(&entry.queue_id),
        )?;
        cx.engine.notices().status_changed();
        return Ok(requested(Some(run_id)));
    }
    let runs = cx.store().runs(&target.thread_id)?;
    let Some(run) = runs.iter().find(|run| run.turn_id == run_id) else {
        return Err(ToolError::new(
            FailureCode::RunNotFound,
            format!(
                "Run {run_id} does not belong to thread {}.",
                target.thread_id
            ),
        ));
    };
    if run.ended_at.is_some() {
        return Ok(InterruptResult {
            thread_id: target.thread_id.clone(),
            run_id: Some(run_id),
            status: InterruptStatus::Settled(Status::of_run(run)),
        });
    }
    if active
        .as_ref()
        .is_none_or(|active| active.turn_id != run_id)
    {
        return Err(ToolError::new(
            FailureCode::ThreadNotInterruptible,
            format!("Run {run_id} is not currently interruptible."),
        ));
    }
    cx.engine.interrupt(&target.thread_id);
    Ok(requested(Some(run_id)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitArgs {
    json: crate::mcp::args::Text<200_000>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResult {
    run_id: TurnId,
}

fn rejection(problem: &str, detail: Option<String>) -> ToolError {
    let message = match detail {
        Some(detail) => {
            let detail: String = detail.chars().take(REJECTION_MAX_CHARS).collect();
            format!("{problem}\n{detail}")
        }
        None => problem.to_owned(),
    };
    ToolError::invalid(message)
}

pub fn submit_output(cx: &Context<'_>, args: SubmitArgs) -> ToolResult<SubmitResult> {
    let caller = cx.live_caller()?;
    let runs = cx.store().runs(&caller.thread_id)?;
    let active = runs.last().filter(|run| run.ended_at.is_none());
    let asked = runs.iter().rev().find(|run| run.output_schema.is_some());
    let owed = asked.filter(|run| {
        Status::of_run(run) == Status::Completed
            && run.output.is_none()
            && !runs
                .iter()
                .skip_while(|later| later.turn_id != run.turn_id)
                .skip(1)
                .any(|later| later.fresh_context)
    });
    let target = match active {
        Some(active) if active.output_schema.is_some() => Some(active),
        Some(_) => owed,
        None => None,
    };
    let Some((run, schema)) =
        target.and_then(|run| run.output_schema.as_ref().map(|schema| (run, schema)))
    else {
        return Err(ToolError::invalid(
            "This turn was not asked for a result. Reply in your message instead.",
        ));
    };
    let value: Value = serde_json::from_str(&args.json)
        .map_err(|_| ToolError::invalid("`json` is not valid JSON text."))?;
    let validator = jsonschema::draft202012::new(schema)
        .map_err(|_| ToolError::invalid("The output schema is not a usable JSON Schema."))?;
    let problems: Vec<String> = validator
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    if !problems.is_empty() {
        return Err(rejection(
            "The result does not match the schema.",
            Some(problems.join("\n")),
        ));
    }
    cx.store().submit_output(&run.turn_id, &value, now_ms())?;
    cx.engine.notices().status_changed();
    Ok(SubmitResult {
        run_id: run.turn_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn output_requests_are_checked_like_t3() {
        let schema = json!({ "type": "object" });
        assert_eq!(
            output_request_problem(&schema, " /Compact "),
            Some("A command cannot be asked for a result. Ask for it in a message.")
        );
        assert_eq!(
            output_request_problem(&schema, "/goal ship it"),
            Some("A command cannot be asked for a result. Ask for it in a message.")
        );
        assert_eq!(output_request_problem(&schema, "Summarize"), None);
        assert_eq!(
            output_request_problem(&json!({ "type": 5 }), "Summarize"),
            Some("The output schema is not a usable JSON Schema.")
        );
        let huge = json!({ "description": "x".repeat(OUTPUT_SCHEMA_MAX_CHARS) });
        assert_eq!(
            output_request_problem(&huge, "Summarize"),
            Some("The output schema is larger than 32000 characters.")
        );
    }

    #[test]
    fn command_ids_follow_t3() {
        assert_eq!(urlencoding("a b/c:d"), "a%20b%2Fc%3Ad");
    }

    #[test]
    fn statuses_serialize_like_t3() {
        assert_eq!(
            serde_json::to_value(InterruptStatus::Outcome(InterruptOutcome::NoActiveRun)).unwrap(),
            "no_active_run"
        );
        assert_eq!(
            serde_json::to_value(InterruptStatus::Settled(Status::Completed)).unwrap(),
            "completed"
        );
        assert_eq!(serde_json::to_value(Delivery::Steered).unwrap(), "steered");
    }
}
