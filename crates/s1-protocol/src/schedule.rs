use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ScheduledRunId, ScheduledTaskId, ThreadId, TurnId};
use crate::model::Timestamp;
use crate::string_enum;

pub const MIN_INTERVAL_MS: u64 = 60_000;
pub const FIXED_TIME_GRACE_MS: i64 = 10 * 60_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TaskSchedule {
    Once {
        run_at: Timestamp,
    },
    Interval {
        every_ms: u64,
    },
    FixedTime {
        time_of_day: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<u8>,
    },
}

string_enum! {
    pub enum ScheduledRunStatus {
        Pending => "pending",
        Running => "running",
        Succeeded => "succeeded",
        Failed => "failed",
        Missed => "missed",
        Cancelled => "cancelled",
    }
}

impl ScheduledRunStatus {
    pub fn is_terminal(self) -> bool {
        match self {
            Self::Pending | Self::Running => false,
            Self::Succeeded | Self::Failed | Self::Missed | Self::Cancelled => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledTaskSummary {
    pub task_id: ScheduledTaskId,
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub title: String,
    pub prompt: String,
    pub schedule: TaskSchedule,
    pub timezone: String,
    pub enabled: bool,
    pub fresh_session: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_scheduled_for: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_status: Option<ScheduledRunStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledTaskRunSummary {
    pub run_id: ScheduledRunId,
    pub task_id: ScheduledTaskId,
    pub scheduled_for: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    pub status: ScheduledRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<ScheduledTaskId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleListResult {
    pub tasks: Vec<ScheduledTaskSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<ScheduledTaskRunSummary>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleUpsertParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<ScheduledTaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::settings::deserialize_nullable_update"
    )]
    pub thread_id: Option<Option<ThreadId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<TaskSchedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh_session: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_request_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleDeleteParams {
    pub task_id: ScheduledTaskId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRunNowParams {
    pub task_id: ScheduledTaskId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRunNowResult {
    pub started: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<ScheduledRunId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_schedule_round_trips_as_tagged_snake_case() {
        let cases = [
            (
                TaskSchedule::Once {
                    run_at: 1_700_000_000_000,
                },
                serde_json::json!({ "type": "once", "run_at": 1_700_000_000_000i64 }),
            ),
            (
                TaskSchedule::Interval { every_ms: 60_000 },
                serde_json::json!({ "type": "interval", "every_ms": 60_000 }),
            ),
            (
                TaskSchedule::FixedTime {
                    time_of_day: "09:30".into(),
                    weekdays: vec![1, 3, 5],
                },
                serde_json::json!({
                    "type": "fixed_time",
                    "time_of_day": "09:30",
                    "weekdays": [1, 3, 5]
                }),
            ),
            (
                TaskSchedule::FixedTime {
                    time_of_day: "08:00".into(),
                    weekdays: Vec::new(),
                },
                serde_json::json!({
                    "type": "fixed_time",
                    "time_of_day": "08:00"
                }),
            ),
        ];
        for (schedule, wire) in cases {
            assert_eq!(serde_json::to_value(&schedule).unwrap(), wire);
            assert_eq!(
                serde_json::from_value::<TaskSchedule>(wire).unwrap(),
                schedule
            );
        }
    }

    #[test]
    fn upsert_params_distinguish_omitted_and_null_thread_id() {
        let omitted: ScheduleUpsertParams =
            serde_json::from_value(serde_json::json!({ "title": "Daily" })).unwrap();
        assert_eq!(omitted.thread_id, None);
        let cleared: ScheduleUpsertParams =
            serde_json::from_value(serde_json::json!({ "thread_id": null })).unwrap();
        assert_eq!(cleared.thread_id, Some(None));
        let bound: ScheduleUpsertParams =
            serde_json::from_value(serde_json::json!({ "thread_id": "thr_1" })).unwrap();
        assert_eq!(bound.thread_id, Some(Some(ThreadId::from_raw("thr_1"))));
    }
}
