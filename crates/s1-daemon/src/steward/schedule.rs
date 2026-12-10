use std::sync::Arc;
use std::time::Duration;

use s1_protocol::model::Timestamp;
use s1_protocol::steward::{MIN_PATROL_INTERVAL_MINUTES, StewardRecord};
use time::{OffsetDateTime, Time};

use crate::engine::Engine;

const SCHEDULER_TICK: Duration = Duration::from_secs(60);
const DAY_SECONDS: i64 = 86_400;

pub(crate) fn weekday_utc(ts_ms: Timestamp) -> Option<u8> {
    let dt = OffsetDateTime::from_unix_timestamp(ts_ms.div_euclid(1000)).ok()?;
    Some(dt.weekday().number_days_from_sunday())
}

pub(crate) fn is_due(record: &StewardRecord, now_ms: Timestamp) -> bool {
    if !record.enabled || record.weekdays.is_empty() {
        return false;
    }
    let Some(day) = weekday_utc(now_ms) else {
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
) -> Option<Timestamp> {
    if weekdays.is_empty() {
        return None;
    }
    let interval_ms = i64::from(interval_minutes.max(MIN_PATROL_INTERVAL_MINUTES)) * 60_000;
    let candidate_ms = from_ms.saturating_add(interval_ms);
    let candidate_dt = OffsetDateTime::from_unix_timestamp(candidate_ms.div_euclid(1000)).ok()?;
    let candidate_day = candidate_dt.weekday().number_days_from_sunday();
    if weekdays.contains(&candidate_day) {
        return Some(candidate_ms);
    }
    let midnight = candidate_dt.replace_time(Time::MIDNIGHT);
    for offset in 1..=7 {
        let next_dt = midnight + time::Duration::seconds(offset * DAY_SECONDS);
        let next_day = next_dt.weekday().number_days_from_sunday();
        if weekdays.contains(&next_day) {
            return Some(next_dt.unix_timestamp() * 1000);
        }
    }
    None
}

impl Engine {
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
            if let Err(error) = self.run_steward_patrol(&project_id).await {
                tracing::warn!(project = %project_id, %error, "scheduled steward patrol failed");
            }
        }
    }

    pub fn start_steward_patrol(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let mut closing = self.closing();
        tokio::spawn(async move {
            tokio::select! {
                _ = closing.wait_for(|closed| *closed) => {}
                () = run_steward_loop(weak) => {}
            }
        });
    }
}

async fn run_steward_loop(weak: std::sync::Weak<Engine>) {
    let mut interval = tokio::time::interval(SCHEDULER_TICK);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let Some(engine) = weak.upgrade() else {
            break;
        };
        engine.patrol_due_stewards().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_respects_weekdays_and_interval() {
        let friday_late = time::Date::from_calendar_date(2026, time::Month::January, 9)
            .unwrap()
            .with_hms(23, 30, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
            * 1000;
        let dt = OffsetDateTime::from_unix_timestamp(friday_late / 1000).unwrap();
        assert_eq!(dt.weekday(), time::Weekday::Friday);
        let next = next_patrol_at(friday_late, 60, &[1, 2, 3, 4, 5]).unwrap();
        let next_dt = OffsetDateTime::from_unix_timestamp(next / 1000).unwrap();
        assert_eq!(next_dt.weekday(), time::Weekday::Monday);

        let monday_morning = next + 60_000;
        let mut record = StewardRecord::disabled("prj_1".into(), monday_morning);
        record.enabled = true;
        record.next_patrol_at = Some(next);
        assert!(is_due(&record, monday_morning));
        assert!(!is_due(&record, friday_late + 24 * 3600 * 1000));
    }
}
