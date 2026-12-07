use s1_protocol::model::{AgentKind, ModelInfo};
use s1_protocol::settings::AgentSettings;

pub(super) fn merge_models(
    catalog: &[ModelInfo],
    settings: &AgentSettings,
    efforts: &[String],
    kind: AgentKind,
) -> Vec<ModelInfo> {
    let mut list: Vec<ModelInfo> = catalog
        .iter()
        .map(|m| ModelInfo {
            hidden: settings.hidden_models.contains(&m.model_id),
            more: settings.more_models.contains(&m.model_id)
                && !settings.hidden_models.contains(&m.model_id),
            legacy: m.legacy || legacy(kind, &m.model_id),
            custom: false,
            ..m.clone()
        })
        .collect();
    for id in &settings.custom_models {
        if list.iter().any(|m| &m.model_id == id) {
            continue;
        }
        list.push(ModelInfo {
            efforts: efforts.to_vec(),
            custom: true,
            hidden: settings.hidden_models.contains(id),
            more: settings.more_models.contains(id) && !settings.hidden_models.contains(id),
            ..ModelInfo::new(id, settings.custom_model_names.get(id).unwrap_or(id))
        });
    }
    list.sort_by_key(|model| {
        let group = if model.hidden {
            3
        } else if model.more {
            2
        } else if settings.favorite_models.contains(&model.model_id) {
            0
        } else {
            1
        };
        let index = settings
            .model_order
            .iter()
            .position(|id| id == &model.model_id)
            .unwrap_or(usize::MAX);
        (group, index)
    });
    list
}

pub(super) fn union_efforts(provider: Vec<String>, catalog: &[ModelInfo]) -> Vec<String> {
    if !provider.is_empty() {
        return provider;
    }
    let mut all: Vec<String> = Vec::new();
    for model in catalog {
        for effort in &model.efforts {
            if !all.contains(effort) {
                all.push(effort.clone());
            }
        }
    }
    all
}

fn legacy(kind: AgentKind, id: &str) -> bool {
    match kind {
        AgentKind::Claude => {
            let id = id.strip_prefix("claude-").unwrap_or(id).replace('.', "-");
            matches!(
                id.as_str(),
                "fable-5-1"
                    | "fable-5"
                    | "opus-5"
                    | "opus-5-0"
                    | "opus-4-8"
                    | "opus-4-7"
                    | "opus-4-6"
                    | "opus-4-6-20251117"
                    | "opus-4-5"
                    | "sonnet-5"
                    | "sonnet-5-0"
                    | "sonnet-4-6"
                    | "sonnet-4-6-20251117"
                    | "haiku-4-5"
                    | "haiku-4-5-20251001"
            )
        }
        AgentKind::Codex => matches!(
            id.strip_prefix("openai.").unwrap_or(id),
            "gpt-6-sol"
                | "gpt-5.6-sol"
                | "gpt-5.6-terra"
                | "gpt-5.6-luna"
                | "gpt-5.5"
                | "gpt-5.4-mini"
                | "gpt-5.3-codex-spark"
        ),
        AgentKind::Agy => matches!(
            id,
            "gemini-3.7-flash-high"
                | "gemini-3.7-flash-medium"
                | "gemini-3.7-flash-low"
                | "gemini-3.6-flash-high"
                | "gemini-3.6-flash-medium"
                | "gemini-3.6-flash-low"
                | "gemini-pro-agent"
                | "gemini-3.1-pro-low"
        ),
        AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake | AgentKind::Opencode | AgentKind::Pi => {
            false
        }
    }
}
