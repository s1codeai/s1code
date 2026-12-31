use serde::{Deserialize, Serialize};

use crate::ids::{RoutineId, ThreadId};
use crate::model::Timestamp;
use crate::string_enum;

pub const ROUTINES: usize = 20;
pub const ROUTINE_NAME_CHARS: usize = 80;
pub const ROUTINE_PROMPT_CHARS: usize = 8_000;
pub const MIN_EVERY_MINUTES: u32 = 10;
pub const MAX_EVERY_MINUTES: u32 = 24 * 60;

string_enum! {
    pub enum RoutineRunStatus {
        Running => "running",
        Done => "done",
        Failed => "failed",
        Skipped => "skipped",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoutineSchedule {
    At {
        time: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<u8>,
    },
    Every {
        minutes: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<u8>,
    },
}

pub fn clock_time(time: &str) -> Option<(i8, i8)> {
    let (hour, minute) = time.split_once(':')?;
    Some((two_digits(hour, 24)?, two_digits(minute, 60)?))
}

fn two_digits(text: &str, limit: i8) -> Option<i8> {
    let plain = text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|value| plain && *value < limit)
}

impl RoutineSchedule {
    pub fn weekdays(&self) -> &[u8] {
        match self {
            Self::At { weekdays, .. } | Self::Every { weekdays, .. } => weekdays,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.weekdays().iter().all(|day| (1..=7).contains(day))
            && match self {
                Self::At { time, .. } => clock_time(time).is_some(),
                Self::Every { minutes, .. } => {
                    (MIN_EVERY_MINUTES..=MAX_EVERY_MINUTES).contains(minutes)
                }
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineRun {
    pub at: Timestamp,
    pub status: RoutineRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamRoutine {
    pub routine_id: RoutineId,
    pub name: String,
    pub prompt: String,
    pub schedule: RoutineSchedule,
    pub enabled: bool,
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<RoutineRun>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamRoutines {
    pub revision: u64,
    pub routines: Vec<WorkstreamRoutine>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutinePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<RoutineSchedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum RoutineEdit {
    Create {
        #[serde(flatten)]
        patch: RoutinePatch,
    },
    Change {
        routine_id: RoutineId,
        #[serde(flatten)]
        patch: RoutinePatch,
    },
    Run {
        routine_id: RoutineId,
    },
    Remove {
        routine_id: RoutineId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineEditParams {
    pub thread_id: ThreadId,
    pub edit: RoutineEdit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_take_a_clock_time_or_an_interval() {
        let at = |time: &str, weekdays: &[u8]| RoutineSchedule::At {
            time: time.into(),
            weekdays: weekdays.to_vec(),
        };
        let every = |minutes| RoutineSchedule::Every {
            minutes,
            weekdays: Vec::new(),
        };
        for (schedule, valid) in [
            (at("09:00", &[]), true),
            (at("23:59", &[1, 5, 7]), true),
            (at("24:00", &[]), false),
            (at("9:00", &[]), false),
            (at("+9:00", &[]), false),
            (at("09:00", &[0]), false),
            (at("09:00", &[8]), false),
            (every(60), true),
            (every(MIN_EVERY_MINUTES - 1), false),
            (every(MAX_EVERY_MINUTES + 1), false),
        ] {
            assert_eq!(schedule.is_valid(), valid, "{schedule:?}");
        }
    }
}
