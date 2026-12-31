pub struct Listing<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub authors: &'a str,
    pub description: &'a str,
}

pub fn search<T>(agents: Vec<T>, query: &str, listing: impl Fn(&T) -> Listing<'_>) -> Vec<T> {
    let query: String = query
        .trim()
        .chars()
        .take(160)
        .collect::<String>()
        .to_lowercase();
    if query.is_empty() {
        return agents;
    }
    let mut matches: Vec<_> = agents
        .into_iter()
        .filter_map(|agent| rank(&listing(&agent), &query).map(|rank| (rank, agent)))
        .collect();
    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, agent)| agent).collect()
}

fn rank(agent: &Listing<'_>, query: &str) -> Option<u8> {
    let id = agent.id.to_lowercase();
    let name = agent.name.to_lowercase();
    let authors = agent.authors.to_lowercase();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_comes_before_its_author_and_the_description() {
        let agents = vec![
            ["alpha", "Alpha", "Example", "Works with cline"],
            ["beta", "Beta", "Cline Bot", ""],
            ["cline", "Cline", "Someone", ""],
            ["gamma", "Gamma", "", ""],
        ];
        let found = |query: &str| -> Vec<&str> {
            search(agents.clone(), query, |[id, name, authors, description]| {
                Listing {
                    id,
                    name,
                    authors,
                    description,
                }
            })
            .into_iter()
            .map(|agent| agent[0])
            .collect()
        };
        assert_eq!(found(" CLINE "), ["cline", "beta", "alpha"]);
        assert_eq!(found(""), ["alpha", "beta", "cline", "gamma"]);
        assert!(found("nothing").is_empty());
    }
}
