use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::event::{EnvEvent, StopReason};
use s1_protocol::ids::{ClientMsgId, ThreadId, TurnId};
use s1_protocol::item::{DelegatedFrom, ItemBody};
use s1_protocol::model::{AgentInfo, ThreadStatus, ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use super::registry::Scope;
use super::thread_link;
use super::tools::{Failure, driver_kind, effort_option_id};
use crate::engine::Engine;
use crate::store::{NewThread, TaskRow};

pub const RUNNING_TASK_NEXT: &str = "Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.";
const DEFAULT_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_WAIT_TIMEOUT: Duration = Duration::from_secs(45);
const DELEGATED_RESULT_INLINE_BYTES: usize = 16_000;
pub const WAKE_CLIENT_PREFIX: &str = "s1-wake:";

type Outcome = Result<Value, Failure>;

pub enum Notice {
    TurnEnded {
        thread: ThreadId,
        turn: TurnId,
        stop: StopReason,
    },
    StatusChanged {
        thread: ThreadId,
    },
}

#[derive(Default)]
pub struct Notices {
    tx: Mutex<Option<mpsc::UnboundedSender<Notice>>>,
    waiters: Mutex<HashMap<ThreadId, Arc<Notify>>>,
}

impl Notices {
    fn send(&self, notice: Notice) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(notice);
        }
    }

    pub fn turn_ended(&self, thread: &ThreadId, turn: &TurnId, stop: StopReason) {
        self.send(Notice::TurnEnded {
            thread: thread.clone(),
            turn: turn.clone(),
            stop,
        });
    }

    pub fn status_changed(&self, thread: &ThreadId) {
        self.send(Notice::StatusChanged {
            thread: thread.clone(),
        });
    }

    fn waiter(&self, thread: &ThreadId) -> Arc<Notify> {
        self.waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(thread.clone())
            .or_insert_with(|| Arc::new(Notify::new()))
            .clone()
    }

    fn notify(&self, thread: &ThreadId) {
        if let Some(waiter) = self
            .waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(thread)
        {
            waiter.notify_waiters();
        }
    }
}

pub fn start(engine: Arc<Engine>) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    *engine
        .notices()
        .tx
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(tx);
    tokio::spawn(async move {
        deliver_pending(&engine);
        while let Some(notice) = rx.recv().await {
            match notice {
                Notice::TurnEnded { thread, turn, stop } => {
                    on_turn_ended(&engine, &thread, &turn, stop)
                }
                Notice::StatusChanged { thread } => engine.notices().notify(&thread),
            }
        }
    });
}

fn is_terminal(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled" | "interrupted")
}

fn failure(code: &'static str, message: impl Into<String>) -> Failure {
    Failure::new(code, message)
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn decoded(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::String(text) => serde_json::from_str(text).ok(),
        other => Some(other.clone()),
    }
}

fn option_pairs(options: &Value) -> Vec<(String, Value)> {
    match options {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                Some((
                    item.get("id")?.as_str()?.to_owned(),
                    item.get("value")?.clone(),
                ))
            })
            .collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

fn options_array(pairs: &[(String, Value)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(id, value)| json!({ "id": id, "value": value }))
            .collect(),
    )
}

fn first_line_title(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut title: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        title.push('…');
    }
    title
}

fn task_prompt(task: &str, role: Option<&str>) -> String {
    match role {
        None | Some("general") => task.to_owned(),
        Some(role) => format!("Act as the {role} sub-agent for this task.\n\n{task}"),
    }
}

fn resolve_agent<'a>(
    agents: &'a [AgentInfo],
    parent: &ThreadSummary,
    target: Option<&Value>,
) -> Result<&'a AgentInfo, Failure> {
    let instance = target.and_then(|t| str_arg(t, "providerInstanceId"));
    let driver = target.and_then(|t| str_arg(t, "driverKind"));
    let found = if let Some(id) = instance {
        agents.iter().find(|a| a.agent_id == id)
    } else if let Some(driver) = driver {
        agents
            .iter()
            .find(|a| driver_kind(a.kind.as_deref()) == driver || a.kind.as_deref() == Some(driver))
    } else {
        agents.iter().find(|a| a.agent_id == parent.agent_id)
    };
    let name = instance.or(driver).unwrap_or(parent.agent_id.as_str());
    let agent = found.ok_or_else(|| {
        failure(
            "provider_unavailable",
            format!("Provider {name} is not configured here. Call orchestrator_capabilities to see the providers."),
        )
    })?;
    let ready =
        agent.enabled && agent.available && agent.status.as_deref().is_none_or(|s| s == "ready");
    if !ready {
        return Err(failure(
            "provider_unavailable",
            format!(
                "{} is unavailable{}. Tell the user; do not run its CLI yourself.",
                agent.name,
                agent
                    .status
                    .as_deref()
                    .map(|s| format!(" ({s})"))
                    .unwrap_or_default()
            ),
        ));
    }
    Ok(agent)
}

fn resolve_model(
    engine: &Engine,
    agent: &AgentInfo,
    parent: &ThreadSummary,
    requested: Option<&str>,
) -> Result<Option<String>, Failure> {
    if let Some(model) = requested {
        let found = agent
            .models
            .iter()
            .find(|m| m.model_id.eq_ignore_ascii_case(model) || m.name.eq_ignore_ascii_case(model));
        return match found {
            Some(m) => Ok(Some(m.model_id.clone())),
            None if agent.models.is_empty() => Ok(Some(model.to_owned())),
            None => Err(failure(
                "model_unavailable",
                format!(
                    "Model {model} is not available for {}. Available: {}.",
                    agent.name,
                    agent
                        .models
                        .iter()
                        .filter(|m| !m.hidden)
                        .map(|m| m.model_id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )),
        };
    }
    if agent.agent_id == parent.agent_id {
        return Ok(parent.model_id.clone());
    }
    Ok(engine
        .settings()
        .agent_or_default(&agent.agent_id)
        .default_model)
}

fn resolve_runtime_mode(
    parent: PermissionMode,
    requested: Option<&str>,
) -> Result<PermissionMode, Failure> {
    match requested {
        None | Some("inherit") => Ok(parent),
        Some(value) => {
            let mode = PermissionMode::parse(value).ok_or_else(|| {
                failure("invalid_request", format!("Unknown runtime mode {value}."))
            })?;
            if mode > parent {
                return Err(failure(
                    "runtime_mode_escalation_denied",
                    format!(
                        "Child runtime mode {} is broader than parent mode {}.",
                        mode.as_str(),
                        parent.as_str()
                    ),
                ));
            }
            Ok(mode)
        }
    }
}

fn git(cwd: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn prepare_worktree(
    engine: &Engine,
    parent: &ThreadSummary,
    child: &ThreadId,
) -> Result<(String, String), Failure> {
    let project = engine
        .store()
        .project(&parent.project_id)
        .map_err(|e| failure("orchestration_error", e.to_string()))?;
    let root = PathBuf::from(&project.workspace_root);
    let parent_cwd = parent
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.clone());
    let base = git(&parent_cwd, &["rev-parse", "HEAD"]).map_err(|_| {
        failure(
            "invalid_request",
            "Unable to resolve the parent checkout commit.",
        )
    })?;
    let home = engine.home();
    let base_dir = if home.as_os_str().is_empty() {
        std::env::temp_dir().join("s1code-worktrees")
    } else {
        home.join("worktrees")
    };
    let path = base_dir.join(&project.name).join(child.as_str());
    let branch = format!("s1code/{}", child.as_str());
    git(
        &root,
        &[
            "worktree",
            "add",
            "-b",
            &branch,
            &path.display().to_string(),
            &base,
        ],
    )
    .map_err(|e| {
        failure(
            "orchestration_error",
            format!("Unable to prepare the child worktree: {e}"),
        )
    })?;
    Ok((path.display().to_string(), branch))
}

pub async fn delegate(engine: &Arc<Engine>, scope: &Scope, args: &Value) -> Outcome {
    let task = str_arg(args, "task")
        .ok_or_else(|| failure("invalid_request", "task is required."))?
        .to_owned();
    let target = decoded(args.get("target"));
    if target
        .as_ref()
        .and_then(|t| str_arg(t, "environmentId"))
        .is_some()
    {
        return Err(failure(
            "invalid_request",
            "Linked environments are not enabled here; say to enable Settings → Labs → Linked environments.",
        ));
    }
    let parent = engine
        .store()
        .thread(&scope.thread_id)
        .map_err(|_| failure("thread_not_found", "This thread no longer exists."))?;
    if let Some(project) = target.as_ref().and_then(|t| str_arg(t, "projectId"))
        && project != parent.project_id.as_str()
    {
        return Err(failure(
            "invalid_request",
            "A local task runs in this thread's project. Omit target.projectId, or pass target.environmentId to run it in that environment's project.",
        ));
    }
    let parent_run = engine
        .store()
        .runs(&parent.thread_id)
        .ok()
        .and_then(|runs| runs.into_iter().last())
        .filter(|run| run.ended_at.is_none());
    let Some(parent_run) = parent_run else {
        return Err(failure(
            "parent_not_active",
            "Delegated tasks require an active run owned by this MCP provider session.",
        ));
    };
    let client_request_id = str_arg(args, "clientRequestId").map(str::to_owned);
    if let Some(key) = client_request_id.as_deref()
        && let Some(existing) = engine
            .store()
            .tasks_for_parent(&parent.thread_id)
            .unwrap_or_default()
            .into_iter()
            .find(|t| t.client_request_id.as_deref() == Some(key))
    {
        return Ok(read_task(engine, &existing, false, false));
    }
    let agents = engine.agent_infos();
    let agent = resolve_agent(&agents, &parent, target.as_ref())?;
    let model = resolve_model(
        engine,
        agent,
        &parent,
        target.as_ref().and_then(|t| str_arg(t, "model")),
    )?;
    let effort_id = effort_option_id(agent.kind.as_deref());
    let explicit_options = target
        .as_ref()
        .and_then(|t| t.get("options"))
        .and_then(|o| decoded(Some(o)));
    let mut options: Vec<(String, Value)> = match &explicit_options {
        Some(options) => option_pairs(options),
        None if agent.agent_id == parent.agent_id => parent
            .effort
            .iter()
            .map(|e| (effort_id.to_owned(), json!(e)))
            .collect(),
        None => Vec::new(),
    };
    options.retain(|(_, v)| !v.is_null());
    let effort = options
        .iter()
        .find(|(id, _)| id == "effort" || id == "reasoningEffort")
        .and_then(|(_, v)| v.as_str())
        .map(str::to_owned);
    let runtime_mode = resolve_runtime_mode(parent.permission_mode, str_arg(args, "runtimeMode"))?;
    match str_arg(args, "interactionMode") {
        None | Some("inherit") | Some("default") => {}
        Some("plan") => {
            return Err(failure(
                "interaction_mode_escalation_denied",
                "Plan interaction mode is not available in this environment yet. Omit interactionMode.",
            ));
        }
        Some(other) => {
            return Err(failure(
                "invalid_request",
                format!("Unknown interaction mode {other}."),
            ));
        }
    }
    let isolation = match str_arg(args, "isolation") {
        None | Some("shared") => "shared",
        Some("worktree") => "worktree",
        Some(other) => {
            return Err(failure(
                "invalid_request",
                format!("Unknown isolation {other}."),
            ));
        }
    };
    let mode = match str_arg(args, "mode") {
        None | Some("async") => "async",
        Some("wait") => "wait",
        Some(other) => return Err(failure("invalid_request", format!("Unknown mode {other}."))),
    };
    let role = str_arg(args, "role").map(str::to_owned);
    let title = str_arg(args, "title")
        .map(first_line_title)
        .unwrap_or_else(|| first_line_title(&task));
    let at = now_ms();
    let child = engine
        .store()
        .create_thread(
            NewThread {
                project_id: parent.project_id.clone(),
                parent_thread_id: Some(parent.thread_id.clone()),
                title: title.clone(),
                agent_id: agent.agent_id.clone(),
                model_id: model.clone(),
                effort: effort.clone(),
                permission_mode: runtime_mode,
                orchestration_enabled: false,
            },
            at,
        )
        .map_err(|e| {
            failure(
                "orchestration_error",
                format!("Unable to create delegated task: {e}"),
            )
        })?;
    let child = if isolation == "worktree" {
        match prepare_worktree(engine, &parent, &child.thread_id) {
            Ok((path, branch)) => engine
                .store()
                .set_worktree(&child.thread_id, &path, Some(&branch))
                .unwrap_or(child),
            Err(err) => {
                let _ = engine.store().delete_thread(&child.thread_id);
                return Err(err);
            }
        }
    } else {
        child
    };
    engine.hub().publish_env(&EnvEvent::ThreadUpserted {
        thread: child.clone(),
    });
    let row = TaskRow {
        task_id: format!(
            "tsk_{}",
            child.thread_id.as_str().trim_start_matches("thr_")
        ),
        parent_thread_id: parent.thread_id.clone(),
        parent_run_id: Some(parent_run.turn_id.to_string()),
        child_thread_id: Some(child.thread_id.clone()),
        title: Some(title),
        task: task.clone(),
        role: role.clone(),
        isolation: isolation.into(),
        mode: mode.into(),
        provider_instance_id: agent.agent_id.clone(),
        model: model.clone(),
        options: options_array(&options),
        runtime_mode: runtime_mode.as_str().into(),
        interaction_mode: "default".into(),
        status: "starting".into(),
        completion_wake: if mode == "wait" {
            "settled_only"
        } else {
            "always"
        }
        .into(),
        completion_delivery: "none".into(),
        summary: None,
        client_request_id,
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    engine.store().insert_task(&row).map_err(|e| {
        failure(
            "orchestration_error",
            format!("Unable to create delegated task: {e}"),
        )
    })?;
    let prompt = task_prompt(&task, role.as_deref());
    engine
        .store()
        .enqueue_message_from(
            &child.thread_id,
            &ClientMsgId::from_raw(format!("s1-task:{}", row.task_id)),
            &prompt,
            Some(DelegatedFrom {
                parent_thread_id: parent.thread_id.clone(),
                agent_id: parent.agent_id.clone(),
            }),
            at,
        )
        .map_err(|e| {
            failure(
                "orchestration_error",
                format!("Unable to start delegated task: {e}"),
            )
        })?;
    engine.wake(&child.thread_id);
    if mode == "wait" {
        let timeout = args
            .get("timeoutMs")
            .and_then(Value::as_f64)
            .map(|ms| Duration::from_millis(ms.max(1.0) as u64))
            .unwrap_or(DEFAULT_WAIT_TIMEOUT)
            .min(MAX_WAIT_TIMEOUT);
        return Ok(await_task(engine, &row.task_id, timeout).await);
    }
    Ok(read_task(engine, &row, false, false))
}

async fn await_task(engine: &Arc<Engine>, task_id: &str, timeout: Duration) -> Value {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let Ok(Some(task)) = engine.store().task(task_id) else {
            return json!({ "taskId": task_id });
        };
        let child = task.child_thread_id.clone();
        let waiting = child
            .as_ref()
            .and_then(|c| engine.store().thread(c).ok())
            .is_some_and(|t| t.status == ThreadStatus::WaitingApproval);
        if is_terminal(&task.status) || waiting {
            return read_task(engine, &task, false, is_terminal(&task.status));
        }
        let notified = child.as_ref().map(|c| engine.notices().waiter(c));
        let sleep = tokio::time::sleep_until(deadline);
        tokio::select! {
            _ = async { match &notified { Some(n) => n.notified().await, None => std::future::pending().await } } => {}
            _ = sleep => {
                let _ = engine.store().update_task(task_id, None, None, Some("always"), None, now_ms());
                let task = engine.store().task(task_id).ok().flatten().unwrap_or(task);
                if is_terminal(&task.status) {
                    deliver_wakes(engine, &task.parent_thread_id);
                }
                return read_task(engine, &task, true, false);
            }
        }
    }
}

fn child_result(engine: &Engine, child: &ThreadId) -> (Option<String>, Option<TurnId>) {
    let runs = engine.store().runs(child).unwrap_or_default();
    let Some(last) = runs.iter().rev().find(|r| r.ended_at.is_some()) else {
        return (None, None);
    };
    let text = engine
        .store()
        .timeline(child)
        .unwrap_or_default()
        .into_iter()
        .rev()
        .find_map(|item| match item.body {
            ItemBody::AgentMsg { text } if item.turn_id == last.turn_id => Some(text),
            _ => None,
        });
    (text, Some(last.turn_id.clone()))
}

fn live_status(engine: &Engine, task: &TaskRow) -> String {
    if is_terminal(&task.status) {
        return task.status.clone();
    }
    let Some(child) = task
        .child_thread_id
        .as_ref()
        .and_then(|c| engine.store().thread(c).ok())
    else {
        return task.status.clone();
    };
    match child.status {
        ThreadStatus::WaitingApproval => "waiting".into(),
        ThreadStatus::Running => "running".into(),
        _ => task.status.clone(),
    }
}

pub fn read_task(
    engine: &Engine,
    task: &TaskRow,
    wait_timed_out: bool,
    mark_delivered: bool,
) -> Value {
    let status = live_status(engine, task);
    let terminal = is_terminal(&status);
    let child = task.child_thread_id.clone();
    let has_pending_child_runs = child.as_ref().is_some_and(|c| {
        engine
            .store()
            .tasks_for_parent(c)
            .unwrap_or_default()
            .iter()
            .any(|t| !is_terminal(&t.status))
    });
    let runs = child
        .as_ref()
        .map(|c| engine.store().runs(c).unwrap_or_default())
        .unwrap_or_default();
    let child_run_id = runs.last().map(|r| r.turn_id.to_string());
    let latest_terminal = runs.iter().rev().find(|r| r.ended_at.is_some());
    let pending_approval = child.as_ref().and_then(|c| {
        engine
            .store()
            .pending_permissions()
            .ok()?
            .into_iter()
            .find(|p| p.thread_id == *c)
            .map(|p| {
                json!({
                    "requestId": p.request_id,
                    "kind": p.action.as_str(),
                    "runId": child_run_id,
                })
            })
    });
    let work_state = if !terminal {
        "working"
    } else if has_pending_child_runs {
        "waiting_for_children"
    } else {
        "result_available"
    };
    let summary = if terminal { task.summary.clone() } else { None };
    if terminal && (mark_delivered || summary.is_some()) && task.completion_delivery != "delivered"
    {
        let _ = engine.store().update_task(
            &task.task_id,
            None,
            None,
            None,
            Some("delivered"),
            now_ms(),
        );
    }
    let mut result = json!({
        "taskId": task.task_id,
        "childThreadId": child,
        "link": child.as_ref().map(|c| thread_link(c.as_str())),
        "childRunId": child_run_id,
        "childNodeId": task.task_id,
        "status": status,
        "workState": work_state,
        "hasPendingChildRuns": has_pending_child_runs,
        "latestTerminalRunId": latest_terminal.map(|r| r.turn_id.to_string()),
        "latestTerminalStatus": if terminal { json!(status) } else { Value::Null },
        "latestTerminalSummary": summary,
        "latestTerminalResultContextTransferId": Value::Null,
        "providerInstanceId": task.provider_instance_id,
        "model": task.model,
        "executedModel": Value::Null,
        "options": task.options,
        "summary": summary,
        "resultContextTransferId": Value::Null,
        "hasPendingQuestion": false,
        "pendingApproval": pending_approval,
        "waitTimedOut": wait_timed_out,
    });
    if !terminal && task.completion_wake == "always" {
        result["next"] = json!(RUNNING_TASK_NEXT);
    }
    result
}

fn own_task(engine: &Engine, scope: &Scope, args: &Value) -> Result<TaskRow, Failure> {
    let task_id =
        str_arg(args, "taskId").ok_or_else(|| failure("invalid_request", "taskId is required."))?;
    engine
        .store()
        .task(task_id)
        .ok()
        .flatten()
        .filter(|t| t.parent_thread_id == scope.thread_id)
        .ok_or_else(|| {
            failure(
                "task_not_found",
                format!("Task {task_id} was not started by this thread."),
            )
        })
}

pub fn task_status(engine: &Arc<Engine>, scope: &Scope, args: &Value) -> Outcome {
    let task = own_task(engine, scope, args)?;
    Ok(read_task(engine, &task, false, true))
}

fn cancel_task(engine: &Engine, task: &TaskRow) {
    if let Some(child) = task.child_thread_id.as_ref() {
        let _ = engine.store().clear_queue(child);
        engine.interrupt(child);
        cancel_children(engine, child);
        let idle = engine
            .store()
            .thread(child)
            .map(|t| !t.status.is_busy())
            .unwrap_or(true);
        if idle && !is_terminal(&task.status) {
            let _ = engine.store().update_task(
                &task.task_id,
                Some("cancelled"),
                None,
                None,
                Some("delivered"),
                now_ms(),
            );
        }
    }
}

pub fn cancel_children(engine: &Engine, parent: &ThreadId) {
    for task in engine.store().tasks_for_parent(parent).unwrap_or_default() {
        if !is_terminal(&task.status) {
            cancel_task(engine, &task);
        }
    }
}

pub fn task_cancel(engine: &Arc<Engine>, scope: &Scope, args: &Value) -> Outcome {
    let task = own_task(engine, scope, args)?;
    if is_terminal(&task.status) {
        return Ok(json!({ "taskId": task.task_id, "status": task.status }));
    }
    cancel_task(engine, &task);
    let status = engine
        .store()
        .task(&task.task_id)
        .ok()
        .flatten()
        .map(|t| t.status)
        .filter(|s| is_terminal(s))
        .unwrap_or_else(|| "cancel_requested".into());
    Ok(json!({ "taskId": task.task_id, "status": status }))
}

fn on_turn_ended(engine: &Arc<Engine>, thread: &ThreadId, _turn: &TurnId, stop: StopReason) {
    engine.notices().notify(thread);
    let Some(task) = engine.store().task_for_child(thread).ok().flatten() else {
        return;
    };
    if is_terminal(&task.status) {
        return;
    }
    if engine.store().queue_len(thread).unwrap_or(0) > 0 {
        return;
    }
    let status = match stop {
        StopReason::Cancelled => "cancelled",
        StopReason::Failed => "failed",
        _ => "completed",
    };
    let (text, _) = child_result(engine, thread);
    let _ = engine.store().update_task(
        &task.task_id,
        Some(status),
        text.as_deref(),
        None,
        Some("pending"),
        now_ms(),
    );
    engine.notices().notify(thread);
    let wakes = engine
        .store()
        .task(&task.task_id)
        .ok()
        .flatten()
        .is_some_and(|t| t.completion_wake == "always");
    if wakes {
        deliver_wakes(engine, &task.parent_thread_id);
    }
}

fn wake_detail(tasks: &[TaskRow]) -> String {
    let mut remaining = DELEGATED_RESULT_INLINE_BYTES;
    tasks
        .iter()
        .map(|task| {
            let title = task
                .title
                .as_deref()
                .map(|t| format!(" ({t})"))
                .unwrap_or_default();
            let thread = task
                .child_thread_id
                .as_ref()
                .map(|c| format!(" in child thread {c}"))
                .unwrap_or_default();
            let label = format!(
                "Delegated task {}{title}{thread} [{}]",
                task.task_id, task.status
            );
            if let Some(result) = task.summary.as_deref() {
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

pub fn deliver_wakes(engine: &Engine, parent: &ThreadId) {
    let pending: Vec<TaskRow> = engine
        .store()
        .tasks_for_parent(parent)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| {
            is_terminal(&t.status)
                && t.completion_delivery == "pending"
                && t.completion_wake == "always"
        })
        .collect();
    if pending.is_empty() {
        return;
    }
    let text = wake_detail(&pending);
    let key = format!(
        "{WAKE_CLIENT_PREFIX}{}",
        pending
            .iter()
            .map(|t| t.task_id.as_str())
            .collect::<Vec<_>>()
            .join(",")
    );
    if engine
        .store()
        .enqueue_message(parent, &ClientMsgId::from_raw(key), &text, now_ms())
        .is_err()
    {
        return;
    }
    for task in &pending {
        let _ = engine.store().update_task(
            &task.task_id,
            None,
            None,
            None,
            Some("delivered"),
            now_ms(),
        );
    }
    engine.wake(parent);
}

fn deliver_pending(engine: &Engine) {
    let mut parents: Vec<ThreadId> = Vec::new();
    for thread in engine.store().threads().unwrap_or_default() {
        for task in engine
            .store()
            .tasks_for_parent(&thread.thread_id)
            .unwrap_or_default()
        {
            if is_terminal(&task.status)
                && task.completion_delivery == "pending"
                && !parents.contains(&task.parent_thread_id)
            {
                parents.push(task.parent_thread_id.clone());
            }
        }
    }
    for parent in parents {
        deliver_wakes(engine, &parent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, status: &str, summary: Option<&str>) -> TaskRow {
        TaskRow {
            task_id: id.into(),
            parent_thread_id: ThreadId::from_raw("thr_p"),
            parent_run_id: None,
            child_thread_id: Some(ThreadId::from_raw(format!("thr_{id}"))),
            title: Some("Review auth".into()),
            task: "t".into(),
            role: None,
            isolation: "shared".into(),
            mode: "async".into(),
            provider_instance_id: "codex".into(),
            model: None,
            options: json!([]),
            runtime_mode: "full-access".into(),
            interaction_mode: "default".into(),
            status: status.into(),
            completion_wake: "always".into(),
            completion_delivery: "pending".into(),
            summary: summary.map(str::to_owned),
            client_request_id: None,
            created_at: 0,
            updated_at: 0,
            completed_at: None,
        }
    }

    #[test]
    fn wake_detail_matches_t3_and_respects_the_inline_budget() {
        let big = "x".repeat(DELEGATED_RESULT_INLINE_BYTES);
        let text = wake_detail(&[
            task("a", "completed", Some("All good")),
            task("b", "failed", Some(&big)),
        ]);
        assert_eq!(
            text,
            "Delegated task a (Review auth) in child thread thr_a [completed]:\nAll good\n\nDelegated task b (Review auth) in child thread thr_b [failed]. Use task_status with taskId b to read the result."
        );
    }

    #[test]
    fn runtime_mode_never_widens() {
        use PermissionMode::*;
        assert_eq!(resolve_runtime_mode(Auto, None).unwrap(), Auto);
        assert_eq!(
            resolve_runtime_mode(FullAccess, Some("approval-required")).unwrap(),
            ApprovalRequired
        );
        assert_eq!(
            resolve_runtime_mode(AutoAcceptEdits, Some("full-access"))
                .unwrap_err()
                .code,
            "runtime_mode_escalation_denied"
        );
    }

    #[test]
    fn titles_and_prompts_follow_t3() {
        assert_eq!(
            first_line_title("\n  Review the auth flow\nmore"),
            "Review the auth flow"
        );
        assert_eq!(
            task_prompt("Do it", Some("review")),
            "Act as the review sub-agent for this task.\n\nDo it"
        );
        assert_eq!(task_prompt("Do it", Some("general")), "Do it");
        assert_eq!(
            option_pairs(&json!({"effort": "high"})),
            vec![("effort".to_owned(), json!("high"))]
        );
        assert_eq!(
            option_pairs(&json!([{"id": "reasoningEffort", "value": "low"}])),
            vec![("reasoningEffort".to_owned(), json!("low"))]
        );
    }
}
