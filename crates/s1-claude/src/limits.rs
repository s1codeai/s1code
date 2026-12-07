use s1_protocol::model::{LimitWindow, LimitWindowKind, Timestamp, UsageLimits};
use s1_provider::json::str_of;
use serde_json::Value;

pub fn claude_window(kind: LimitWindowKind, window: &Value) -> Option<LimitWindow> {
    let utilization = window.get("utilization")?.as_f64()?;
    let reset = window.get("resetsAt").and_then(Value::as_i64);
    Some(LimitWindow::new(kind, utilization * 100.0, reset))
}

pub fn claude_window_kind(name: &str) -> Option<LimitWindowKind> {
    match name {
        "five_hour" => Some(LimitWindowKind::FiveHour),
        "seven_day" => Some(LimitWindowKind::Weekly),
        _ => None,
    }
}

pub fn usage_limits(frame: &Value, now: Timestamp) -> Option<UsageLimits> {
    let info = frame.get("rate_limit_info")?;
    let mut windows: Vec<_> = info
        .get("unifiedWindows")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, window)| claude_window(claude_window_kind(name)?, window))
        .collect();
    if windows.is_empty()
        && let Some(kind) = str_of(info, "rateLimitType").and_then(claude_window_kind)
        && let Some(window) = claude_window(kind, info)
    {
        windows.push(window);
    }
    if windows.is_empty() {
        return None;
    }
    Some(UsageLimits::from_windows(None, windows, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rate_limit_event_reports_unified_windows() {
        let frame = json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1796490000,"rateLimitType":"seven_day","utilization":0.93,"unifiedWindows":{"seven_day":{"utilization":0.93,"resetsAt":1796490000,"status":"allowed_warning"},"five_hour":{"utilization":0.341,"resetsAt":1796400000},"seven_day_opus":{"utilization":0.5}}}});
        let limits = usage_limits(&frame, 7).unwrap();
        assert_eq!(
            limits.windows,
            vec![
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    used_percent: 34,
                    resets_at: Some(1_796_400_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    used_percent: 93,
                    resets_at: Some(1_796_490_000_000)
                },
            ]
        );
        let flat = json!({"rate_limit_info":{"rateLimitType":"five_hour","utilization":0.2,"resetsAt":10}});
        assert_eq!(usage_limits(&flat, 7).unwrap().windows[0].used_percent, 20);
        assert!(usage_limits(&json!({"rate_limit_info":{"status":"rejected"}}), 7).is_none());
    }
}
