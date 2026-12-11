use jiff::civil::Date;
use jiff::tz::TimeZone;
use s1_protocol::model::Timestamp;
use s1_protocol::schedule::{FIXED_TIME_GRACE_MS, MIN_INTERVAL_MS, TaskSchedule};
use s1_protocol::{ErrorCode, RpcError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DueAction {
    None,
    Run {
        scheduled_for: Timestamp,
        next_run_at: Option<Timestamp>,
        disable: bool,
    },
    Missed {
        scheduled_for: Timestamp,
        next_run_at: Option<Timestamp>,
    },
    Advance {
        next_run_at: Option<Timestamp>,
        disable: bool,
    },
}

pub fn default_timezone() -> String {
    TimeZone::try_system()
        .ok()
        .filter(|tz| *tz != TimeZone::unknown())
        .and_then(|tz| tz.iana_name().map(str::to_owned))
        .unwrap_or_else(|| "UTC".to_owned())
}

pub fn validate_timezone(name: &str) -> Result<TimeZone, RpcError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Etc/Unknown") {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "timezone"));
    }
    let tz = TimeZone::get(trimmed)
        .map_err(|_| RpcError::new(ErrorCode::InvalidParams).with("field", "timezone"))?;
    if tz == TimeZone::unknown() || tz.iana_name().is_none() {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "timezone"));
    }
    Ok(tz)
}

pub fn normalize_and_validate_schedule(schedule: TaskSchedule) -> Result<TaskSchedule, RpcError> {
    match schedule {
        TaskSchedule::Once { run_at } => {
            jiff::Timestamp::from_millisecond(run_at)
                .map_err(|_| RpcError::new(ErrorCode::InvalidParams).with("field", "schedule"))?;
            Ok(TaskSchedule::Once { run_at })
        }
        TaskSchedule::Interval { every_ms } => {
            if every_ms < MIN_INTERVAL_MS || i64::try_from(every_ms).is_err() {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "schedule"));
            }
            Ok(TaskSchedule::Interval { every_ms })
        }
        TaskSchedule::FixedTime {
            time_of_day,
            mut weekdays,
        } => {
            parse_time_of_day(&time_of_day)?;
            if weekdays.iter().any(|day| *day > 6) {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "schedule"));
            }
            weekdays.sort_unstable();
            weekdays.dedup();
            Ok(TaskSchedule::FixedTime {
                time_of_day,
                weekdays,
            })
        }
    }
}

pub fn parse_time_of_day(value: &str) -> Result<(i8, i8), RpcError> {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "time_of_day"));
    }
    let hour: i8 = value[0..2]
        .parse()
        .ok()
        .filter(|h: &i8| {
            (0..=23).contains(h) && bytes[0].is_ascii_digit() && bytes[1].is_ascii_digit()
        })
        .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", "time_of_day"))?;
    let minute: i8 = value[3..5]
        .parse()
        .ok()
        .filter(|m: &i8| {
            (0..=59).contains(m) && bytes[3].is_ascii_digit() && bytes[4].is_ascii_digit()
        })
        .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", "time_of_day"))?;
    Ok((hour, minute))
}

pub fn initial_next_run(
    schedule: &TaskSchedule,
    tz: &TimeZone,
    now_ms: Timestamp,
) -> Result<Option<Timestamp>, RpcError> {
    match schedule {
        TaskSchedule::Once { run_at } => Ok(Some(*run_at)),
        TaskSchedule::Interval { every_ms } => Ok(Some(now_ms.saturating_add(*every_ms as i64))),
        TaskSchedule::FixedTime {
            time_of_day,
            weekdays,
        } => next_fixed_time_after(now_ms, time_of_day, weekdays, tz).map(Some),
    }
}

pub fn next_fixed_time_after(
    after_ms: Timestamp,
    time_of_day: &str,
    weekdays: &[u8],
    tz: &TimeZone,
) -> Result<Timestamp, RpcError> {
    let (hour, minute) = parse_time_of_day(time_of_day)?;
    let ts = jiff::Timestamp::from_millisecond(after_ms)
        .map_err(|_| RpcError::invalid_params("timestamp out of range"))?;
    let mut date = ts.to_zoned_datetime(tz.clone()).date();
    for _ in 0..14 {
        if weekday_matches(date, weekdays) {
            let zdt = date
                .at(hour, minute, 0, 0)
                .to_zoned_datetime(tz.clone())
                .map_err(RpcError::internal)?;
            let candidate = zdt.timestamp().as_millisecond();
            if candidate > after_ms {
                return Ok(candidate);
            }
        }
        date = date.tomorrow().map_err(RpcError::internal)?;
    }
    Err(RpcError::invalid_params(
        "unable to compute next fixed_time",
    ))
}

pub fn latest_fixed_time_at_or_before(
    now_ms: Timestamp,
    floor_ms: Timestamp,
    time_of_day: &str,
    weekdays: &[u8],
    tz: &TimeZone,
) -> Result<Option<Timestamp>, RpcError> {
    let (hour, minute) = parse_time_of_day(time_of_day)?;
    let ts = jiff::Timestamp::from_millisecond(now_ms)
        .map_err(|_| RpcError::invalid_params("timestamp out of range"))?;
    let mut date = ts.to_zoned_datetime(tz.clone()).date();
    for _ in 0..14 {
        if weekday_matches(date, weekdays) {
            let zdt = date
                .at(hour, minute, 0, 0)
                .to_zoned_datetime(tz.clone())
                .map_err(RpcError::internal)?;
            let candidate = zdt.timestamp().as_millisecond();
            if candidate <= now_ms {
                return Ok((candidate >= floor_ms).then_some(candidate));
            }
        }
        date = date.yesterday().map_err(RpcError::internal)?;
    }
    Ok(None)
}

pub fn recompute_after_rollback(
    schedule: &TaskSchedule,
    tz: &TimeZone,
    enabled: bool,
    next_run_at: Option<Timestamp>,
    last_scheduled_for: Option<Timestamp>,
    prev_wall_ms: Timestamp,
    now_ms: Timestamp,
) -> Result<Option<Option<Timestamp>>, RpcError> {
    if !enabled {
        return Ok(None);
    }
    let Some(old_next) = next_run_at else {
        return Ok(None);
    };
    match schedule {
        TaskSchedule::Once { .. } => Ok(None),
        TaskSchedule::Interval { every_ms } => {
            let every = *every_ms as i64;
            let remaining = old_next.saturating_sub(prev_wall_ms).clamp(0, every);
            let mut recomputed = now_ms.saturating_add(remaining);
            if last_scheduled_for == Some(recomputed) {
                recomputed = recomputed.saturating_add(1);
            }
            Ok((recomputed != old_next).then_some(Some(recomputed)))
        }
        TaskSchedule::FixedTime {
            time_of_day,
            weekdays,
        } => {
            let after = match last_scheduled_for {
                Some(prev) => now_ms.max(prev),
                None => now_ms,
            };
            let recomputed = next_fixed_time_after(after, time_of_day, weekdays, tz)?;
            Ok((recomputed != old_next).then_some(Some(recomputed)))
        }
    }
}

pub fn evaluate_due(
    schedule: &TaskSchedule,
    tz: &TimeZone,
    enabled: bool,
    next_run_at: Option<Timestamp>,
    last_scheduled_for: Option<Timestamp>,
    now_ms: Timestamp,
) -> Result<DueAction, RpcError> {
    if !enabled {
        return Ok(DueAction::None);
    }
    let Some(due_at) = next_run_at else {
        return Ok(DueAction::None);
    };
    if now_ms < due_at {
        return Ok(DueAction::None);
    }
    match schedule {
        TaskSchedule::Once { .. } => {
            if last_scheduled_for.is_some_and(|prev| prev >= due_at) {
                return Ok(DueAction::Advance {
                    next_run_at: None,
                    disable: true,
                });
            }
            Ok(DueAction::Run {
                scheduled_for: due_at,
                next_run_at: None,
                disable: true,
            })
        }
        TaskSchedule::Interval { every_ms } => {
            let every = (*every_ms as i64).max(1);
            let steps_behind = now_ms.saturating_sub(due_at) / every;
            let next = due_at.saturating_add(steps_behind.saturating_add(1).saturating_mul(every));
            if last_scheduled_for == Some(due_at) {
                return Ok(DueAction::Advance {
                    next_run_at: Some(next),
                    disable: false,
                });
            }
            Ok(DueAction::Run {
                scheduled_for: due_at,
                next_run_at: Some(next),
                disable: false,
            })
        }
        TaskSchedule::FixedTime {
            time_of_day,
            weekdays,
        } => {
            let slot = latest_fixed_time_at_or_before(now_ms, due_at, time_of_day, weekdays, tz)?
                .unwrap_or(due_at);
            let next = next_fixed_time_after(now_ms, time_of_day, weekdays, tz)?;
            if last_scheduled_for.is_some_and(|prev| prev >= slot) {
                return Ok(DueAction::Advance {
                    next_run_at: Some(next),
                    disable: false,
                });
            }
            let lateness = now_ms.saturating_sub(slot);
            if lateness <= FIXED_TIME_GRACE_MS {
                Ok(DueAction::Run {
                    scheduled_for: slot,
                    next_run_at: Some(next),
                    disable: false,
                })
            } else {
                Ok(DueAction::Missed {
                    scheduled_for: slot,
                    next_run_at: Some(next),
                })
            }
        }
    }
}

fn weekday_matches(date: Date, weekdays: &[u8]) -> bool {
    if weekdays.is_empty() {
        return true;
    }
    let sunday_zero = date.weekday().to_sunday_zero_offset() as u8;
    weekdays.contains(&sunday_zero)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(iso: &str) -> Timestamp {
        iso.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }

    #[test]
    fn validates_intervals_time_of_day_weekdays_and_timezones() {
        assert!(
            normalize_and_validate_schedule(TaskSchedule::Interval { every_ms: 59_999 }).is_err()
        );
        assert!(
            normalize_and_validate_schedule(TaskSchedule::Interval { every_ms: 60_000 }).is_ok()
        );

        for bad in ["9:00", "24:00", "12:60", "ab:cd", "12345"] {
            assert!(
                normalize_and_validate_schedule(TaskSchedule::FixedTime {
                    time_of_day: bad.into(),
                    weekdays: vec![],
                })
                .is_err(),
                "{bad}"
            );
        }
        assert!(
            normalize_and_validate_schedule(TaskSchedule::FixedTime {
                time_of_day: "09:05".into(),
                weekdays: vec![7],
            })
            .is_err()
        );
        let normalized = normalize_and_validate_schedule(TaskSchedule::FixedTime {
            time_of_day: "09:05".into(),
            weekdays: vec![5, 1, 5, 0],
        })
        .unwrap();
        assert_eq!(
            normalized,
            TaskSchedule::FixedTime {
                time_of_day: "09:05".into(),
                weekdays: vec![0, 1, 5],
            }
        );
        assert!(validate_timezone("").is_err());
        assert!(validate_timezone("Etc/Unknown").is_err());
        assert!(validate_timezone("Mars/Olympus").is_err());
        assert!(validate_timezone("America/New_York").is_ok());
        assert!(validate_timezone("Asia/Shanghai").is_ok());
    }

    #[test]
    fn fixed_time_handles_weekdays_rollover_and_dst_transitions() {
        let ny = validate_timezone("America/New_York").unwrap();
        let fri = ts("2026-03-06T15:00:00Z");
        let next = next_fixed_time_after(fri, "09:30", &[1], &ny).unwrap();
        assert_eq!(next, ts("2026-03-09T13:30:00Z"));

        let before_spring_gap = ts("2026-03-08T06:30:00Z");
        let spring_next = next_fixed_time_after(before_spring_gap, "02:30", &[], &ny).unwrap();
        assert_eq!(spring_next, ts("2026-03-08T07:30:00Z"));
        let after_spring_gap = next_fixed_time_after(spring_next, "02:30", &[], &ny).unwrap();
        assert_eq!(after_spring_gap, ts("2026-03-09T06:30:00Z"));

        let before_fall_fold = ts("2026-11-01T05:00:00Z");
        let fall_first = next_fixed_time_after(before_fall_fold, "01:30", &[], &ny).unwrap();
        assert_eq!(fall_first, ts("2026-11-01T05:30:00Z"));
        let fall_after = next_fixed_time_after(fall_first, "01:30", &[], &ny).unwrap();
        assert_eq!(fall_after, ts("2026-11-02T06:30:00Z"));
    }

    #[test]
    fn due_evaluation_enforces_grace_window_and_single_catchup() {
        let utc = validate_timezone("UTC").unwrap();
        let due = ts("2026-04-01T09:00:00Z");

        let within_grace = evaluate_due(
            &TaskSchedule::FixedTime {
                time_of_day: "09:00".into(),
                weekdays: vec![],
            },
            &utc,
            true,
            Some(due),
            None,
            due + 9 * 60_000,
        )
        .unwrap();
        assert_eq!(
            within_grace,
            DueAction::Run {
                scheduled_for: due,
                next_run_at: Some(ts("2026-04-02T09:00:00Z")),
                disable: false,
            }
        );

        let past_grace = evaluate_due(
            &TaskSchedule::FixedTime {
                time_of_day: "09:00".into(),
                weekdays: vec![],
            },
            &utc,
            true,
            Some(due),
            None,
            due + 11 * 60_000,
        )
        .unwrap();
        assert_eq!(
            past_grace,
            DueAction::Missed {
                scheduled_for: due,
                next_run_at: Some(ts("2026-04-02T09:00:00Z")),
            }
        );

        let interval_missed_five = evaluate_due(
            &TaskSchedule::Interval { every_ms: 60_000 },
            &utc,
            true,
            Some(100_000),
            None,
            100_000 + 5 * 60_000 + 15_000,
        )
        .unwrap();
        assert_eq!(
            interval_missed_five,
            DueAction::Run {
                scheduled_for: 100_000,
                next_run_at: Some(100_000 + 6 * 60_000),
                disable: false,
            }
        );

        let once_overdue = evaluate_due(
            &TaskSchedule::Once { run_at: 50_000 },
            &utc,
            true,
            Some(50_000),
            None,
            5_000_000,
        )
        .unwrap();
        assert_eq!(
            once_overdue,
            DueAction::Run {
                scheduled_for: 50_000,
                next_run_at: None,
                disable: true,
            }
        );
    }

    #[test]
    fn interval_rollback_by_exact_multiple_avoids_last_scheduled_slot() {
        let utc = validate_timezone("UTC").unwrap();
        let recomputed = recompute_after_rollback(
            &TaskSchedule::Interval { every_ms: 60_000 },
            &utc,
            true,
            Some(220_000),
            Some(160_000),
            170_000,
            110_000,
        )
        .unwrap();
        assert_eq!(recomputed, Some(Some(160_001)));
    }
}
