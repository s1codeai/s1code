use s1_protocol::model::AgentInfo;
use s1_protocol::model_selection::{ModelOptions, ModelSelection};
use s1_protocol::settings::{AgentSettings, Settings};

pub fn configured_model(agent: &AgentInfo, config: &AgentSettings) -> String {
    if let Some(id) = &config.default_model
        && agent.models.iter().any(|model| model.model_id == *id)
    {
        return id.clone();
    }
    agent
        .models
        .iter()
        .find(|model| model.is_default && !model.hidden)
        .or_else(|| agent.models.iter().find(|model| !model.hidden))
        .map(|model| model.model_id.clone())
        .unwrap_or_default()
}

pub fn picker_selection(
    settings: &Settings,
    agent: &AgentInfo,
    model_id: Option<&str>,
    current: Option<&ModelSelection>,
) -> ModelSelection {
    let config = settings.agent_or_default(&agent.agent_id);
    let fallback = configured_model(agent, &config);
    let current = current.filter(|selection| selection.agent_id == agent.agent_id);
    if let Some(current) = current {
        let current_model = if current.model_id.is_empty() {
            fallback.as_str()
        } else {
            &current.model_id
        };
        if model_id.is_none_or(|id| id == current_model) {
            return selection(agent, current_model.into(), current.options.clone());
        }
    }
    let remembered = settings
        .model_memory
        .last_model_by_agent
        .get(&agent.agent_id)
        .filter(|id| agent.models.iter().any(|model| model.model_id == **id));
    let id = model_id
        .map(str::to_owned)
        .or_else(|| remembered.cloned())
        .unwrap_or_else(|| fallback.clone());
    let options = remembered_options(settings, agent, &id, &fallback)
        .cloned()
        .unwrap_or_else(|| ModelOptions {
            effort: (id == fallback).then_some(config.default_effort).flatten(),
            service_tier: None,
        });
    selection(agent, id, options)
}

pub fn new_thread_selection(
    settings: &Settings,
    agents: &[AgentInfo],
    project_agent: Option<&str>,
    forced_agent: Option<&str>,
    carried: Option<&ModelSelection>,
) -> Option<ModelSelection> {
    let ready = |id: &str| {
        agents
            .iter()
            .find(|agent| agent.enabled && agent.available && agent.agent_id == id)
    };
    if let Some(agent) = forced_agent.and_then(ready) {
        return Some(picker_selection(settings, agent, None, None));
    }
    let configured_agent = settings.defaults.agent_id.as_deref().and_then(ready);
    let explicit = project_agent.and_then(ready).or_else(|| {
        configured_agent.filter(|agent| {
            settings
                .agent(&agent.agent_id)
                .and_then(|config| config.default_model.as_ref())
                .is_some_and(|id| agent.models.iter().any(|model| model.model_id == *id))
        })
    });
    if let Some(agent) = explicit {
        let config = settings.agent_or_default(&agent.agent_id);
        let id = configured_model(agent, &config);
        let options = ModelOptions {
            effort: config.default_effort,
            service_tier: None,
        };
        return Some(selection(agent, id, options));
    }
    if let Some(current) = carried
        && let Some(agent) = ready(&current.agent_id)
    {
        return Some(picker_selection(settings, agent, None, Some(current)));
    }
    let agent = settings
        .model_memory
        .active_agent
        .as_deref()
        .and_then(ready)
        .or(configured_agent)
        .or_else(|| agents.iter().find(|agent| agent.enabled && agent.available))?;
    Some(picker_selection(settings, agent, None, None))
}

fn remembered_options<'a>(
    settings: &'a Settings,
    agent: &AgentInfo,
    id: &str,
    fallback: &str,
) -> Option<&'a ModelOptions> {
    settings
        .model_memory
        .options(&agent.agent_id, id)
        .or_else(|| {
            (id == fallback)
                .then(|| settings.model_memory.options(&agent.agent_id, ""))
                .flatten()
        })
}

fn selection(agent: &AgentInfo, model_id: String, options: ModelOptions) -> ModelSelection {
    ModelSelection {
        agent_id: agent.agent_id.clone(),
        model_id,
        options,
    }
    .normalized(agent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::model::{AgentKind, AgentStatus, Capabilities, ModelInfo, ServiceTier};
    use std::collections::BTreeMap;

    fn agent(id: &str, name: &str, models: Vec<ModelInfo>) -> AgentInfo {
        AgentInfo {
            capabilities: Capabilities::default(),
            agent_id: id.into(),
            name: name.into(),
            available: true,
            text_model: None,
            version: None,
            version_advisory: None,
            update: None,
            models,
            status: AgentStatus::Ready,
            probe_pending: false,
            enabled: true,
            kind: if id == "claude" {
                AgentKind::Claude
            } else {
                AgentKind::Codex
            },
            command: None,
            efforts: Vec::new(),
            checked_at: None,
            health: None,
            removable: false,
            limits: None,
        }
    }

    fn model(id: &str, efforts: &[&str], default: Option<&str>, fast: bool) -> ModelInfo {
        ModelInfo {
            efforts: efforts.iter().map(|effort| (*effort).into()).collect(),
            default_effort: default.map(str::to_owned),
            service_tiers: if fast {
                vec![ServiceTier {
                    id: "fast".into(),
                    name: "Fast".into(),
                }]
            } else {
                Vec::new()
            },
            ..ModelInfo::new(id, id)
        }
    }

    #[test]
    fn claude_recovers_model_and_options_after_codex_selection() {
        let claude = agent(
            "claude",
            "Claude",
            vec![
                model("opus", &["low", "high"], Some("low"), true),
                model("sonnet", &["low", "high"], Some("low"), true),
            ],
        );
        let codex = agent(
            "codex",
            "Codex",
            vec![model("gpt", &["low", "high"], Some("low"), false)],
        );
        let mut settings = Settings::default();
        let sonnet = selection(
            &claude,
            "sonnet".into(),
            ModelOptions {
                effort: Some("high".into()),
                service_tier: Some("fast".into()),
            },
        );
        settings.model_memory.remember(sonnet.clone(), false);
        let codex_pick = picker_selection(&settings, &codex, Some("gpt"), Some(&sonnet));
        assert_eq!(codex_pick.options.effort.as_deref(), Some("low"));
        assert_eq!(codex_pick.options.service_tier, None);
        settings.model_memory.remember(codex_pick.clone(), false);
        let browsed = picker_selection(&settings, &claude, None, Some(&codex_pick));
        assert_eq!(browsed, sonnet);
        let opus = picker_selection(&settings, &claude, Some("opus"), Some(&sonnet));
        assert_eq!(opus.options.effort.as_deref(), Some("low"));
        assert_eq!(opus.options.service_tier.as_deref(), Some("default"));
        settings.model_memory.remember(opus.clone(), false);
        assert_eq!(
            picker_selection(&settings, &claude, Some("sonnet"), Some(&opus)),
            sonnet
        );
    }

    #[test]
    fn changing_options_on_an_older_model_keeps_the_last_model_selection() {
        let claude = agent(
            "claude",
            "Claude",
            vec![
                model("opus", &["low", "high"], Some("low"), true),
                model("sonnet", &["low", "high"], Some("low"), true),
            ],
        );
        let mut settings = Settings::default();
        let sonnet = picker_selection(&settings, &claude, Some("sonnet"), None);
        settings.model_memory.remember(sonnet.clone(), false);
        let opus = selection(
            &claude,
            "opus".into(),
            ModelOptions {
                effort: Some("high".into()),
                service_tier: Some("fast".into()),
            },
        );
        settings.model_memory.remember(opus.clone(), true);
        assert_eq!(picker_selection(&settings, &claude, None, None), sonnet);
        assert_eq!(
            picker_selection(&settings, &claude, Some("opus"), None),
            opus
        );
    }

    #[test]
    fn first_pick_uses_the_configured_models_effort_and_reset_stays_independent() {
        let claude = agent(
            "claude",
            "Claude",
            vec![
                model("opus", &["low", "high"], None, true),
                model("sonnet", &["high"], None, false),
            ],
        );
        let mut settings = Settings::default();
        settings.upsert(AgentSettings {
            default_model: Some("opus".into()),
            default_effort: Some("high".into()),
            ..AgentSettings::new("claude")
        });
        let mut picked = picker_selection(&settings, &claude, Some("opus"), None);
        assert_eq!(picked.options.effort.as_deref(), Some("high"));
        picked.options.effort = None;
        picked.options.service_tier = Some("fast".into());
        settings.model_memory.remember(picked.clone(), true);
        let other = picker_selection(&settings, &claude, Some("sonnet"), Some(&picked));
        assert_eq!(other.options, ModelOptions::default());
        assert_eq!(
            picker_selection(&settings, &claude, Some("opus"), Some(&other)),
            picked
        );
    }

    #[test]
    fn current_thread_options_take_precedence_on_reselect() {
        let claude = agent(
            "claude",
            "Claude",
            vec![model("opus", &["low", "high"], Some("low"), true)],
        );
        let mut settings = Settings::default();
        let mut own = picker_selection(&settings, &claude, Some("opus"), None);
        settings.model_memory.remember(own.clone(), false);
        own.options.effort = Some("high".into());
        own.options.service_tier = Some("fast".into());
        assert_eq!(
            picker_selection(&settings, &claude, Some("opus"), Some(&own)),
            own
        );
    }

    #[test]
    fn new_thread_uses_project_then_carry_then_sticky_then_configured_then_available() {
        let claude = agent(
            "claude",
            "Claude",
            vec![model("opus", &["low", "high"], Some("low"), true)],
        );
        let codex = agent(
            "codex",
            "Codex",
            vec![model("gpt", &["medium"], Some("medium"), false)],
        );
        let mut settings = Settings::default();
        settings.defaults.agent_id = Some("codex".into());
        settings.agents.push(AgentSettings {
            default_effort: Some("high".into()),
            ..AgentSettings::new("claude")
        });
        let claude_choice = picker_selection(&settings, &claude, None, None);
        let codex_choice = picker_selection(&settings, &codex, None, None);
        let agents = [claude, codex];
        assert_eq!(
            new_thread_selection(&settings, &agents, None, None, None),
            Some(codex_choice.clone())
        );
        settings.model_memory.remember(claude_choice.clone(), false);
        assert_eq!(
            new_thread_selection(&settings, &agents, None, None, None),
            Some(claude_choice.clone())
        );
        assert_eq!(
            new_thread_selection(&settings, &agents, None, None, Some(&codex_choice)),
            Some(codex_choice.clone())
        );
        assert_eq!(
            new_thread_selection(
                &settings,
                &agents,
                Some("claude"),
                None,
                Some(&codex_choice)
            ),
            Some(claude_choice.clone())
        );
        assert_eq!(
            new_thread_selection(&settings, &agents, Some("claude"), Some("codex"), None),
            Some(codex_choice)
        );
        settings.upsert(AgentSettings {
            default_model: Some("gpt".into()),
            ..AgentSettings::new("codex")
        });
        assert_eq!(
            new_thread_selection(&settings, &agents, None, None, Some(&claude_choice))
                .unwrap()
                .agent_id,
            "codex"
        );
        settings.model_memory = Default::default();
        settings.defaults.agent_id = Some("missing".into());
        assert_eq!(
            new_thread_selection(&settings, &agents, None, None, None),
            Some(claude_choice)
        );
    }

    #[test]
    fn unavailable_remembered_model_falls_back_to_configured_model_and_filters_options() {
        let codex = agent(
            "codex",
            "Codex",
            vec![model("gpt", &["medium"], Some("medium"), false)],
        );
        let mut settings = Settings::default();
        settings.model_memory.remember(
            ModelSelection {
                agent_id: "codex".into(),
                model_id: "retired".into(),
                options: ModelOptions::default(),
            },
            false,
        );
        settings.model_memory.options_by_model_by_agent.insert(
            "codex".into(),
            BTreeMap::from([(
                "gpt".into(),
                ModelOptions {
                    effort: Some("max".into()),
                    service_tier: Some("fast".into()),
                },
            )]),
        );
        let selection = picker_selection(&settings, &codex, None, None);
        assert_eq!(selection.model_id, "gpt");
        assert_eq!(selection.options.effort.as_deref(), Some("medium"));
        assert_eq!(selection.options.service_tier, None);
    }
}
