use s1_protocol::model::{LimitWindow, LimitWindowKind, Timestamp, UsageLimits, parse_timestamp};
use s1_provider::json::{str_of, text_of};
use serde_json::Value;

fn window(name: &str, used: f64, reset: Option<i64>) -> Option<LimitWindow> {
    let (kind, scope) = match name {
        "five_hour" => (LimitWindowKind::FiveHour, None),
        "seven_day" => (LimitWindowKind::Weekly, None),
        "seven_day_opus" => (LimitWindowKind::Weekly, Some("Opus")),
        "seven_day_sonnet" => (LimitWindowKind::Weekly, Some("Sonnet")),
        "seven_day_fable" => (LimitWindowKind::Weekly, Some("Fable")),
        "seven_day_oauth_apps" => (LimitWindowKind::Weekly, Some("OAuth")),
        _ => return None,
    };
    let mut result = LimitWindow::new(kind, used, reset);
    result.scope = scope.map(str::to_owned);
    Some(result)
}

fn stream_window(name: &str, data: &Value) -> Option<LimitWindow> {
    window(
        name,
        data["utilization"].as_f64()? * 100.0,
        data["resetsAt"].as_i64(),
    )
}

fn monthly_spend(data: &Value) -> Option<f64> {
    let spend = &data["spend"];
    let used = &spend["used"];
    let limit = &spend["limit"];
    if spend["enabled"] == true
        && text_of(used, "currency").is_some()
        && used["currency"] == limit["currency"]
        && used["exponent"].is_u64()
        && used["exponent"] == limit["exponent"]
        && let Some(used) = used["amount_minor"].as_u64()
        && let Some(cap) = limit["amount_minor"].as_u64().filter(|v| *v > 0)
    {
        return Some(used as f64 * 100.0 / cap as f64);
    }
    let extra = &data["extra_usage"];
    if extra["is_enabled"] != true {
        return None;
    }
    if let Some(used) = extra["used_credits"].as_f64().filter(|v| *v >= 0.0)
        && let Some(cap) = extra["monthly_limit"].as_f64().filter(|v| *v > 0.0)
    {
        return Some(used * 100.0 / cap);
    }
    extra["utilization"].as_f64().filter(|v| *v >= 0.0)
}

pub fn probe_limits(response: &Value, now: Timestamp) -> Option<UsageLimits> {
    if response["rate_limits_available"] != true {
        return None;
    }
    let data = &response["rate_limits"];
    let reset = |row: &Value| text_of(row, "resets_at").and_then(parse_timestamp);
    let mut windows: Vec<_> = data
        .as_object()?
        .iter()
        .filter_map(|(name, row)| window(name, row["utilization"].as_f64()?, reset(row)))
        .collect();
    for row in data["model_scoped"].as_array().into_iter().flatten() {
        if let (Some(name), Some(used)) =
            (text_of(row, "display_name"), row["utilization"].as_f64())
        {
            let mut weekly = LimitWindow::new(LimitWindowKind::Weekly, used, reset(row));
            weekly.scope = Some(name.to_owned());
            windows.push(weekly);
        }
    }
    if let Some(percent) = monthly_spend(data) {
        windows.push(LimitWindow::new(LimitWindowKind::Monthly, percent, None));
    }
    Some(UsageLimits::from_windows(None, windows, now))
}

pub fn usage_limits(frame: &Value, now: Timestamp) -> Option<UsageLimits> {
    let info = frame.get("rate_limit_info")?;
    let mut windows: Vec<_> = info
        .get("unifiedWindows")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, window)| stream_window(name, window))
        .collect();
    if windows.is_empty()
        && let Some(window) =
            str_of(info, "rateLimitType").and_then(|name| stream_window(name, info))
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
    fn probe_keeps_scopes_independent_and_validates_monthly_units() {
        let mut usage = json!({"rate_limits_available": true, "rate_limits": {
            "seven_day": {"utilization": 15},
            "seven_day_opus": {"utilization": 18},
            "model_scoped": [{"display_name":"Opus","utilization":21}, {"display_name":"Fable","utilization":null}],
            "spend": {"enabled":true, "used":{"currency":"USD","exponent":2,"amount_minor":1200},
                "limit":{"currency":"USD","exponent":2,"amount_minor":3000}}
        }});
        let limits = probe_limits(&usage, 1).unwrap();
        assert_eq!(
            limits
                .windows
                .iter()
                .map(|w| (w.kind, w.scope.as_deref(), w.used_percent))
                .collect::<Vec<_>>(),
            [
                (LimitWindowKind::Weekly, None, 15),
                (LimitWindowKind::Weekly, Some("Opus"), 21),
                (LimitWindowKind::Monthly, None, 40)
            ]
        );
        usage["rate_limits"]["spend"]["used"]["currency"] = json!("CAD");
        assert!(monthly_spend(&usage["rate_limits"]).is_none());
        usage["rate_limits"]["extra_usage"] =
            json!({"is_enabled":true,"used_credits":4,"monthly_limit":8});
        assert_eq!(monthly_spend(&usage["rate_limits"]), Some(50.0));
        usage["rate_limits_available"] = json!(false);
        assert!(probe_limits(&usage, 1).is_none());
    }

    #[test]
    fn rate_limit_event_reports_unified_windows() {
        let frame = json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1796490000,"rateLimitType":"seven_day","utilization":0.93,"unifiedWindows":{"seven_day":{"utilization":0.93,"resetsAt":1796490000,"status":"allowed_warning"},"five_hour":{"utilization":0.341,"resetsAt":1796400000},"seven_day_opus":{"utilization":0.5}}}});
        let limits = usage_limits(&frame, 7).unwrap();
        assert_eq!(
            limits.windows,
            vec![
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 34,
                    resets_at: Some(1_796_400_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 93,
                    resets_at: Some(1_796_490_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    duration_minutes: None,
                    budget: None,
                    scope: Some("Opus".into()),
                    used_percent: 50,
                    resets_at: None
                },
            ]
        );
        let flat = json!({"rate_limit_info":{"rateLimitType":"five_hour","utilization":0.2,"resetsAt":10}});
        assert_eq!(usage_limits(&flat, 7).unwrap().windows[0].used_percent, 20);
        assert!(usage_limits(&json!({"rate_limit_info":{"status":"rejected"}}), 7).is_none());
    }
}
