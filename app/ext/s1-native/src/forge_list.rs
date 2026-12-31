use std::cell::RefCell;
use std::num::NonZeroU32;

use futures::{StreamExt, stream};
use nsh_core::prelude::*;
use s1_client_core::forge_list::{
    EnvironmentListings, ForgeListStep, attention, forge_group, linked_threads, merge_environments,
    merge_filter_candidates,
};
use s1_protocol::ProjectId;
use s1_protocol::forge_list::{
    ForgeListEntry, ForgeListFailure, ForgeListFilters, ForgeListItem, ForgeListPage,
    ForgeListRepository, ForgeListTarget, ForgePullRequestInput,
};
use s1_protocol::ops::{ForgeIssueGet, ForgeList, ForgePullRequestGet};
use std::collections::BTreeMap;

use crate::bridge::Bridge;
use crate::codes::{
    FailureCode, ForgeListFailureReason, ForgeListInvolvement, ForgeListKind, ForgeListSort,
    ForgeListState, PullRequestChecksState, PullRequestPanelTab, PullRequestState,
};
use crate::issues::{IssueLoad, IssueStateView};
use crate::pr_panel::PullRequestPanelLoad;
use crate::rpc;
use crate::state::{online_ids, with_store};

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeListOptions {
    pub kind: ForgeListKind,
    pub state: ForgeListState,
    pub involvement: ForgeListInvolvement,
    pub sort: ForgeListSort,
    pub query: String,
    pub project_id: Option<String>,
    pub excluded_projects: Vec<String>,
    pub host: Option<String>,
    pub draft: Option<bool>,
    pub review: Option<String>,
    pub checks: Option<String>,
    pub author: Option<String>,
    pub assignee: Option<String>,
    pub labels: Vec<String>,
}

fn project_in<'a>(key: &'a str, env_id: &str) -> Option<&'a str> {
    key.split_once('/')
        .filter(|(env, _)| *env == env_id)
        .map(|(_, project)| project)
}

impl ForgeListOptions {
    fn filters_for(&self, env_id: &str) -> Option<ForgeListFilters> {
        let project_id = match &self.project_id {
            Some(key) => Some(ProjectId::from_raw(project_in(key, env_id)?)),
            None => None,
        };
        Some(ForgeListFilters {
            kind: self.kind.into(),
            state: self.state.into(),
            involvement: self.involvement.into(),
            sort: self.sort.into(),
            query: self.query.clone(),
            project_id,
            excluded_projects: self
                .excluded_projects
                .iter()
                .filter_map(|key| project_in(key, env_id))
                .map(ProjectId::from_raw)
                .collect(),
            host: self.host.clone(),
            draft: self.draft,
            review: self.review.clone(),
            checks: self.checks.clone(),
            author: self.author.clone(),
            assignee: self.assignee.clone(),
            labels: self.labels.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeRepositoryView {
    pub env_id: String,
    pub project_id: String,
    pub project_name: String,
    pub host: String,
    pub name: String,
}

fn repository_view(env_id: String, repository: ForgeListRepository) -> ForgeRepositoryView {
    ForgeRepositoryView {
        env_id,
        project_id: repository.project_id.into_string(),
        project_name: repository.project_name,
        host: repository.host,
        name: repository.name,
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeListErrorView {
    pub retry_at: Option<f64>,
    pub repository: ForgeRepositoryView,
    pub reason: ForgeListFailureReason,
}

fn failure_view(env_id: String, failure: ForgeListFailure) -> ForgeListErrorView {
    ForgeListErrorView {
        repository: repository_view(env_id, failure.repository),
        reason: failure.reason.bridge(),
        retry_at: failure.retry_at.bridge(),
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeTargetView {
    pub env_id: String,
    pub project_id: String,
    pub host: String,
    pub repository: String,
    pub number: u32,
}

impl ForgeTargetView {
    pub(crate) fn target(self) -> Option<ForgeListTarget> {
        Some(ForgeListTarget {
            project_id: ProjectId::from_raw(self.project_id),
            host: self.host,
            repository: self.repository,
            number: NonZeroU32::new(self.number)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeEntryView {
    pub target: ForgeTargetView,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub label_colors: Vec<crate::review::LabelColorView>,
    pub assignees: Vec<String>,
    pub comment_count: Option<u32>,
    pub updated_at: Option<String>,
    pub created_at: String,
    pub issue_state: Option<IssueStateView>,
    pub pull_request_state: Option<PullRequestState>,
    pub draft: bool,
    pub viewer: Option<String>,
    pub viewer_review_requested: bool,
    pub group: Option<crate::codes::ForgeGroup>,
    pub attention: Option<crate::codes::ForgeAttention>,
    pub head_sha: Option<String>,
    pub stack_number: Option<u32>,
    pub stack_member: bool,
    pub head_branch: Option<String>,
    pub base_branch: Option<String>,
    pub review_decision: Option<crate::codes::PullRequestReviewDecision>,
    pub mergeability: Option<crate::codes::PullRequestMergeability>,
    pub checks: Option<PullRequestChecksState>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

fn row(
    env_id: String,
    entry: ForgeListEntry,
    viewers: Option<&std::collections::BTreeMap<String, String>>,
    filters: &ForgeListFilters,
    members: &std::collections::HashSet<String>,
) -> ForgeEntryView {
    let group = forge_group(&entry, viewers, filters).bridge();
    let attention = attention(&entry, viewers).bridge();
    let viewer = viewers.and_then(|v| v.get(&entry.repository.host)).cloned();
    let ForgeListRepository {
        project_id,
        host,
        name: repository,
        ..
    } = entry.repository;
    let target = |number| ForgeTargetView {
        env_id,
        project_id: project_id.into_string(),
        host,
        repository,
        number,
    };
    match entry.item {
        ForgeListItem::PullRequest(pr) => ForgeEntryView {
            target: target(pr.identity.key.number.get()),
            stack_member: members.contains(&pr.identity.url),
            url: pr.identity.url,
            title: pr.snapshot.title,
            author: pr.snapshot.author.map(|author| author.login),
            labels: pr.labels,
            label_colors: pr.label_colors.bridge(),
            assignees: Vec::new(),
            comment_count: pr.snapshot.comment_count,
            updated_at: pr.snapshot.updated_at,
            created_at: pr.created_at,
            issue_state: None,
            pull_request_state: Some(pr.snapshot.state.into()),
            draft: pr.snapshot.is_draft,
            viewer,
            group,
            attention,
            viewer_review_requested: pr.requested_viewer,
            stack_number: pr.stack_number.map(NonZeroU32::get),
            head_sha: pr.head_sha,
            head_branch: Some(pr.snapshot.head_branch),
            base_branch: Some(pr.snapshot.base_branch),
            review_decision: pr.snapshot.review_decision.bridge(),
            mergeability: pr.snapshot.mergeability.bridge(),
            checks: pr.snapshot.checks_state.bridge(),
            additions: pr.snapshot.additions,
            deletions: pr.snapshot.deletions,
        },
        ForgeListItem::Issue(issue) => ForgeEntryView {
            target: target(issue.number.get()),
            url: issue.url,
            title: issue.summary.title,
            author: issue.summary.author,
            labels: issue.summary.labels,
            label_colors: issue.summary.label_colors.bridge(),
            assignees: issue.summary.assignees,
            comment_count: Some(issue.summary.comment_count),
            updated_at: Some(issue.summary.updated_at),
            created_at: issue.created_at,
            issue_state: Some(issue.summary.state.into()),
            pull_request_state: None,
            draft: false,
            viewer,
            group,
            attention,
            viewer_review_requested: false,
            stack_number: None,
            stack_member: false,
            head_sha: None,
            head_branch: None,
            base_branch: None,
            review_decision: None,
            mergeability: None,
            checks: None,
            additions: None,
            deletions: None,
        },
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeViewerView {
    pub env_id: String,
    pub host: String,
    pub login: String,
}

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct ForgeListView {
    pub viewers: Vec<ForgeViewerView>,
    pub project_count: u32,
    pub repositories: Vec<ForgeRepositoryView>,
    pub rows: Vec<ForgeEntryView>,
    pub failures: Vec<ForgeListErrorView>,
    pub has_more: bool,
    pub error: Option<FailureCode>,
}

rpc::fallible!(ForgeListView);

thread_local! {
    static LISTS: RefCell<[EnvironmentListings; 2]> = RefCell::default();
}

fn list_slot(kind: ForgeListKind) -> usize {
    match kind {
        ForgeListKind::PullRequests => 0,
        ForgeListKind::Issues => 1,
    }
}

pub fn reset(env_id: &str) {
    LISTS.with_borrow_mut(|lists| lists.iter_mut().for_each(|list| list.reset(env_id)));
}

pub fn recheck(env_id: &str) {
    LISTS.with_borrow_mut(|lists| lists.iter_mut().for_each(|list| list.recheck(env_id)));
}

pub fn invalidate(kind: ForgeListKind) {
    crate::reads::invalidate(kind);
    LISTS.with_borrow_mut(|lists| lists[list_slot(kind)].invalidate());
}

pub async fn filter_candidates(
    repositories: Vec<ForgeRepositoryView>,
    kind: crate::codes::ForgeFilterKind,
    query: String,
) -> crate::review::ForgeCandidatesLoad {
    use s1_protocol::forge_list::ForgeFilterInput;
    use s1_protocol::ops::ForgeFilterCandidates;

    let mut seen = std::collections::HashSet::new();
    let requests = repositories
        .into_iter()
        .filter(|repo| {
            seen.insert((
                repo.env_id.clone(),
                repo.host.to_ascii_lowercase(),
                repo.name.to_ascii_lowercase(),
            ))
        })
        .map(|repo| {
            let input = ForgeFilterInput {
                project_id: ProjectId::from_raw(repo.project_id),
                host: repo.host,
                repository: repo.name,
                kind: kind.into(),
                query: query.clone(),
            };
            async move { rpc::call::<ForgeFilterCandidates>(&repo.env_id, &input).await }
        });
    let mut answers = stream::iter(requests).buffered(6);
    let mut pages = Vec::new();
    let mut error = None;
    while let Some(answer) = answers.next().await {
        match answer {
            Ok(page) => pages.push(page),
            Err(failure) => {
                error.get_or_insert(failure.code);
            }
        }
    }
    crate::review::ForgeCandidatesLoad {
        value: Some(merge_filter_candidates(pages).into()),
        error,
    }
}

pub async fn list(
    options: ForgeListOptions,
    more: bool,
    progress: Callback<ForgeListView>,
) -> ForgeListView {
    let slot = list_slot(options.kind);
    let environments: Vec<_> = crate::state::machines()
        .into_iter()
        .filter_map(|(env_id, online)| {
            options
                .filters_for(&env_id)
                .map(|filters| (env_id, filters, online))
        })
        .collect();
    let Some((_, order, _)) = environments.first().cloned() else {
        return ForgeListView::default();
    };
    let steps = LISTS.with_borrow_mut(|lists| lists[slot].begin(environments, more));
    let mut pending = stream::FuturesUnordered::new();
    for (index, (env_id, step)) in steps.into_iter().enumerate() {
        pending.push(async move {
            let answer = match step {
                ForgeListStep::Settled(page) => Ok(page),
                ForgeListStep::Read(read) => rpc::call::<ForgeList>(&env_id, &read.input)
                    .await
                    .map(|page| {
                        LISTS.with_borrow_mut(|lists| lists[slot].finish(&env_id, *read, page))
                    }),
            };
            (index, env_id, answer)
        });
    }
    let mut pages = BTreeMap::new();
    let mut error = None;
    while let Some((index, env_id, answer)) = pending.next().await {
        match answer {
            Ok(page) => {
                let useful = !page.entries.is_empty();
                pages.insert(index, (env_id, page));
                if useful && !more && !pending.is_empty() {
                    progress.post(list_view(pages.values().cloned().collect(), &order, None));
                }
            }
            Err(failure) => {
                error.get_or_insert(failure.code);
            }
        }
    }
    list_view(pages.into_values().collect(), &order, error)
}

fn list_view(
    pages: Vec<(String, ForgeListPage)>,
    order: &ForgeListFilters,
    error: Option<FailureCode>,
) -> ForgeListView {
    let merged = merge_environments(pages, order);
    ForgeListView {
        project_count: merged.project_count,
        repositories: merged
            .repositories
            .into_iter()
            .map(|(env_id, repository)| repository_view(env_id, repository))
            .collect(),
        rows: merged
            .entries
            .into_iter()
            .map(|(env_id, entry)| {
                let viewers = merged.viewers.get(&env_id);
                row(env_id, entry, viewers, order, &merged.stack_members)
            })
            .collect(),
        viewers: merged
            .viewers
            .into_iter()
            .flat_map(|(env_id, logins)| {
                logins
                    .into_iter()
                    .map(move |(host, login)| ForgeViewerView {
                        env_id: env_id.clone(),
                        host,
                        login,
                    })
            })
            .collect(),
        failures: merged
            .failures
            .into_iter()
            .map(|(env_id, failure)| failure_view(env_id, failure))
            .collect(),
        has_more: merged.has_more,
        error,
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeThreadView {
    pub env_id: String,
    pub url: String,
    pub id: String,
    pub title: String,
}

pub fn threads(kind: ForgeListKind, target: ForgeTargetView) -> Vec<ForgeThreadView> {
    let Some(target) = target.target() else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    for env_id in online_ids() {
        with_store(&env_id, |store| {
            matches.extend(
                linked_threads(store.env().threads(), target.clone(), kind.into())
                    .into_iter()
                    .map(|(thread, url)| ForgeThreadView {
                        env_id: env_id.clone(),
                        url,
                        id: thread.thread_id.to_string(),
                        title: thread.title.clone(),
                    }),
            );
        });
    }
    matches
}

pub async fn pull_request(
    target: ForgeTargetView,
    tab: PullRequestPanelTab,
    cursor: Option<String>,
    cache_key: Option<String>,
) -> PullRequestPanelLoad {
    let env_id = target.env_id.clone();
    let Some(target) = target.target() else {
        return PullRequestPanelLoad::result(Err(FailureCode::InvalidParams.into()));
    };
    crate::reads::load_panel::<ForgePullRequestGet>(
        cache_key,
        &env_id,
        ForgePullRequestInput {
            target,
            tab: tab.into(),
            cursor,
        },
    )
    .await
}

pub async fn issue_comments(
    target: ForgeTargetView,
    cursor: String,
) -> crate::issues::IssueCommentsLoad {
    let env_id = target.env_id.clone();
    let Some(target) = target.target() else {
        return crate::issues::IssueCommentsLoad {
            comments: Vec::new(),
            next_cursor: None,
            error: Some(crate::issues::IssueFailure::Reference),
        };
    };
    crate::issues::comments(
        &env_id,
        s1_protocol::issue::IssueCommentsTarget::Project(target),
        cursor,
    )
    .await
}

pub async fn issue(target: ForgeTargetView, cache_key: Option<String>) -> IssueLoad {
    let env_id = target.env_id.clone();
    let Some(target) = target.target() else {
        return IssueLoad {
            retry_at: None,
            detail: None,
            error: Some(crate::issues::IssueFailure::Reference),
        };
    };
    crate::issues::checked::<ForgeIssueGet>(&env_id, target, cache_key).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(project_id: Option<&str>, excluded: &[&str]) -> ForgeListOptions {
        ForgeListOptions {
            kind: ForgeListKind::Issues,
            state: ForgeListState::Open,
            involvement: ForgeListInvolvement::All,
            sort: ForgeListSort::Updated,
            query: String::new(),
            project_id: project_id.map(str::to_owned),
            excluded_projects: excluded.iter().map(|key| (*key).to_owned()).collect(),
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
    fn project_filters_reach_only_the_machine_that_owns_the_project() {
        let chosen = options(Some("machine-b/same"), &[]);
        assert!(chosen.filters_for("local").is_none());
        let remote = chosen.filters_for("machine-b").unwrap();
        assert_eq!(remote.project_id.unwrap().as_str(), "same");

        let hidden = options(None, &["local/same", "machine-b/other"]);
        let local = hidden.filters_for("local").unwrap();
        assert_eq!(
            local
                .excluded_projects
                .iter()
                .map(ProjectId::as_str)
                .collect::<Vec<_>>(),
            ["same"]
        );
        let remote = hidden.filters_for("machine-b").unwrap();
        assert_eq!(
            remote
                .excluded_projects
                .iter()
                .map(ProjectId::as_str)
                .collect::<Vec<_>>(),
            ["other"]
        );
    }
}
