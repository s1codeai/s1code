use std::collections::{HashMap, HashSet};

use s1_protocol::pull_request::panel::{
    PullRequestPanelStack, PullRequestPanelStackKind, PullRequestPanelStackLayer,
};
use s1_protocol::pull_request::{
    PullRequestStackLayer, PullRequestState, ThreadPullRequestKey, ThreadPullRequestLink,
    ThreadPullRequestLinkSource,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn environment_links(
    current: Vec<ThreadPullRequestLink>,
    dismissed: &[ThreadPullRequestKey],
    others: impl IntoIterator<Item = ThreadPullRequestLink>,
) -> Vec<ThreadPullRequestLink> {
    let mut links = current;
    for link in others {
        if dismissed.iter().any(|key| key.matches(&link.identity.key)) {
            continue;
        }
        match links
            .iter_mut()
            .find(|known| known.identity.key.matches(&link.identity.key))
        {
            Some(known) if synced_at(&link) > synced_at(known) => *known = link,
            Some(_) => {}
            None => links.push(link),
        }
    }
    links
}

fn synced_at(link: &ThreadPullRequestLink) -> Option<OffsetDateTime> {
    let value = link
        .snapshot
        .as_ref()
        .map_or(link.linked_at.as_str(), |snapshot| {
            snapshot.synced_at.as_str()
        });
    OffsetDateTime::parse(value, &Rfc3339).ok()
}

pub fn derived_stack(
    links: &[ThreadPullRequestLink],
    target: &ThreadPullRequestKey,
) -> Option<PullRequestPanelStack> {
    let links: Vec<_> = links
        .iter()
        .filter(|link| {
            link.stack.is_none()
                && link.source != ThreadPullRequestLinkSource::StackDismissed
                && link.identity.key.host.eq_ignore_ascii_case(&target.host)
                && link
                    .identity
                    .key
                    .repository
                    .eq_ignore_ascii_case(&target.repository)
        })
        .filter_map(|link| Some((link, link.snapshot.as_ref()?)))
        .collect();
    let selected = links
        .iter()
        .position(|(link, _)| link.identity.key.matches(target))?;
    let mut heads = HashMap::new();
    for (index, (_, snapshot)) in links.iter().enumerate() {
        heads
            .entry(snapshot.head_branch.as_str())
            .and_modify(|slot| *slot = None)
            .or_insert(Some(index));
    }
    let parents: Vec<_> = links
        .iter()
        .enumerate()
        .map(|(index, (link, snapshot))| {
            let parent = heads
                .get(snapshot.base_branch.as_str())
                .copied()
                .flatten()?;
            (index != parent && !landed_before_linked(link, links[parent].0)).then_some(parent)
        })
        .collect();
    let mut root = selected;
    let mut ancestors = HashSet::new();
    while let Some(parent) = parents[root] {
        if !ancestors.insert(root) {
            return None;
        }
        root = parent;
    }
    let mut children = vec![Vec::new(); links.len()];
    for (index, parent) in parents.into_iter().enumerate() {
        if let Some(parent) = parent {
            children[parent].push(index);
        }
    }
    let mut layers = Vec::new();
    let mut remaining = vec![(root, 0u32)];
    while let Some((index, depth)) = remaining.pop() {
        let (link, snapshot) = links[index];
        layers.push(PullRequestPanelStackLayer {
            depth,
            layer: PullRequestStackLayer {
                number: link.identity.key.number,
                head_branch: snapshot.head_branch.clone(),
                state: snapshot.state,
                title: Some(snapshot.title.clone()),
                is_draft: Some(snapshot.is_draft),
                head_sha: None,
            },
        });
        remaining.extend(
            children[index]
                .iter()
                .rev()
                .map(|child| (*child, depth + 1)),
        );
    }
    (layers.len() > 1).then(|| PullRequestPanelStack {
        kind: PullRequestPanelStackKind::Derived,
        number: None,
        base: links[root].1.base_branch.clone(),
        layers,
        fresh: true,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::pull_request::GitStatusPullRequest;

    fn link(number: u32, head: &str, base: &str) -> ThreadPullRequestLink {
        GitStatusPullRequest {
            number: number.try_into().unwrap(),
            title: format!("PR {number}"),
            url: format!("https://github.com/s1-test/demo/pull/{number}"),
            base_ref: base.into(),
            head_ref: head.into(),
            state: PullRequestState::Open,
            is_draft: None,
            updated_at: None,
        }
        .branch_link()
        .unwrap()
    }

    #[test]
    fn orders_the_base_and_children_without_claiming_native_membership() {
        let links = [
            link(2, "upper", "lower"),
            link(1, "lower", "main"),
            link(3, "side", "lower"),
        ];
        let stack = derived_stack(&links, &links[0].identity.key).unwrap();
        assert_eq!(stack.kind, PullRequestPanelStackKind::Derived);
        assert_eq!(stack.base, "main");
        let layers: Vec<_> = stack
            .layers
            .iter()
            .map(|layer| (layer.layer.number.get(), layer.depth))
            .collect();
        assert_eq!(layers, [(1, 0), (2, 1), (3, 1)]);
        assert!(
            stack
                .layers
                .iter()
                .all(|layer| layer.layer.head_sha.is_none())
        );
        let duplicate = [links[0].clone(), links[1].clone(), link(3, "lower", "main")];
        assert!(derived_stack(&duplicate, &duplicate[0].identity.key).is_none());
        let cycle = [link(1, "lower", "upper"), link(2, "upper", "lower")];
        assert!(derived_stack(&cycle, &cycle[0].identity.key).is_none());
    }

    fn synced(number: u32, head: &str, base: &str, at: &str) -> ThreadPullRequestLink {
        let mut link = link(number, head, base);
        link.linked_at = at.into();
        if let Some(snapshot) = link.snapshot.as_mut() {
            snapshot.synced_at = at.into();
        }
        link
    }

    #[test]
    fn stacks_pull_requests_linked_from_other_threads() {
        let upper = synced(2, "upper", "lower", "2026-12-07T10:00:00Z");
        let lower = synced(1, "lower", "main", "2026-12-07T09:00:00Z");
        assert!(derived_stack(std::slice::from_ref(&upper), &upper.identity.key).is_none());
        let links = environment_links(vec![upper.clone()], &[], [lower.clone()]);
        let stack = derived_stack(&links, &upper.identity.key).unwrap();
        let layers: Vec<_> = stack
            .layers
            .iter()
            .map(|layer| (layer.layer.number.get(), layer.depth))
            .collect();
        assert_eq!(layers, [(1, 0), (2, 1)]);

        let renamed = synced(2, "upper", "renamed", "2026-12-07T11:00:00Z");
        let links = environment_links(vec![upper.clone()], &[], [renamed, lower.clone()]);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].snapshot.as_ref().unwrap().base_branch, "renamed");
        assert!(derived_stack(&links, &upper.identity.key).is_none());

        let dismissed = lower.identity.key.clone();
        let links = environment_links(vec![upper.clone()], &[dismissed], [lower]);
        assert!(derived_stack(&links, &upper.identity.key).is_none());
    }
}
