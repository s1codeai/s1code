use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::model::AgentKind;
use s1_protocol::model_selection::ModelSelection;
use s1_provider::{LaunchCommand, Provider, TextError, TextRequest};
use serde_json::{Value, json};

use crate::agent::launcher::Launcher;

pub(crate) struct TextGenerator {
    provider: Arc<dyn Provider>,
    command: LaunchCommand,
    model: String,
    effort: Option<String>,
    pub(super) kind: AgentKind,
}

impl TextGenerator {
    pub(crate) fn for_agent(launcher: &Launcher, agent_id: &str) -> Option<Self> {
        let (kind, provider, command) = launcher.text_generator(agent_id)?;
        let model = provider.text_model()?.to_owned();
        Some(Self {
            provider,
            command,
            model,
            effort: None,
            kind,
        })
    }

    pub(super) fn for_selection(launcher: &Launcher, selection: ModelSelection) -> Option<Self> {
        let mut generator = Self::for_agent(launcher, &selection.agent_id)?;
        generator.model = selection.model_id;
        generator.effort = selection.options.effort;
        Some(generator)
    }

    pub(crate) async fn generate(
        self,
        cwd: PathBuf,
        prompt: String,
        schema: Value,
    ) -> Result<Value, TextError> {
        self.provider
            .generate(TextRequest {
                program: self.command.program,
                env: self.command.env,
                cwd,
                prompt,
                schema,
                model: self.model,
                effort: self.effort,
            })
            .await
    }

    pub(crate) async fn field(
        self,
        cwd: PathBuf,
        prompt: String,
        field: &'static str,
        timeout: Duration,
    ) -> Option<String> {
        let request = self.generate(cwd, prompt, single_field_schema(field));
        field_within(request, field, timeout).await
    }
}

pub(crate) fn can_generate(launcher: &Launcher, agent_id: &str) -> bool {
    TextGenerator::for_agent(launcher, agent_id).is_some()
}

fn single_field_schema(field: &str) -> Value {
    json!({
        "type": "object",
        "properties": { (field): { "type": "string" } },
        "required": [field],
        "additionalProperties": false
    })
}

pub(crate) async fn field_within(
    request: impl Future<Output = Result<Value, TextError>>,
    field: &str,
    timeout: Duration,
) -> Option<String> {
    let value = tokio::time::timeout(timeout, request).await.ok()?.ok()?;
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_field_schema_requires_only_that_string() {
        assert_eq!(
            single_field_schema("branch"),
            json!({
                "type": "object",
                "properties": { "branch": { "type": "string" } },
                "required": ["branch"],
                "additionalProperties": false
            })
        );
    }

    #[tokio::test]
    async fn field_within_reads_the_named_string() {
        let ready = async { Ok(json!({ "message": "Fix it", "other": 1 })) };
        assert_eq!(
            field_within(ready, "message", Duration::from_secs(1)).await,
            Some("Fix it".to_owned())
        );
    }
}
