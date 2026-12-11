use std::str::FromStr;

use s1_protocol::ids::{ProjectId, ScheduledRunId, ScheduledTaskId, ThreadId, TurnId};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::permission::PermissionMode;
use s1_protocol::schedule::{
    MIN_INTERVAL_MS, ScheduleDeleteParams, ScheduleListParams, ScheduleRunNowParams,
    ScheduleUpsertParams, ScheduledRunStatus, ScheduledTaskRunSummary, ScheduledTaskSummary,
    TaskSchedule,
};
use s1_protocol::task::InteractionMode;
use s1_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Context;
use super::text::{first_line_title, truncate_utf16};
use crate::mcp::args::RequestKey;
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::mcp::time::IsoTime;
use crate::scheduler::math::parse_time_of_day;

const MAX_DERIVED_TITLE_UTF16: usize = 80;
const KEEP_DERIVED_TITLE_UTF16: usize = 77;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ScheduleInput {
    Interval {
        #[serde(rename = "everyMs")]
        every_ms: Option<u64>,
    },
    FixedTime {
        #[serde(rename = "timeOfDay")]
        time_of_day: Option<String>,
        weekdays: Option<Vec<u8>>,
    },
    Once {
        #[serde(rename = "runAt")]
        run_at: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTaskArgs {
    environment_id: Option<String>,
    project_id: Option<ProjectId>,
    prompt: Option<String>,
    schedule: Option<ScheduleInput>,
    title: Option<String>,
    enabled: Option<bool>,
    bind_to_current_thread: Option<bool>,
    fresh_session: Option<bool>,
    client_request_id: Option<RequestKey>,
    scheduled_task_id: Option<ScheduledTaskId>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    environment_id: Option<String>,
    project_id: Option<ProjectId>,
    scheduled_task_id: Option<ScheduledTaskId>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteArgs {
    environment_id: Option<String>,
    scheduled_task_id: ScheduledTaskId,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunNowArgs {
    environment_id: Option<String>,
    task_id: ScheduledTaskId,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleView {
    Interval {
        #[serde(rename = "everyMs")]
        every_ms: u64,
    },
    FixedTime {
        #[serde(rename = "timeOfDay")]
        time_of_day: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<u8>,
    },
    Once {
        #[serde(rename = "runAt")]
        run_at: IsoTime,
    },
}

impl From<TaskSchedule> for ScheduleView {
    fn from(schedule: TaskSchedule) -> Self {
        match schedule {
            TaskSchedule::Interval { every_ms } => Self::Interval { every_ms },
            TaskSchedule::FixedTime {
                time_of_day,
                weekdays,
            } => Self::FixedTime {
                time_of_day,
                weekdays,
            },
            TaskSchedule::Once { run_at } => Self::Once {
                run_at: IsoTime(run_at),
            },
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTaskView {
    scheduled_task_id: ScheduledTaskId,
    project_id: ProjectId,
    thread_id: Option<ThreadId>,
    title: String,
    prompt: String,
    schedule: ScheduleView,
    timezone: String,
    enabled: bool,
    fresh_session: bool,
    next_run_at: Option<IsoTime>,
    last_run_at: Option<IsoTime>,
    last_status: Option<ScheduledRunStatus>,
    last_thread_id: Option<ThreadId>,
    last_error: Option<String>,
    created_at: IsoTime,
    updated_at: IsoTime,
}

impl From<ScheduledTaskSummary> for ScheduledTaskView {
    fn from(task: ScheduledTaskSummary) -> Self {
        Self {
            scheduled_task_id: task.task_id,
            project_id: task.project_id,
            thread_id: task.thread_id,
            title: task.title,
            prompt: task.prompt,
            schedule: task.schedule.into(),
            timezone: task.timezone,
            enabled: task.enabled,
            fresh_session: task.fresh_session,
            next_run_at: task.next_run_at.map(IsoTime),
            last_run_at: task.last_run_at.map(IsoTime),
            last_status: task.last_status,
            last_thread_id: task.last_thread_id,
            last_error: task.last_error,
            created_at: IsoTime(task.created_at),
            updated_at: IsoTime(task.updated_at),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTaskRunView {
    run_id: ScheduledRunId,
    scheduled_task_id: ScheduledTaskId,
    scheduled_for: IsoTime,
    started_at: Option<IsoTime>,
    ended_at: Option<IsoTime>,
    status: ScheduledRunStatus,
    thread_id: Option<ThreadId>,
    turn_id: Option<TurnId>,
    error: Option<String>,
}

impl From<ScheduledTaskRunSummary> for ScheduledTaskRunView {
    fn from(run: ScheduledTaskRunSummary) -> Self {
        Self {
            run_id: run.run_id,
            scheduled_task_id: run.task_id,
            scheduled_for: IsoTime(run.scheduled_for),
            started_at: run.started_at.map(IsoTime),
            ended_at: run.ended_at.map(IsoTime),
            status: run.status,
            thread_id: run.thread_id,
            turn_id: run.turn_id,
            error: run.error,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResult {
    tasks: Vec<ScheduledTaskView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runs: Option<Vec<ScheduledTaskRunView>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    scheduled_task_id: ScheduledTaskId,
    deleted: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunThreadView {
    thread_id: ThreadId,
    link: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<ProjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunNowResult {
    started: bool,
    run_id: Option<ScheduledRunId>,
    thread: Option<RunThreadView>,
}

pub fn schedule(cx: &Context<'_>, args: ScheduleTaskArgs) -> ToolResult<ScheduledTaskView> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    match args.scheduled_task_id.clone() {
        Some(task_id) => update_task(cx, &caller, task_id, args),
        None => create_task(cx, &caller, args),
    }
}

fn create_task(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    args: ScheduleTaskArgs,
) -> ToolResult<ScheduledTaskView> {
    let project_id = args.project_id.unwrap_or_else(|| caller.project_id.clone());
    let prompt = require_non_empty(
        args.prompt.as_deref(),
        "Creating a scheduled task requires a non-empty prompt.",
    )?;
    let schedule_input = args
        .schedule
        .ok_or_else(|| ToolError::invalid("Creating a scheduled task requires schedule."))?;
    let schedule = parse_schedule(schedule_input)?;
    let title = args
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| derive_title(&prompt));
    let same_project = project_id == caller.project_id;
    let thread_id = match args.bind_to_current_thread {
        Some(true) if !same_project => {
            return Err(ToolError::invalid(
                "bindToCurrentThread=true requires the task's projectId to match the current thread's project.",
            ));
        }
        Some(true) => Some(Some(caller.thread_id.clone())),
        Some(false) => Some(None),
        None if same_project => Some(Some(caller.thread_id.clone())),
        None => Some(None),
    };
    let task = cx
        .engine
        .upsert_schedule(ScheduleUpsertParams {
            task_id: None,
            project_id: Some(project_id),
            thread_id,
            title: Some(title),
            prompt: Some(prompt),
            schedule: Some(schedule),
            timezone: None,
            enabled: args.enabled,
            fresh_session: args.fresh_session,
            client_request_id: args.client_request_id.map(RequestKey::into_string),
        })
        .map_err(map_schedule_error)?;
    Ok(task.into())
}

fn update_task(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    task_id: ScheduledTaskId,
    args: ScheduleTaskArgs,
) -> ToolResult<ScheduledTaskView> {
    let title = args
        .title
        .as_deref()
        .map(|raw| require_non_empty(Some(raw), "title cannot be empty."))
        .transpose()?;
    let prompt = args
        .prompt
        .as_deref()
        .map(|raw| require_non_empty(Some(raw), "prompt cannot be empty."))
        .transpose()?;
    let schedule = args.schedule.map(parse_schedule).transpose()?;
    let thread_id = match args.bind_to_current_thread {
        None => None,
        Some(true) => Some(Some(caller.thread_id.clone())),
        Some(false) => Some(None),
    };
    let task = cx
        .engine
        .upsert_schedule(ScheduleUpsertParams {
            task_id: Some(task_id),
            project_id: args.project_id,
            thread_id,
            title,
            prompt,
            schedule,
            timezone: None,
            enabled: args.enabled,
            fresh_session: args.fresh_session,
            client_request_id: args.client_request_id.map(RequestKey::into_string),
        })
        .map_err(map_schedule_error)?;
    Ok(task.into())
}

pub fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<ListResult> {
    ensure_local(args.environment_id.as_deref())?;
    let project_id = match args.project_id {
        Some(id) => Some(id),
        None if args.scheduled_task_id.is_some() => None,
        None => Some(cx.caller()?.project_id),
    };
    let listed = cx
        .engine
        .list_schedules(ScheduleListParams {
            project_id,
            thread_id: None,
            task_id: args.scheduled_task_id.clone(),
        })
        .map_err(map_schedule_error)?;
    let runs = args
        .scheduled_task_id
        .as_ref()
        .map(|_| listed.runs.into_iter().map(Into::into).collect());
    Ok(ListResult {
        tasks: listed.tasks.into_iter().map(Into::into).collect(),
        runs,
    })
}

pub fn delete(cx: &Context<'_>, args: DeleteArgs) -> ToolResult<DeleteResult> {
    ensure_local(args.environment_id.as_deref())?;
    let _caller = cx.live_caller()?;
    cx.engine
        .delete_schedule(ScheduleDeleteParams {
            task_id: args.scheduled_task_id.clone(),
        })
        .map_err(map_schedule_error)?;
    Ok(DeleteResult {
        scheduled_task_id: args.scheduled_task_id,
        deleted: true,
    })
}

pub async fn run_now(cx: &Context<'_>, args: RunNowArgs) -> ToolResult<RunNowResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    check_run_now_caller(&caller)?;
    let outcome = cx
        .engine
        .run_schedule_now(ScheduleRunNowParams {
            task_id: args.task_id,
        })
        .await
        .map_err(map_schedule_error)?;
    let thread = if outcome.started {
        outcome.thread_id.map(|thread_id| {
            let summary = cx.store().thread(&thread_id).ok();
            let title = summary.as_ref().map(|t| t.title.clone());
            RunThreadView {
                link: thread_link(&thread_id, title.as_deref()),
                project_id: summary.as_ref().map(|t| t.project_id.clone()),
                title,
                thread_id,
            }
        })
    } else {
        None
    };
    Ok(RunNowResult {
        started: outcome.started,
        run_id: outcome.run_id,
        thread,
    })
}

fn check_run_now_caller(caller: &ThreadSummary) -> ToolResult<()> {
    if caller.permission_mode != PermissionMode::FullAccess {
        return Err(ToolError::new(
            FailureCode::RuntimeModeEscalationDenied,
            format!(
                "Running a scheduled task now requires a full-access caller (caller runs in {}).",
                caller.permission_mode
            ),
        ));
    }
    if caller.interaction_mode != InteractionMode::Default {
        return Err(ToolError::new(
            FailureCode::InteractionModeEscalationDenied,
            format!(
                "Running a scheduled task now requires a default-interaction-mode caller (caller runs in {}).",
                caller.interaction_mode
            ),
        ));
    }
    Ok(())
}

fn require_non_empty(value: Option<&str>, message: &str) -> ToolResult<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| ToolError::invalid(message))
}

fn derive_title(prompt: &str) -> String {
    let line = first_line_title(prompt).unwrap_or_else(|| prompt.trim().to_owned());
    truncate_utf16(&line, MAX_DERIVED_TITLE_UTF16, KEEP_DERIVED_TITLE_UTF16)
}

fn parse_schedule(input: ScheduleInput) -> ToolResult<TaskSchedule> {
    match input {
        ScheduleInput::Interval { every_ms } => {
            let every_ms = every_ms
                .ok_or_else(|| ToolError::invalid("interval schedule requires everyMs."))?;
            if every_ms < MIN_INTERVAL_MS || i64::try_from(every_ms).is_err() {
                return Err(ToolError::invalid(format!(
                    "interval schedule requires everyMs >= {MIN_INTERVAL_MS}."
                )));
            }
            Ok(TaskSchedule::Interval { every_ms })
        }
        ScheduleInput::FixedTime {
            time_of_day,
            weekdays,
        } => {
            let time_of_day = time_of_day
                .ok_or_else(|| ToolError::invalid("fixed_time schedule requires timeOfDay."))?;
            parse_time_of_day(&time_of_day).map_err(|_| {
                ToolError::invalid("timeOfDay must be in HH:MM 24-hour format (00:00-23:59).")
            })?;
            let weekdays = weekdays.unwrap_or_default();
            if weekdays.iter().any(|day| *day > 6) {
                return Err(ToolError::invalid(
                    "weekdays entries must be integers from 0 (Sunday) to 6 (Saturday).",
                ));
            }
            Ok(TaskSchedule::FixedTime {
                time_of_day,
                weekdays,
            })
        }
        ScheduleInput::Once { run_at } => {
            let raw = require_non_empty(run_at.as_deref(), "once schedule requires runAt.")?;
            let ts = parse_run_at(&raw)?;
            Ok(TaskSchedule::Once { run_at: ts })
        }
    }
}

fn parse_run_at(raw: &str) -> ToolResult<Timestamp> {
    if let Ok(ts) = jiff::Timestamp::from_str(raw) {
        return Ok(ts.as_millisecond());
    }
    if let Ok(zoned) = jiff::ZonedDateTime::from_str(raw) {
        return Ok(zoned.timestamp().as_millisecond());
    }
    Err(ToolError::invalid(format!(
        "Invalid runAt timestamp '{raw}'. Expected an ISO-8601 / RFC3339 timestamp with timezone offset (e.g. 2026-12-10T16:00:00Z)."
    )))
}

fn map_schedule_error(err: RpcError) -> ToolError {
    let field = err.params.get("field").and_then(Value::as_str);
    let reason = err.params.get("reason").and_then(Value::as_str);
    let kind = err.params.get("kind").and_then(Value::as_str);
    match err.code {
        ErrorCode::InvalidParams => {
            let msg = match (reason, field) {
                (Some("thread_unavailable"), _) => {
                    "The target thread is archived or its worktree was removed and cannot be bound."
                }
                (_, Some("thread_id")) => {
                    "The bound thread must belong to the same project as the scheduled task."
                }
                (_, Some("project_id")) => "A scheduled task cannot be moved to another project.",
                (_, Some("schedule")) => "Invalid schedule configuration.",
                (_, Some("time_of_day")) => {
                    "timeOfDay must be in HH:MM 24-hour format (00:00-23:59)."
                }
                (_, Some("timezone")) => "Invalid timezone.",
                (_, Some("title")) => "title cannot be empty.",
                (_, Some("prompt")) => "prompt cannot be empty.",
                _ => return ToolError::invalid(err.to_string()),
            };
            ToolError::invalid(msg)
        }
        ErrorCode::NotFound => match kind {
            Some("scheduled_task") => {
                ToolError::new(FailureCode::TaskNotFound, "Scheduled task not found.")
            }
            Some("project") => ToolError::new(FailureCode::ProjectNotFound, "Project not found."),
            Some("thread") => ToolError::new(FailureCode::ThreadNotFound, "Thread not found."),
            _ => ToolError::from(err),
        },
        ErrorCode::AgentNotFound | ErrorCode::AgentDisabled => ToolError::new(
            FailureCode::ProviderUnavailable,
            "No enabled provider is available to run the scheduled task.",
        ),
        _ => ToolError::from(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso_and_offset_run_at_timestamps() {
        assert_eq!(
            parse_run_at("2026-12-10T16:00:00Z").unwrap(),
            1_796_918_400_000
        );
        assert_eq!(
            parse_run_at("2026-12-11T00:00:00+08:00").unwrap(),
            1_796_918_400_000
        );
        assert_eq!(
            parse_run_at("2026-12-11T00:00:00+08:00[Asia/Shanghai]").unwrap(),
            1_796_918_400_000
        );
        assert!(parse_run_at("not-a-timestamp").is_err());
        assert!(parse_run_at("2026-13-45T99:00:00Z").is_err());
    }

    #[test]
    fn derives_short_single_line_title_from_prompt() {
        assert_eq!(
            derive_title("\n  Run nightly checks  \nThen report failures"),
            "Run nightly checks"
        );
        let long = "a".repeat(120);
        let derived = derive_title(&long);
        assert_eq!(derived.len(), 80);
        assert!(derived.ends_with("..."));
    }

    #[test]
    fn rejects_invalid_schedule_inputs() {
        assert!(
            parse_schedule(ScheduleInput::Interval {
                every_ms: Some(1_000)
            })
            .is_err()
        );
        assert!(
            parse_schedule(ScheduleInput::FixedTime {
                time_of_day: Some("25:00".into()),
                weekdays: None,
            })
            .is_err()
        );
        assert!(
            parse_schedule(ScheduleInput::FixedTime {
                time_of_day: Some("09:30".into()),
                weekdays: Some(vec![7]),
            })
            .is_err()
        );
    }
}
