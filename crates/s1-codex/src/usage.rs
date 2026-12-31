use s1_protocol::context::ContextReport;
use s1_protocol::event::Usage;
use s1_protocol::model::{LimitWindow, LimitWindowKind, Timestamp, UsageLimits};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Breakdown {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
}

impl Breakdown {
    fn from(value: Option<&Value>) -> Option<Self> {
        let value = value?;
        let field = |key: &str| value.get(key).and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
        Some(Self {
            input: field("inputTokens"),
            cached: field("cachedInputTokens"),
            cache_write: field("cacheWriteInputTokens"),
            output: field("outputTokens"),
            reasoning: field("reasoningOutputTokens"),
        })
    }

    fn regressed(&self, previous: &Self) -> bool {
        self.input < previous.input
            || self.cached < previous.cached
            || self.cache_write < previous.cache_write
            || self.output < previous.output
            || self.reasoning < previous.reasoning
    }

    fn minus(&self, previous: &Self) -> Self {
        Self {
            input: self.input - previous.input,
            cached: self.cached - previous.cached,
            cache_write: self.cache_write - previous.cache_write,
            output: self.output - previous.output,
            reasoning: self.reasoning - previous.reasoning,
        }
    }
}

pub fn context_report(token_usage: &Value) -> Option<ContextReport> {
    let last = token_usage.get("last")?;
    let field = |key: &str| last.get(key).and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
    let window = token_usage
        .get("modelContextWindow")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0) as u64;
    let input = field("inputTokens");
    let output = field("outputTokens");
    let used = match field("totalTokens") {
        0 => input + output,
        total => total,
    };
    ContextReport::from_turn_tokens(
        used,
        window,
        field("cachedInputTokens"),
        input,
        output,
        field("reasoningOutputTokens"),
    )
}

#[derive(Debug, Default)]
pub struct TurnUsage {
    baseline: Option<Breakdown>,
    active: Option<String>,
    total: Breakdown,
    observed: bool,
    context_tokens: Option<u64>,
    context_window: Option<u64>,
}

impl TurnUsage {
    pub fn begin(&mut self, turn_id: &str, fresh: bool) {
        if self.active.as_deref() == Some(turn_id) {
            return;
        }
        self.active = Some(turn_id.to_owned());
        if fresh {
            self.total = Breakdown::default();
            self.observed = false;
            self.context_tokens = None;
            self.context_window = None;
        }
    }

    pub fn update(&mut self, turn_id: &str, token_usage: &Value) -> Option<u64> {
        let current = Breakdown::from(token_usage.get("total"))?;
        if self.active.as_deref() != Some(turn_id) {
            self.baseline = Some(current);
            return None;
        }
        let last = Breakdown::from(token_usage.get("last")).unwrap_or_default();
        if last.input > 0 {
            self.context_tokens = Some(last.input);
        }
        if let Some(window) = token_usage
            .get("modelContextWindow")
            .and_then(Value::as_i64)
            .filter(|w| *w > 0)
        {
            self.context_window = Some(window as u64);
        }
        let delta = match &self.baseline {
            Some(previous) if !current.regressed(previous) => current.minus(previous),
            _ => last,
        };
        self.baseline = Some(current);
        if delta != Breakdown::default() {
            self.observed = true;
        }
        self.total.input += delta.input;
        self.total.cached += delta.cached;
        self.total.cache_write += delta.cache_write;
        self.total.output += delta.output;
        self.total.reasoning += delta.reasoning;
        Some(delta.output)
    }

    pub fn complete(&mut self) -> Usage {
        self.active = None;
        let mut usage = if self.observed {
            Usage {
                input_tokens: Some(self.total.input),
                output_tokens: Some(self.total.output),
                cache_read_tokens: Some(self.total.cached),
                cache_write_tokens: Some(self.total.cache_write),
                ..Usage::default()
            }
        } else {
            Usage::default()
        };
        usage.context_tokens = self.context_tokens.take();
        usage.context_window = self.context_window.take();
        self.total = Breakdown::default();
        self.observed = false;
        usage
    }
}

fn limit_window(window: &Value, fallback: LimitWindowKind) -> Option<LimitWindow> {
    let used = window.get("usedPercent")?.as_f64()?;
    let minutes = match window.get("windowDurationMins") {
        None | Some(Value::Null) => None,
        Some(value) => Some(u32::try_from(value.as_u64()?).ok()?).filter(|v| *v > 0),
    };
    let kind = match minutes {
        Some(300) => LimitWindowKind::FiveHour,
        Some(10080) => LimitWindowKind::Weekly,
        Some(43200) => LimitWindowKind::Monthly,
        Some(_) => LimitWindowKind::Session,
        None => fallback,
    };
    let reset = window.get("resetsAt").and_then(Value::as_i64);
    let mut window = LimitWindow::new(kind, used, reset);
    if kind == LimitWindowKind::Session {
        window.duration_minutes = minutes;
    }
    Some(window)
}

pub fn usage_limits(snapshot: &Value, now: Timestamp) -> Option<UsageLimits> {
    if snapshot["limitId"]
        .as_str()
        .is_some_and(|id| !id.is_empty() && id != "codex")
    {
        return None;
    }
    let primary = if matches!(snapshot["planType"].as_str(), Some("free" | "go")) {
        LimitWindowKind::Monthly
    } else {
        LimitWindowKind::Session
    };
    let mut windows: Vec<LimitWindow> =
        [("primary", primary), ("secondary", LimitWindowKind::Weekly)]
            .into_iter()
            .filter_map(|(field, fallback)| limit_window(snapshot.get(field)?, fallback))
            .collect();
    let individual = &snapshot["individualLimit"];
    if let Some(remaining) = individual["remainingPercent"].as_f64() {
        let mut credit = LimitWindow::new(
            LimitWindowKind::Monthly,
            100.0 - remaining,
            individual["resetsAt"].as_i64(),
        );
        credit.scope = Some("credits".into());
        windows.push(credit);
    }
    let plan = snapshot
        .get("planType")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if windows.is_empty() && plan.is_none() {
        return None;
    }
    Some(UsageLimits::from_windows(plan, windows, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_account_ignores_model_ticks_and_keeps_the_monthly_allowance() {
        let mut snapshot =
            json!({"limitId":"codex_other","planType":"free","primary":{"usedPercent":22}});
        assert!(usage_limits(&snapshot, 10).is_none());
        snapshot["limitId"] = json!("codex");
        let limits = usage_limits(&snapshot, 10).unwrap();
        assert_eq!(limits.windows[0].kind.as_str(), "monthly");
    }

    #[test]
    fn context_report_uses_the_last_request_and_the_window() {
        let report = context_report(&json!({
            "total": {"totalTokens": 90000, "inputTokens": 80000, "cachedInputTokens": 0, "outputTokens": 10000, "reasoningOutputTokens": 0},
            "last": {"totalTokens": 21000, "inputTokens": 20000, "cachedInputTokens": 15000, "cacheWriteInputTokens": 0, "outputTokens": 1000, "reasoningOutputTokens": 400},
            "modelContextWindow": 258400
        }))
        .unwrap();
        assert_eq!((report.used, report.window), (21000, 258400));
        let total: u64 = report
            .slices
            .iter()
            .filter(|s| s.kind != s1_protocol::context::ContextKind::FreeSpace)
            .map(|s| s.tokens)
            .sum();
        assert_eq!(total, 21000);
        let windowless =
            context_report(&json!({"last": {"inputTokens": 5}, "modelContextWindow": null}))
                .unwrap();
        assert_eq!((windowless.used, windowless.window), (5, 0));
        assert_eq!(context_report(&json!({"last": {}})), None);
    }

    fn usage(total: (u64, u64), last: (u64, u64)) -> Value {
        json!({
            "total": { "totalTokens": total.0 + total.1, "inputTokens": total.0, "cachedInputTokens": 0,
                       "cacheWriteInputTokens": 0, "outputTokens": total.1, "reasoningOutputTokens": 0 },
            "last": { "totalTokens": last.0 + last.1, "inputTokens": last.0, "cachedInputTokens": 0,
                      "cacheWriteInputTokens": 0, "outputTokens": last.1, "reasoningOutputTokens": 0 },
            "modelContextWindow": 258400
        })
    }

    #[test]
    fn first_update_uses_last_then_deltas_of_total() {
        let mut state = TurnUsage::default();
        state.begin("t1", true);
        let outputs = [
            state.update("t1", &usage((22438, 288), (22438, 288))),
            state.update("t1", &usage((45221, 315), (22783, 27))),
            state.update("other", &usage((45221, 315), (22783, 27))),
        ];
        assert_eq!(outputs, [Some(288), Some(27), None]);
        assert_eq!(
            state.complete(),
            Usage {
                input_tokens: Some(45221),
                output_tokens: Some(315),
                context_tokens: Some(22783),
                context_window: Some(258400),
                cache_read_tokens: Some(0),
                cache_write_tokens: Some(0),
                ..Usage::default()
            }
        );
    }

    #[test]
    fn updates_for_other_turns_only_move_the_baseline() {
        let mut state = TurnUsage::default();
        state.update("old", &usage((100, 10), (100, 10)));
        state.begin("t2", true);
        state.update("old", &usage((150, 12), (50, 2)));
        state.update("t2", &usage((200, 20), (50, 8)));
        assert_eq!(
            state.complete(),
            Usage {
                input_tokens: Some(50),
                output_tokens: Some(8),
                context_tokens: Some(50),
                context_window: Some(258400),
                cache_read_tokens: Some(0),
                cache_write_tokens: Some(0),
                ..Usage::default()
            }
        );
        state.begin("t3", true);
        assert_eq!(state.complete(), Usage::default());
    }

    #[test]
    fn rate_limit_snapshot_keeps_independent_short_windows() {
        let limits = usage_limits(
            &json!({
                "planType": "plus",
                "primary": {"usedPercent": 21, "windowDurationMins": 15},
                "secondary": {"usedPercent": 88, "windowDurationMins": 60}
            }),
            1,
        )
        .unwrap();
        assert_eq!(
            limits
                .windows
                .iter()
                .map(|w| w.used_percent)
                .collect::<Vec<_>>(),
            [21, 88]
        );
        assert!(
            limits
                .windows
                .iter()
                .all(|w| w.kind == LimitWindowKind::Session)
        );
        assert_eq!(
            limits
                .windows
                .iter()
                .map(|w| w.duration_minutes)
                .collect::<Vec<_>>(),
            [Some(15), Some(60)]
        );
    }

    #[test]
    fn rate_limit_snapshot_uses_only_the_windows_present_on_the_account() {
        let mut snapshot = json!({"planType":"pro", "primary":{"usedPercent": 14, "windowDurationMins": 10080}, "secondary":null});
        let windows = |s: &Value| {
            usage_limits(s, 1)
                .unwrap()
                .windows
                .into_iter()
                .map(|w| w.kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(windows(&snapshot), [LimitWindowKind::Weekly]);
        snapshot["planType"] = json!("plus");
        snapshot["secondary"] = snapshot["primary"].take();
        snapshot["primary"] = json!({"usedPercent":10, "windowDurationMins":300});
        assert_eq!(
            windows(&snapshot),
            [LimitWindowKind::FiveHour, LimitWindowKind::Weekly]
        );
        snapshot["primary"] = Value::Null;
        assert_eq!(windows(&snapshot), [LimitWindowKind::Weekly]);
        snapshot["secondary"] = Value::Null;
        assert!(windows(&snapshot).is_empty());
        snapshot["primary"] = json!({"usedPercent": 20});
        assert_eq!(windows(&snapshot), [LimitWindowKind::Session]);
        snapshot["primary"] = json!({"usedPercent": 0, "windowDurationMins": 43200});
        snapshot["individualLimit"] = json!({"remainingPercent": 90});
        let limits = usage_limits(&snapshot, 3).unwrap();
        assert_eq!(limits.windows[0].kind, LimitWindowKind::Monthly);
        assert_eq!(limits.windows[1].scope.as_deref(), Some("credits"));
    }

    #[test]
    fn rate_limit_snapshot_maps_windows_by_duration() {
        let snapshot = json!({
            "limitId": "codex", "planType": "plus",
            "primary": { "usedPercent": 12.4, "windowDurationMins": 300, "resetsAt": 1_796_490_000 },
            "secondary": { "usedPercent": 41.0, "windowDurationMins": 10080, "resetsAt": null },
            "credits": null
        });
        let limits = usage_limits(&snapshot, 5).unwrap();
        assert_eq!(limits.plan.as_deref(), Some("plus"));
        assert_eq!(limits.updated_at, 5);
        assert_eq!(
            limits.windows,
            vec![
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 12,
                    resets_at: Some(1_796_490_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    duration_minutes: None,
                    budget: None,
                    scope: None,
                    used_percent: 41,
                    resets_at: None
                },
            ]
        );
        assert!(
            usage_limits(
                &json!({ "primary": null, "secondary": null, "planType": null }),
                5
            )
            .is_none()
        );
    }
}
