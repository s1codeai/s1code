use std::time::Duration;

use http::StatusCode;
use s1_protocol::model::ModelInfo;
use s1_provider::{LaunchCommand, ProviderStatus, StartError, cli_version};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use crate::http::Client;
use crate::normalize::parse_models;
use crate::server::ManagedServer;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(120);
const STARTING_RETRY: Duration = Duration::from_secs(1);
const CATALOG_SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const CATALOG_POLL: Duration = Duration::from_millis(250);

pub(crate) fn supported(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 2)
}

pub(crate) fn unsupported(version: &str) -> StartError {
    StartError::Failed(format!(
        "OpenCode {version} is no longer supported. Upgrade OpenCode to the latest version."
    ))
}

pub async fn server_status(server: &ManagedServer, env: &s1_provider::Env) -> ProviderStatus {
    let result = load_models(&server.client).await;
    let authenticated = match &result {
        Ok(models) if !models.is_empty() => Some(true),
        Err(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => Some(false),
        _ => None,
    };
    let mut status = ProviderStatus {
        authenticated,
        models: result.unwrap_or_default(),
        ..ProviderStatus::installed(Some(server.version.clone()))
    };
    if authenticated != Some(false)
        && let Some((account, limits)) = crate::limits::read(&server.client, env).await
    {
        status.account = account;
        status.limits = Some(limits);
    }
    status
}

async fn load_models(client: &Client) -> Result<Vec<ModelInfo>, StatusCode> {
    let Ok(first) = timeout(CATALOG_TIMEOUT, async {
        loop {
            match read_catalog(client).await {
                Err((StatusCode::SERVICE_UNAVAILABLE, body))
                    if body["service"] == "plugin" || body["code"] == "service_starting" =>
                {
                    sleep(STARTING_RETRY).await;
                }
                result => break result.map_err(|(status, _)| status),
            }
        }
    })
    .await
    else {
        return Ok(Vec::new());
    };
    let first = first?;
    let mut latest = parse_models(&first);
    let mut previous = fingerprint(&first);
    let _ = timeout(CATALOG_SETTLE_TIMEOUT, async {
        loop {
            sleep(CATALOG_POLL).await;
            let Ok(catalog) = read_catalog(client).await else {
                break;
            };
            let models = parse_models(&catalog);
            let current = fingerprint(&catalog);
            if !models.is_empty() {
                latest = models;
                if current == previous {
                    break;
                }
            }
            previous = current;
        }
    })
    .await;
    latest.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.model_id.cmp(&right.model_id))
    });
    Ok(latest)
}

async fn read_catalog(client: &Client) -> Result<Value, (StatusCode, Value)> {
    match client.get_json("/api/model").await {
        Ok((status, body)) if status.is_success() => Ok(body),
        Ok((status, body)) => Err((status, body)),
        Err(_) => Err((StatusCode::BAD_GATEWAY, Value::Null)),
    }
}

fn fingerprint(catalog: &Value) -> Vec<String> {
    let mut models: Vec<_> = catalog["data"]
        .as_array()
        .or_else(|| catalog.as_array())
        .into_iter()
        .flatten()
        .map(|model| {
            let mut variants: Vec<_> = model["variants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|variant| variant["id"].as_str())
                .collect();
            variants.sort_unstable();
            json!([
                model["providerID"],
                model["id"],
                model["name"],
                model["providerName"],
                variants,
                model["family"],
                model["time"]["released"],
                model["status"],
                model["cost"]
            ])
            .to_string()
        })
        .collect();
    models.sort_unstable();
    models
}

pub(crate) async fn opencode_version(command: &LaunchCommand) -> Option<String> {
    let line = cli_version(command).await?;
    let version = line
        .strip_prefix("opencode ")
        .unwrap_or(&line)
        .trim_start_matches('v');
    (!version.is_empty()).then(|| version.to_owned())
}

#[cfg(test)]
mod tests {
    use super::supported;

    #[test]
    fn only_opencode_2_and_later_are_supported() {
        assert!(supported("2.4.5"));
        assert!(supported("3.0.0"));
        assert!(!supported("1.19.6"));
        assert!(!supported("0.9.0"));
        assert!(!supported("dev"));
    }
}
