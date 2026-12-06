pub mod attachments;
pub mod background;
pub mod context;
pub mod launch;
pub mod normalize;
pub mod probe;
pub mod session;
pub mod subagent;
pub mod tail;
pub mod text;
pub mod tools;
pub mod wire;

use s1_protocol::model::{ModelInfo, ServiceTier};
use s1_provider::{DriverHandle, LaunchCommand, ProviderStatus, SessionConfig, StartError};

#[derive(Clone, Default)]
pub struct ClaudeProvider {
    _private: (),
}

impl ClaudeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn probe(&self, command: &LaunchCommand) -> ProviderStatus {
        probe::check_status(command).await
    }

    pub async fn start(&self, config: SessionConfig) -> Result<DriverHandle, StartError> {
        session::start(config).await
    }
}

pub const FAST_TIER: &str = "fast";
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const MODELS: [(&str, &str); 4] = [
    ("opus", "Opus"),
    ("fable", "Fable"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

pub fn catalog() -> Vec<ModelInfo> {
    MODELS
        .iter()
        .map(|(id, name)| ModelInfo {
            efforts: EFFORTS.iter().map(|e| (*e).to_owned()).collect(),
            service_tiers: vec![ServiceTier {
                id: FAST_TIER.to_owned(),
                name: "Fast".to_owned(),
            }],
            ..ModelInfo::new(id, name)
        })
        .collect()
}

impl s1_provider::Provider for ClaudeProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities::of(s1_protocol::model::AgentKind::Claude)
    }

    fn start(
        &self,
        config: SessionConfig,
    ) -> s1_provider::BoxFuture<Result<DriverHandle, StartError>> {
        Box::pin(session::start(config))
    }

    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: std::path::PathBuf,
    ) -> s1_provider::BoxFuture<Option<s1_protocol::model::ProviderCatalog>> {
        Box::pin(async move { probe::workspace_catalog(&command, &cwd).await })
    }

    fn probe(&self, command: LaunchCommand) -> s1_provider::BoxFuture<ProviderStatus> {
        Box::pin(async move {
            let mut status = probe::check_status(&command).await;
            if status.installed && status.models.is_empty() {
                status.models = catalog();
            }
            status
        })
    }

    fn efforts(&self) -> Vec<String> {
        EFFORTS.iter().map(|e| (*e).to_owned()).collect()
    }

    fn text_model(&self) -> Option<&'static str> {
        Some(text::TEXT_MODEL)
    }

    fn generate(
        &self,
        request: s1_provider::TextRequest,
    ) -> s1_provider::BoxFuture<Result<serde_json::Value, s1_provider::TextError>> {
        Box::pin(text::generate(request))
    }
}

#[cfg(test)]
mod catalog_tests {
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
