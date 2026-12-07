use std::num::NonZeroU32;

use s1_protocol::forge_list::{ForgeListItem, ListedPullRequest};
use serde::Deserialize;
use serde_json::json;

use super::{
    Error, Forge, GraphQlRequest, Node, Priority, PullRequestChecksState, Repository, timestamp,
};
use crate::forge::issues::Connection;
use crate::forge::listing::ListRows;

const ROW_FIELDS: &str = "
  number title url state isDraft baseRefName headRefName createdAt updatedAt closedAt mergedAt
  author { login }
  additions deletions changedFiles mergeable reviewDecision
  labels(first: 20) { nodes { name } }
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
    viewer: Option<Viewer>,
}

#[derive(Deserialize)]
struct Viewer {
    login: String,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum SearchNode {
    PullRequest(Box<SearchPull>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPull {
    #[serde(flatten)]
    node: Node,
    created_at: String,
    labels: Connection<Label>,
    review_requests: Connection<ReviewRequest>,
    list_commits: Connection<SearchCommit>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewRequest {
    requested_reviewer: Option<RequestedReviewer>,
}

#[derive(Deserialize)]
struct RequestedReviewer {
    login: Option<String>,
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
        observed_at: String,
    ) -> ForgeListItem {
        let identity = repo.identity(self.node.number);
        let mut snapshot = self.node.detail(repo, observed_at, Vec::new()).snapshot;
        snapshot.checks_state = self.list_commits.nodes().last().and_then(|commit| {
            commit
                .commit
                .status_check_rollup
                .map(|rollup| rollup.state.into())
        });
        let requested_viewer = viewer.is_some_and(|viewer| {
            self.review_requests.nodes().any(|review| {
                review
                    .requested_reviewer
                    .and_then(|reviewer| reviewer.login)
                    .is_some_and(|login| login.eq_ignore_ascii_case(&viewer.login))
            })
        });
        ForgeListItem::PullRequest(Box::new(ListedPullRequest {
            identity,
            snapshot,
            requested_viewer,
            created_at: self.created_at,
            labels: self.labels.nodes().map(|label| label.name).collect(),
        }))
    }
}

impl Forge {
    pub(crate) async fn listed_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<Option<ForgeListItem>, Error> {
        let query = format!(
            "query PullRequestListNumber($owner: String!, $name: String!, $number: Int!) {{
              viewer {{ login }}
              repository(owner: $owner, name: $name) {{
                pullRequest(number: $number) {{ {ROW_FIELDS} }}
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
        Ok(answer
            .repository
            .and_then(|repository| repository.pull_request)
            .map(|row| row.listed(repo, answer.viewer.as_ref(), timestamp(self.clock.now_ms()))))
    }

    pub(crate) async fn list_pull_requests(
        &self,
        repo: &Repository,
        query: &str,
        rows: u32,
        cursor: Option<&str>,
    ) -> Result<ListRows, Error> {
        let document = format!(
            "query PullRequestSearch($q: String!, $rows: Int!, $cursor: String) {{
              viewer {{ login }}
              search(type: ISSUE, query: $q, first: $rows, after: $cursor) {{
                pageInfo {{ hasNextPage endCursor }}
                nodes {{ __typename ... on PullRequest {{ {ROW_FIELDS} }} }}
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
                    variables: json!({"q": query, "rows": rows, "cursor": cursor}),
                },
            )
            .await?;
        let next = answer.search.next()?;
        let observed_at = timestamp(self.clock.now_ms());
        let items = answer
            .search
            .nodes()
            .map(|SearchNode::PullRequest(pull)| {
                pull.listed(repo, answer.viewer.as_ref(), observed_at.clone())
            })
            .collect();
        Ok((items, next))
    }
}
