use std::time::Duration;

use jiff::civil::{Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, ToSpan, ZonedDateTime};
use s1_protocol::model::Timestamp;
use s1_protocol::workstream::routine::{RoutineSchedule, clock_time};

fn local(at: Timestamp, zone: &TimeZone) -> ZonedDateTime {
    jiff::Timestamp::from_millisecond(at)
        .unwrap_or_default()
        .to_zoned_datetime(zone.clone())
}

pub(crate) fn day_of(at: Timestamp) -> String {
    local(at, &TimeZone::system()).date().to_string()
}

pub(crate) fn stamp(at: Timestamp) -> String {
    local(at, &TimeZone::system())
        .strftime("%A %Y-%m-%d %H:%M")
        .to_string()
}

pub(crate) fn ago(at: Timestamp, now: Timestamp) -> String {
    let minutes = (now - at).max(0) / 60_000;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..2_880 => (minutes / 60, "hour"),
        _ => (minutes / 1_440, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

pub(crate) fn days_between(from: Timestamp, to: Timestamp) -> i32 {
    let day = |at| local(at, &TimeZone::system()).date();
    day(from).until(day(to)).map_or(0, |span| span.get_days())
}

pub(crate) fn passed(at: Timestamp, times: &[(i8, i8)]) -> usize {
    times.iter().filter(|time| !before(at, **time)).count()
}

pub(crate) fn hour_of(at: Timestamp) -> i8 {
    local(at, &TimeZone::system()).hour()
}

pub(crate) fn before(at: Timestamp, (hour, minute): (i8, i8)) -> bool {
    let at = local(at, &TimeZone::system());
    (at.hour(), at.minute()) < (hour, minute)
}

pub(crate) fn at_most(wait: Duration, from: Timestamp, times: &[(i8, i8)]) -> Duration {
    times
        .iter()
        .filter_map(|(hour, minute)| {
            let schedule = RoutineSchedule::At {
                time: format!("{hour:02}:{minute:02}"),
                weekdays: Vec::new(),
            };
            let left = next_run(&schedule, from)? - from;
            u64::try_from(left).ok().map(Duration::from_millis)
        })
        .fold(wait, Duration::min)
}

pub(crate) fn today() -> String {
    day_of(s1_protocol::model::now_ms())
}

pub(crate) fn next_run(schedule: &RoutineSchedule, after: Timestamp) -> Option<Timestamp> {
    next_in(schedule, after, &TimeZone::system())
}

fn allowed(weekdays: &[u8], day: Weekday) -> bool {
    weekdays.is_empty()
        || u8::try_from(day.to_monday_one_offset()).is_ok_and(|day| weekdays.contains(&day))
}

fn next_in(schedule: &RoutineSchedule, after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
    let from = local(after, zone);
    match schedule {
        RoutineSchedule::At { time, weekdays } => {
            let (hour, minute) = clock_time(time)?;
            let time = Time::new(hour, minute, 0, 0).ok()?;
            (0..=7)
                .filter_map(|days| from.date().checked_add(days.days()).ok())
                .filter(|date| allowed(weekdays, date.weekday()))
                .filter_map(|date| date.to_datetime(time).to_zoned_datetime(zone.clone()).ok())
                .map(|at| at.timestamp().as_millisecond())
                .find(|at| *at > after)
        }
        RoutineSchedule::Every { minutes, weekdays } => {
            let step = Span::new().minutes(i64::from(*minutes));
            let next = from.checked_add(step).ok()?;
            if allowed(weekdays, next.weekday()) {
                return Some(next.timestamp().as_millisecond());
            }
            (1..=7)
                .filter_map(|days| next.date().checked_add(days.days()).ok())
                .find(|date| allowed(weekdays, date.weekday()))
                .and_then(|date| date.to_zoned_datetime(zone.clone()).ok())
                .map(|at| at.timestamp().as_millisecond())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse::<ZonedDateTime>()
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    #[test]
    fn a_distance_is_told_in_its_largest_plain_unit() {
        for (minutes, told) in [
            (0, "just now"),
            (1, "1 minute ago"),
            (59, "59 minutes ago"),
            (60, "1 hour ago"),
            (14 * 60 + 50, "14 hours ago"),
            (47 * 60, "47 hours ago"),
            (48 * 60, "2 days ago"),
        ] {
            assert_eq!(ago(5, 5 + minutes * 60_000), told);
        }
        assert_eq!(ago(60_000, 0), "just now");
    }

    #[test]
    fn runs_land_on_the_next_allowed_time() {
        let zone = TimeZone::get("America/New_York").unwrap();
        let daily = |time: &str, weekdays: &[u8]| RoutineSchedule::At {
            time: time.into(),
            weekdays: weekdays.to_vec(),
        };
        let every = |minutes, weekdays: &[u8]| RoutineSchedule::Every {
            minutes,
            weekdays: weekdays.to_vec(),
        };
        let workdays = &[1, 2, 3, 4, 5];
        for (schedule, after, next) in [
            (
                daily("09:00", &[]),
                "2026-12-25T08:59[America/New_York]",
                "2026-12-25T09:00[America/New_York]",
            ),
            (
                daily("09:00", &[]),
                "2026-12-25T09:00[America/New_York]",
                "2026-12-26T09:00[America/New_York]",
            ),
            (
                daily("09:00", &[1]),
                "2026-12-25T10:00[America/New_York]",
                "2026-12-28T09:00[America/New_York]",
            ),
            (
                daily("02:30", &[]),
                "2027-03-13T12:00[America/New_York]",
                "2027-03-14T03:30[America/New_York]",
            ),
            (
                every(60, workdays),
                "2026-12-25T10:15[America/New_York]",
                "2026-12-25T11:15[America/New_York]",
            ),
            (
                every(60, workdays),
                "2026-12-25T23:30[America/New_York]",
                "2026-12-28T00:00[America/New_York]",
            ),
        ] {
            assert_eq!(
                next_in(&schedule, at(after), &zone),
                Some(at(next)),
                "{schedule:?} after {after}"
            );
        }
    }
}
