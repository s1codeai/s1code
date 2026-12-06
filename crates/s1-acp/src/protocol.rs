use std::collections::{BTreeMap, HashSet};

use s1_protocol::model::ModelInfo;
use s1_protocol::permission::Decision;
use serde_json::{Value, json};

pub(crate) fn initialize(name: &str, version: &str) -> Value {
    let info = json!({"name": name, "version": version});
    json!({
        "protocolVersion": 2,
        "info": info,
        "capabilities": {},
        "clientInfo": info,
        "clientCapabilities": {}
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

pub fn parse_session_meta(result: &Value) -> SessionMeta {
    let mut meta = SessionMeta {
        current_model: result["models"]["currentModelId"]
            .as_str()
            .map(str::to_owned),
        has_legacy_modes: result["modes"]["availableModes"].is_array(),
        has_legacy_models: result["models"]["availableModels"].is_array(),
        ..SessionMeta::default()
    };

    let mut efforts = Vec::new();
    let mut effort_names = BTreeMap::new();
    let mut default_effort = None;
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
                    default_effort = option["currentValue"].as_str().map(str::to_owned);
                    for (value, name) in collect_select_options(&option["options"]) {
                        if !efforts.contains(&value) {
                            efforts.push(value.clone());
                            if name != value {
                                effort_names.insert(value, name);
                            }
                        }
                    }
                }
                "model" => {
                    meta.model_config_id = Some(id.to_owned());
                    let current = option["currentValue"].as_str();
                    if meta.current_model.is_none() {
                        meta.current_model = current.map(str::to_owned);
                    }
                    for (value, name) in collect_select_options(&option["options"]) {
                        let is_default = current == Some(value.as_str());
                        config_models.push((value, name, is_default));
                    }
                }
                "mode" => {
                    meta.mode_config_id = Some(id.to_owned());
                }
                _ => {}
            }
        }
    }

    let model = |id: &str, name: &str, is_default: bool| ModelInfo {
        is_default,
        efforts: efforts.clone(),
        effort_names: effort_names.clone(),
        default_effort: default_effort.clone(),
        ..ModelInfo::new(id, name)
    };
    if let Some(available) = result["models"]["availableModels"].as_array() {
        let current = result["models"]["currentModelId"].as_str();
        for entry in available {
            let Some(id) = entry["modelId"].as_str() else {
                continue;
            };
            let name = entry["name"].as_str().unwrap_or(id);
            meta.models.push(model(id, name, current == Some(id)));
        }
    } else {
        for (value, name, is_default) in &config_models {
            meta.models.push(model(value, name, *is_default));
        }
    }
    if meta.models.is_empty() && !efforts.is_empty() {
        meta.models.push(model("default", "Default", true));
    }

    meta.efforts = efforts;
    meta
}

fn collect_select_options(value: &Value) -> Vec<(String, String)> {
    let named = |item: &Value| {
        let value = item["value"].as_str()?;
        let name = item["name"].as_str().unwrap_or(value);
        Some((value.to_owned(), name.to_owned()))
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|item| match item["options"].as_array() {
            Some(nested) => nested.iter().filter_map(named).collect::<Vec<_>>(),
            None => named(item).into_iter().collect(),
        })
        .collect()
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
