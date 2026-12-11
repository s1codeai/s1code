use std::sync::Arc;

use jiff::tz::TimeZone;
use s1_protocol::event::EnvEvent;
use s1_protocol::model::Timestamp;
use s1_protocol::schedule::{MIN_INTERVAL_MS, TaskSchedule};
use s1_protocol::steward::{MIN_PATROL_INTERVAL_MINUTES, StewardRecord};

use crate::engine::Engine;
use crate::scheduler::math::{DueAction, evaluate_due, validate_timezone};

const STEWARD_PATROL_JOB_ID: &str = "steward:patrol";
const STALE_REPORT_PATROL_MS: i64 = 120_000;

fn parse_timezone_or_utc(name: &str) -> TimeZone {
    validate_timezone(name).unwrap_or(TimeZone::UTC)
}

pub(crate) fn weekday_in_tz(ts_ms: Timestamp, timezone: &str) -> Option<u8> {
    let ts = jiff::Timestamp::from_millisecond(ts_ms).ok()?;
    let tz = parse_timezone_or_utc(timezone);
    Some(
        ts.to_zoned_datetime(tz)
            .date()
            .weekday()
            .to_sunday_zero_offset() as u8,
    )
}

pub(crate) fn is_due(record: &StewardRecord, now_ms: Timestamp) -> bool {
    if !record.enabled || record.weekdays.is_empty() {
        return false;
    }
    let Some(day) = weekday_in_tz(now_ms, &record.timezone) else {
        return false;
    };
    if !record.weekdays.contains(&day) {
        return false;
    }
    record.next_patrol_at.is_none_or(|next| next <= now_ms)
}

pub(crate) fn next_patrol_at(
    from_ms: Timestamp,
    interval_minutes: u32,
    weekdays: &[u8],
    timezone: &str,
) -> Option<Timestamp> {
    if weekdays.is_empty() {
        return None;
    }
    let interval_ms = i64::from(interval_minutes.max(MIN_PATROL_INTERVAL_MINUTES)) * 60_000;
    let candidate_ms = from_ms.saturating_add(interval_ms);
    if (0..=6u8).all(|day| weekdays.contains(&day)) {
        return Some(candidate_ms);
    }
    let tz = parse_timezone_or_utc(timezone);
    let ts = jiff::Timestamp::from_millisecond(candidate_ms).ok()?;
    let mut date = ts.to_zoned_datetime(tz.clone()).date();
    let candidate_day = date.weekday().to_sunday_zero_offset() as u8;
    if weekdays.contains(&candidate_day) {
        return Some(candidate_ms);
    }
    for _ in 0..7 {
        date = date.tomorrow().ok()?;
        let next_day = date.weekday().to_sunday_zero_offset() as u8;
        if weekdays.contains(&next_day) {
            let zdt = date.at(0, 0, 0, 0).to_zoned_datetime(tz).ok()?;
            return Some(zdt.timestamp().as_millisecond());
        }
    }
    None
}

impl Engine {
    pub async fn tick_stewards(self: &Arc<Self>) {
        self.patrol_due_stewards().await;
        self.report_due_stewards().await;
    }

    pub async fn patrol_due_stewards(self: &Arc<Self>) {
        let now = self.clock().now_ms();
        let due = match self.store().list_due_stewards(now) {
            Ok(list) => list,
            Err(error) => {
                tracing::warn!(%error, "could not query due stewards");
                return;
            }
        };
        for stored in due {
            if !is_due(&stored.record, now) {
                continue;
            }
            let project_id = stored.record.project_id;
            if let Err(error) = self.run_steward_patrol(&project_id, false).await {
                tracing::warn!(project = %project_id, %error, "scheduled steward patrol failed");
            }
        }
    }

    pub async fn report_due_stewards(self: &Arc<Self>) {
        let now = self.clock().now_ms();
        let due = match self.store().list_due_steward_reports(now) {
            Ok(list) => list,
            Err(error) => {
                tracing::warn!(%error, "could not query due steward reports");
                return;
            }
        };
        for stored in due {
            self.process_due_steward_report(stored, now).await;
        }
    }

    async fn process_due_steward_report(
        self: &Arc<Self>,
        stored: crate::store::steward::StoredSteward,
        now: Timestamp,
    ) {
        let Some(schedule) = &stored.record.report_schedule else {
            return;
        };
        let Ok(tz) = validate_timezone(&stored.record.timezone) else {
            return;
        };
        let project_id = stored.record.project_id.clone();
        let action = match evaluate_due(
            schedule,
            &tz,
            stored.record.enabled,
            stored.record.next_report_at,
            stored.record.last_report_scheduled_for,
            now,
        ) {
            Ok(action) => action,
            Err(error) => {
                tracing::warn!(project = %project_id, %error, "steward report schedule evaluation failed");
                return;
            }
        };
        match action {
            DueAction::None => {}
            DueAction::Advance {
                next_run_at,
                disable,
            } => {
                let next = if disable { None } else { next_run_at };
                if let Ok(updated) = self.store().update_steward_report_state(
                    &project_id,
                    Some(next),
                    None,
                    None,
                    None,
                    now,
                ) {
                    self.hub().publish_env(&EnvEvent::StewardUpdated {
                        summary: updated.record.summary(updated.last_digest),
                    });
                }
            }
            DueAction::Missed {
                scheduled_for,
                next_run_at,
            } => {
                if let Ok(updated) = self.store().update_steward_report_state(
                    &project_id,
                    Some(next_run_at),
                    Some(scheduled_for),
                    None,
                    None,
                    now,
                ) {
                    self.hub().publish_env(&EnvEvent::StewardUpdated {
                        summary: updated.record.summary(updated.last_digest),
                    });
                }
            }
            DueAction::Run {
                scheduled_for,
                next_run_at,
                disable,
            } => {
                let next = if disable { None } else { next_run_at };
                let stale = stored
                    .record
                    .last_patrol_at
                    .is_none_or(|last| now.saturating_sub(last) > STALE_REPORT_PATROL_MS);
                let auto_executed = if stale {
                    match self.run_steward_patrol(&project_id, false).await {
                        Ok(report) => report.auto_executed,
                        Err(error) => {
                            tracing::warn!(project = %project_id, %error, "pre-report steward patrol failed");
                            0
                        }
                    }
                } else {
                    0
                };
                if let Err(error) = self
                    .deliver_steward_briefing(
                        &project_id,
                        auto_executed,
                        Some(next),
                        Some(scheduled_for),
                        false,
                        now,
                    )
                    .await
                {
                    tracing::warn!(project = %project_id, %error, "scheduled steward briefing failed");
                }
            }
        }
    }

    pub fn start_steward_patrol(self: &Arc<Self>) {
        if let Err(error) = self.scheduler().register_internal_job(
            STEWARD_PATROL_JOB_ID,
            TaskSchedule::Interval {
                every_ms: MIN_INTERVAL_MS,
            },
            Some("UTC".to_owned()),
            self.clock().now_ms(),
            Arc::new(|engine| {
                Box::pin(async move {
                    engine.tick_stewards().await;
                })
            }),
        ) {
            tracing::warn!(%error, "could not register steward patrol job");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_respects_weekdays_and_interval() {
        let friday_late = "2026-01-09T23:30:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond();
        assert_eq!(weekday_in_tz(friday_late, "UTC"), Some(5));
        let next = next_patrol_at(friday_late, 60, &[1, 2, 3, 4, 5], "UTC").unwrap();
        assert_eq!(weekday_in_tz(next, "UTC"), Some(1));

        let monday_morning = next + 60_000;
        let mut record = StewardRecord::disabled("prj_1".into(), monday_morning);
        record.enabled = true;
        record.next_patrol_at = Some(next);
        assert!(is_due(&record, monday_morning));
        assert!(!is_due(&record, friday_late + 24 * 3600 * 1000));
    }
}
