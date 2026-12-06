use std::process::Stdio;
use std::time::Duration;

use http_body_util::BodyExt;
use s1_protocol::model::ModelInfo;
use s1_provider::{LaunchCommand, ProviderStatus};
use tokio::process::Command;

use crate::http::{Client, SseParser};
use crate::normalize::parse_models;
use crate::server::ManagedServer;

pub async fn probe(command: LaunchCommand) -> ProviderStatus {
    let Some(version) = cli_version(&command).await else {
        return ProviderStatus::default();
    };
    let dir = tempfile::tempdir().ok();
    let server = match ManagedServer::spawn_in(&command, dir.as_ref().map(|d| d.path())).await {
        Ok(server) => server,
        Err(_) => {
            return ProviderStatus {
                installed: true,
                version: Some(version),
                authenticated: None,
                models: Vec::new(),
            };
        }
    };
    let models = fetch_models(&server.client).await;
    let server_version = server.version.clone();
    server.shutdown().await;
    ProviderStatus {
        installed: true,
        version: Some(server_version),
        authenticated: Some(!models.is_empty()),
        models,
    }
}

pub async fn fetch_models(client: &Client) -> Vec<ModelInfo> {
    tokio::time::timeout(Duration::from_secs(10), fetch_models_inner(client))
        .await
        .unwrap_or_default()
}

async fn fetch_models_inner(client: &Client) -> Vec<ModelInfo> {
    let sse = client.open_sse("/api/event").await.ok();
    let initial = match client.get_json("/api/model").await {
        Ok((status, body)) if status.is_success() => parse_models(&body),
        _ => return Vec::new(),
    };
    if !initial.is_empty() {
        return initial;
    }
    let Some(mut body) = sse else {
        return Vec::new();
    };
    let mut parser = SseParser::default();
    let mut updated = false;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            break;
        };
        if let Some(data) = frame.data_ref()
            && parser
                .push(data)
                .into_iter()
                .any(|event| event["type"].as_str() == Some("model.updated"))
        {
            updated = true;
            break;
        }
    }
    if !updated {
        return Vec::new();
    }
    match client.get_json("/api/model").await {
        Ok((status, body)) if status.is_success() => parse_models(&body),
        _ => Vec::new(),
    }
}

async fn cli_version(command: &LaunchCommand) -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new(&command.program)
            .arg("--version")
            .env_clear()
            .envs(&command.env)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?.trim();
    let version = line
        .strip_prefix("opencode ")
        .unwrap_or(line)
        .trim_start_matches('v');
    (!version.is_empty()).then(|| version.to_owned())
}
