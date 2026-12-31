mod activity;
mod merge;
mod merge_wait;
mod policy;
mod reactions;

pub use activity::{CheckEvent, check_events};
pub use merge::MergeFlight;
pub use merge_wait::{MergeWaitStep, merge_wait_step};
pub use policy::{PullRequestFocus, can_merge, panel_reasons, snapshot_focus};
pub use reactions::preview_reactions;

use std::cmp::Reverse;
use std::collections::HashMap;

use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::panel::PullRequestPanelStackKind;
use s1_protocol::pull_request::{
    PullRequestState, ThreadPullRequestLink, derived_parents, visible_pull_requests,
};

pub struct DisplayPullRequest {
    pub link: ThreadPullRequestLink,
    pub stack: Option<PullRequestPanelStackKind>,
    pub depth: u32,
}

pub fn for_thread(thread: &ThreadSummary) -> Vec<DisplayPullRequest> {
    order(visible_pull_requests(thread))
}

fn is_open(link: &ThreadPullRequestLink) -> bool {
    link.snapshot
        .as_ref()
        .is_none_or(|s| s.state == PullRequestState::Open)
}

#[derive(Default, Clone, Copy)]
struct Position {
    group: usize,
    depth: u32,
    kind: Option<PullRequestPanelStackKind>,
}

fn positions(links: &[ThreadPullRequestLink]) -> Vec<Position> {
    let mut slots: Vec<_> = (0..links.len())
        .map(|group| Position {
            group,
            ..Position::default()
        })
        .collect();
    let mut native = HashMap::new();
    let mut membership = HashMap::new();
    let repository = |link: &ThreadPullRequestLink| {
        let key = &link.identity.key;
        (
            key.host.to_ascii_lowercase(),
            key.repository.to_ascii_lowercase(),
        )
    };
    for (index, link) in links.iter().enumerate() {
        let Some(stack) = link.stack.as_ref().map(|saved| &saved.stack) else {
            continue;
        };
        let repo = repository(link);
        let group = *native.entry((repo.clone(), &stack.id)).or_insert(index);
        for (depth, layer) in stack.layers.iter().enumerate() {
            membership.insert(
                (repo.clone(), layer.number),
                Position {
                    group,
                    depth: depth as u32,
                    kind: Some(PullRequestPanelStackKind::Native),
                },
            );
        }
    }
    let mut indices = Vec::new();
    for (index, link) in links.iter().enumerate() {
        if let Some(slot) = membership.get(&(repository(link), link.identity.key.number)) {
            slots[index] = *slot;
        } else {
            indices.push(index);
        }
    }
    let members: Vec<_> = indices.iter().map(|&i| &links[i]).collect();
    let parents = derived_parents(&members);
    let mut children = vec![Vec::new(); indices.len()];
    let mut roots = Vec::new();
    for (child, parent) in parents.into_iter().enumerate() {
        if let Some(parent) = parent {
            children[parent].push(child);
        } else {
            roots.push(child);
        }
    }
    for root in roots {
        if children[root].is_empty() {
            continue;
        }
        let mut pending = vec![(root, 0)];
        while let Some((index, depth)) = pending.pop() {
            slots[indices[index]] = Position {
                group: indices[root],
                depth,
                kind: Some(PullRequestPanelStackKind::Derived),
            };
            pending.extend(children[index].iter().map(|&child| (child, depth + 1)));
        }
    }
    slots
}

fn order(links: Vec<ThreadPullRequestLink>) -> Vec<DisplayPullRequest> {
    let slots = positions(&links);
    let mut newest = vec![String::new(); links.len()];
    for (position, link) in slots.iter().zip(&links) {
        if is_open(link) && link.linked_at > newest[position.group] {
            newest[position.group].clone_from(&link.linked_at);
        }
    }
    let one_chain = slots.iter().all(|s| s.group == slots[0].group);
    let mut rows: Vec<_> = links.into_iter().zip(slots).enumerate().collect();
    rows.sort_by_cached_key(|(index, (link, slot))| {
        let open = is_open(link);
        let latest = if open || one_chain {
            &newest[slot.group]
        } else {
            link.snapshot
                .as_ref()
                .and_then(|s| s.updated_at.as_ref())
                .unwrap_or(&link.linked_at)
        };
        (
            !open,
            Reverse(latest.clone()),
            slot.group,
            Reverse(slot.depth),
            Reverse(*index),
        )
    });
    rows.into_iter()
        .map(|(_, (link, slot))| DisplayPullRequest {
            link,
            stack: slot.kind,
            depth: slot.depth,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::pull_request::{
        GitStatusPullRequest, PullRequestStack, PullRequestStackLayer, ThreadPullRequestStack,
        ThreadPullRequestStackKind,
    };

    fn link(repo: &str, number: u32, head: &str, base: &str, day: u32) -> ThreadPullRequestLink {
        GitStatusPullRequest {
            number: number.try_into().unwrap(),
            title: format!("PR {number}"),
            url: format!("https://github.com/{repo}/pull/{number}"),
            base_ref: base.into(),
            head_ref: head.into(),
            head_sha: None,
            state: PullRequestState::Open,
            is_draft: None,
            merged_at: None,
            updated_at: Some(format!("2026-12-{day:02}T00:00:00Z")),
        }
        .branch_link()
        .unwrap()
    }

    #[test]
    fn prioritizes_the_top_of_the_latest_open_chain_without_crossing_repositories() {
        let base = link("x/demo", 1, "base", "main", 5);
        let mut upper = link("X/Demo", 2, "upper", "base", 1);
        let mut other = link("y/demo", 1, "base", "main", 3);
        let rows = order(vec![base.clone(), other.clone(), upper.clone()]);
        assert_eq!(rows[0].link, upper);
        assert_eq!(rows[0].depth, 1);
        assert_eq!(rows[1].link, base);
        assert_eq!(rows[2].stack, None);
        other.linked_at = "2026-12-10T00:00:00Z".into();
        assert_eq!(
            order(vec![base.clone(), other.clone(), upper.clone()])[0].link,
            other
        );
        other.snapshot.as_mut().unwrap().state = PullRequestState::Merged;
        upper.snapshot.as_mut().unwrap().state = PullRequestState::Closed;
        assert_eq!(order(vec![other, upper, base.clone()])[0].link, base);
        assert!(order(vec![]).is_empty());
    }

    #[test]
    fn native_stack_order_survives_renamed_branches_and_closed_layers() {
        let mut links = vec![
            link("x/demo", 1, "head", "main", 3),
            link("x/demo", 2, "renamed", "main", 2),
        ];
        let stack = ThreadPullRequestStack {
            kind: ThreadPullRequestStackKind::Native,
            stack: PullRequestStack {
                id: "stack".into(),
                number: 1.try_into().unwrap(),
                url: "url".into(),
                base: "main".into(),
                layers: links
                    .iter()
                    .map(|link| PullRequestStackLayer {
                        number: link.identity.key.number,
                        head_branch: "old".into(),
                        state: PullRequestState::Open,
                        is_draft: None,
                        head_sha: None,
                        title: None,
                    })
                    .collect(),
            },
        };
        links[1].stack = Some(stack);
        assert_eq!(order(links.clone())[0].link, links[1]);
        links[1].snapshot.as_mut().unwrap().state = PullRequestState::Merged;
        assert_eq!(order(links.clone())[0].link, links[0]);
    }
}
