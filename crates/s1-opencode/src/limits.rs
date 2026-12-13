use std::time::Duration;

use s1_protocol::model::{
    LimitBudget, LimitWindow, LimitWindowKind, Timestamp, UsageLimits, now_ms, parse_timestamp,
};
use s1_provider::json::{owned_text_of, text_of};
use s1_provider::{Env, ProviderAccount};
use serde_json::{Value, json};

use crate::http::Client;

const TIMEOUT: Duration = Duration::from_secs(5);
type Report = (ProviderAccount, UsageLimits);

pub(super) async fn read(client: &Client, env: &Env) -> Option<Report> {
    let checked = now_ms();
    let (status, body) =
        tokio::time::timeout(TIMEOUT, client.get_json("/api/experimental/usage/limits"))
            .await
            .ok()?
            .ok()?;
    let server = if status.is_success() && !body.is_null() {
        Some(snapshot(body.get("data")?, checked)?)
    } else if matches!(status.as_u16(), 404 | 405) || (status.is_success() && body.is_null()) {
        None
    } else {
        return None;
    };
    if server
        .as_ref()
        .is_some_and(|(_, limits)| !limits.windows.is_empty())
    {
        return server;
    }
    if let Some(key) = env
        .get("OPENCODE_API_KEY")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        && let Some(report) = go_usage(key, checked).await
    {
        return Some(report);
    }
    server
}

async fn go_usage(key: &str, checked: Timestamp) -> Option<Report> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let response = client
        .get("https://opencode.ai/inference/go/v1/usage")
        .bearer_auth(key)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: Value = response.json().await.ok()?;
    let windows = go_windows(body.get("usage")?)?;
    if windows.is_empty() {
        return None;
    }
    let account = ProviderAccount {
        kind: Some("opencodeGo".into()),
        ..ProviderAccount::default()
    };
    Some((account, UsageLimits::from_windows(None, windows, checked)))
}

fn go_windows(go: &Value) -> Option<Vec<LimitWindow>> {
    let mut windows = Vec::new();
    for (key, kind) in [
        ("rolling", LimitWindowKind::FiveHour),
        ("weekly", LimitWindowKind::Weekly),
        ("monthly", LimitWindowKind::Monthly),
    ] {
        let Some(meter) = go.as_object()?.get(key).filter(|v| !v.is_null()) else {
            continue;
        };
        let limited = match meter.get("limited") {
            Some(value) => value.as_bool()?,
            None => match text_of(meter, "status")? {
                "ok" => false,
                "rate-limited" => true,
                _ => return None,
            },
        };
        let used = if limited {
            100.0
        } else {
            meter["percent"].as_f64()?
        };
        let reset = meter["resetsAt"]
            .as_i64()
            .or_else(|| parse_timestamp(meter["resetsAt"].as_str()?));
        let mut window = LimitWindow::new(kind, used, reset);
        window.scope = Some("Go".into());
        windows.push(window);
    }
    Some(windows)
}

fn snapshot(data: &Value, checked: Timestamp) -> Option<Report> {
    let mut windows = Vec::new();
    let mut account = ProviderAccount::default();
    if !data.is_null() {
        let workspace = data.get("workspace")?;
        text_of(workspace, "id")?;
        account.label = owned_text_of(workspace, "name");
        if let Some(go) = data.get("go").filter(|value| !value.is_null()) {
            windows = go_windows(go)?;
        }
        account.kind = Some(
            if windows.is_empty() {
                "opencodeConsole"
            } else {
                "opencodeGo"
            }
            .into(),
        );
        for budget in data["budgets"].as_array()? {
            windows.extend(budget_windows(budget)?);
        }
    }
    Some((account, UsageLimits::from_windows(None, windows, checked)))
}

fn budget_windows(budget: &Value) -> Option<Vec<LimitWindow>> {
    let id = text_of(budget, "id")?;
    let limit = budget["limit"].as_f64()?;
    let shared = match text_of(budget, "scope")? {
        "combined" => true,
        "each" => budget["shared"].as_bool()?,
        _ => return None,
    };
    let per_model = match text_of(budget, "per")? {
        "model" => true,
        "set" => false,
        _ => return None,
    };
    let models = match text_of(budget, "coverage")? {
        "models" => budget["models"].as_array()?.as_slice(),
        "all" => &[],
        _ => return None,
    };
    let window = |key: String, scope, spent: f64, most_used| {
        let percent = if limit > 0.0 {
            spent / limit * 100.0
        } else {
            100.0
        };
        let mut window = LimitWindow::new(
            LimitWindowKind::Budget,
            percent,
            budget["resetsAt"].as_i64(),
        );
        window.budget = Some(LimitBudget {
            id: key,
            shared,
            most_used,
        });
        window.scope = scope;
        window
    };
    if per_model && !models.is_empty() && models.iter().all(|model| model["spent"].is_number()) {
        return models
            .iter()
            .map(|model| {
                let key = json!([
                    id,
                    text_of(model, "providerID")?,
                    text_of(model, "modelID")?
                ]);
                Some(window(
                    key.to_string(),
                    Some(owned_text_of(model, "name")?),
                    model["spent"].as_f64()?,
                    false,
                ))
            })
            .collect();
    }
    let names = models
        .iter()
        .filter_map(|model| text_of(model, "name"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(vec![window(
        id.into(),
        (!names.is_empty()).then_some(names),
        budget["spent"].as_f64()?,
        per_model,
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_api_uses_iso_resets_and_skips_windows_not_reported() {
        let windows = go_windows(&json!({
            "rolling":{"status":"ok","percent":32,"resetsAt":"2026-11-21T15:00:00.000Z"},
            "weekly":{"status":"rate-limited","percent":95,"resetsAt":"2026-11-23T00:00:00.000Z"}
        }))
        .unwrap();
        assert_eq!(
            windows.iter().map(|w| w.used_percent).collect::<Vec<_>>(),
            [32, 100]
        );
        assert_eq!(
            windows[0].resets_at,
            parse_timestamp("2026-11-21T15:00:00Z")
        );
        assert_eq!(windows[1].kind, LimitWindowKind::Weekly);
    }

    #[test]
    fn unavailable_workspaces_clear_old_windows_and_malformed_responses_do_not() {
        for body in [Value::Null, json!({"workspace":{"id":"ws"},"budgets":[]})] {
            let (_, limits) = snapshot(&body, 4).unwrap();
            assert!(limits.windows.is_empty());
        }
        assert!(snapshot(&json!({}), 4).is_none());
        assert!(
            snapshot(
                &json!({"workspace":{"id":"ws"},"budgets":[{"scope":"unknown"}]}),
                4
            )
            .is_none()
        );
    }

    #[test]
    fn overlapping_budgets_stay_distinct_and_zero_spending_caps_are_exhausted() {
        let shared = json!({"id":"one","limit":0,"spent":0,"shared":true,"scope":"each","per":"set","coverage":"all","models":[]});
        let mut second = shared.clone();
        second["id"] = json!("two");
        second["limit"] = json!(10);
        let by_model = json!({"id":"three","limit":10,"spent":3,"shared":false,"scope":"each","per":"model","coverage":"models","models":[{"name":"A"},{"name":"B"}]});
        let response = json!({"workspace":{"id":"ws"},"budgets":[shared,second,by_model]});
        let (account, limits) = snapshot(&response, 4).unwrap();
        assert_eq!(account.kind.as_deref(), Some("opencodeConsole"));
        let windows = limits.windows;
        assert_eq!(
            windows.iter().map(|w| w.used_percent).collect::<Vec<_>>(),
            [100, 0, 30]
        );
        assert!(windows[0].budget.as_ref().unwrap().shared);
        assert!(windows[2].budget.as_ref().unwrap().most_used);
        assert_eq!(windows[2].scope.as_deref(), Some("A, B"));
    }
}
