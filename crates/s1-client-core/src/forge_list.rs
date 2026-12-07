use std::cmp::{Ordering, Reverse};
use std::collections::HashSet;

use s1_protocol::forge_list::{
    ForgeListEntry, ForgeListFilters, ForgeListInput, ForgeListItem, ForgeListKind, ForgeListPage,
    ForgeListSort, ForgeListTarget, ListedPullRequest,
};
use s1_protocol::issue::ThreadIssueKey;
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::{
    PullRequestChecksState, PullRequestMergeability, PullRequestReviewDecision, PullRequestState,
    ThreadPullRequestKey, visible_pull_requests,
};
use s1_protocol::source_control::SourceControlProviderKind;

#[derive(Default)]
pub struct ForgeListing {
    revision: u64,
    filters: Option<ForgeListFilters>,
    page: Option<ForgeListPage>,
}

pub struct ForgeListRead {
    pub input: ForgeListInput,
    revision: u64,
    previous: Option<ForgeListPage>,
}

impl ForgeListing {
    pub fn begin(&mut self, filters: ForgeListFilters, more: bool) -> ForgeListRead {
        self.revision = self.revision.wrapping_add(1);
        let previous = if more && self.filters.as_ref() == Some(&filters) {
            self.page.clone()
        } else {
            None
        };
        ForgeListRead {
            input: ForgeListInput {
                filters,
                cursors: previous.as_ref().map(|page| page.next_cursors.clone()),
            },
            previous,
            revision: self.revision,
        }
    }

    pub fn finish(&mut self, read: ForgeListRead, page: ForgeListPage) -> ForgeListPage {
        let page = merge_pages(read.previous, page, &read.input.filters);
        if self.revision == read.revision {
            self.filters = Some(read.input.filters);
            self.page = Some(page.clone());
        }
        page
    }
}

fn merge_pages(
    previous: Option<ForgeListPage>,
    mut page: ForgeListPage,
    filters: &ForgeListFilters,
) -> ForgeListPage {
    if let Some(previous) = previous {
        page.entries.extend(previous.entries);
        page.failures
            .extend(previous.failures.into_iter().filter(|failure| {
                let repository = &failure.repository;
                let key = format!(
                    "{} {}",
                    repository.host,
                    repository.name.to_ascii_lowercase()
                );
                !previous.next_cursors.contains_key(&key)
            }));
    }
    let mut seen = HashSet::new();
    page.entries.retain(|entry| {
        let url = match &entry.item {
            ForgeListItem::PullRequest(pr) => &pr.identity.url,
            ForgeListItem::Issue(issue) => &issue.url,
        };
        seen.insert(url.to_ascii_lowercase())
    });
    page.entries.sort_by(|a, b| {
        compare(a, b, filters)
            .then_with(|| b.repository.host.cmp(&a.repository.host))
            .then_with(|| a.repository.name.cmp(&b.repository.name))
    });
    page
}

fn size(pr: &ListedPullRequest) -> Option<u64> {
    Some(u64::from(pr.snapshot.additions?) + u64::from(pr.snapshot.deletions?))
}

fn merge_readiness(pr: &ListedPullRequest) -> u8 {
    let snapshot = &pr.snapshot;
    if snapshot.mergeability == Some(PullRequestMergeability::Conflicting) {
        return 4;
    }
    if snapshot.state != PullRequestState::Open {
        return 3;
    }
    if snapshot.is_draft || snapshot.checks_state != Some(PullRequestChecksState::Passing) {
        return 2;
    }
    u8::from(snapshot.review_decision != Some(PullRequestReviewDecision::Approved))
}

fn blocked_on_author(pr: &ListedPullRequest) -> u8 {
    let snapshot = &pr.snapshot;
    if snapshot.state != PullRequestState::Open {
        return 6;
    }
    if snapshot.mergeability == Some(PullRequestMergeability::Conflicting) {
        return 0;
    }
    if snapshot.review_decision == Some(PullRequestReviewDecision::ChangesRequested) {
        return 1;
    }
    if snapshot.checks_state == Some(PullRequestChecksState::Failing) {
        return 2;
    }
    if snapshot.is_draft {
        return 3;
    }
    if snapshot.checks_state == Some(PullRequestChecksState::Passing)
        && snapshot.review_decision == Some(PullRequestReviewDecision::Approved)
    {
        return 5;
    }
    4
}

fn compare(a: &ForgeListEntry, b: &ForgeListEntry, filters: &ForgeListFilters) -> Ordering {
    match (&a.item, &b.item) {
        (ForgeListItem::PullRequest(a), ForgeListItem::PullRequest(b)) => {
            let smallest = || (size(a).is_none(), size(a)).cmp(&(size(b).is_none(), size(b)));
            match filters.sort {
                ForgeListSort::Ready if filters.query.trim().is_empty() => merge_readiness(a)
                    .cmp(&merge_readiness(b))
                    .then_with(smallest),
                ForgeListSort::Blocked if filters.query.trim().is_empty() => {
                    if filters.involvement
                        == s1_protocol::forge_list::ForgeListInvolvement::Authored
                    {
                        blocked_on_author(a).cmp(&blocked_on_author(b))
                    } else {
                        b.requested_viewer.cmp(&a.requested_viewer)
                    }
                }
                ForgeListSort::Updated | ForgeListSort::Ready | ForgeListSort::Blocked => {
                    Ordering::Equal
                }
                ForgeListSort::Newest => b.created_at.cmp(&a.created_at),
                ForgeListSort::Oldest => a.created_at.cmp(&b.created_at),
                ForgeListSort::Largest => size(b).cmp(&size(a)),
                ForgeListSort::Smallest => smallest(),
            }
            .then_with(|| b.snapshot.updated_at.cmp(&a.snapshot.updated_at))
            .then_with(|| a.identity.key.number.cmp(&b.identity.key.number))
        }
        (ForgeListItem::Issue(a), ForgeListItem::Issue(b)) => {
            let primary = match filters.sort {
                ForgeListSort::Newest => b.created_at.cmp(&a.created_at),
                ForgeListSort::Ready
                | ForgeListSort::Blocked
                | ForgeListSort::Updated
                | ForgeListSort::Oldest
                | ForgeListSort::Largest
                | ForgeListSort::Smallest => Ordering::Equal,
            };
            primary
                .then_with(|| b.summary.updated_at.cmp(&a.summary.updated_at))
                .then_with(|| a.key.key.cmp(&b.key.key))
        }
        (ForgeListItem::PullRequest(_), ForgeListItem::Issue(_)) => Ordering::Less,
        (ForgeListItem::Issue(_), ForgeListItem::PullRequest(_)) => Ordering::Greater,
    }
}

pub fn linked_threads<'a>(
    threads: impl Iterator<Item = &'a ThreadSummary>,
    target: ForgeListTarget,
    kind: ForgeListKind,
) -> Vec<&'a ThreadSummary> {
    let pr = ThreadPullRequestKey {
        host: target.host.clone(),
        repository: target.repository.clone(),
        number: target.number,
    };
    let issue = ThreadIssueKey {
        tracker: SourceControlProviderKind::GitHub,
        host: target.host,
        scope: target.repository,
        key: target.number.to_string(),
    };
    let mut matches: Vec<_> = threads
        .filter(|thread| {
            !thread.archived
                && match kind {
                    ForgeListKind::PullRequests => visible_pull_requests(thread)
                        .iter()
                        .any(|link| link.identity.key.matches(&pr)),
                    ForgeListKind::Issues => {
                        thread.issues.iter().any(|link| link.key.matches(&issue))
                    }
                }
        })
        .collect();
    matches.sort_by_key(|thread| Reverse(thread.updated_at));
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::forge_list::{ForgeListInvolvement, ForgeListState};

    fn filters(query: &str) -> ForgeListFilters {
        ForgeListFilters {
            kind: ForgeListKind::Issues,
            state: ForgeListState::Open,
            involvement: ForgeListInvolvement::All,
            sort: ForgeListSort::Updated,
            query: query.to_owned(),
            project_id: None,
            excluded_projects: Vec::new(),
            host: None,
            draft: None,
            review: None,
            checks: None,
            author: None,
            assignee: None,
            labels: Vec::new(),
        }
    }

    #[test]
    fn forge_listing_keeps_new_query_cursors_when_an_older_request_finishes_last() {
        let mut listing = ForgeListing::default();
        let old = listing.begin(filters("old"), false);
        let fresh = listing.begin(filters("fresh"), false);
        let cursors = [("github.com s1-test/demo".to_owned(), "next".to_owned())].into();
        listing.finish(
            fresh,
            ForgeListPage {
                next_cursors: cursors,
                ..Default::default()
            },
        );
        listing.finish(old, ForgeListPage::default());
        let next = listing.begin(filters("fresh"), true);
        assert_eq!(
            next.input.cursors.unwrap()["github.com s1-test/demo"],
            "next"
        );
        let changed = listing.begin(filters("another search"), true);
        assert!(changed.input.cursors.is_none());
    }
}
