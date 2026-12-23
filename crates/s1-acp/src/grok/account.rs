use std::io;
use std::time::Duration;

use s1_protocol::model::{
    LimitWindow, LimitWindowKind, Timestamp, UsageLimits, now_ms, parse_timestamp,
};
use s1_provider::json::{owned_text_of, str_of, text_of};
use s1_provider::{ProviderAccount, ProviderStatus};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::peer::Peer;

const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(8);
const USAGE_METHODS: [&str; 2] = ["_x.ai/account/usage", "_x.ai/billing"];

pub(super) async fn describe<W, R>(peer: &mut Peer<W, R>, status: &mut ProviderStatus)
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let asked = async {
        let subscription = peer
            .exchange("_x.ai/auth/check_subscription", json!({}))
            .await?;
        status.account = account(&subscription.unwrap_or_default()["meta"]);
        for method in USAGE_METHODS {
            if let Ok(report) = peer.exchange(method, json!({})).await? {
                status.limits = limits(&report, now_ms());
                break;
            }
        }
        io::Result::Ok(())
    };
    let _ = tokio::time::timeout(ACCOUNT_TIMEOUT, asked).await;
}

fn account(meta: &Value) -> ProviderAccount {
    ProviderAccount {
        kind: owned_text_of(meta, "subscription_tier"),
        label: text_of(meta, "subscription_tier").map(plan_name),
        email: owned_text_of(meta, "email"),
    }
}

fn plan_name(tier: &str) -> String {
    match tier {
        "supergrok_lite" => "SuperGrok Lite",
        "supergrok" => "SuperGrok",
        "supergrok_plus" => "SuperGrok Plus",
        "supergrok_heavy" => "SuperGrok Heavy",
        "x_basic" => "X Basic",
        "x_premium" => "X Premium",
        "x_premium_plus" => "X Premium+",
        other => other,
    }
    .to_owned()
}

fn limits(report: &Value, now: Timestamp) -> Option<UsageLimits> {
    let window = if report["kind"] == "planUsage" {
        plan_window(report)
    } else {
        billing_window(&report["config"])
    }?;
    Some(UsageLimits::from_windows(None, vec![window], now))
}

fn plan_window(report: &Value) -> Option<LimitWindow> {
    let kind = match str_of(report, "period")? {
        "weekly" => LimitWindowKind::Weekly,
        "monthly" => LimitWindowKind::Monthly,
        _ => return None,
    };
    let used = report["usedPercent"].as_f64()?;
    Some(LimitWindow::new(kind, used, report["resetsAtMs"].as_i64()))
}

fn billing_window(config: &Value) -> Option<LimitWindow> {
    let period = &config["currentPeriod"];
    let kind = match str_of(period, "type")? {
        "USAGE_PERIOD_TYPE_WEEKLY" => LimitWindowKind::Weekly,
        "USAGE_PERIOD_TYPE_MONTHLY" => LimitWindowKind::Monthly,
        _ => return None,
    };
    let start = str_of(period, "start").and_then(parse_timestamp);
    let end = str_of(period, "end").and_then(parse_timestamp);
    let used = match &config["creditUsagePercent"] {
        Value::Null if start? < end? => 0.0,
        used => used.as_f64()?,
    };
    Some(LimitWindow::new(kind, used, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEEK_END: i64 = 1_798_329_600_000;

    fn window(report: Value) -> Option<LimitWindow> {
        limits(&report, 1).map(|limits| limits.windows[0].clone())
    }

    fn billing(used: Value, kind: &str) -> Value {
        json!({"config": {
            "creditUsagePercent": used,
            "currentPeriod": {"type": kind, "start": "2026-12-20T00:00:00Z", "end": "2026-12-27T00:00:00Z"},
            "onDemandCap": {"val": 0},
            "prepaidBalance": {"val": 0},
            "isUnifiedBillingUser": true
        }})
    }

    #[test]
    fn both_generations_report_one_plan_window() {
        let recorded = window(billing(json!(37.5), "USAGE_PERIOD_TYPE_WEEKLY")).unwrap();
        assert_eq!(recorded.kind, LimitWindowKind::Weekly);
        assert_eq!(recorded.used_percent, 38);
        assert_eq!(recorded.resets_at, Some(WEEK_END));

        let plan = window(json!({
            "kind": "planUsage", "period": "monthly", "usedPercent": 12, "resetsAtMs": WEEK_END,
        }))
        .unwrap();
        assert_eq!(plan.kind, LimitWindowKind::Monthly);
        assert_eq!(plan.used_percent, 12);
        assert_eq!(plan.resets_at, Some(WEEK_END));
    }

    #[test]
    fn a_missing_share_of_a_known_period_is_zero() {
        let unused = window(billing(Value::Null, "USAGE_PERIOD_TYPE_WEEKLY")).unwrap();
        assert_eq!(unused.used_percent, 0);
        assert_eq!(
            window(json!({"config": {"currentPeriod": {"type": "USAGE_PERIOD_TYPE_WEEKLY"}}})),
            None
        );
    }

    #[test]
    fn accounts_without_a_plan_meter_show_none() {
        for report in [
            json!({"kind": "modelEndpoint"}),
            json!({"kind": "apiKey"}),
            json!({"kind": "managedByTeam"}),
            json!({"kind": "noBillingData"}),
            json!({"kind": "planUsage", "period": "daily", "usedPercent": 3}),
            billing(json!(10), "USAGE_PERIOD_TYPE_UNSPECIFIED"),
            Value::Null,
        ] {
            assert_eq!(limits(&report, 1), None, "{report}");
        }
    }

    #[test]
    fn the_account_names_its_plan_the_way_grok_does() {
        let signed_in = account(&json!({
            "email": "someone@example.invalid", "auth_mode": "Oidc", "subscription_tier": "x_premium_plus",
        }));
        assert_eq!(signed_in.email.as_deref(), Some("someone@example.invalid"));
        assert_eq!(signed_in.label.as_deref(), Some("X Premium+"));
        let recorded = account(&json!({
            "email": "someone@example.invalid", "auth_mode": "Oidc", "subscription_tier": null,
        }));
        assert_eq!((recorded.kind, recorded.label), (None, None));
        assert_eq!(account(&Value::Null), ProviderAccount::default());
    }
}
