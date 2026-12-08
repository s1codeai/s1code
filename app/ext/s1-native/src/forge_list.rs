use std::cell::RefCell;
use std::num::NonZeroU32;

use nsh_core::prelude::*;
use s1_client_core::forge_list::{ForgeListing, linked_threads};
use s1_protocol::ProjectId;
use s1_protocol::forge_list::{
    ForgeListEntry, ForgeListFailure, ForgeListFilters, ForgeListItem, ForgeListRepository,
    ForgeListTarget, ForgePullRequestInput,
};
use s1_protocol::ops::{ForgeIssueGet, ForgeList, ForgePullRequestGet};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    FailureCode, ForgeListFailureReason, ForgeListInvolvement, ForgeListKind, ForgeListSort,
    ForgeListState, PullRequestChecksState, PullRequestPanelTab, PullRequestState,
};
use crate::issues::{IssueLoad, IssueStateView};
use crate::pr_panel::PullRequestPanelLoad;
use crate::rpc;
use crate::state::with_store;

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

impl From<ForgeListOptions> for ForgeListFilters {
    fn from(options: ForgeListOptions) -> Self {
        Self {
            kind: options.kind.into(),
            state: options.state.into(),
            involvement: options.involvement.into(),
            sort: options.sort.into(),
            query: options.query,
            project_id: options.project_id.map(ProjectId::from_raw),
            excluded_projects: options
                .excluded_projects
                .into_iter()
                .map(ProjectId::from_raw)
                .collect(),
            host: options.host,
            draft: options.draft,
            review: options.review,
            checks: options.checks,
            author: options.author,
            assignee: options.assignee,
            labels: options.labels,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeRepositoryView {
    pub project_id: String,
    pub project_name: String,
    pub host: String,
    pub name: String,
}

view_from!(ForgeListRepository => ForgeRepositoryView { project_id, project_name, host, name });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeListErrorView {
    pub repository: ForgeRepositoryView,
    pub reason: ForgeListFailureReason,
}

view_from!(ForgeListFailure => ForgeListErrorView { repository, reason });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeTargetView {
    pub project_id: String,
    pub host: String,
    pub repository: String,
    pub number: u32,
}

impl ForgeTargetView {
    fn target(self) -> Option<ForgeListTarget> {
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
    pub updated_at: Option<String>,
    pub issue_state: Option<IssueStateView>,
    pub pull_request_state: Option<PullRequestState>,
    pub draft: bool,
    pub checks: Option<PullRequestChecksState>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

fn row(entry: ForgeListEntry) -> ForgeEntryView {
    let ForgeListRepository {
        project_id,
        host,
        name: repository,
        ..
    } = entry.repository;
    let target = |number| ForgeTargetView {
        project_id: project_id.into_string(),
        host,
        repository,
        number,
    };
    match entry.item {
        ForgeListItem::PullRequest(pr) => ForgeEntryView {
            target: target(pr.identity.key.number.get()),
            url: pr.identity.url,
            title: pr.snapshot.title,
            author: pr.snapshot.author.map(|author| author.login),
            labels: pr.labels,
            updated_at: pr.snapshot.updated_at,
            issue_state: None,
            pull_request_state: Some(pr.snapshot.state.into()),
            draft: pr.snapshot.is_draft,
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
            updated_at: Some(issue.summary.updated_at),
            issue_state: Some(issue.summary.state.into()),
            pull_request_state: None,
            draft: false,
            checks: None,
            additions: None,
            deletions: None,
        },
    }
}

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct ForgeListView {
    pub project_count: u32,
    pub repositories: Vec<ForgeRepositoryView>,
    pub rows: Vec<ForgeEntryView>,
    pub failures: Vec<ForgeListErrorView>,
    pub has_more: bool,
    pub error: Option<FailureCode>,
}

rpc::fallible!(ForgeListView);

thread_local! {
    static LISTS: RefCell<[ForgeListing; 2]> = RefCell::default();
}

fn list_slot(kind: ForgeListKind) -> usize {
    match kind {
        ForgeListKind::PullRequests => 0,
        ForgeListKind::Issues => 1,
    }
}

pub async fn list(env_id: &str, options: ForgeListOptions, more: bool) -> ForgeListView {
    let slot = list_slot(options.kind);
    let read = LISTS.with_borrow_mut(|lists| lists[slot].begin(options.into(), more));
    let input = read.input.clone();
    rpc::read::<ForgeList, _>(env_id, &input, |page| {
        let page = LISTS.with_borrow_mut(|lists| lists[slot].finish(read, page));
        ForgeListView {
            project_count: page.project_count,
            repositories: page.repositories.bridge(),
            rows: page.entries.into_iter().map(row).collect(),
            failures: page.failures.bridge(),
            has_more: !page.next_cursors.is_empty(),
            error: None,
        }
    })
    .await
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeThreadView {
    pub id: String,
    pub title: String,
}

pub fn threads(env_id: &str, kind: ForgeListKind, target: ForgeTargetView) -> Vec<ForgeThreadView> {
    if rpc::environment(env_id).is_err() {
        return Vec::new();
    }
    let Some(target) = target.target() else {
        return Vec::new();
    };
    with_store(env_id, |store| {
        linked_threads(store.env().threads(), target, kind.into())
            .into_iter()
            .map(|thread| ForgeThreadView {
                id: thread.thread_id.to_string(),
                title: thread.title.clone(),
            })
            .collect()
    })
    .unwrap_or_default()
}

pub async fn pull_request(
    env_id: &str,
    target: ForgeTargetView,
    tab: PullRequestPanelTab,
    cursor: Option<String>,
) -> PullRequestPanelLoad {
    let Some(target) = target.target() else {
        return PullRequestPanelLoad {
            panel: None,
            error: Some(FailureCode::InvalidParams),
        };
    };
    let result = rpc::call::<ForgePullRequestGet>(
        env_id,
        &ForgePullRequestInput {
            target,
            tab: tab.into(),
            cursor,
        },
    )
    .await;
    match result {
        Ok(panel) => PullRequestPanelLoad {
            panel: Some((*panel).into()),
            error: None,
        },
        Err(error) => PullRequestPanelLoad {
            panel: None,
            error: Some(error.code),
        },
    }
}

pub async fn issue(env_id: &str, target: ForgeTargetView) -> IssueLoad {
    let Some(target) = target.target() else {
        return IssueLoad {
            detail: None,
            error: Some(crate::issues::IssueFailure::Reference),
        };
    };
    match rpc::call::<ForgeIssueGet>(env_id, &target).await {
        Ok(detail) => IssueLoad {
            detail: Some((*detail).into()),
            error: None,
        },
        Err(error) => IssueLoad {
            detail: None,
            error: Some(error.into()),
        },
    }
}
