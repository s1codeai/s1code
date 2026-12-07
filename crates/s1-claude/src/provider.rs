use std::path::PathBuf;

use s1_protocol::model::{AgentKind, Capabilities, ModelInfo, ProviderCatalog, ServiceTier};
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
    TextError, TextRequest,
};
use serde_json::Value;

use crate::{probe, session, text};

pub const FAST_TIER: &str = "fast";
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const MODELS: [(&str, &str); 4] = [
    ("opus", "Opus"),
    ("fable", "Fable"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

#[derive(Clone, Default)]
pub struct ClaudeProvider {
    _private: (),
}

impl ClaudeProvider {
    pub fn new() -> Self {
        Self::default()
    }
}

fn efforts() -> Vec<String> {
    EFFORTS.iter().map(|effort| (*effort).to_owned()).collect()
}

fn catalog() -> Vec<ModelInfo> {
    MODELS
        .iter()
        .map(|(id, name)| ModelInfo {
            efforts: efforts(),
            service_tiers: vec![ServiceTier {
                id: FAST_TIER.to_owned(),
                name: "Fast".to_owned(),
            }],
            ..ModelInfo::new(id, name)
        })
        .collect()
}

impl Provider for ClaudeProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(AgentKind::Claude)
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        Box::pin(session::start(config))
    }

    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: PathBuf,
    ) -> BoxFuture<Option<ProviderCatalog>> {
        Box::pin(async move { probe::workspace_catalog(&command, &cwd).await })
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async move {
            let mut status = probe::check_status(&command).await;
            if status.installed && status.models.is_empty() {
                status.models = catalog();
            }
            status
        })
    }

    fn efforts(&self) -> Vec<String> {
        efforts()
    }

    fn text_model(&self) -> Option<&'static str> {
        Some(text::TEXT_MODEL)
    }

    fn generate(&self, request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
        Box::pin(text::generate(request))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_uses_cli_aliases_with_efforts_and_fast_tier() {
        let models = catalog();
        let ids: Vec<&str> = models.iter().map(|m| m.model_id.as_str()).collect();
        assert_eq!(ids, ["opus", "fable", "sonnet", "haiku"]);
        assert!(models.iter().all(|m| m.efforts.len() == EFFORTS.len()));
        assert_eq!(models[0].service_tiers[0].id, FAST_TIER);
    }
}
