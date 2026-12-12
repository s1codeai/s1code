use std::collections::HashMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{PullRequestState, ThreadPullRequestLink};

pub fn derived_parents(links: &[&ThreadPullRequestLink]) -> Vec<Option<usize>> {
    let branch = |link: &ThreadPullRequestLink, name: &str| {
        let key = &link.identity.key;
        (
            key.host.to_ascii_lowercase(),
            key.repository.to_ascii_lowercase(),
            name.to_owned(),
        )
    };
    let mut heads = HashMap::new();
    for (index, link) in links.iter().enumerate() {
        if let Some(snapshot) = &link.snapshot {
            heads
                .entry(branch(link, &snapshot.head_branch))
                .and_modify(|slot| *slot = None)
                .or_insert(Some(index));
        }
    }
    links
        .iter()
        .enumerate()
        .map(|(index, link)| {
            let snapshot = link.snapshot.as_ref()?;
            let parent = heads
                .get(&branch(link, &snapshot.base_branch))
                .copied()
                .flatten()?;
            (index != parent && !landed_before_linked(link, links[parent])).then_some(parent)
        })
        .collect()
}

fn landed_before_linked(link: &ThreadPullRequestLink, parent: &ThreadPullRequestLink) -> bool {
    let Some(snapshot) = link
        .snapshot
        .as_ref()
        .filter(|snapshot| snapshot.state != PullRequestState::Open)
    else {
        return false;
    };
    let ended = snapshot
        .merged_at
        .as_ref()
        .or(snapshot.closed_at.as_ref())
        .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok());
    let linked = OffsetDateTime::parse(&parent.linked_at, &Rfc3339).ok();
    ended
        .zip(linked)
        .is_some_and(|(ended, linked)| ended < linked)
}
