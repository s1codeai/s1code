use std::collections::BTreeMap;
use std::num::NonZeroU32;

use s1_protocol::forge_list::*;
use serde::Deserialize;
use serde_json::json;

use super::{
    Error, Forge, GraphQlRequest, Node, Priority, PullRequestChecksState, Repository, timestamp,
};
use crate::forge::issues::Connection;
use crate::forge::listing::search_query;

const ROW_FIELDS: &str = "
  number title url headRefOid state isDraft isCrossRepository baseRefName headRefName createdAt updatedAt closedAt mergedAt
  author { login }
  additions deletions mergeable reviewDecision
  totalCommentsCount labels(first: 20) { nodes { name color } }
  reviewRequests(first: 30) { nodes { requestedReviewer { ... on User { login } } } }
  listCommits: commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }";

#[derive(Deserialize)]
struct NumberAnswer {
    repository: Option<NumberRepository>,
    viewer: Option<Viewer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NumberRepository {
    pull_request: Option<SearchPull>,
}

#[derive(Deserialize)]
struct Search {
    search: Connection<SearchNode>,
    viewer: Viewer,
}

#[derive(Deserialize)]
struct Viewer {
    login: String,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum SearchNode {
    PullRequest {
        repository: SearchRepository,
        #[serde(flatten)]
        pull: Box<SearchPull>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPull {
    stack: Option<StackNumber>,
    #[serde(flatten)]
    node: Node,
    created_at: String,
    labels: Connection<crate::forge::review::Label>,
    review_requests: Connection<super::review::Requested>,
    list_commits: Connection<SearchCommit>,
}

#[derive(Deserialize)]
struct StackNumber {
    number: NonZeroU32,
}

#[derive(Deserialize)]
struct SearchRepository {
    #[serde(rename = "nameWithOwner")]
    name: String,
}

#[derive(Deserialize)]
struct SearchCommit {
    commit: SearchCommitData,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchCommitData {
    status_check_rollup: Option<CheckRollup>,
}

#[derive(Deserialize)]
struct CheckRollup {
    state: CheckRollupState,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum CheckRollupState {
    Error,
    Expected,
    Failure,
    Pending,
    Success,
}

impl From<CheckRollupState> for PullRequestChecksState {
    fn from(state: CheckRollupState) -> Self {
        match state {
            CheckRollupState::Error | CheckRollupState::Failure => Self::Failing,
            CheckRollupState::Expected | CheckRollupState::Pending => Self::Pending,
            CheckRollupState::Success => Self::Passing,
        }
    }
}

impl SearchPull {
    fn listed(
        self,
        repo: &Repository,
        viewer: Option<&Viewer>,
        reviewing: bool,
        observed_at: String,
    ) -> ForgeListItem {
        let identity = repo.identity(self.node.number);
        let head_sha = self.node.head_ref_oid.clone();
        let cross_repository = self.node.is_cross_repository == Some(true);
        let mut snapshot = self.node.detail(repo, observed_at, Vec::new()).snapshot;
        snapshot.checks_state = self.list_commits.nodes().last().and_then(|commit| {
            commit
                .commit
                .status_check_rollup
                .map(|rollup| rollup.state.into())
        });
        let requested_viewer = viewer.is_some_and(|viewer| {
            !snapshot
                .author
                .as_ref()
                .is_some_and(|actor| actor.login.eq_ignore_ascii_case(&viewer.login))
                && (reviewing
                    || self.review_requests.nodes().any(|review| {
                        review
                            .login()
                            .is_some_and(|login| login.eq_ignore_ascii_case(&viewer.login))
                    }))
        });
        let (labels, label_colors) = crate::forge::review::labels(self.labels.nodes());
        ForgeListItem::PullRequest(Box::new(ListedPullRequest {
            identity,
            snapshot,
            head_sha,
            cross_repository,
            stack_number: self.stack.map(|s| s.number),
            requested_viewer,
            created_at: self.created_at,
            labels,
            label_colors,
        }))
    }
}

impl Forge {
    pub(crate) async fn listed_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<(Option<ForgeListItem>, Option<String>), Error> {
        let stack = stack_fields(repo);
        let query = format!(
            "query PullRequestListNumber($owner: String!, $name: String!, $number: Int!) {{
              viewer {{ login }}
              repository(owner: $owner, name: $name) {{
                pullRequest(number: $number) {{ {ROW_FIELDS} {stack} }}
              }}
            }}"
        );
        let answer: NumberAnswer = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: &query,
                    operation_name: "PullRequestListNumber",
                    variables: json!({"owner": repo.owner, "name": repo.name, "number": number}),
                },
            )
            .await?;
        let item = answer
            .repository
            .and_then(|repository| repository.pull_request)
            .map(|row| {
                row.listed(
                    repo,
                    answer.viewer.as_ref(),
                    false,
                    timestamp(self.clock.now_ms()),
                )
            });
        Ok((item, answer.viewer.map(|viewer| viewer.login)))
    }

    pub(crate) async fn search_pulls(
        &self,
        selected: BTreeMap<String, (ForgeListRepository, Repository)>,
        filters: &ForgeListFilters,
        cursors: Option<&ForgeListCursors>,
        page: &mut ForgeListPage,
    ) {
        let mut hosts = BTreeMap::<String, Repositories>::new();
        for (view, repo) in selected.into_values() {
            hosts
                .entry(view.host.clone())
                .or_default()
                .insert(view.name.to_ascii_lowercase(), (view, repo));
        }
        for (host, repos) in hosts {
            let mut roles = vec![filters.involvement];
            if filters.grouped() {
                roles.extend([
                    ForgeListInvolvement::Authored,
                    ForgeListInvolvement::Reviewing,
                ]);
            }
            let mut items = BTreeMap::new();
            let mut roles = roles.into_iter();
            while let Some(involvement) = roles.next() {
                let key = format!("{host} {involvement}");
                let cursor = cursors.and_then(|c| c.get(&key));
                if cursors.is_some() && cursor.is_none() {
                    continue;
                }
                let scoped = ForgeListFilters {
                    involvement,
                    ..filters.clone()
                };
                match self
                    .search_slice(&repos, &scoped, cursor.map(String::as_str))
                    .await
                {
                    Ok((viewer, entries, next)) => {
                        page.viewers.insert(host.clone(), viewer);
                        for entry in entries {
                            if let ForgeListItem::PullRequest(pr) = &entry.item {
                                items.insert(pr.identity.url.clone(), entry);
                            }
                        }
                        if let Some(next) = next {
                            page.next_cursors.insert(key, next);
                        }
                    }
                    Err(error) => {
                        if let Some(cursor) = cursor {
                            page.next_cursors.insert(key, cursor.clone());
                        }
                        page.failures.extend(repos.values().map(|(repository, _)| {
                            ForgeListFailure {
                                repository: repository.clone(),
                                reason: error.reason(),
                                retry_at: error.retry_at(),
                            }
                        }));
                        for role in roles {
                            let pending = format!("{host} {role}");
                            if let Some(cursor) = cursors.and_then(|c| c.get(&pending)) {
                                page.next_cursors.insert(pending, cursor.clone());
                            }
                        }
                        break;
                    }
                }
            }
            page.entries.extend(items.into_values());
        }
    }

    async fn search_slice(
        &self,
        repos: &Repositories,
        filters: &ForgeListFilters,
        continuation: Option<&str>,
    ) -> Result<(String, Vec<ForgeListEntry>, Option<String>), Error> {
        let (_, repo) = repos.values().next().ok_or(Error::Invalid)?;
        let (offset, cursor) = match continuation {
            None => (0, None),
            Some(raw) => {
                let (offset, cursor) = raw.split_once(':').ok_or(Error::Invalid)?;
                let offset = offset.parse::<usize>().map_err(|_| Error::Invalid)?;
                if offset >= PULL_REQUEST_LIMIT || cursor.is_empty() || cursor.len() > 4096 {
                    return Err(Error::Invalid);
                }
                (offset, Some(cursor))
            }
        };
        let rows = (PULL_REQUEST_LIMIT - offset).min(99);
        let query = search_query(repos.values().map(|(_, repo)| repo), filters);
        let stack = stack_fields(repo);
        let document = format!(
            "query PullRequestSearch($q: String!, $rows: Int!, $cursor: String) {{
              viewer {{ login }}
              search(type: ISSUE, query: $q, first: $rows, after: $cursor) {{
                pageInfo {{ hasNextPage endCursor }}
                nodes {{ __typename ... on PullRequest {{ repository {{ nameWithOwner }} {ROW_FIELDS} {stack} }} }}
              }}
            }}"
        );
        let answer: Search = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: &document,
                    operation_name: "PullRequestSearch",
                    variables: json!({"q":query,"rows":rows,"cursor":cursor}),
                },
            )
            .await?;
        let next = answer.search.next()?;
        let observed_at = timestamp(self.clock.now_ms());
        let reviewing = filters.involvement == ForgeListInvolvement::Reviewing;
        let mut entries = Vec::new();
        let mut count = 0;
        for SearchNode::PullRequest { repository, pull } in answer.search.nodes().take(rows) {
            count += 1;
            let (view, repo) = repos
                .get(&repository.name.to_ascii_lowercase())
                .ok_or(Error::Invalid)?;
            let item = pull.listed(repo, Some(&answer.viewer), reviewing, observed_at.clone());
            if reviewing && matches!(&item,ForgeListItem::PullRequest(pr) if !pr.requested_viewer) {
                continue;
            }
            entries.push(ForgeListEntry {
                repository: view.clone(),
                item,
            });
        }
        let delivered = offset + count;
        let next = next
            .filter(|c| count > 0 && delivered < PULL_REQUEST_LIMIT && Some(c.as_str()) != cursor)
            .map(|c| format!("{delivered}:{c}"));
        Ok((answer.viewer.login, entries, next))
    }
}

type Repositories = BTreeMap<String, (ForgeListRepository, Repository)>;

fn stack_fields(repo: &Repository) -> &'static str {
    if repo.host.cloud() {
        "stack { number }"
    } else {
        ""
    }
}
