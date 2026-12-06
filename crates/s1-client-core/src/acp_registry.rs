use s1_protocol::acp_registry::{AcpRegistryAgent, AcpRegistryCatalog};

pub fn search(catalog: AcpRegistryCatalog, query: &str) -> Vec<AcpRegistryAgent> {
    let query: String = query
        .trim()
        .chars()
        .take(160)
        .collect::<String>()
        .to_lowercase();
    if query.is_empty() {
        return catalog.agents;
    }
    let mut matches: Vec<_> = catalog
        .agents
        .into_iter()
        .filter_map(|agent| rank(&agent, &query).map(|rank| (rank, agent)))
        .collect();
    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, agent)| agent).collect()
}

fn rank(agent: &AcpRegistryAgent, query: &str) -> Option<u8> {
    let id = agent.target.agent_id.to_lowercase();
    let name = agent.name.to_lowercase();
    let authors = agent.authors.join(" ").to_lowercase();
    let identity = format!("{id} {name}");
    let terms = || query.split_whitespace();
    if id == query || name == query {
        return Some(0);
    }
    if id.starts_with(query) || name.starts_with(query) {
        return Some(10);
    }
    if terms().all(|term| {
        identity
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word.starts_with(term))
    }) {
        return Some(20);
    }
    if terms().all(|term| identity.contains(term)) {
        return Some(30);
    }
    if terms().all(|term| authors.contains(term)) {
        return Some(40);
    }
    let searchable = format!("{identity} {authors} {}", agent.description.to_lowercase());
    terms().all(|term| searchable.contains(term)).then_some(50)
}
