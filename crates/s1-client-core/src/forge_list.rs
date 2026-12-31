use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, HashSet};

use s1_protocol::forge_list::{
    ForgeListEntry, ForgeListFailure, ForgeListFilters, ForgeListInput, ForgeListInvolvement,
    ForgeListItem, ForgeListKind, ForgeListPage, ForgeListRepository, ForgeListSort,
    ForgeListTarget, ListedPullRequest, PULL_REQUEST_LIMIT,
};
use s1_protocol::issue::ThreadIssueKey;
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::{
    PullRequestChecksState, PullRequestMergeability, PullRequestReviewDecision, PullRequestState,
    ThreadPullRequestKey, visible_pull_requests,
};
use s1_protocol::review::ForgeCandidates;
use s1_protocol::source_control::{SourceControlFailureReason, SourceControlProviderKind};

#[derive(Default)]
pub struct ForgeListing {
    revision: u64,
    filters: Option<ForgeListFilters>,
    page: Option<ForgeListPage>,
    cached: Option<ForgeListPage>,
}

pub struct ForgeListRead {
    pub input: ForgeListInput,
    revision: u64,
    previous: Option<ForgeListPage>,
}

fn transient(failure: &ForgeListFailure) -> bool {
    matches!(
        failure.reason,
        SourceControlFailureReason::Unreachable | SourceControlFailureReason::RateLimited
    )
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

    pub fn finish(&mut self, read: ForgeListRead, mut page: ForgeListPage) -> ForgeListPage {
        if read.previous.is_none()
            && !page.failures.is_empty()
            && self.filters.as_ref() == Some(&read.input.filters)
            && let Some(old) = self.page.as_ref().or(self.cached.as_ref())
        {
            let affected = |entry: &&ForgeListEntry| {
                page.failures
                    .iter()
                    .any(|failure| transient(failure) && failure.repository == entry.repository)
            };
            page.entries
                .extend(old.entries.iter().filter(affected).cloned());
            for (host, viewer) in &old.viewers {
                if page
                    .failures
                    .iter()
                    .any(|failure| transient(failure) && &failure.repository.host == host)
                {
                    page.viewers
                        .entry(host.clone())
                        .or_insert_with(|| viewer.clone());
                }
            }
        }
        let page = merge_pages(read.previous, page, &read.input.filters);
        if self.revision == read.revision {
            self.filters = Some(read.input.filters);
            self.page = Some(page.clone());
            self.cached = None;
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
    pub fn reset(&mut self, env: &str) {
        if let Some(listing) = self.listings.get_mut(env) {
            *listing = ForgeListing {
                revision: listing.revision.wrapping_add(1),
                ..Default::default()
            };
        }
    }

    pub fn recheck(&mut self, env: &str) {
        if let Some(listing) = self.listings.get_mut(env) {
            listing.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        self.listings
            .values_mut()
            .for_each(ForgeListing::invalidate);
    }

    pub fn begin(
        &mut self,
        environments: Vec<(String, ForgeListFilters, bool)>,
        more: bool,
    ) -> Vec<(String, ForgeListStep)> {
        self.listings
            .retain(|env_id, _| environments.iter().any(|(wanted, _, _)| wanted == env_id));
        environments
            .into_iter()
            .filter_map(|(env_id, filters, online)| {
                let listing = self.listings.entry(env_id.clone()).or_default();
                let step = if !online {
                    ForgeListStep::Settled(listing.last(&filters)?)
                } else if let Some(page) = listing.settled(&filters).filter(|_| more) {
                    ForgeListStep::Settled(page)
                } else {
                    ForgeListStep::Read(Box::new(listing.begin(filters, more)))
                };
                Some((env_id, step))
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
    fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Some(page) = self.page.take() {
            self.cached = Some(page);
        }
    }

    fn last(&self, filters: &ForgeListFilters) -> Option<ForgeListPage> {
        if self.filters.as_ref() != Some(filters) {
            return None;
        }
        let page = self.page.as_ref().or(self.cached.as_ref())?;
        Some(ForgeListPage {
            next_cursors: BTreeMap::new(),
            ..page.clone()
        })
    }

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
    pub viewers: BTreeMap<String, BTreeMap<String, String>>,
    pub project_count: u32,
    pub repositories: Vec<(String, ForgeListRepository)>,
    pub entries: Vec<(String, ForgeListEntry)>,
    pub failures: Vec<(String, ForgeListFailure)>,
    pub has_more: bool,
    pub stack_members: HashSet<String>,
}

pub fn merge_filter_candidates(
    pages: impl IntoIterator<Item = ForgeCandidates>,
) -> ForgeCandidates {
    let mut people = BTreeMap::new();
    let mut labels = BTreeMap::new();
    let mut truncated = false;
    for page in pages {
        truncated |= page.truncated;
        for person in page.people {
            people
                .entry(person.login.to_ascii_lowercase())
                .or_insert(person);
        }
        for label in page.labels {
            labels.entry(label.name.to_lowercase()).or_insert(label);
        }
    }
    ForgeCandidates {
        people: people.into_values().collect(),
        labels: labels.into_values().collect(),
        truncated,
    }
}

pub fn merge_environments(
    pages: Vec<(String, ForgeListPage)>,
    filters: &ForgeListFilters,
) -> MergedForgeList {
    let mut merged = MergedForgeList::default();
    let mut seen = HashSet::new();
    for (env_id, page) in pages {
        merged.viewers.insert(env_id.clone(), page.viewers);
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
    merged.entries.sort_by(|(env_a, a), (env_b, b)| {
        let group = |env: &str, entry: &ForgeListEntry| {
            forge_group(entry, merged.viewers.get(env), filters)
        };
        group(env_a, a).cmp(&group(env_b, b)).then_with(|| {
            order(
                (a, merged.viewers.get(env_a)),
                (b, merged.viewers.get(env_b)),
                filters,
            )
        })
    });
    if filters.kind == ForgeListKind::PullRequests && merged.entries.len() >= PULL_REQUEST_LIMIT {
        merged.entries.truncate(PULL_REQUEST_LIMIT);
        merged.has_more = false;
    }
    merged.stack_members = listed_stack_members(&merged.entries);
    merged
}

fn listed_stack_members(entries: &[(String, ForgeListEntry)]) -> HashSet<String> {
    use s1_protocol::pull_request::{
        ThreadPullRequestLink, ThreadPullRequestLinkSource, derived_parents,
    };
    let links: Vec<_> = entries
        .iter()
        .filter_map(|(_, entry)| {
            let ForgeListItem::PullRequest(pr) = &entry.item else {
                return None;
            };
            if pr.snapshot.state != PullRequestState::Open || pr.cross_repository {
                return None;
            }
            Some(ThreadPullRequestLink {
                identity: pr.identity.clone(),
                repository_web_url: None,
                source: ThreadPullRequestLinkSource::Stack,
                linked_at: pr.created_at.clone(),
                snapshot: Some(pr.snapshot.clone()),
                watch: None,
                ended_watch: None,
                merge_wait: None,
                stack: None,
            })
        })
        .collect();
    let mut members = HashSet::new();
    for (index, parent) in derived_parents(&links.iter().collect::<Vec<_>>())
        .into_iter()
        .enumerate()
    {
        if let Some(parent) = parent {
            members.insert(links[index].identity.url.clone());
            members.insert(links[parent].identity.url.clone());
        }
    }
    members
}

fn entry_url(entry: &ForgeListEntry) -> &str {
    match &entry.item {
        ForgeListItem::PullRequest(pr) => &pr.identity.url,
        ForgeListItem::Issue(issue) => &issue.url,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForgeGroup {
    NeedsMe,
    Mine,
    Others,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeAttention {
    ReviewRequested,
    Conflicts,
    ChangesRequested,
    ChecksFailed,
    ReadyToMerge,
}

fn signed_in(login: Option<&String>, name: &str) -> bool {
    login.is_some_and(|login| login.eq_ignore_ascii_case(name))
}

fn authored(pr: &ListedPullRequest, login: Option<&String>) -> bool {
    pr.snapshot
        .author
        .as_ref()
        .is_some_and(|author| signed_in(login, &author.login))
}

fn login<'a>(
    entry: &ForgeListEntry,
    viewers: Option<&'a BTreeMap<String, String>>,
) -> Option<&'a String> {
    viewers.and_then(|viewers| viewers.get(&entry.repository.host))
}

pub fn attention(
    entry: &ForgeListEntry,
    viewers: Option<&BTreeMap<String, String>>,
) -> Option<ForgeAttention> {
    let ForgeListItem::PullRequest(pr) = &entry.item else {
        return None;
    };
    let snapshot = &pr.snapshot;
    if snapshot.state != PullRequestState::Open || snapshot.is_draft {
        return None;
    }
    if !authored(pr, login(entry, viewers)) {
        return pr
            .requested_viewer
            .then_some(ForgeAttention::ReviewRequested);
    }
    if snapshot.mergeability == Some(PullRequestMergeability::Conflicting) {
        return Some(ForgeAttention::Conflicts);
    }
    if snapshot.review_decision == Some(PullRequestReviewDecision::ChangesRequested) {
        return Some(ForgeAttention::ChangesRequested);
    }
    if snapshot.checks_state == Some(PullRequestChecksState::Failing) {
        return Some(ForgeAttention::ChecksFailed);
    }
    let settled = snapshot.checks_state != Some(PullRequestChecksState::Pending);
    let reviewed = snapshot.review_decision != Some(PullRequestReviewDecision::ReviewRequired);
    let mergeable = snapshot.mergeability == Some(PullRequestMergeability::Mergeable);
    (settled && reviewed && mergeable).then_some(ForgeAttention::ReadyToMerge)
}

pub fn forge_group(
    entry: &ForgeListEntry,
    viewers: Option<&BTreeMap<String, String>>,
    filters: &ForgeListFilters,
) -> Option<ForgeGroup> {
    if !filters.grouped() {
        return None;
    }
    if attention(entry, viewers).is_some() {
        return Some(ForgeGroup::NeedsMe);
    }
    let login = login(entry, viewers);
    let mine = match &entry.item {
        ForgeListItem::PullRequest(pr) => authored(pr, login) || pr.requested_viewer,
        ForgeListItem::Issue(issue) => issue
            .summary
            .assignees
            .iter()
            .any(|assignee| signed_in(login, assignee)),
    };
    Some(if mine {
        ForgeGroup::Mine
    } else {
        ForgeGroup::Others
    })
}

type Viewed<'a> = (&'a ForgeListEntry, Option<&'a BTreeMap<String, String>>);

fn order(a: Viewed, b: Viewed, filters: &ForgeListFilters) -> Ordering {
    let (left, right) = (&a.0.repository, &b.0.repository);
    compare(a, b, filters)
        .then_with(|| right.host.cmp(&left.host))
        .then_with(|| left.name.cmp(&right.name))
}

fn merge_pages(
    previous: Option<ForgeListPage>,
    mut page: ForgeListPage,
    filters: &ForgeListFilters,
) -> ForgeListPage {
    if let Some(previous) = previous {
        for (host, viewer) in previous.viewers {
            page.viewers.entry(host).or_insert(viewer);
        }
        let requests: HashSet<_> = previous
            .entries
            .iter()
            .filter_map(|e| match &e.item {
                ForgeListItem::PullRequest(p) if p.requested_viewer => Some(&p.identity.url),
                ForgeListItem::PullRequest(_) | ForgeListItem::Issue(_) => None,
            })
            .collect();
        for entry in &mut page.entries {
            if let ForgeListItem::PullRequest(pr) = &mut entry.item {
                pr.requested_viewer |= requests.contains(&pr.identity.url);
            }
        }
        page.entries
            .extend(previous.entries.into_iter().filter(|entry| {
                !page
                    .failures
                    .iter()
                    .any(|failure| !transient(failure) && failure.repository == entry.repository)
            }));
        page.failures
            .extend(previous.failures.into_iter().filter(|failure| {
                let repository = &failure.repository;
                let key = format!(
                    "{} {}",
                    repository.host,
                    repository.name.to_ascii_lowercase()
                );
                let assigned = format!("{key} {}", ForgeListInvolvement::Assigned);
                !previous.next_cursors.contains_key(&key)
                    && !previous.next_cursors.contains_key(&assigned)
                    && !previous.next_cursors.keys().any(|k| {
                        k.split_once(' ').is_some_and(|(host, _)| {
                            filters.kind == ForgeListKind::PullRequests && host == repository.host
                        })
                    })
            }));
    }
    let mut seen = HashSet::new();
    page.entries
        .retain(|entry| seen.insert(entry_url(entry).to_ascii_lowercase()));
    let mut failed = HashSet::new();
    page.failures.retain(|failure| {
        failed.insert((
            failure.repository.host.clone(),
            failure.repository.name.to_ascii_lowercase(),
        ))
    });
    page.entries.sort_by(|a, b| {
        let group = |entry| forge_group(entry, Some(&page.viewers), filters);
        group(a)
            .cmp(&group(b))
            .then_with(|| order((a, Some(&page.viewers)), (b, Some(&page.viewers)), filters))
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

fn blocked_rank(
    pr: &ListedPullRequest,
    login: Option<&String>,
    involvement: ForgeListInvolvement,
) -> u8 {
    if involvement == ForgeListInvolvement::Authored || authored(pr, login) {
        return blocked_on_author(pr);
    }
    if involvement == ForgeListInvolvement::Reviewing || pr.requested_viewer {
        return 10 + u8::from(pr.snapshot.state != PullRequestState::Open);
    }
    20
}

fn compare((a, a_viewers): Viewed, (b, b_viewers): Viewed, filters: &ForgeListFilters) -> Ordering {
    let (a_login, b_login) = (login(a, a_viewers), login(b, b_viewers));
    match (&a.item, &b.item) {
        (ForgeListItem::PullRequest(a), ForgeListItem::PullRequest(b)) => {
            let smallest = || (size(a).is_none(), size(a)).cmp(&(size(b).is_none(), size(b)));
            match filters.sort {
                ForgeListSort::Ready if filters.query.trim().is_empty() => merge_readiness(a)
                    .cmp(&merge_readiness(b))
                    .then_with(smallest),
                ForgeListSort::Blocked if filters.query.trim().is_empty() => blocked_rank(
                    a,
                    a_login,
                    filters.involvement,
                )
                .cmp(&blocked_rank(b, b_login, filters.involvement)),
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

pub fn checkout_threads<'a>(
    threads: impl Iterator<Item = &'a ThreadSummary>,
    resolved: &s1_protocol::pull_request::GitResolvePullRequestResult,
) -> Vec<&'a ThreadSummary> {
    let Some(checkout) = &resolved.checkout else {
        return Vec::new();
    };
    if resolved.head_sha.as_ref() != Some(&checkout.head_sha) || checkout.head_sha.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<_> = threads
        .filter(|thread| {
            !thread.archived
                && !thread.worktree_removed
                && thread.parent_thread_id.is_none()
                && thread.project_id == checkout.project_id
                && thread.worktree_path == checkout.worktree_path
                && thread
                    .git_status
                    .as_ref()
                    .and_then(|status| status.branch.as_ref())
                    .or(thread.branch.as_ref())
                    .is_none_or(|branch| branch == &checkout.branch)
        })
        .collect();
    matches.sort_by_key(|thread| Reverse(thread.updated_at));
    matches
}

pub fn linked_threads<'a>(
    threads: impl Iterator<Item = &'a ThreadSummary>,
    target: ForgeListTarget,
    kind: ForgeListKind,
) -> Vec<(&'a ThreadSummary, String)> {
    all_linked_threads(threads.filter(|thread| !thread.archived), target, kind)
}

pub fn all_linked_threads<'a>(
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

    #[test]
    fn filter_candidates_keep_hosted_matches_and_deduplicate_across_repositories() {
        let page = |login: &str, label: &str, color: &str, truncated| {
            serde_json::from_value(serde_json::json!({
                "people":[{"login":login,"team":false,"requested":false}],
                "labels":[{"name":label,"color":color,"applied":false}],
                "truncated":truncated
            }))
            .unwrap()
        };
        let merged = merge_filter_candidates([
            page("Pat", "bug", "cc0000", false),
            page("pat", "docs", "ffffff", true),
            page("Lee", "BUG", "000000", false),
        ]);
        assert_eq!(
            merged
                .people
                .iter()
                .map(|p| p.login.as_str())
                .collect::<Vec<_>>(),
            ["Lee", "Pat"]
        );
        assert_eq!(
            merged
                .labels
                .iter()
                .map(|l| l.name.as_str())
                .collect::<Vec<_>>(),
            ["bug", "docs"]
        );
        assert_eq!(merged.labels[0].color.as_deref(), Some("cc0000"));
        assert!(merged.truncated);
    }

    #[test]
    fn checkout_reuse_requires_the_verified_head_path_and_project() {
        let mut thread: ThreadSummary = serde_json::from_value(serde_json::json!({
            "thread_id":"t", "project_id":"p", "title":"test", "agent_id":"codex",
            "permission_mode":"approval-required", "status":"idle", "last_seq":0,
            "branch":"main", "created_at":0,"updated_at":0
        }))
        .unwrap();
        let mut resolved = serde_json::from_value(serde_json::json!({
            "head_sha":"new", "checkout":{"project_id":"p","branch":"feature","worktree_path":"/pr","head_sha":"new"},
            "pull_request":{"number":1,"url":"https://github.com/a/b/pull/1","title":"PR","base_branch":"main","head_branch":"feature","state":"open"}
        })).unwrap();
        let matches =
            |t: &ThreadSummary, r: &s1_protocol::pull_request::GitResolvePullRequestResult| {
                !checkout_threads(std::iter::once(t), r).is_empty()
            };
        assert!(!matches(&thread, &resolved));
        thread.branch = Some("feature".into());
        assert!(!matches(&thread, &resolved));
        thread.worktree_path = Some("/pr".into());
        assert!(matches(&thread, &resolved));
        thread.archived = true;
        assert!(!matches(&thread, &resolved));
        thread.archived = false;
        resolved.head_sha = Some("moved".into());
        assert!(!matches(&thread, &resolved));
    }

    #[test]
    fn a_partial_refresh_keeps_only_the_failed_repository_for_the_same_query() {
        let mut listing = ForgeListing::default();
        let read = listing.begin(filters("same"), false);
        let cached = issue("a", 1, "now");
        listing.finish(
            read,
            page(vec![cached.clone(), issue("b", 2, "now")], false),
        );
        let mut partial = page(vec![issue("b", 3, "now")], false);
        partial.failures.push(ForgeListFailure {
            repository: cached.repository.clone(),
            reason: s1_protocol::source_control::SourceControlFailureReason::RateLimited,
            retry_at: Some(123),
        });
        let read = listing.begin(filters("same"), false);
        let refreshed = listing.finish(read, partial.clone());
        assert!(refreshed.entries.contains(&cached));
        assert!(!refreshed.entries.contains(&issue("b", 2, "now")));
        let read = listing.begin(filters("other"), false);
        assert!(
            !listing
                .finish(read, partial.clone())
                .entries
                .contains(&cached)
        );
        partial.failures[0].reason = SourceControlFailureReason::Forbidden;
        for more in [false, true] {
            let read = listing.begin(filters("same"), false);
            listing.finish(read, page(vec![cached.clone()], true));
            let read = listing.begin(filters("same"), more);
            assert!(
                !listing
                    .finish(read, partial.clone())
                    .entries
                    .contains(&cached)
            );
        }
    }

    #[test]
    fn branch_dependencies_disable_speed_merge_on_both_members() {
        let mut child = pull(10, "alice", false, false);
        let ForgeListItem::PullRequest(pr) = &mut child.item else {
            unreachable!()
        };
        pr.snapshot.base_branch = "feature".into();
        pr.snapshot.head_branch = "child".into();
        let entries = vec![
            ("local".into(), pull(7, "alice", false, false)),
            ("local".into(), child),
        ];
        let members = listed_stack_members(&entries);
        assert!(members.contains("https://github.com/a/b/pull/7"));
        assert!(members.contains("https://github.com/a/b/pull/10"));
    }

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
                ("local".to_owned(), filters(""), true),
                ("machine-b".to_owned(), filters(""), true),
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
        listings.reset("machine-b");
        let left = listings.begin(wanted(), true);
        assert!(matches!(left[0], (ref env, ForgeListStep::Settled(_)) if env == "local"));
        let ForgeListStep::Read(reconnected) = &left[1].1 else {
            panic!("a reconnected machine must not reuse an old cursor");
        };
        assert!(reconnected.input.cursors.is_none());
        let dropped = listings.begin(vec![("local".to_owned(), filters(""), true)], true);
        assert_eq!(dropped.len(), 1);
    }

    #[test]
    fn a_machine_that_is_away_keeps_its_rows_until_it_answers_again() {
        let mut lists = EnvironmentListings::default();
        let mut start = |query: &str, online| {
            lists
                .begin(vec![("env".into(), filters(query), online)], false)
                .pop()
                .map(|(_, step)| step)
        };
        let Some(ForgeListStep::Read(read)) = start("", true) else {
            panic!("a first page is always read");
        };
        assert!(start("", false).is_none());
        lists.finish("env", *read, page(vec![issue("here", 1, "now")], true));
        for reconnected in [false, true] {
            if reconnected {
                lists.recheck("env");
            }
            let mut steps = lists.begin(vec![("env".into(), filters(""), false)], false);
            let Some((_, ForgeListStep::Settled(kept))) = steps.pop() else {
                panic!("nothing is asked of a machine that is away");
            };
            assert_eq!(kept.entries, [issue("here", 1, "now")]);
            assert!(kept.next_cursors.is_empty());
        }
        let other = lists.begin(vec![("env".into(), filters("other"), false)], false);
        assert!(other.is_empty());
        let mut again = lists.begin(vec![("env".into(), filters(""), true)], true);
        let Some((_, ForgeListStep::Read(read))) = again.pop() else {
            panic!("a reconnected machine is asked again");
        };
        assert!(read.input.cursors.is_none());
    }

    #[test]
    fn manual_refresh_drops_cached_pages_even_if_a_previous_read_arrives_late() {
        let mut lists = EnvironmentListings::default();
        let start = |lists: &mut EnvironmentListings, more| {
            let (_, step) = lists
                .begin(vec![("env".into(), filters(""), true)], more)
                .pop()
                .unwrap();
            let ForgeListStep::Read(read) = step else {
                panic!("expected a fresh request")
            };
            *read
        };
        let old = start(&mut lists, false);
        lists.invalidate();
        lists.finish("env", old, page(vec![issue("here", 1, "now")], true));
        assert!(start(&mut lists, true).input.cursors.is_none());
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

    fn pull(number: u32, author: &str, requested: bool, conflict: bool) -> ForgeListEntry {
        serde_json::from_value(serde_json::json!({
            "repository": {"project_id":"p","project_name":"demo","host":"github.com","name":"a/b"},
            "item":{"kind":"pull_request","value":{
                "identity":{"host":"github.com","repository":"a/b","number":number,"url":format!("https://github.com/a/b/pull/{number}")},
                "snapshot":{"title":"PR","state":"open","is_draft":false,"base_branch":"main","head_branch":"feature",
                    "synced_at":"now","updated_at":format!("2026-05-{number:02}"),"author":{"login":author},
                    "mergeability": if conflict {"conflicting"} else {"mergeable"}},
                "created_at":"now","labels":[],"requested_viewer":requested
            }}
        })).unwrap()
    }

    #[test]
    fn puts_rows_that_wait_on_the_signed_in_account_first_and_sorts_within_groups() {
        let mut filters = filters("");
        filters.kind = ForgeListKind::PullRequests;
        filters.sort = ForgeListSort::Blocked;
        let viewed = |login: &str, entries| {
            let mut p = serde_json::to_value(page(entries, false)).unwrap();
            p["viewers"] = serde_json::json!({"github.com":login});
            serde_json::from_value(p).unwrap()
        };
        let pages = vec![
            (
                "here".into(),
                viewed(
                    "me",
                    vec![pull(4, "someone", false, false), pull(1, "ME", false, true)],
                ),
            ),
            (
                "there".into(),
                viewed(
                    "you",
                    vec![pull(2, "you", false, false), pull(3, "me", true, false)],
                ),
            ),
        ];
        let numbers = |f: &ForgeListFilters| {
            merge_environments(pages.clone(), f)
                .entries
                .into_iter()
                .map(|(_, e)| match e.item {
                    ForgeListItem::PullRequest(pr) => pr.identity.key.number.get(),
                    ForgeListItem::Issue(_) => unreachable!(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers(&filters), [1, 2, 3, 4]);
        filters.query = "some".into();
        assert_eq!(numbers(&filters), [4, 3, 2, 1]);
    }

    #[test]
    fn groups_follow_who_has_the_next_step() {
        let me: BTreeMap<String, String> = [("github.com".into(), "me".into())].into();
        let mut all = filters("");
        all.kind = ForgeListKind::PullRequests;
        let place = |change: serde_json::Value| {
            let mut entry =
                serde_json::to_value(pull(1, change["by"].as_str().unwrap_or("me"), false, false))
                    .unwrap();
            let value = &mut entry["item"]["value"];
            value["requested_viewer"] = (change["asked"] == true).into();
            for (key, field) in change["snapshot"].as_object().into_iter().flatten() {
                value["snapshot"][key] = field.clone();
            }
            let entry: ForgeListEntry = serde_json::from_value(entry).unwrap();
            (
                forge_group(&entry, Some(&me), &all).unwrap(),
                attention(&entry, Some(&me)),
            )
        };
        let needs = |reason| (ForgeGroup::NeedsMe, Some(reason));
        let cases = [
            (serde_json::json!({}), needs(ForgeAttention::ReadyToMerge)),
            (
                serde_json::json!({"snapshot": {"mergeability": "conflicting", "checks_state": "failing"}}),
                needs(ForgeAttention::Conflicts),
            ),
            (
                serde_json::json!({"snapshot": {"review_decision": "changes-requested", "checks_state": "failing"}}),
                needs(ForgeAttention::ChangesRequested),
            ),
            (
                serde_json::json!({"snapshot": {"checks_state": "failing"}}),
                needs(ForgeAttention::ChecksFailed),
            ),
            (
                serde_json::json!({"by": "you", "asked": true}),
                needs(ForgeAttention::ReviewRequested),
            ),
            (
                serde_json::json!({"snapshot": {"checks_state": "pending"}}),
                (ForgeGroup::Mine, None),
            ),
            (
                serde_json::json!({"snapshot": {"review_decision": "review-required"}}),
                (ForgeGroup::Mine, None),
            ),
            (
                serde_json::json!({"snapshot": {"mergeability": "unknown"}}),
                (ForgeGroup::Mine, None),
            ),
            (
                serde_json::json!({"snapshot": {"is_draft": true, "checks_state": "failing"}}),
                (ForgeGroup::Mine, None),
            ),
            (
                serde_json::json!({"by": "you", "snapshot": {"checks_state": "failing"}}),
                (ForgeGroup::Others, None),
            ),
        ];
        for (change, expected) in cases {
            assert_eq!(place(change.clone()), expected, "{change}");
        }

        let mut assigned = issue("a", 1, "now");
        let ForgeListItem::Issue(row) = &mut assigned.item else {
            unreachable!()
        };
        row.summary.assignees = vec!["ME".into()];
        assert_eq!(
            forge_group(&assigned, Some(&me), &filters("")),
            Some(ForgeGroup::Mine)
        );
        assert_eq!(
            forge_group(&issue("a", 2, "now"), Some(&me), &filters("")),
            Some(ForgeGroup::Others)
        );
        assert_eq!(forge_group(&assigned, Some(&me), &filters("text")), None);
    }
}
