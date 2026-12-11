use nsh_core::prelude::*;
use s1_protocol::schedule::{ScheduleRunNowResult, ScheduledTaskSummary, TaskSchedule};

use crate::bridge::Bridge;
use crate::codes::{FailureCode, ScheduleKind, ScheduledRunStatus};
use crate::rpc::Failure;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ScheduledTaskView {
    pub env_id: String,
    pub task_id: String,
    pub project_id: String,
    pub thread_id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub schedule_kind: ScheduleKind,
    pub run_at: Option<f64>,
    pub every_ms: Option<f64>,
    pub time_of_day: Option<String>,
    pub weekdays: Vec<u32>,
    pub timezone: String,
    pub enabled: bool,
    pub fresh_session: bool,
    pub next_run_at: Option<f64>,
    pub last_run_at: Option<f64>,
    pub last_status: Option<ScheduledRunStatus>,
    pub last_thread_id: Option<String>,
    pub last_error: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ScheduleRunNowResultView {
    pub ok: bool,
    pub error: Option<FailureCode>,
    pub detail: Option<String>,
    pub started: bool,
    pub thread_id: Option<String>,
    pub run_id: Option<String>,
}

pub fn scheduled_task(env_id: &str, task: &ScheduledTaskSummary) -> ScheduledTaskView {
    let (schedule_kind, run_at, every_ms, time_of_day, weekdays) = match &task.schedule {
        TaskSchedule::Once { run_at } => (
            ScheduleKind::Once,
            Some(*run_at as f64),
            None,
            None,
            Vec::new(),
        ),
        TaskSchedule::Interval { every_ms } => (
            ScheduleKind::Interval,
            None,
            Some(*every_ms as f64),
            None,
            Vec::new(),
        ),
        TaskSchedule::FixedTime {
            time_of_day,
            weekdays,
        } => (
            ScheduleKind::FixedTime,
            None,
            None,
            Some(time_of_day.clone()),
            weekdays.iter().copied().map(u32::from).collect(),
        ),
    };
    ScheduledTaskView {
        env_id: env_id.to_owned(),
        task_id: task.task_id.to_string(),
        project_id: task.project_id.to_string(),
        thread_id: task.thread_id.clone().bridge(),
        title: task.title.clone(),
        prompt: task.prompt.clone(),
        schedule_kind,
        run_at,
        every_ms,
        time_of_day,
        weekdays,
        timezone: task.timezone.clone(),
        enabled: task.enabled,
        fresh_session: task.fresh_session,
        next_run_at: task.next_run_at.bridge(),
        last_run_at: task.last_run_at.bridge(),
        last_status: task.last_status.map(Into::into),
        last_thread_id: task.last_thread_id.clone().bridge(),
        last_error: task.last_error.clone(),
        created_at: task.created_at as f64,
        updated_at: task.updated_at as f64,
    }
}

pub fn run_now_ok(result: ScheduleRunNowResult) -> ScheduleRunNowResultView {
    ScheduleRunNowResultView {
        ok: true,
        error: None,
        detail: None,
        started: result.started,
        thread_id: result.thread_id.bridge(),
        run_id: result.run_id.map(|id| id.into_string()),
    }
}

pub fn run_now_err(failure: Failure) -> ScheduleRunNowResultView {
    ScheduleRunNowResultView {
        ok: false,
        error: Some(failure.code),
        detail: failure.text("reason").map(str::to_owned),
        started: false,
        thread_id: None,
        run_id: None,
    }
}
