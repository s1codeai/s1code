use std::collections::{BTreeMap, HashSet};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use s1_protocol::forge_list::*;
use s1_protocol::issue::{IssueDetail, IssueStateCategory};
use s1_protocol::model::ProjectSummary;
use s1_protocol::pull_request::PullRequestState;
use s1_protocol::pull_request::panel::PullRequestPanel;
use s1_protocol::{ErrorCode, Op, RpcError, ops};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::issues::IssueLocation;
use super::pull_requests::Repository;
use super::{Error, Forge};
use crate::engine::Engine;

const ISSUE_PAGE_SIZE: u32 = 50;
const CONCURRENCY: usize = 6;
static SEARCH_TERMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[^\s"]*(?:"[^"]*"[^\s"]*|[^\s"]+)|"[^"]*$"#).expect("valid search term pattern")
});

impl Engine {
    pub(crate) async fn forge_list(
        self: &Arc<Self>,
        input: ForgeListInput,
    ) -> Result<ForgeListPage, RpcError> {
        let filters = Arc::new(input.filters);
        let projects = self.store().projects()?;
        let mut page = ForgeListPage {
            project_count: u32::try_from(
                projects
                    .iter()
                    .filter(|project| !project.is_scratch())
                    .count(),
            )
            .unwrap_or(u32::MAX),
            ..Default::default()
        };
        let slots = Arc::new(Semaphore::new(CONCURRENCY));
        let selected = self
            .forge_list_repositories(projects, &filters, &slots, &mut page)
            .await?;

        if filters.kind == ForgeListKind::PullRequests && exact_number(&filters).is_none() {
            self.forge()
                .search_pulls(selected, &filters, input.cursors.as_ref(), &mut page)
                .await;
            return Ok(page);
        }
        let mut roles = vec![filters.involvement];
        if filters.kind == ForgeListKind::Issues && filters.grouped() {
            roles.push(ForgeListInvolvement::Assigned);
        }
        let slices = selected.into_iter().flat_map(|(key, view)| {
            roles.iter().map(move |role| {
                let key = if *role == ForgeListInvolvement::Assigned {
                    format!("{key} {role}")
                } else {
                    key.clone()
                };
                (key, *role, view.clone())
            })
        });
        let mut reads = JoinSet::new();
        for (key, involvement, (repository, repo)) in slices {
            let cursor = match &input.cursors {
                Some(cursors) => match cursors.get(&key) {
                    Some(cursor) => Some(cursor.clone()),
                    None => continue,
                },
                None => None,
            };
            let engine = self.clone();
            let slots = slots.clone();
            let filters = ForgeListFilters {
                involvement,
                ..filters.as_ref().clone()
            };
            reads.spawn(async move {
                let _slot = slots.acquire().await.map_err(RpcError::internal)?;
                let result = engine
                    .forge()
                    .read_forge_page(&repo, &filters, cursor.as_deref())
                    .await;
                Ok::<_, RpcError>((key, cursor, repository, result))
            });
        }
        while let Some(result) = reads.join_next().await {
            let (key, cursor, repository, result) = result.map_err(RpcError::internal)??;
            match result {
                Ok(((rows, next), viewer)) => {
                    if let Some(viewer) = viewer {
                        page.viewers.insert(repository.host.clone(), viewer);
                    }
                    page.entries
                        .extend(rows.into_iter().map(|item| ForgeListEntry {
                            repository: repository.clone(),
                            item,
                        }));
                    if let Some(next) = next.filter(|next| cursor.as_ref() != Some(next)) {
                        page.next_cursors.insert(key, next);
                    }
                }
                Err(error) => {
                    page.failures.push(ForgeListFailure {
                        repository,
                        reason: error.reason(),
                        retry_at: error.retry_at(),
                    });
                    if let Some(cursor) = cursor {
                        page.next_cursors.insert(key, cursor);
                    }
                }
            }
        }
        page.failures
            .sort_by(|a, b| a.repository.name.cmp(&b.repository.name));
        page.failures.dedup_by(|a, b| a.repository == b.repository);
        let mut seen = HashSet::new();
        page.entries.retain(|entry| match &entry.item {
            ForgeListItem::Issue(issue) => seen.insert(issue.url.clone()),
            ForgeListItem::PullRequest(pr) => seen.insert(pr.identity.url.clone()),
        });
        Ok(page)
    }

    async fn forge_list_repositories(
        self: &Arc<Self>,
        projects: Vec<ProjectSummary>,
        filters: &ForgeListFilters,
        slots: &Arc<Semaphore>,
        page: &mut ForgeListPage,
    ) -> Result<BTreeMap<String, (ForgeListRepository, Repository)>, RpcError> {
        let mut reads = JoinSet::new();
        for project in projects.into_iter().filter(|project| !project.is_scratch()) {
            let engine = self.clone();
            let slots = slots.clone();
            reads.spawn(async move {
                let _slot = slots.acquire().await.ok()?;
                let repo = engine
                    .git_at(Path::new(&project.workspace_root))
                    .github_repository()
                    .await?;
                Some((project, repo))
            });
        }
        let mut selected = BTreeMap::new();
        while let Some(result) = reads.join_next().await {
            let Some((project, repo)) = result.map_err(RpcError::internal)? else {
                continue;
            };
            let repository = repository_view(project, &repo);
            if in_scope(filters, &repository) {
                let key = format!(
                    "{} {}",
                    repository.host,
                    repository.name.to_ascii_lowercase()
                );
                let entry = selected
                    .entry(key)
                    .or_insert_with(|| (repository.clone(), repo.clone()));
                if repository.project_id.as_str() < entry.0.project_id.as_str() {
                    *entry = (repository.clone(), repo);
                }
            }
            page.repositories.push(repository);
        }
        page.repositories.sort_by(|a, b| {
            a.project_name
                .cmp(&b.project_name)
                .then(a.name.cmp(&b.name))
        });
        Ok(selected)
    }

    pub(crate) async fn forge_list_repository(
        &self,
        target: &ForgeListTarget,
    ) -> Result<Repository, RpcError> {
        self.forge_repository(&target.project_id, &target.host, &target.repository)
            .await
    }

    pub(crate) async fn repository_project(
        &self,
        preferred: Option<&s1_protocol::ProjectId>,
        host: &str,
        repository: &str,
    ) -> Result<Option<s1_protocol::ProjectId>, RpcError> {
        let mut projects = self.store().projects()?;
        projects.sort_by_key(|project| Some(&project.project_id) != preferred);
        for project in projects {
            if self
                .forge_repository(&project.project_id, host, repository)
                .await
                .is_ok()
            {
                return Ok(Some(project.project_id));
            }
        }
        Ok(None)
    }

    pub(super) async fn forge_repository(
        &self,
        project_id: &s1_protocol::ProjectId,
        host: &str,
        repository: &str,
    ) -> Result<Repository, RpcError> {
        let project = self.store().project(project_id)?;
        let repo = self
            .git_at(Path::new(&project.workspace_root))
            .github_repository()
            .await;
        repo.filter(|repo| {
            !project.is_scratch()
                && repo.host.as_str().eq_ignore_ascii_case(host)
                && repo.name_with_owner().eq_ignore_ascii_case(repository)
        })
        .ok_or_else(|| RpcError::new(ErrorCode::NotFound))
    }

    pub(crate) async fn forge_pull_request(
        &self,
        input: ForgePullRequestInput,
    ) -> Result<Box<PullRequestPanel>, RpcError> {
        let repo = self.forge_list_repository(&input.target).await?;
        self.forge()
            .pull_request_panel(
                &repo,
                input.target.number,
                input.tab,
                input.cursor.as_deref(),
            )
            .await
            .map(Box::new)
            .map_err(|error| error.rpc(ops::ForgePullRequestGet::NAME))
    }

    pub(crate) async fn forge_issue(
        &self,
        input: ForgeListTarget,
    ) -> Result<Box<IssueDetail>, RpcError> {
        let repo = self.forge_list_repository(&input).await?;
        let location = IssueLocation {
            repo,
            number: input.number,
        };
        self.forge()
            .issue_detail(&location)
            .await
            .map(|(_, detail)| Box::new(detail))
            .map_err(|error| error.rpc(ops::ForgeIssueGet::NAME))
    }
}

impl Forge {
    async fn read_forge_page(
        &self,
        repo: &Repository,
        filters: &ForgeListFilters,
        cursor: Option<&str>,
    ) -> Result<(ListRows, Option<String>), Error> {
        if let Some(number) = exact_number(filters) {
            let found = match filters.kind {
                ForgeListKind::PullRequests => self.listed_pull_request(repo, number).await,
                ForgeListKind::Issues => {
                    let location = IssueLocation {
                        repo: repo.clone(),
                        number,
                    };
                    self.issue_detail(&location).await.map(|(_, detail)| {
                        let key = location.key();
                        let url = format!("https://{}/{}/issues/{}", key.host, key.scope, number);
                        (
                            Some(ForgeListItem::Issue(Box::new(ListedIssue {
                                number,
                                key,
                                url,
                                summary: detail.summary,
                                created_at: detail.created_at,
                            }))),
                            None,
                        )
                    })
                }
            };
            let (item, viewer) = match found {
                Ok(result) => result,
                Err(Error::NotFound) => (None, None),
                Err(error) => return Err(error),
            };
            let rows = item
                .into_iter()
                .filter(|item| matches_state(item, filters.state))
                .collect();
            return Ok(((rows, None), viewer));
        }
        let query = search_query(std::iter::once(repo), filters);
        self.list_issues(repo, &query, ISSUE_PAGE_SIZE, cursor)
            .await
    }
}

fn exact_number(filters: &ForgeListFilters) -> Option<NonZeroU32> {
    if filters.involvement != ForgeListInvolvement::All
        || filters.draft.is_some()
        || filters.review.is_some()
        || filters.checks.is_some()
        || filters.author.is_some()
        || filters.assignee.is_some()
        || filters.labels.iter().any(|label| !label.trim().is_empty())
    {
        return None;
    }
    let number: NonZeroU32 = filters.query.trim().trim_start_matches('#').parse().ok()?;
    i32::try_from(number.get()).ok().map(|_| number)
}

fn matches_state(item: &ForgeListItem, state: ForgeListState) -> bool {
    let current = match item {
        ForgeListItem::PullRequest(pr) => match pr.snapshot.state {
            PullRequestState::Open => ForgeListState::Open,
            PullRequestState::Closed => ForgeListState::Closed,
            PullRequestState::Merged => ForgeListState::Merged,
        },
        ForgeListItem::Issue(issue) => match issue.summary.state.category {
            IssueStateCategory::Open => ForgeListState::Open,
            IssueStateCategory::Closed => ForgeListState::Closed,
        },
    };
    state == ForgeListState::All || state == current
}

fn repository_view(project: ProjectSummary, repo: &Repository) -> ForgeListRepository {
    ForgeListRepository {
        project_id: project.project_id,
        project_name: project.name,
        host: repo.host.as_str().to_owned(),
        name: repo.name_with_owner(),
    }
}

fn in_scope(filters: &ForgeListFilters, repo: &ForgeListRepository) -> bool {
    filters
        .project_id
        .as_ref()
        .is_none_or(|id| *id == repo.project_id)
        && !filters.excluded_projects.contains(&repo.project_id)
        && filters
            .host
            .as_ref()
            .is_none_or(|host| host.eq_ignore_ascii_case(&repo.host))
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn qualifier(words: &mut Vec<String>, key: &str, value: Option<&str>) {
    if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
        if value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@'))
        {
            words.push(format!("{key}:{value}"));
        } else {
            words.push(format!("{key}:{}", quoted(value)));
        }
    }
}

pub(super) fn search_query<'a>(
    repos: impl Iterator<Item = &'a Repository>,
    filters: &ForgeListFilters,
) -> String {
    let kind = match filters.kind {
        ForgeListKind::PullRequests => "pr",
        ForgeListKind::Issues => "issue",
    };
    let mut words = vec![format!("is:{kind}")];
    words.extend(repos.map(|repo| format!("repo:{}", repo.name_with_owner())));
    if filters.state != ForgeListState::All {
        words.push(format!("is:{}", filters.state));
        if filters.kind == ForgeListKind::PullRequests && filters.state == ForgeListState::Closed {
            words.push("is:unmerged".to_owned());
        }
    }
    if filters.kind == ForgeListKind::Issues && filters.sort == ForgeListSort::Newest {
        words.push("sort:created-desc".to_owned());
    } else {
        words.push("sort:updated-desc".to_owned());
    }
    let involving = match filters.involvement {
        ForgeListInvolvement::All => None,
        ForgeListInvolvement::Authored => Some("author:@me"),
        ForgeListInvolvement::Reviewing => Some("review-requested:@me"),
        ForgeListInvolvement::Assigned => Some("assignee:@me"),
        ForgeListInvolvement::Mentioned => Some("mentions:@me"),
    };
    words.extend(involving.map(str::to_owned));
    if let Some(draft) = filters.draft {
        words.push(format!("draft:{draft}"));
    }
    qualifier(&mut words, "review", filters.review.as_deref());
    qualifier(&mut words, "status", filters.checks.as_deref());
    qualifier(&mut words, "author", filters.author.as_deref());
    qualifier(&mut words, "assignee", filters.assignee.as_deref());
    for label in filters
        .labels
        .iter()
        .take(if filters.kind == ForgeListKind::Issues {
            20
        } else {
            10
        })
    {
        qualifier(&mut words, "label", Some(label));
    }
    for term in SEARCH_TERMS.find_iter(&filters.query).take(30) {
        let word = term.as_str();
        if let Some((key @ ("label" | "author" | "assignee" | "head" | "base"), value)) =
            word.split_once(':')
        {
            qualifier(&mut words, key, Some(value.trim_matches('"')));
        } else {
            words.push(quoted(word.trim_matches('"')));
        }
    }
    words.join(" ")
}

pub(super) type ListRows = (Vec<ForgeListItem>, Option<String>);
