use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{AgentInfo, ModelInfo, ThreadSummary};

pub const STANDARD_TIER: &str = "default";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
}

impl ModelOptions {
    pub fn normalized(self, model: Option<&ModelInfo>) -> Self {
        let Some(model) = model else {
            return Self::default();
        };
        Self {
            effort: self
                .effort
                .filter(|effort| model.efforts.contains(effort))
                .or_else(|| {
                    model
                        .default_effort
                        .clone()
                        .filter(|effort| model.efforts.contains(effort))
                }),
            service_tier: self
                .service_tier
                .filter(|tier| model.supports_tier(tier))
                .or_else(|| model.default_tier().map(str::to_owned)),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSelection {
    pub agent_id: String,
    pub model_id: String,
    #[serde(flatten)]
    pub options: ModelOptions,
}

impl ModelSelection {
    pub fn normalized(mut self, agent: &AgentInfo) -> Self {
        self.options = self
            .options
            .normalized(agent.models.iter().find(|m| m.model_id == self.model_id));
        self
    }
}

impl From<&ThreadSummary> for ModelSelection {
    fn from(thread: &ThreadSummary) -> Self {
        Self {
            agent_id: thread.agent_id.clone(),
            model_id: thread.model_id.clone().unwrap_or_default(),
            options: ModelOptions {
                effort: thread.effort.clone(),
                service_tier: thread.service_tier.clone(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMemoryUpdate {
    #[serde(flatten)]
    pub selection: ModelSelection,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub options_only: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelMemory {
    pub active_agent: Option<String>,
    pub last_model_by_agent: BTreeMap<String, String>,
    pub options_by_model_by_agent: BTreeMap<String, BTreeMap<String, ModelOptions>>,
}

impl ModelMemory {
    pub fn remember(&mut self, selection: ModelSelection, options_only: bool) {
        self.active_agent = Some(selection.agent_id.clone());
        let last_model = self
            .last_model_by_agent
            .entry(selection.agent_id.clone())
            .or_insert_with(|| selection.model_id.clone());
        if !options_only {
            last_model.clone_from(&selection.model_id);
        }
        self.options_by_model_by_agent
            .entry(selection.agent_id)
            .or_default()
            .insert(selection.model_id, selection.options);
    }

    pub fn forget_agent(&mut self, agent_id: &str) {
        self.last_model_by_agent.remove(agent_id);
        self.options_by_model_by_agent.remove(agent_id);
        if self.active_agent.as_deref() == Some(agent_id) {
            self.active_agent = None;
        }
    }

    pub fn options(&self, agent_id: &str, model_id: &str) -> Option<&ModelOptions> {
        self.options_by_model_by_agent.get(agent_id)?.get(model_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ServiceTier;
    use crate::ops::ThreadUpdateParams;
    use serde_json::{json, to_value};

    #[test]
    fn catalog_round_trips_optional_provider_hints_without_changing_selection_ids() {
        let wire = json!({
            "model_id": "gateway/alpha", "name": "Alpha", "description": "Preview model",
            "efforts": ["thorough"], "effort_names": {"thorough": "Think longer"},
            "effort_descriptions": {"thorough": "For difficult questions"}
        });
        let model = serde_json::from_value::<ModelInfo>(wire.clone()).unwrap();
        assert_eq!(to_value(model).unwrap(), wire);
        let old = json!({"model_id":"plain","name":"Plain"});
        let model = serde_json::from_value::<ModelInfo>(old.clone()).unwrap();
        assert_eq!(to_value(model).unwrap(), old);
    }

    #[test]
    fn model_options_round_trip_and_drop_unknown_or_unsupported_values() {
        let original = json!({
            "agent_id": "codex", "model_id": "gpt", "effort": "extreme",
            "service_tier": "unknown", "unknown_option": true,
        });
        let selection: ModelSelection = serde_json::from_value(original).unwrap();
        assert_eq!(
            to_value(&selection).unwrap(),
            json!({
                "agent_id": "codex", "model_id": "gpt", "effort": "extreme", "service_tier": "unknown",
            })
        );
        let model = ModelInfo {
            efforts: vec!["medium".into()],
            default_effort: Some("medium".into()),
            service_tiers: vec![ServiceTier {
                id: "priority".into(),
                name: "Fast".into(),
            }],
            default_service_tier: Some("priority".into()),
            ..ModelInfo::new("gpt", "GPT")
        };
        assert_eq!(
            selection.options.clone().normalized(None),
            ModelOptions::default()
        );
        assert_eq!(
            selection.options.normalized(Some(&model)),
            ModelOptions {
                effort: Some("medium".into()),
                service_tier: Some("priority".into())
            }
        );
    }

    #[test]
    fn thread_update_preserves_omission_and_explicit_standard() {
        let legacy = json!({ "thread_id": "thr_example", "effort": "high" });
        let update: ThreadUpdateParams = serde_json::from_value(legacy).unwrap();
        assert_eq!(update.service_tier, None);
        assert!(to_value(&update).unwrap().get("service_tier").is_none());
        let standard = ThreadUpdateParams {
            service_tier: Some(STANDARD_TIER.into()),
            ..update
        };
        let decoded: ThreadUpdateParams =
            serde_json::from_value(to_value(&standard).unwrap()).unwrap();
        assert_eq!(decoded, standard);
    }
}
