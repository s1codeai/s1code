use s1_protocol::ids::{ClientMsgId, ItemId, RequestId, TaskId, ThreadId, TurnId};
use s1_protocol::model::{CreationSource, ThreadStatus, ThreadSummary, now_ms};
use s1_protocol::task::CompletionDelivery;
use s1_protocol::workstream::weight::{Weight, WorkPick};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::status::Status;
use super::tasks::RUNNING_TASK_NEXT;
use super::text::output_request_problem;
use super::{Context, active_run, delegated_from};
use crate::engine::Engine;
use crate::mcp::args::{Prompt, RequestKey, thread_wait_timeout};
use crate::mcp::delegation::{self, Raised};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::mcp::wake::WAKE_CLIENT_PREFIX;
use crate::store::background::maintenance_command;
use crate::store::{NewMessage, Placement, RunRow, Store};
use crate::workstream::weight::{self, Raise, Table};

const REJECTION_MAX_CHARS: usize = 2_000;

fn command_id(cx: &Context<'_>, operation: &str, key: Option<&RequestKey>) -> String {
    let key = RequestKey::or_random(key);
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
    weight: Option<Weight>,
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
    #[serde(skip_serializing_if = "Option::is_none", default)]
    read: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    work: Option<WorkPick>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    weight_note: Option<String>,
}

enum Dispatch {
    Start,
    Queue,
    Steer(TurnId),
    Restart,
}

struct SendPlan {
    mode: SendMode,
    supports_steer: bool,
    carries_request: bool,
    own_turn: bool,
}

pub async fn send(cx: &Context<'_>, args: SendArgs) -> ToolResult<SendResult> {
    ensure_local(args.environment_id.as_deref())?;
    let (caller, target) = cx.authorize(
        &args.thread_id,
        &format!("Thread {} was not found.", args.thread_id),
    )?;
    ensure_sendable(&caller, &target)?;
    keep_to_the_list(cx.store(), &caller, &target)?;
    let command = command_id(cx, "thread-send", args.client_request_id.as_ref());
    let _request = cx.engine.reserve_request(&command).await;
    if let Some(stored) = cx.replay(&command)? {
        return Ok(stored);
    }
    let output_schema = args.output_schema.map(Value::Object);
    check_sendable(&target, &args.message, output_schema.as_ref())?;
    let raise = match args.weight {
        Some(weight) => raise(cx, &caller, &target, weight)?,
        None => Raising::default(),
    };
    let transition = match &raise.to {
        Some(raised) => {
            let to = raised.choice.selection.clone();
            let mut transition = cx.engine.prepare_selection(&target, to)?;
            transition.automatic = true;
            Some(transition)
        }
        None => None,
    };
    let carries_request = args.fresh_context || output_schema.is_some() || transition.is_some();
    let plan = SendPlan {
        mode: effective_mode(args.mode, carries_request),
        supports_steer: cx
            .engine
            .launcher()
            .capabilities(&target.agent_id)
            .is_some_and(|caps| caps.steer),
        carries_request,
        own_turn: maintenance_command(args.message.as_str()),
    };
    let dispatch = plan_dispatch(cx, &caller, &target, &plan)?;
    let message = NewMessage {
        transition,
        dispatch: None,
        text: args.message.as_str().to_owned(),
        delegated_from: Some(delegated_from(&caller)),
        moved_from: None,
        fresh_context: args.fresh_context,
        output_schema,
        own_turn: matches!(dispatch, Dispatch::Queue | Dispatch::Restart),
        show_pending: false,
        attachments: Vec::new(),
        context: None,
        placement: if matches!(dispatch, Dispatch::Restart) {
            Placement::Front
        } else {
            Placement::Back
        },
    };
    let (accepted, entry) = cx
        .engine
        .enqueue_for_delivery(
            &target.thread_id,
            &ClientMsgId::from_raw(format!("s1-send:{command}")),
            message,
        )
        .await?;
    let dispatch = if accepted.queued && matches!(dispatch, Dispatch::Start) {
        Dispatch::Queue
    } else {
        dispatch
    };
    let queued_run = entry.as_ref().map(|entry| entry.turn_id.clone());
    let (run_id, status, delivery) = deliver(cx, &target, &dispatch, queued_run);
    cx.engine.wake(&target.thread_id);
    let task_id = match (&dispatch, entry.as_ref()) {
        (Dispatch::Steer(_), _) | (_, None) => None,
        (_, Some(_)) if caller.thread_id == target.thread_id => None,
        (_, Some(entry)) => delegation::follow_up(cx.engine, &target, entry, raise.to.as_ref())?,
    };
    let result = SendResult {
        thread_id: target.thread_id.clone(),
        link: thread_link(&target.thread_id, Some(&target.title)),
        message_id: accepted.item_id,
        run_id,
        task_id,
        status,
        read: (delivery == Delivery::Steered).then_some(false),
        work: raise.to.map(|raised| raised.choice.work),
        weight_note: raise.note.map(str::to_owned),
        delivery,
    };
    cx.remember(&command, &result)?;
    Ok(result)
}

#[derive(Default)]
struct Raising {
    to: Option<Raised>,
    note: Option<&'static str>,
}

fn raise(
    cx: &Context<'_>,
    project: &ThreadSummary,
    chat: &ThreadSummary,
    weight: Weight,
) -> ToolResult<Raising> {
    if project.workstream.is_none() || chat.parent_thread_id.as_ref() != Some(&project.thread_id) {
        return Err(ToolError::invalid(
            "`weight` works only for a chat this Project sent out. Send again without it.",
        ));
    }
    if chat.cloud.is_some() {
        let note = Some("Sent. A cloud chat keeps its model.");
        return Ok(Raising { to: None, note });
    }
    let store = cx.store();
    let current = store
        .queued(&chat.thread_id)?
        .into_iter()
        .rev()
        .find_map(|entry| Some(entry.transition?.handoff.to))
        .unwrap_or_else(|| chat.into());
    let given = match store.task_for_child(&chat.thread_id)? {
        Some(last) => weight::given(cx.engine, &last, &current)?,
        None => None,
    };
    let keeps_model = store.fallback(&chat.thread_id)?.is_some();
    let agents = cx.engine.agents();
    let table = Table {
        engine: cx.engine,
        agents: &agents,
        project,
    };
    Ok(match table.raise(&current, given, keeps_model, weight) {
        Raise::To(choice) => Raising {
            to: Some(Raised {
                options: table.options(&choice.selection),
                choice,
            }),
            note: None,
        },
        Raise::AlreadyThere => Raising {
            to: None,
            note: Some(
                "Sent. The chat already works at this weight or above, so nothing was raised.",
            ),
        },
        Raise::AtTheTop => Raising {
            to: None,
            note: Some("Sent. There is no step above: same model, same effort."),
        },
    })
}

pub fn is_provider_subagent(thread: &ThreadSummary) -> bool {
    thread.parent_thread_id.is_some() && thread.creation_source == CreationSource::Provider
}

pub fn ensure_sendable(caller: &ThreadSummary, target: &ThreadSummary) -> ToolResult<()> {
    if !is_provider_subagent(target) {
        return Ok(());
    }
    Err(read_only_subagent_send(
        &caller.thread_id,
        &target.thread_id,
        target.parent_thread_id.as_ref(),
    ))
}

fn keep_to_the_list(
    store: &Store,
    caller: &ThreadSummary,
    target: &ThreadSummary,
) -> ToolResult<()> {
    if caller.workstream.is_none() {
        return Ok(());
    }
    let Some(run) = store.run_of_chat(&target.thread_id)? else {
        return Ok(());
    };
    Err(ToolError::new(
        FailureCode::ThreadNotSendable,
        format!(
            "Nothing was sent: this chat works on task {}. Put what has to change on its page with project_tasks, action write, and the chat is told at once.",
            run.task_id
        ),
    ))
}

pub fn read_only_subagent_send(
    caller: &ThreadId,
    target: &ThreadId,
    parent: Option<&ThreadId>,
) -> ToolError {
    let next = match parent {
        Some(parent) if parent == caller => {
            " It is your own subagent: use your provider's subagent tool if it can still reach it."
                .to_owned()
        }
        Some(parent) => format!(" To change its work, message its parent thread {parent}."),
        None => String::new(),
    };
    ToolError::new(
        FailureCode::ThreadNotSendable,
        format!(
            "Nothing was sent: thread {target} is a subagent its provider runs, so it is read-only. Do not send to it again. s1_thread_read shows its work.{next}"
        ),
    )
}

pub fn live_question_ids(store: &Store, thread: &ThreadId) -> ToolResult<Vec<RequestId>> {
    let Some(run) = active_run(store, thread)? else {
        return Ok(Vec::new());
    };
    Ok(store.open_question_ids(thread, &run.turn_id)?)
}

pub fn question_blocks_send(thread: &ThreadId, requests: &[RequestId]) -> ToolError {
    let ids: Vec<&str> = requests.iter().map(RequestId::as_str).collect();
    ToolError::new(
        FailureCode::ThreadNotSendable,
        format!(
            "Nothing was sent: thread {thread} is waiting on a question, and a message cannot reach it. Read the question with s1_pending_request action read, threadId {thread}, and requestId {}. Answer it with action respond only when the answer follows from the user's instructions; otherwise ask the user. Never guess an answer.",
            ids.join(" or ")
        ),
    )
}

fn check_sendable(
    target: &ThreadSummary,
    message: &str,
    output_schema: Option<&Value>,
) -> ToolResult<()> {
    if let Some(problem) = output_schema.and_then(|schema| output_request_problem(schema, message))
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
    Ok(())
}

fn effective_mode(mode: SendMode, carries_request: bool) -> SendMode {
    match mode {
        SendMode::Steer | SendMode::Restart if carries_request => SendMode::Queue,
        mode @ (SendMode::Auto | SendMode::Queue | SendMode::Steer | SendMode::Restart) => mode,
    }
}

fn plan_dispatch(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    target: &ThreadSummary,
    plan: &SendPlan,
) -> ToolResult<Dispatch> {
    let mode = plan.mode;
    if mode == SendMode::Steer && !plan.supports_steer {
        return Err(ToolError::new(
            FailureCode::ThreadNotSendable,
            "The selected provider cannot steer a running turn.",
        ));
    }
    let active = active_run(cx.store(), &target.thread_id)?;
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
    let joins = !plan.own_turn && cx.store().steerable_turn(&target.thread_id)?.is_some();
    let auto_steers = plan.supports_steer && !plan.carries_request && !sender_queued && joins;
    let questions = live_question_ids(cx.store(), &target.thread_id)?;
    if !questions.is_empty() && (mode == SendMode::Steer || (mode == SendMode::Auto && auto_steers))
    {
        return Err(question_blocks_send(&target.thread_id, &questions));
    }
    Ok(match (mode, steerable) {
        (SendMode::Steer, Some(run)) if joins => Dispatch::Steer(run),
        (SendMode::Restart, Some(_)) => Dispatch::Restart,
        (SendMode::Auto, Some(run)) if auto_steers => Dispatch::Steer(run),
        _ if active.is_some() || !queued.is_empty() => Dispatch::Queue,
        _ => Dispatch::Start,
    })
}

fn deliver(
    cx: &Context<'_>,
    target: &ThreadSummary,
    dispatch: &Dispatch,
    queued_run: Option<TurnId>,
) -> (TurnId, Status, Delivery) {
    match dispatch {
        Dispatch::Steer(run) => {
            if let Some(queued) = &queued_run {
                cx.engine.steer_queued(&target.thread_id, queued, run);
            }
            (run.clone(), Status::Running, Delivery::Steered)
        }
        Dispatch::Restart => {
            cx.engine.interrupt(&target.thread_id);
            (
                queued_run.unwrap_or_default(),
                Status::Queued,
                Delivery::Restarted,
            )
        }
        Dispatch::Queue => (
            queued_run.unwrap_or_default(),
            Status::Queued,
            Delivery::Queued,
        ),
        Dispatch::Start => (
            queued_run.unwrap_or_default(),
            Status::Starting,
            Delivery::Started,
        ),
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_question_request_ids: Option<Vec<RequestId>>,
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
        let working = !queued.is_empty() || runs.iter().any(RunRow::is_active);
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

const LAUNCH_NOTICE_WAIT: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

pub fn notify_when_launch_ends(
    engine: std::sync::Arc<Engine>,
    caller: ThreadId,
    launched: ThreadSummary,
    run: TurnId,
) {
    tokio::spawn(async move {
        if let Err(error) = launch_notice(&engine, &caller, &launched, &run).await {
            tracing::warn!(thread = %caller, launched = %launched.thread_id, %error, "launch completion notice failed");
        }
    });
}

async fn launch_notice(
    engine: &Engine,
    caller: &ThreadId,
    launched: &ThreadSummary,
    run: &TurnId,
) -> ToolResult<()> {
    let args = WaitArgs {
        environment_id: None,
        thread_id: launched.thread_id.clone(),
        run_id: Some(run.clone()),
        timeout_ms: None,
        until_delegated_work_settled: true,
        until_output: false,
    };
    let deadline = tokio::time::Instant::now() + LAUNCH_NOTICE_WAIT;
    let Some(observed) = engine
        .notices()
        .settle(deadline, || {
            let observed = observe(engine, &launched.thread_id, Some(run), &args)?;
            Ok::<_, ToolError>(observed.settled.then_some(observed))
        })
        .await?
    else {
        return Ok(());
    };
    let status = observed
        .result_run
        .map_or(observed.status, |result| result.status);
    let (_, _reservation) = engine.reserve_thread(caller).await?;
    let thread = engine.store().thread(caller)?;
    if thread.archived || thread.worktree_removed {
        return Ok(());
    }
    let text = format!(
        "The thread you launched, {}, ended: {status}. Read it with s1_thread_read threadId {}.",
        thread_link(&launched.thread_id, Some(&launched.title)),
        launched.thread_id
    );
    engine.store().enqueue_message(
        caller,
        &ClientMsgId::from_raw(format!(
            "{WAKE_CLIENT_PREFIX}launch:{}:{run}",
            launched.thread_id
        )),
        &text,
        now_ms(),
    )?;
    engine.wake(caller);
    engine.notices().status_changed();
    Ok(())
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
    let timeout = thread_wait_timeout(args.timeout_ms).map_err(ToolError::invalid)?;
    let deadline = tokio::time::Instant::now() + timeout;
    let mut selected: Option<Option<TurnId>> = None;
    let settled = cx
        .engine
        .notices()
        .settle(deadline, || {
            let run = selected
                .as_ref()
                .map_or(args.run_id.as_ref(), Option::as_ref);
            let observed = observe(cx.engine, &target.thread_id, run, &args)?;
            selected.get_or_insert_with(|| observed.run_id.clone());
            let questions_changed = if let Some(known) = &cx.known_questions {
                live_question_ids(cx.store(), &target.thread_id)?.as_slice() != known
            } else {
                false
            };
            Ok::<_, ToolError>((observed.settled || questions_changed).then_some(observed))
        })
        .await?;
    let observed = match settled {
        Some(observed) => observed,
        None => observe(
            cx.engine,
            &target.thread_id,
            selected.flatten().as_ref(),
            &args,
        )?,
    };
    let timed_out = !observed.settled;
    let next =
        (timed_out && observed.status != Status::Waiting && wakes_caller(cx, &target.thread_id)?)
            .then_some(RUNNING_TASK_NEXT);
    let pending_question_request_ids = cx
        .known_questions
        .as_ref()
        .map(|_| live_question_ids(cx.store(), &target.thread_id))
        .transpose()?;
    Ok(WaitResult {
        pending_question_request_ids,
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
    let active = active_run(cx.store(), &target.thread_id)?;
    let requested = |run_id: Option<TurnId>| InterruptResult {
        thread_id: target.thread_id.clone(),
        status: InterruptStatus::Outcome(match run_id {
            Some(_) => InterruptOutcome::InterruptRequested,
            None => InterruptOutcome::NoActiveRun,
        }),
        run_id,
    };
    if active.is_some() && !cx.engine.can_stop(&target) {
        return Err(ToolError::new(
            FailureCode::ThreadNotInterruptible,
            format!(
                "Thread {} is a subagent whose provider cannot stop it on its own. Stop its parent thread instead.",
                target.thread_id
            ),
        ));
    }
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
    if !run.is_active() {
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
    let active = runs.last().filter(|run| run.is_active());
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
    use super::*;

    #[test]
    fn command_ids_are_percent_encoded() {
        assert_eq!(urlencoding("a b/c:d"), "a%20b%2Fc%3Ad");
    }

    #[test]
    fn statuses_serialize() {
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
