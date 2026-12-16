use s1_protocol::model::{ModelInfo, ProviderSkill, ServiceTier, SkillScope};
use s1_provider::json::{owned_text_of, text_of};
use serde_json::Value;

pub const PREFERRED_DEFAULT_MODELS: [&str; 3] = ["gpt-6-astra", "gpt-5.6-sol", "gpt-5.6-terra"];

pub fn model_family(slug: &str) -> &str {
    if slug.starts_with("openai.gpt-") {
        &slug["openai.".len()..]
    } else {
        slug
    }
}

pub fn default_reasoning_effort(model: &str) -> Option<&'static str> {
    (model_family(model) == "gpt-6-astra").then_some("medium")
}

pub fn pick_default_model(models: &[Value]) -> Option<String> {
    let slug = |model: &Value| {
        model
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    PREFERRED_DEFAULT_MODELS
        .iter()
        .find_map(|preferred| {
            models.iter().find(|model| {
                model
                    .get("model")
                    .and_then(Value::as_str)
                    .is_some_and(|s| model_family(s) == *preferred)
            })
        })
        .or_else(|| {
            models
                .iter()
                .find(|model| model.get("isDefault").and_then(Value::as_bool) == Some(true))
        })
        .and_then(slug)
}

pub fn skill_infos(response: &Value, cwd: &str) -> Vec<ProviderSkill> {
    let entries = response
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let Some(entry) = entries
        .iter()
        .find(|entry| entry.get("cwd").and_then(Value::as_str) == Some(cwd))
        .or_else(|| entries.first())
    else {
        return Vec::new();
    };
    entry
        .get("skills")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|skill| skill.get("enabled").and_then(Value::as_bool) != Some(false))
        .filter_map(|skill| {
            let name = text_of(skill, "name")?;
            let interface = skill.get("interface").unwrap_or(&Value::Null);
            let description = text_of(skill, "shortDescription")
                .or_else(|| text_of(interface, "shortDescription"))
                .or_else(|| text_of(skill, "description"))
                .map(str::to_owned);
            let scope = match text_of(skill, "scope") {
                Some("user") => Some(SkillScope::User),
                Some("repo") => Some(SkillScope::Project),
                Some("system" | "admin") => Some(SkillScope::System),
                _ => None,
            };
            Some(ProviderSkill {
                name: name.to_owned(),
                description,
                scope,
                invoke: format!("${name}"),
            })
        })
        .collect()
}

pub fn model_infos(models: &[Value]) -> Vec<ModelInfo> {
    let mut seen = std::collections::HashSet::new();
    models
        .iter()
        .filter_map(|entry| {
            let id = text_of(entry, "model").or_else(|| text_of(entry, "id"))?;
            if !seen.insert(id) {
                return None;
            }
            let mut model = ModelInfo::new(id, text_of(entry, "displayName").unwrap_or(id));
            model.description = owned_text_of(entry, "description");
            model.is_default = entry["isDefault"] == true;
            model.hidden = entry["hidden"] == true;
            model.audio_input = entry["inputModalities"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "audio"));
            for item in entry["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(level) = item["reasoningEffort"].as_str() {
                    model.add_effort(level, text_of(item, "name"), text_of(item, "description"));
                }
            }
            model.default_effort = owned_text_of(entry, "defaultReasoningEffort")
                .filter(|level| model.efforts.contains(level));
            model.service_tiers = entry["serviceTiers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|tier| {
                    let id = owned_text_of(tier, "id")?;
                    let name = owned_text_of(tier, "name").unwrap_or_else(|| id.clone());
                    Some(ServiceTier { id, name })
                })
                .collect();
            if model.service_tiers.is_empty()
                && let Some(tiers) = entry["additionalSpeedTiers"].as_array()
            {
                model
                    .service_tiers
                    .extend(
                        tiers
                            .iter()
                            .filter_map(Value::as_str)
                            .map(|id| ServiceTier {
                                id: id.to_owned(),
                                name: id.to_owned(),
                            }),
                    );
            }
            model.default_service_tier = owned_text_of(entry, "defaultServiceTier");
            Some(model)
        })
        .collect()
}

pub fn version_from_user_agent(user_agent: &str) -> Option<String> {
    let (_, rest) = user_agent.split_once('/')?;
    let version: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    (!version.is_empty()).then_some(version)
}

pub fn cli_version(stdout: &str) -> Option<String> {
    stdout.split_whitespace().find_map(|token| {
        let token = token.strip_prefix('v').unwrap_or(token);
        is_cli_version(token).then(|| token.to_owned())
    })
}

fn is_cli_version(token: &str) -> bool {
    let (core, pre) = match token.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (token, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && pre
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn skills_pick_the_requested_cwd_and_skip_disabled_ones() {
        let response = json!({"data": [
            {"cwd": "/other", "skills": [{"name": "elsewhere", "enabled": true}]},
            {"cwd": "/repo", "skills": [
                {"name": "review", "description": "Long text", "scope": "repo", "enabled": true,
                 "interface": {"shortDescription": "Review changes"}},
                {"name": "off", "enabled": false},
                {"name": "plain", "description": "Plain skill", "scope": "user"},
                {"name": " ", "enabled": true}
            ]}
        ]});
        let skills = skill_infos(&response, "/repo");
        assert_eq!(
            skills,
            [
                ProviderSkill {
                    name: "review".into(),
                    description: Some("Review changes".into()),
                    scope: Some(SkillScope::Project),
                    invoke: "$review".into(),
                },
                ProviderSkill {
                    name: "plain".into(),
                    description: Some("Plain skill".into()),
                    scope: Some(SkillScope::User),
                    invoke: "$plain".into(),
                },
            ]
        );
        assert_eq!(skill_infos(&response, "/missing")[0].name, "elsewhere");
        assert!(skill_infos(&json!({}), "/repo").is_empty());
    }

    #[test]
    fn model_catalog_maps_efforts_and_tiers() {
        let models = model_infos(&[
            json!({
                "id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol",
                "isDefault": true, "hidden": false, "defaultReasoningEffort": "low",
                "inputModalities": ["text", "image", "audio"],
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "low", "description": "" },
                    { "reasoningEffort": "max", "description": "Think for longer" }
                ],
                "serviceTiers": [{ "id": "priority", "name": "Fast", "description": "" }]
            }),
            json!({ "model": "bare", "displayName": " " }),
            json!({ "displayName": "no id" }),
        ]);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "GPT-6.2-Sol");
        assert!(models[0].is_default);
        assert!(models[0].audio_input && !models[1].audio_input);
        assert_eq!(models[0].efforts, vec!["low", "max"]);
        assert_eq!(models[0].effort_descriptions["max"], "Think for longer");
        assert_eq!(models[0].default_effort.as_deref(), Some("low"));
        assert_eq!(models[0].service_tiers[0].name, "Fast");
        assert_eq!(models[1].name, "bare");
        assert!(models[1].efforts.is_empty());
    }

    #[test]
    fn catalog_keeps_new_levels_in_reported_order_and_only_advertises_valid_defaults() {
        let models = model_infos(&[
            json!({
                "model":"openai.gpt-next", "displayName":" GPT Next ",
                "supportedReasoningEfforts":[
                    {"reasoningEffort":"fast-think"}, {"reasoningEffort":" "},
                    {"reasoningEffort":"fast-think"}, {"reasoningEffort":"deep"}
                ],
                "defaultReasoningEffort":"retired"
            }),
            json!({"model":"openai.gpt-next", "displayName":"Duplicate"}),
            json!({"model":" ", "id":"other", "displayName":""}),
        ]);
        assert_eq!(models[0].name, "GPT Next");
        assert_eq!(models[0].efforts, ["fast-think", "deep"]);
        assert_eq!(models[0].default_effort, None);
        assert_eq!(models[1].model_id, "other");
    }

    #[test]
    fn default_model_prefers_t3_families_then_is_default() {
        let models = vec![
            json!({ "model": "gpt-5.6-terra", "isDefault": false }),
            json!({ "model": "gpt-6-luna", "isDefault": true }),
            json!({ "model": "openai.gpt-5.6-sol", "isDefault": false }),
        ];
        assert_eq!(
            pick_default_model(&models).as_deref(),
            Some("openai.gpt-5.6-sol")
        );
        let plain = vec![
            json!({ "model": "o9", "isDefault": false }),
            json!({ "model": "gpt-6-luna", "isDefault": true }),
        ];
        assert_eq!(pick_default_model(&plain).as_deref(), Some("gpt-6-luna"));
        assert_eq!(pick_default_model(&[json!({ "model": "x" })]), None);
        assert_eq!(
            default_reasoning_effort("openai.gpt-6-astra"),
            Some("medium")
        );
        assert_eq!(default_reasoning_effort("gpt-6-luna"), None);
    }

    #[test]
    fn versions_are_parsed_like_t3() {
        assert_eq!(
            version_from_user_agent(
                "t3code_desktop/0.156.1 (Debian 13.0.0; x86_64) unknown (t3code_desktop; 0.1.0)"
            )
            .as_deref(),
            Some("0.156.1")
        );
        assert_eq!(
            cli_version("codex-cli 0.172.0\n").as_deref(),
            Some("0.172.0")
        );
        assert_eq!(
            cli_version("codex-cli 0.160.0-alpha.1").as_deref(),
            Some("0.160.0-alpha.1")
        );
        assert_eq!(cli_version("0.1.4161006").as_deref(), Some("0.1.4161006"));
        assert_eq!(cli_version("nothing here"), None);
    }
}
