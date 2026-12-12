use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, HashSet};

use s1_protocol::forge_list::{
    ForgeListEntry, ForgeListFailure, ForgeListFilters, ForgeListInput, ForgeListItem,
    ForgeListKind, ForgeListPage, ForgeListRepository, ForgeListSort, ForgeListTarget,
    ListedPullRequest,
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

pub enum ForgeListStep {
    Read(Box<ForgeListRead>),
    Settled(ForgeListPage),
}

#[derive(Default)]
pub struct EnvironmentListings {
    listings: BTreeMap<String, ForgeListing>,
}

impl EnvironmentListings {
    pub fn begin(
        &mut self,
        environments: Vec<(String, ForgeListFilters)>,
        more: bool,
    ) -> Vec<(String, ForgeListStep)> {
        self.listings
            .retain(|env_id, _| environments.iter().any(|(wanted, _)| wanted == env_id));
        environments
            .into_iter()
            .map(|(env_id, filters)| {
                let listing = self.listings.entry(env_id.clone()).or_default();
                let step = match listing.settled(&filters).filter(|_| more) {
                    Some(page) => ForgeListStep::Settled(page),
                    None => ForgeListStep::Read(Box::new(listing.begin(filters, more))),
                };
                (env_id, step)
            })
            .collect()
    }

    pub fn finish(
        &mut self,
        env_id: &str,
        read: ForgeListRead,
        page: ForgeListPage,
    ) -> ForgeListPage {
        match self.listings.get_mut(env_id) {
            Some(listing) => listing.finish(read, page),
            None => merge_pages(read.previous, page, &read.input.filters),
        }
    }
}

impl ForgeListing {
    fn settled(&self, filters: &ForgeListFilters) -> Option<ForgeListPage> {
        if self.filters.as_ref() != Some(filters) {
            return None;
        }
        self.page
            .clone()
            .filter(|page| page.next_cursors.is_empty())
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct MergedForgeList {
    pub project_count: u32,
    pub repositories: Vec<(String, ForgeListRepository)>,
    pub entries: Vec<(String, ForgeListEntry)>,
    pub failures: Vec<(String, ForgeListFailure)>,
    pub has_more: bool,
}

pub fn merge_environments(
    pages: Vec<(String, ForgeListPage)>,
    filters: &ForgeListFilters,
) -> MergedForgeList {
    let mut merged = MergedForgeList::default();
    let mut seen = HashSet::new();
    for (env_id, page) in pages {
        merged.project_count = merged.project_count.saturating_add(page.project_count);
        merged.has_more |= !page.next_cursors.is_empty();
        merged.repositories.extend(
            page.repositories
                .into_iter()
                .map(|repository| (env_id.clone(), repository)),
        );
        merged.failures.extend(
            page.failures
                .into_iter()
                .map(|failure| (env_id.clone(), failure)),
        );
        merged.entries.extend(
            page.entries
                .into_iter()
                .filter(|entry| seen.insert(entry_url(entry).to_ascii_lowercase()))
                .map(|entry| (env_id.clone(), entry)),
        );
    }
    merged
        .entries
        .sort_by(|(_, a), (_, b)| order(a, b, filters));
    merged
}

fn entry_url(entry: &ForgeListEntry) -> &str {
    match &entry.item {
        ForgeListItem::PullRequest(pr) => &pr.identity.url,
        ForgeListItem::Issue(issue) => &issue.url,
    }
}

fn order(a: &ForgeListEntry, b: &ForgeListEntry, filters: &ForgeListFilters) -> Ordering {
    compare(a, b, filters)
        .then_with(|| b.repository.host.cmp(&a.repository.host))
        .then_with(|| a.repository.name.cmp(&b.repository.name))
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
    page.entries
        .retain(|entry| seen.insert(entry_url(entry).to_ascii_lowercase()));
    page.entries.sort_by(|a, b| order(a, b, filters));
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
) -> Vec<(&'a ThreadSummary, String)> {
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
        .filter(|thread| !thread.archived)
        .filter_map(|thread| {
            let url = match kind {
                ForgeListKind::PullRequests => {
                    visible_pull_requests(thread)
                        .into_iter()
                        .find(|link| link.identity.key.matches(&pr))?
                        .identity
                        .url
                }
                ForgeListKind::Issues => thread
                    .issues
                    .iter()
                    .find(|link| link.key.matches(&issue))?
                    .url
                    .clone(),
            };
            Some((thread, url))
        })
        .collect();
    matches.sort_by_key(|(thread, _)| Reverse(thread.updated_at));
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

    fn issue(project: &str, number: u32, updated_at: &str) -> ForgeListEntry {
        serde_json::from_value(serde_json::json!({
            "repository": {"project_id": project, "project_name": project, "host": "github.com", "name": "s1-test/demo"},
            "item": {"kind": "issue", "value": {
                "number": number,
                "key": {"tracker": "github", "host": "github.com", "scope": "s1-test/demo", "key": number.to_string()},
                "url": format!("https://github.com/s1-test/demo/issues/{number}"),
                "summary": {"display_key": format!("#{number}"), "title": "Issue", "state": {"category": "open", "name": "open"},
                    "author": null, "assignees": [], "labels": [], "updated_at": updated_at, "comment_count": 0},
                "created_at": updated_at
            }}
        }))
        .unwrap()
    }

    fn page(entries: Vec<ForgeListEntry>, more: bool) -> ForgeListPage {
        ForgeListPage {
            project_count: 1,
            repositories: vec![entries[0].repository.clone()],
            entries,
            next_cursors: if more {
                [("github.com s1-test/demo".to_owned(), "next".to_owned())].into()
            } else {
                Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn environments_merge_by_recency_and_the_first_machine_keeps_a_shared_item() {
        let merged = merge_environments(
            vec![
                (
                    "local".to_owned(),
                    page(vec![issue("here", 1, "2026-01-01")], false),
                ),
                (
                    "machine-b".to_owned(),
                    page(
                        vec![
                            issue("there", 1, "2026-03-01"),
                            issue("there", 2, "2026-02-01"),
                        ],
                        true,
                    ),
                ),
            ],
            &filters(""),
        );
        let rows: Vec<_> = merged
            .entries
            .iter()
            .map(|(env, entry)| (env.as_str(), entry.repository.project_id.as_str()))
            .collect();
        assert_eq!(rows, [("machine-b", "there"), ("local", "here")]);
        assert_eq!(merged.project_count, 2);
        assert_eq!(merged.repositories.len(), 2);
        assert!(merged.has_more);
    }

    #[test]
    fn loading_more_reads_only_machines_that_have_more() {
        let mut listings = EnvironmentListings::default();
        let wanted = || {
            vec![
                ("local".to_owned(), filters("")),
                ("machine-b".to_owned(), filters("")),
            ]
        };
        for (env_id, step) in listings.begin(wanted(), false) {
            let ForgeListStep::Read(read) = step else {
                panic!("a first page is always read");
            };
            let more = env_id == "machine-b";
            listings.finish(
                &env_id,
                *read,
                page(vec![issue(&env_id, 1, "2026-01-01")], more),
            );
        }
        let steps = listings.begin(wanted(), true);
        assert!(matches!(steps[0], (ref env, ForgeListStep::Settled(_)) if env == "local"));
        let ForgeListStep::Read(read) = &steps[1].1 else {
            panic!("the machine with a cursor reads its next page");
        };
        assert_eq!(
            read.input.cursors.as_ref().unwrap()["github.com s1-test/demo"],
            "next"
        );
        let dropped = listings.begin(vec![("local".to_owned(), filters(""))], true);
        assert_eq!(dropped.len(), 1);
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
