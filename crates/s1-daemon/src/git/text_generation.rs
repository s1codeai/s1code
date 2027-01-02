use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::model::AgentKind;
use s1_protocol::model_selection::ModelSelection;
use s1_provider::{LaunchCommand, Provider, Searched, TextError, TextRequest};
use serde_json::{Value, json};

use crate::agent::launcher::Launcher;
use crate::agent::maintenance::{Work, resolve_provider};

pub(crate) struct TextGenerator {
    provider: Arc<dyn Provider>,
    maintenance: Arc<crate::agent::maintenance::Maintenance>,
    agent_id: String,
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
            maintenance: launcher.maintenance.clone(),
            agent_id: agent_id.to_owned(),
            command,
            model,
            effort: None,
            kind,
        })
    }

    fn for_selection(launcher: &Launcher, selection: ModelSelection) -> Option<Self> {
        let mut generator = Self::for_agent(launcher, &selection.agent_id)?;
        generator.model = selection.model_id;
        generator.effort = selection.options.effort;
        Some(generator)
    }

    pub(crate) fn resolve<'a>(
        launcher: &Launcher,
        selections: impl IntoIterator<Item = &'a ModelSelection>,
        fallback_agent: Option<&str>,
    ) -> Option<Self> {
        let mut selections = selections.into_iter().peekable();
        if selections.peek().is_some() {
            let agents = launcher.agents();
            for selection in selections {
                let Some(agent) = agents.iter().find(|agent| {
                    agent.agent_id == selection.agent_id
                        && agent.enabled
                        && agent.available
                        && agent.text_model.is_some()
                }) else {
                    continue;
                };
                let model = agent
                    .models
                    .iter()
                    .find(|model| model.model_id == selection.model_id);
                if model.is_none() && agent.text_model.as_ref() != Some(&selection.model_id) {
                    continue;
                }
                let mut selection = selection.clone();
                selection.options = selection.options.normalized(model);
                if let Some(generator) = Self::for_selection(launcher, selection) {
                    return Some(generator);
                }
            }
        }
        fallback_agent.and_then(|agent| Self::for_agent(launcher, agent))
    }

    pub(crate) fn selection(&self) -> (&str, &str) {
        (&self.agent_id, &self.model)
    }

    pub(crate) fn goes_online(&self) -> bool {
        self.provider.goes_online()
    }

    async fn ready(
        &self,
        cwd: PathBuf,
        prompt: String,
        schema: Value,
    ) -> Result<(TextRequest, Work), TextError> {
        let command = resolve_provider(self.command.clone())
            .await
            .map_err(|error| TextError::new(error.to_string()))?;
        let work = self.maintenance.work(&self.agent_id, Some(&command)).await;
        let request = TextRequest {
            program: command.program,
            env: command.env,
            cwd,
            prompt,
            schema,
            model: self.model.clone(),
            effort: self.effort.clone(),
        };
        Ok((request, work))
    }

    pub(crate) async fn generate(
        self,
        cwd: PathBuf,
        prompt: String,
        schema: Value,
    ) -> Result<Value, TextError> {
        let (request, _work) = self.ready(cwd, prompt, schema).await?;
        self.provider.generate(request).await
    }

    pub(crate) async fn look_online(
        self,
        cwd: PathBuf,
        prompt: String,
        schema: Value,
    ) -> Result<Searched, TextError> {
        let (request, _work) = self.ready(cwd, prompt, schema).await?;
        self.provider.look_online(request).await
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
