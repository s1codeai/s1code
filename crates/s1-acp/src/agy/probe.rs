use std::process::{Output, Stdio};
use std::time::Duration;

use s1_protocol::model::{
    LimitWindow, LimitWindowKind, ModelInfo, UsageLimits, now_ms, parse_timestamp,
};
use s1_provider::json::text_of;
use s1_provider::process::agent_command;
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version};
use serde_json::Value;

use super::setup::{LOGIN_VERSION, cli_release};

const USAGE_VERSION: semver::Version = semver::Version::new(1, 5, 22);

async fn run(command: &LaunchCommand, args: &[impl AsRef<std::ffi::OsStr>]) -> Option<Output> {
    let output = agent_command(&command.program, &command.env)
        .args(args)
        .env_clear()
        .envs(&command.env)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(Duration::from_secs(10), output)
        .await
        .ok()?
        .ok()
}

fn account(command: &LaunchCommand, status: Option<&Output>) -> ProviderAccount {
    let has_env = |key| {
        command
            .env
            .get(key)
            .is_some_and(|value| !value.trim().is_empty())
    };
    let message = status
        .filter(|o| o.status.success())
        .and_then(|o| std::str::from_utf8(&o.stdout).ok())
        .unwrap_or_default()
        .trim();
    let google = message.ends_with("(Google OAuth).");
    let email = message
        .strip_prefix("Signed in as ")
        .and_then(|s| s.split_whitespace().next())
        .filter(|s| s.contains('@'))
        .map(str::to_owned);
    let kind = if !google && (has_env("GOOGLE_API_KEY") || has_env("GOOGLE_CLOUD_PROJECT")) {
        "agent-platform"
    } else if !google && has_env("GEMINI_API_KEY") {
        "gemini-api-key"
    } else {
        "oauth-personal"
    };
    ProviderAccount {
        kind: Some(kind.into()),
        email,
        label: None,
    }
}

fn limits(output: &Output) -> Option<UsageLimits> {
    let data: Value = serde_json::from_slice(&output.stdout).ok()?;
    if !output.status.success() || data["status"] != "SUCCESS" || data["command"]["name"] != "usage"
    {
        return None;
    }
    let mut windows = Vec::new();
    for group in data["command"]["data"]["groups"].as_array()? {
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let kind = match text_of(bucket, "window") {
                Some("weekly") => LimitWindowKind::Weekly,
                Some("5h") => LimitWindowKind::FiveHour,
                _ => continue,
            };
            let Some(fraction) = bucket["remaining_fraction"]
                .as_f64()
                .filter(|v| (0.0..=1.0).contains(v))
            else {
                continue;
            };
            let reset = text_of(bucket, "reset_time").and_then(parse_timestamp);
            let mut window = LimitWindow::new(kind, (1.0 - fraction) * 100.0, reset);
            window.scope = text_of(group, "name")
                .or_else(|| text_of(bucket, "id"))
                .map(str::to_owned);
            windows.push(window);
        }
    }
    (!windows.is_empty()).then(|| UsageLimits::from_windows(None, windows, now_ms()))
}

pub(crate) async fn check(command: LaunchCommand, args: &[String]) -> ProviderStatus {
    let model_args: Vec<_> = args.iter().chain(&command.args).collect();
    let version = cli_version(&command).await;
    let release = version.as_deref().and_then(cli_release);
    let login = async {
        if release.as_ref()? < &LOGIN_VERSION {
            return None;
        }
        run(&command, &["login", "--status"]).await
    };
    let (login, models) = tokio::join!(login, run(&command, &model_args));
    if version.is_none() && login.is_none() && models.is_none() {
        return ProviderStatus::default();
    }
    let account = account(&command, login.as_ref());
    let mut authenticated = match login.as_ref().and_then(|o| o.status.code()) {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    };
    let limits = if authenticated != Some(false)
        && account.kind.as_deref() == Some("oauth-personal")
        && release.is_some_and(|v| v >= USAGE_VERSION)
    {
        let usage = run(&command, &["usage", "--json"]).await;
        let limits = usage.as_ref().and_then(limits);
        if limits.is_some() {
            authenticated = Some(true);
        } else if authenticated.is_none()
            && usage.is_some_and(|o| {
                String::from_utf8_lossy(&o.stderr)
                    .to_ascii_lowercase()
                    .contains("please sign in")
            })
        {
            authenticated = Some(false);
        }
        limits
    } else {
        None
    };
    let models = models
        .filter(|o| o.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| {
                    let (id, name) = line.split_once('\t')?;
                    Some(ModelInfo::new(id, name))
                })
                .collect()
        })
        .unwrap_or_default();
    ProviderStatus {
        account,
        authenticated,
        models,
        limits,
        ..ProviderStatus::installed(version)
    }
}
