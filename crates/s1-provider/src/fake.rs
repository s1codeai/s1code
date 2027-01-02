mod context;
mod development;
mod display;
mod github;
pub mod maintenance;
mod orchestration;
mod project;
mod sandbox;
mod scenarios;
mod session;
mod tasks;
#[cfg(test)]
mod tests;
mod turn;

use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{
    ActionCode, CommandOutput, ItemBody, ItemStatus, Location, PlanEntry, PlanEntryStatus,
    Question, SystemCode,
};
use s1_protocol::model::{AgentKind, Capabilities, ModelInfo, ProviderCatalog};
use s1_protocol::permission::{Decision, SessionScope};
use s1_protocol::task::InteractionMode;
use tokio::sync::mpsc;

use crate::attachment::SavedAttachment;
use crate::diff::line_diff;
use crate::driver::{
    ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle, LaunchCommand,
    McpServerConfig, Provider, ProviderStatus, SessionConfig, StartError,
};
use crate::events::EventSink;
use crate::output::from_text;
use crate::output_pace::Generated;
use crate::text::{Searched, TextError, TextRequest};

use context::{FAKE_CONTEXT_WINDOW, context_report, context_tokens, fake_catalog, fake_limits};
pub use sandbox::marked as is_sandbox;
use scenarios::{Scenario, Variant};
use turn::{Consent, Stop, Turn, exec_body};

pub fn scenario_names() -> impl Iterator<Item = &'static str> {
    scenarios::SCENARIOS
        .iter()
        .map(|scenario| scenario.name)
        .chain(scenarios::VARIANTS.iter().map(|(id, _, _)| *id))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile(AgentKind);

impl Default for Profile {
    fn default() -> Self {
        Self(AgentKind::Fake)
    }
}

impl Profile {
    pub fn of(kind: AgentKind) -> Self {
        Self(kind)
    }

    pub fn id(self) -> &'static str {
        match self.0 {
            AgentKind::Fake => "fake",
            AgentKind::Claude => "fake-claude",
            AgentKind::Codex => "fake-codex",
            AgentKind::Acp => "fake-acp",
            AgentKind::Agy => "fake-agy",
            AgentKind::Dsh => "fake-dsh",
            AgentKind::Grok => "fake-grok",
            AgentKind::Pi => "fake-pi",
            AgentKind::Opencode => "fake-opencode",
        }
    }

    fn capabilities(self) -> Capabilities {
        Capabilities::of(self.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FakeProvider {
    profile: Profile,
    pace: Duration,
}

impl FakeProvider {
    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }

    pub fn new(pace: Duration) -> Self {
        Self {
            pace,
            ..Self::default()
        }
    }
}

impl Provider for FakeProvider {
    fn capabilities(&self) -> Capabilities {
        self.profile.capabilities()
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let pace = self.pace;
        let profile = self.profile;
        Box::pin(async move {
            if config
                .env
                .get("S1_FAKE_START_FAILURE")
                .is_some_and(|v| v == "1")
            {
                return Err(StartError::Failed("Simulated startup failure".into()));
            }
            Ok(session::spawn(config, pace, profile))
        })
    }

    fn text_model(&self) -> Option<&'static str> {
        Some("fake-text")
    }

    fn goes_online(&self) -> bool {
        true
    }

    fn look_online(&self, request: TextRequest) -> BoxFuture<Result<Searched, TextError>> {
        Box::pin(async move { Ok(project::online(&request.prompt)) })
    }

    fn generate(&self, request: TextRequest) -> BoxFuture<Result<serde_json::Value, TextError>> {
        if request.schema["properties"]["stops"].is_object() {
            return Box::pin(async move {
                Ok(serde_json::json!({"stops":[{
                    "title":"Follow the parser", "summary":"Check how delimiters are parsed.",
                    "attention":{"kind":"contract","note":"Check the empty input case."},
                    "excerpts":[{"path":"src/parser.rs","side":"new","start":1,"end":9,"caption":"Parser change"}],
                    "files":[], "notes":[], "questions":["How is empty input handled?"]
                }]}))
            });
        }
        if request.schema["properties"]["branch"].is_object() {
            let branch = if request.prompt.contains("Use a semantic prefix and slash") {
                "fix/parser"
            } else {
                "fix-parser"
            };
            return Box::pin(async move { Ok(serde_json::json!({ "branch": branch })) });
        }
        if let Some(answer) = project::answer(&request) {
            return Box::pin(async move { Ok(answer) });
        }
        if request.schema["properties"]["message"].is_object() {
            return Box::pin(async {
                Ok(serde_json::json!({ "message": "Update selected files" }))
            });
        }
        if request.schema["properties"]["body"].is_object() {
            let body = if request.prompt.contains("## Parser review") {
                "## Parser review\n\nUpdate how the parser handles delimiters."
            } else {
                "Update how the parser handles delimiters."
            };
            return Box::pin(async move {
                Ok(serde_json::json!({ "title": "Update parser handling", "body": body }))
            });
        }
        let title = match request.prompt.split_once("\n\nUser message:\n") {
            Some((_, text)) if !text.contains('\n') && text.chars().count() <= 60 => text,
            Some(_) => "Generated Title",
            None => "Regenerated Title",
        }
        .to_owned();
        Box::pin(async move { Ok(serde_json::json!({ "title": title, "needsRefinement": false })) })
    }

    fn workspace_catalog(
        &self,
        _command: LaunchCommand,
        _cwd: PathBuf,
    ) -> BoxFuture<Option<ProviderCatalog>> {
        Box::pin(async { Some(fake_catalog()) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                authenticated: Some(true),
                models: scenario_names()
                    .map(|id| ModelInfo {
                        is_default: id == "parser",
                        ..ModelInfo::new(id, id)
                    })
                    .collect(),
                limits: Some(fake_limits(34, 62)),
                ..ProviderStatus::installed(None)
            }
        })
    }
}
