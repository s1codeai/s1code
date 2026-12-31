use s1_protocol::model::{AgentInfo, AgentStatus, ProviderAuth, ProviderHealth, ProviderState};
use s1_protocol::settings::Settings;

pub(crate) fn agents_after(
    agents: &[AgentInfo],
    before: &Settings,
    after: &Settings,
) -> Option<Vec<AgentInfo>> {
    let mut changed = false;
    let shown = agents
        .iter()
        .filter_map(|agent| {
            let id = &agent.agent_id;
            let old = before.provider_instances.get(id);
            let new = after.provider_instances.get(id);
            if agent.removable && old.is_some() && new.is_none() {
                changed = true;
                return None;
            }
            let mut agent = agent.clone();
            let enabled = after.agent_or_default(id).enabled;
            if before.agent_or_default(id).enabled != enabled {
                changed = true;
                switch(&mut agent, enabled);
            }
            let name = new.and_then(|provider| provider.display_name.as_ref());
            if let Some(name) = name
                && old.and_then(|provider| provider.display_name.as_ref()) != Some(name)
            {
                changed = true;
                agent.name.clone_from(name);
            }
            Some(agent)
        })
        .collect();
    changed.then_some(shown)
}

fn switch(agent: &mut AgentInfo, enabled: bool) {
    agent.enabled = enabled;
    agent.available = false;
    agent.probe_pending = false;
    if enabled {
        agent.status = AgentStatus::Checking;
        agent.health = None;
        return;
    }
    agent.status = AgentStatus::Disabled;
    let known = agent.health.take();
    agent.health = Some(ProviderHealth {
        state: ProviderState::Disabled,
        installed: known.as_ref().is_some_and(|health| health.installed),
        executable: known.as_ref().and_then(|health| health.executable.clone()),
        config_dir: known.as_ref().and_then(|health| health.config_dir.clone()),
        auth: known.map_or_else(ProviderAuth::default, |health| health.auth),
        message: None,
    });
}
