use std::collections::{HashMap, HashSet};

use s1_protocol::model::ModelInfo;
use s1_protocol::permission::Decision;
use s1_provider::json::{owned_text_of, text_of};
use serde_json::{Value, json};

pub(crate) fn initialize(name: &str, version: &str) -> Value {
    let info = json!({"name": name, "version": version});
    json!({
        "protocolVersion": 2,
        "info": info,
        "capabilities": {"elicitation": {"form": {}}},
        "clientInfo": info,
        "clientCapabilities": {"elicitation": {"form": {}}}
    })
}

pub(crate) fn is_v2(hello: &Value) -> bool {
    hello["info"].is_object()
}

pub(crate) fn session_capability(hello: &Value, capability: &str) -> bool {
    hello["agentCapabilities"]["sessionCapabilities"][capability].is_object()
        || hello["agentCapabilities"]["session_capabilities"][capability].is_object()
        || hello["capabilities"]["session"][capability].is_object()
        || (is_v2(hello)
            && hello["capabilities"]["session"].is_object()
            && matches!(capability, "resume" | "close"))
}

pub(crate) fn error_message(error: &Value) -> Option<&str> {
    error["message"].as_str().or_else(|| error.as_str())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionMeta {
    pub current_model: Option<String>,
    pub model_config_id: Option<String>,
    pub effort_config_id: Option<String>,
    pub mode_config_id: Option<String>,
    pub has_legacy_modes: bool,
    pub has_legacy_models: bool,
    pub models: Vec<ModelInfo>,
    pub efforts: Vec<String>,
    pub commands: HashSet<String>,
    pub windows: HashMap<String, u64>,
}

pub fn command_names(update: &Value) -> HashSet<String> {
    update["availableCommands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["name"].as_str())
        .map(str::to_owned)
        .collect()
}

fn reasoning_levels(options: &Value, current: &Value, label: &str) -> ModelInfo {
    let mut levels = ModelInfo::default();
    for entry in select_options(options) {
        if let Some(id) = entry["value"].as_str() {
            levels.add_effort(id, text_of(entry, label), text_of(entry, "description"));
        }
    }
    levels.default_effort = current
        .as_str()
        .filter(|value| levels.efforts.iter().any(|id| id == value))
        .map(str::to_owned);
    levels
}

fn advertised_levels(metadata: &Value, session: &ModelInfo) -> ModelInfo {
    if metadata["supportsReasoningEffort"] == false {
        return ModelInfo::default();
    }
    if metadata["reasoningEfforts"].is_array() {
        return reasoning_levels(
            &metadata["reasoningEfforts"],
            &metadata["reasoningEffort"],
            "label",
        );
    }
    session.clone()
}

pub fn parse_session_meta(result: &Value) -> SessionMeta {
    let available = result["models"]["availableModels"]
        .as_array()
        .filter(|list| !list.is_empty());
    let mut meta = SessionMeta {
        current_model: result["models"]["currentModelId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        has_legacy_modes: result["modes"]["availableModes"].is_array(),
        has_legacy_models: available.is_some(),
        ..SessionMeta::default()
    };
    let mut levels = ModelInfo::default();
    let mut config_models = Vec::new();
    if let Some(options) = result["configOptions"].as_array() {
        let has_canonical_effort = options
            .iter()
            .any(|option| option["category"] == "thought_level");
        for option in options {
            let Some(id) = option["id"]
                .as_str()
                .or_else(|| option["configId"].as_str())
            else {
                continue;
            };
            let category = option["category"].as_str().unwrap_or_default();
            let category =
                if !has_canonical_effort && category == "thinking" && option["type"] == "select" {
                    "thought_level"
                } else {
                    category
                };
            match category {
                "thought_level" => {
                    meta.effort_config_id = Some(id.to_owned());
                    levels = reasoning_levels(&option["options"], &option["currentValue"], "name");
                }
                "model" => {
                    meta.model_config_id = Some(id.to_owned());
                    if available.is_none() {
                        meta.current_model = option["currentValue"].as_str().map(str::to_owned);
                        config_models.extend(select_options(&option["options"]));
                    }
                }
                "mode" => meta.mode_config_id = Some(id.to_owned()),
                _ => {}
            }
        }
    }
    let mut seen = HashSet::new();
    let mut push = |entry: &Value, key: &str| {
        let Some(id) = entry[key].as_str().filter(|id| !id.trim().is_empty()) else {
            return;
        };
        if seen.insert(id.to_owned()) {
            if let Some(window) = entry["_meta"]["totalContextTokens"].as_u64() {
                meta.windows.insert(id.to_owned(), window);
            }
            meta.models.push(ModelInfo {
                model_id: id.to_owned(),
                name: text_of(entry, "name").unwrap_or(id).to_owned(),
                description: owned_text_of(entry, "description"),
                is_default: meta.current_model.as_deref() == Some(id),
                ..if meta.effort_config_id.is_some() {
                    advertised_levels(&entry["_meta"], &levels)
                } else {
                    ModelInfo::default()
                }
            });
        }
    };
    if let Some(entries) = available {
        for entry in entries {
            push(entry, "modelId");
        }
    } else {
        for entry in config_models {
            push(entry, "value");
        }
    }
    meta.efforts = levels.efforts.clone();
    if meta.models.is_empty() && !meta.efforts.is_empty() {
        meta.models.push(ModelInfo {
            model_id: "default".into(),
            name: "Default".into(),
            is_default: true,
            ..levels
        });
    }
    meta
}

fn select_options(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten().flat_map(|item| {
        item["options"]
            .as_array()
            .map_or_else(|| std::slice::from_ref(item), Vec::as_slice)
    })
}

pub fn outcome(options: &Value, decision: Decision) -> Value {
    let preferred: &[&str] = match decision {
        Decision::Deny => &["reject_once"],
        Decision::AllowOnce => &["allow_once"],
        Decision::AllowSession => &["allow_always", "allow_once"],
    };
    let Some(list) = options.as_array() else {
        return json!({"outcome": "cancelled"});
    };
    for kind in preferred {
        if let Some(id) = list
            .iter()
            .find(|o| o["kind"] == *kind)
            .and_then(|o| o["optionId"].as_str())
        {
            return json!({"outcome": "selected", "optionId": id});
        }
    }
    json!({"outcome": "cancelled"})
}

pub(crate) fn auto_outcome(options: &Value) -> Value {
    let once = outcome(options, Decision::AllowOnce);
    if once["outcome"] == "selected" {
        once
    } else {
        outcome(options, Decision::AllowSession)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_recorded_dsh_discovery_config_options() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/dsh-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        assert_eq!(meta.model_config_id.as_deref(), Some("model"));
        assert_eq!(meta.effort_config_id.as_deref(), Some("reasoning_effort"));
        assert_eq!(meta.efforts, vec!["off", "low", "high", "max"]);
        assert_eq!(meta.models.len(), 1);
        assert_eq!(
            meta.models[0].model_id,
            "[\"deepseek-official\",\"deepseek-v4-flash\"]"
        );
        assert_eq!(meta.models[0].name, "deepseek-v4-flash");
        assert!(meta.models[0].is_default);
        assert_eq!(meta.models[0].default_effort.as_deref(), Some("high"));
    }

    #[test]
    fn serializes_the_agents_effort_label_separately_from_its_id() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/dsh-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        let model = serde_json::to_value(&meta.models[0]).unwrap();
        assert_eq!(model["efforts"][0], "off");
        assert_eq!(model["effort_names"]["off"], "Off");
        assert_eq!(
            model["effort_descriptions"]["high"],
            "The default balance for most tasks."
        );
    }

    #[test]
    fn catalog_uses_advertised_options_when_the_legacy_model_list_is_empty() {
        let meta = parse_session_meta(&json!({
            "models":{"availableModels":[]},
            "configOptions":[
                {"id":"engine","category":"model","type":"select","currentValue":"a",
                 "options":[{"value":"a","name":"Alpha"},{"value":"a","name":"Duplicate"}]},
                {"id":"depth","category":"thought_level","type":"select","currentValue":"retired",
                 "options":[{"value":"custom","name":"Take time"}]}
            ]
        }));
        assert!(!meta.has_legacy_models);
        assert_eq!(
            meta.models
                .iter()
                .map(|m| m.model_id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(meta.models[0].name, "Alpha");
        assert!(meta.models[0].is_default);
        assert_eq!(meta.models[0].default_effort, None);
        assert_eq!(meta.models[0].effort_names["custom"], "Take time");
    }

    #[test]
    fn catalog_prefers_per_model_reasoning_metadata_over_the_current_session() {
        let meta = parse_session_meta(&json!({
            "models":{"currentModelId":"basic","availableModels":[
                {"modelId":"basic","name":"Basic"},
                {"modelId":"plain","name":"Plain","_meta":{"supportsReasoningEffort":false}},
                {"modelId":"pro","name":"Pro","_meta":{
                    "reasoningEffort":"deep",
                    "reasoningEfforts":[{"value":"instant"},{"value":"deep","label":"Think longer"}]
                }}
            ]},
            "configOptions":[{"id":"level","category":"thought_level","type":"select",
                "currentValue":"low","options":[{"value":"low","name":"Low"}]}]
        }));
        assert_eq!(meta.models[0].efforts, ["low"]);
        assert!(meta.models[1].efforts.is_empty());
        assert!(meta.models[1].effort_names.is_empty());
        assert_eq!(meta.models[1].default_effort, None);
        assert_eq!(meta.models[2].efforts, ["instant", "deep"]);
        assert_eq!(meta.models[2].effort_names["deep"], "Think longer");
        assert_eq!(meta.models[2].default_effort.as_deref(), Some("deep"));
    }

    #[test]
    fn parses_recorded_agy_discovery_models_and_modes() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/agy-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        assert!(meta.has_legacy_modes);
        assert!(meta.has_legacy_models);
        assert_eq!(meta.models.len(), 2);
        assert_eq!(meta.models[0].model_id, "gemini-4-neon-high");
        assert!(meta.models[0].is_default);
        assert_eq!(meta.efforts, vec!["low", "medium", "high", "xhigh"]);
    }

    #[test]
    fn declining_without_a_one_time_option_cancels() {
        assert_eq!(
            outcome(
                &json!([{"kind":"reject_always","optionId":"forever"}]),
                Decision::Deny
            ),
            json!({"outcome":"cancelled"})
        );
    }
}
