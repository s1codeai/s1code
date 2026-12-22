use std::collections::HashSet;
use std::num::NonZeroU32;

use reqwest::Method;
use s1_protocol::forge_list::{ForgeListItem, ListedIssue};
use s1_protocol::issue::tools::{CreateIssueInput, IssueListState};
use s1_protocol::issue::{
    IssueComment, IssueCommentsPage, IssueDetail, IssuePullRequest, IssueState, IssueStateCategory,
    IssueSummary, ThreadIssueKey,
};
use s1_protocol::pull_request::PullRequestState;
use s1_protocol::source_control::SourceControlProviderKind;
use serde::Deserialize;
use serde_json::{Value, json};

use super::pull_requests::Repository;
use super::review::Label;
use super::{Error, Forge, GraphQlError, GraphQlRequest, Priority, RestRequest, Url};

#[derive(Clone)]
pub(crate) struct IssueLocation {
    pub repo: Repository,
    pub number: NonZeroU32,
}

impl IssueLocation {
    pub fn parse(url: &str) -> Option<Self> {
        let url = Url::parse(url.trim()).ok()?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return None;
        }
        let mut parts = url.path().trim_end_matches('/').split('/').skip(1);
        let (owner, name, "issues", key, None) = (
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next(),
        ) else {
            return None;
        };
        let repo = Repository::new(url.host_str()?, &format!("{owner}/{name}"))?;
        Self::new(repo, key)
    }

    pub fn new(repo: Repository, key: &str) -> Option<Self> {
        let number: NonZeroU32 = key.parse().ok()?;
        (key == number.to_string() && i32::try_from(number.get()).is_ok())
            .then_some(Self { repo, number })
    }

    pub fn key(&self) -> ThreadIssueKey {
        ThreadIssueKey {
            tracker: SourceControlProviderKind::GitHub,
            host: self.repo.host.as_str().to_owned(),
            scope: self.repo.name_with_owner(),
            key: self.number.to_string(),
        }
    }

    fn variables(&self) -> Value {
        json!({"owner": self.repo.owner, "name": self.repo.name, "number": self.number})
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SetStateError {
    #[error(transparent)]
    Forge(#[from] Error),
    #[error("The issue has no state named {0:?}. Read the issue to see its states.")]
    UnknownState(String),
    #[error("GitHub cannot change why a closed issue was closed. Reopen it, then close it again.")]
    ClosedReason,
}

#[derive(Deserialize)]
pub(crate) struct IssueMetadata {
    pub number: NonZeroU32,
    pub title: String,
    pub url: String,
}

#[derive(Deserialize)]
struct CreatedIssue {
    number: NonZeroU32,
    title: String,
    html_url: String,
}

#[derive(Deserialize)]
struct ParentRepository {
    #[serde(rename = "nameWithOwner")]
    scope: String,
}

#[derive(Deserialize)]
struct ParentAnswer {
    repository: Option<RepositoryParent>,
}

#[derive(Deserialize)]
struct RepositoryParent {
    parent: Option<ParentRepository>,
}

#[derive(Deserialize)]
struct RepositoryAnswer<T> {
    repository: Option<IssueRepository<T>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueRepository<T> {
    issue: Option<T>,
    planning_statuses: Option<Connection<PlanningStatus>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: Option<bool>,
    has_previous_page: Option<bool>,
    start_cursor: Option<String>,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Connection<T> {
    nodes: Option<Vec<Option<T>>>,
    page_info: Option<PageInfo>,
    total_count: Option<u32>,
}

impl<T> Connection<T> {
    pub(super) fn has_more(&self) -> bool {
        self.page_info
            .as_ref()
            .is_some_and(|p| p.has_next_page == Some(true))
    }

    pub(super) fn has_previous(&self) -> bool {
        self.page_info
            .as_ref()
            .is_some_and(|p| p.has_previous_page == Some(true))
    }

    pub(super) fn nodes(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten().flatten()
    }

    fn previous(&self) -> Result<Option<String>, Error> {
        match self.page_info.as_ref() {
            Some(page) if page.has_previous_page == Some(true) => page
                .start_cursor
                .clone()
                .filter(|cursor| !cursor.trim().is_empty() && cursor.len() <= 4096)
                .map(Some)
                .ok_or(Error::Invalid),
            Some(_) | None => Ok(None),
        }
    }

    pub(super) fn next(&self) -> Result<Option<String>, Error> {
        match self.page_info.as_ref() {
            Some(page) if page.has_next_page == Some(true) => {
                page.end_cursor.clone().map(Some).ok_or(Error::Invalid)
            }
            Some(_) | None => Ok(None),
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
enum Category {
    Open,
    Closed,
}

impl From<Category> for IssueStateCategory {
    fn from(value: Category) -> Self {
        match value {
            Category::Open => Self::Open,
            Category::Closed => Self::Closed,
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum StateReason {
    Completed,
    NotPlanned,
    Duplicate,
    Reopened,
}

impl StateReason {
    fn close_reason(self) -> Option<&'static str> {
        match self {
            Self::Completed => Some("completed"),
            Self::NotPlanned => Some("not-planned"),
            Self::Duplicate => Some("duplicate"),
            Self::Reopened => None,
        }
    }
}

#[derive(Deserialize)]
struct PlanningStatus {
    id: String,
    name: String,
    category: StatusCategory,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusCategory {
    key: String,
    state: Category,
    state_reason: Option<StateReason>,
}

impl From<&PlanningStatus> for IssueState {
    fn from(raw: &PlanningStatus) -> Self {
        let reason = raw
            .category
            .state_reason
            .and_then(StateReason::close_reason);
        Self {
            category: raw.category.state.into(),
            name: raw.name.clone(),
            close_reason: reason
                .filter(|_| raw.category.state == Category::Closed)
                .map(str::to_owned),
        }
    }
}

fn legacy_states() -> [IssueState; 4] {
    [
        ("Open", None),
        ("Completed", Some("completed")),
        ("Not planned", Some("not-planned")),
        ("Duplicate", Some("duplicate")),
    ]
    .map(|(name, reason)| IssueState {
        category: if reason.is_some() {
            IssueStateCategory::Closed
        } else {
            IssueStateCategory::Open
        },
        name: name.into(),
        close_reason: reason.map(str::to_owned),
    })
}

fn effective_state(
    category: Category,
    reason: Option<StateReason>,
    status: Option<&PlanningStatus>,
) -> IssueState {
    if let Some(status) = status {
        return status.into();
    }
    let [open, completed, not_planned, duplicate] = legacy_states();
    match (category, reason) {
        (Category::Open, _) => open,
        (Category::Closed, Some(StateReason::Completed)) => completed,
        (Category::Closed, Some(StateReason::NotPlanned)) => not_planned,
        (Category::Closed, Some(StateReason::Duplicate)) => duplicate,
        (Category::Closed, Some(StateReason::Reopened) | None) => IssueState {
            category: IssueStateCategory::Closed,
            name: "Closed".into(),
            close_reason: None,
        },
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Actor {
    login: String,
    avatar_url: Option<String>,
}

impl Actor {
    fn avatar(&self) -> Option<(String, String)> {
        Some((self.login.clone(), self.avatar_url.clone()?))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComment {
    #[serde(default, deserialize_with = "super::review::reactions::decode")]
    reaction_groups: Vec<s1_protocol::review::ForgeReaction>,
    id: String,
    author: Option<Actor>,
    body: String,
    created_at: String,
}

impl From<RawComment> for IssueComment {
    fn from(raw: RawComment) -> Self {
        Self {
            id: raw.id,
            reactions: raw.reaction_groups,
            author: raw.author.map(|actor| actor.login),
            body: raw.body,
            created_at: raw.created_at,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIssue {
    #[serde(flatten)]
    meta: IssueMetadata,
    author: Option<Actor>,
    state: Category,
    state_reason: Option<StateReason>,
    status: Option<PlanningStatus>,
    updated_at: String,
    #[serde(rename = "listCreatedAt")]
    created_at: Option<String>,
    assignees: Option<Connection<Actor>>,
    labels: Option<Connection<Label>>,
    comments: Option<Connection<RawComment>>,
}

impl RawIssue {
    fn summary(self) -> IssueSummary {
        let (labels, label_colors) =
            super::review::labels(self.labels.into_iter().flat_map(Connection::nodes));
        IssueSummary {
            display_key: format!("#{}", self.meta.number),
            title: self.meta.title,
            state: effective_state(self.state, self.state_reason, self.status.as_ref()),
            author: self.author.map(|actor| actor.login),
            assignees: self
                .assignees
                .into_iter()
                .flat_map(Connection::nodes)
                .map(|actor| actor.login)
                .collect(),
            labels,
            label_colors,
            updated_at: self.updated_at,
            comment_count: self
                .comments
                .and_then(|comments| comments.total_count)
                .unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    #[serde(flatten)]
    row: RawIssue,
    created_at: String,
    closed_at: Option<String>,
    body: Option<String>,
    viewer_can_close: bool,
    viewer_can_reopen: bool,
    viewer_can_set_status: Option<bool>,
    closed_by_pull_requests_references: Option<Connection<RawPullRequest>>,
    timeline_items: Connection<CrossReference>,
}

#[derive(Deserialize)]
struct RawPullRequest {
    url: String,
    title: String,
    state: String,
}

#[derive(Deserialize)]
struct CrossReference {
    source: CrossReferencedSource,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum CrossReferencedSource {
    PullRequest(RawPullRequest),
    Issue,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueCollections {
    labels: Option<Connection<Label>>,
    assignees: Option<Connection<Actor>>,
    closed_by_pull_requests_references: Option<Connection<RawPullRequest>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedIssue {
    id: String,
    state: Category,
    state_reason: Option<StateReason>,
}

#[derive(Deserialize)]
struct SearchAnswer {
    viewer: Option<Actor>,
    search: Connection<SearchNode>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum SearchNode {
    Issue(Box<RawIssue>),
}

#[derive(Deserialize)]
struct StatusChange {
    #[serde(rename = "setIssueStatus")]
    result: Option<serde_json::Map<String, Value>>,
}

const ISSUE_ROW: &str = "number title url state stateReason updatedAt author { login avatarUrl }";
const STATUS_FIELDS: &str = "id name category { key state stateReason }";
const DETAIL_FIELDS: &str = "body createdAt closedAt viewerCanClose viewerCanReopen
    assignees(first: 100) { nodes { login avatarUrl } pageInfo { hasNextPage endCursor } }
    labels(first: 100) { nodes { name color } pageInfo { hasNextPage endCursor } }
    comments(last: 100) { totalCount pageInfo { hasPreviousPage startCursor } nodes { id author { login avatarUrl } body createdAt ...ReviewReactions } }
    closedByPullRequestsReferences(first: 20, includeClosedPrs: true) {
        pageInfo { hasNextPage endCursor } nodes { url title state }
    }
    timelineItems(last: 100, itemTypes: [CROSS_REFERENCED_EVENT]) {
        nodes { ... on CrossReferencedEvent { source { __typename ... on PullRequest { url title state } } } }
    }";
const COLLECTIONS_QUERY: &str = "query IssueCollections(
    $owner: String!, $name: String!, $number: Int!, $labels: String, $assignees: String, $closing: String,
    $withLabels: Boolean!, $withAssignees: Boolean!, $withClosing: Boolean!
) {
    repository(owner: $owner, name: $name) { issue(number: $number) {
        labels(first: 100, after: $labels) @include(if: $withLabels) {
            nodes { name color } pageInfo { hasNextPage endCursor }
        }
        assignees(first: 100, after: $assignees) @include(if: $withAssignees) {
            nodes { login avatarUrl } pageInfo { hasNextPage endCursor }
        }
        closedByPullRequestsReferences(first: 20, after: $closing, includeClosedPrs: true) @include(if: $withClosing) {
            nodes { url title state } pageInfo { hasNextPage endCursor }
        }
    } }
}";

pub(super) fn status_field_refused(error: &GraphQlError) -> bool {
    error.message.as_deref().is_some_and(|message| {
        message.contains("planningStatus")
            || message.contains("viewerCanSetStatus")
            || message.contains("Field 'status' doesn't exist on type 'Issue'")
            || message.contains("Cannot query field \"status\" on type \"Issue\"")
    })
}

impl Forge {
    pub(crate) async fn issue_parent(
        &self,
        repo: &Repository,
    ) -> Result<Option<Repository>, Error> {
        let answer: ParentAnswer = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: "query IssueParentRepository($owner: String!, $name: String!) {
                repository(owner: $owner, name: $name) { parent { nameWithOwner } }
            }",
                    operation_name: "IssueParentRepository",
                    variables: json!({"owner": repo.owner, "name": repo.name}),
                },
            )
            .await?;
        answer
            .repository
            .and_then(|bound| bound.parent)
            .map(|parent| Repository::new(repo.host.as_str(), &parent.scope).ok_or(Error::Invalid))
            .transpose()
    }

    async fn issue_query<T: serde::de::DeserializeOwned>(
        &self,
        location: &IssueLocation,
        operation_name: &str,
        query: &str,
    ) -> Result<T, Error> {
        let result: RepositoryAnswer<T> = self
            .graphql(
                &location.repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query,
                    operation_name,
                    variables: location.variables(),
                },
            )
            .await?;
        result
            .repository
            .and_then(|repo| repo.issue)
            .ok_or(Error::NotFound)
    }

    pub(crate) async fn issue_metadata(
        &self,
        location: &IssueLocation,
    ) -> Result<IssueMetadata, Error> {
        self.issue_query(location, "IssueLinkMetadata",
            "query IssueLinkMetadata($owner: String!, $name: String!, $number: Int!) {
                repository(owner: $owner, name: $name) { issue(number: $number) { number title url } }
            }").await
    }

    pub(crate) async fn issue_detail(
        &self,
        location: &IssueLocation,
    ) -> Result<(String, IssueDetail), Error> {
        let mut repository = if location.repo.host.cloud() {
            match self.issue_detail_query(location, true).await {
                Err(Error::IssueStatusesUnavailable) => {
                    self.issue_detail_query(location, false).await?
                }
                result => result?,
            }
        } else {
            self.issue_detail_query(location, false).await?
        };
        let mut issue = repository.issue.take().ok_or(Error::NotFound)?;
        self.complete_issue_collections(location, &mut issue)
            .await?;
        issue.decode(repository.planning_statuses)
    }

    pub(crate) async fn issue_comments(
        &self,
        location: &IssueLocation,
        cursor: &str,
    ) -> Result<IssueCommentsPage, Error> {
        #[derive(Deserialize)]
        struct Comments {
            comments: Connection<RawComment>,
        }
        let mut variables = location.variables();
        variables["before"] = json!(cursor);
        let answer: RepositoryAnswer<Comments> = self.graphql(
            &location.repo.host, Priority::Interactive, &GraphQlRequest {
                operation_name: "IssueComments",
                query: reaction_document!("query IssueComments($owner: String!, $name: String!, $number: Int!, $before: String!) {
                    repository(owner: $owner, name: $name) { issue(number: $number) {
                        comments(last: 100, before: $before) {
                            pageInfo { hasPreviousPage startCursor } nodes { id author { login avatarUrl } body createdAt ...ReviewReactions }
                        }
                    } }
                }"),
                variables,
            }
        ).await?;
        let comments = answer
            .repository
            .and_then(|repo| repo.issue)
            .ok_or(Error::NotFound)?
            .comments;
        let next_cursor = comments.previous()?;
        if next_cursor.as_deref() == Some(cursor) {
            return Err(Error::Invalid);
        }
        Ok(IssueCommentsPage {
            comments: comments.nodes().map(Into::into).collect(),
            next_cursor,
        })
    }

    async fn issue_detail_query(
        &self,
        location: &IssueLocation,
        statuses: bool,
    ) -> Result<IssueRepository<RawDetail>, Error> {
        let (operation_name, planning, status) = if statuses {
            (
                "IssueDetailWithStatus",
                format!("planningStatuses(first: 50) {{ nodes {{ {STATUS_FIELDS} }} }}"),
                format!("viewerCanSetStatus status {{ {STATUS_FIELDS} }}"),
            )
        } else {
            ("IssueDetail", String::new(), String::new())
        };
        let query = format!(
            "query {operation_name}($owner: String!, $name: String!, $number: Int!) {{
            repository(owner: $owner, name: $name) {{
                {planning} issue(number: $number) {{ {ISSUE_ROW} {DETAIL_FIELDS} {status} }}
            }}
        }}{}",
            reaction_document!("")
        );
        let answer: RepositoryAnswer<RawDetail> = self
            .graphql(
                &location.repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: &query,
                    operation_name,
                    variables: location.variables(),
                },
            )
            .await?;
        answer.repository.ok_or(Error::NotFound)
    }

    async fn complete_issue_collections(
        &self,
        location: &IssueLocation,
        issue: &mut RawDetail,
    ) -> Result<(), Error> {
        let mut seen = HashSet::new();
        loop {
            let labels = next_page(&issue.row.labels)?;
            let assignees = next_page(&issue.row.assignees)?;
            let closing = next_page(&issue.closed_by_pull_requests_references)?;
            if labels.is_none() && assignees.is_none() && closing.is_none() {
                return Ok(());
            }
            if !seen.insert((labels.clone(), assignees.clone(), closing.clone())) {
                return Err(Error::Invalid);
            }
            let answer: RepositoryAnswer<IssueCollections> = self.graphql(&location.repo.host, Priority::Interactive,
                &GraphQlRequest { query: COLLECTIONS_QUERY, operation_name: "IssueCollections",
                    variables: json!({"owner": location.repo.owner, "name": location.repo.name, "number": location.number,
                        "labels": labels, "assignees": assignees, "closing": closing,
                        "withLabels": labels.is_some(), "withAssignees": assignees.is_some(), "withClosing": closing.is_some()}) }).await?;
            let page = answer
                .repository
                .and_then(|repo| repo.issue)
                .ok_or(Error::NotFound)?;
            extend_page(&mut issue.row.labels, page.labels, labels.is_some())?;
            extend_page(
                &mut issue.row.assignees,
                page.assignees,
                assignees.is_some(),
            )?;
            extend_page(
                &mut issue.closed_by_pull_requests_references,
                page.closed_by_pull_requests_references,
                closing.is_some(),
            )?;
        }
    }

    pub(crate) async fn search_issues(
        &self,
        repo: &Repository,
        state: IssueListState,
        query: Option<&str>,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<(Vec<(IssueMetadata, IssueSummary)>, Option<String>), Error> {
        let query = search_query(repo, state, query);
        let search = self.issue_search(repo, &query, limit, cursor).await?.search;
        let next = search.next()?;
        let rows = search
            .nodes()
            .map(|SearchNode::Issue(row)| {
                let meta = IssueMetadata {
                    number: row.meta.number,
                    title: row.meta.title.clone(),
                    url: row.meta.url.clone(),
                };
                (meta, row.summary())
            })
            .collect();
        Ok((rows, next))
    }

    pub(crate) async fn list_issues(
        &self,
        repo: &Repository,
        query: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<(super::listing::ListRows, Option<String>), Error> {
        let SearchAnswer { viewer, search } = self.issue_search(repo, query, limit, cursor).await?;
        let next = search.next()?;
        let items = search
            .nodes()
            .map(|SearchNode::Issue(row)| {
                let location = IssueLocation {
                    repo: repo.clone(),
                    number: row.meta.number,
                };
                let key = location.key();
                let url = format!("https://{}/{}/issues/{}", key.host, key.scope, key.key);
                let created_at = row.created_at.clone().ok_or(Error::Invalid)?;
                Ok(ForgeListItem::Issue(Box::new(ListedIssue {
                    number: location.number,
                    key,
                    url,
                    summary: row.summary(),
                    created_at,
                })))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(((items, next), viewer.map(|actor| actor.login)))
    }

    async fn issue_search(
        &self,
        repo: &Repository,
        query: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<SearchAnswer, Error> {
        let variables = json!({"q": query, "cursor": cursor, "rows": limit});
        if repo.host.cloud() {
            match self.issue_search_query(repo, &variables, true).await {
                Err(Error::IssueStatusesUnavailable) => {
                    self.issue_search_query(repo, &variables, false).await
                }
                result => result,
            }
        } else {
            self.issue_search_query(repo, &variables, false).await
        }
    }

    async fn issue_search_query(
        &self,
        repo: &Repository,
        variables: &Value,
        statuses: bool,
    ) -> Result<SearchAnswer, Error> {
        let (operation_name, status) = if statuses {
            (
                "IssueSearchWithStatus",
                format!("status {{ {STATUS_FIELDS} }}"),
            )
        } else {
            ("IssueSearch", String::new())
        };
        let query = format!(
            "query {operation_name}($q: String!, $rows: Int!, $cursor: String) {{
            viewer {{ login }}
            search(type: ISSUE, query: $q, first: $rows, after: $cursor) {{
                pageInfo {{ hasNextPage endCursor }}
                nodes {{ __typename ... on Issue {{
                    {ISSUE_ROW} {status} listCreatedAt: createdAt
                    labels(first: 20) {{ nodes {{ name color }} }}
                    assignees(first: 20) {{ nodes {{ login }} }}
                    comments {{ totalCount }}
                }} }}
            }}
        }}"
        );
        let answer: SearchAnswer = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: &query,
                    operation_name,
                    variables,
                },
            )
            .await?;
        Ok(answer)
    }

    pub(crate) async fn create_issue(
        &self,
        repo: &Repository,
        input: &CreateIssueInput,
    ) -> Result<IssueMetadata, Error> {
        let body = json!({
            "title": input.title.trim(), "body": input.body.as_deref().unwrap_or_default(),
            "labels": input.labels.as_deref().unwrap_or_default(),
            "assignees": input.assignees.as_deref().unwrap_or_default(),
        });
        let bytes = self
            .rest(
                &repo.host,
                RestRequest {
                    method: Method::POST,
                    body: Some(&body),
                    ..RestRequest::get(&["repos", &repo.owner, &repo.name, "issues"])
                },
            )
            .await?;
        let created: CreatedIssue = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        Ok(IssueMetadata {
            number: created.number,
            title: created.title,
            url: created.html_url,
        })
    }

    async fn verified_issue(&self, location: &IssueLocation) -> Result<VerifiedIssue, Error> {
        self.issue_query(location, "IssueNodeId",
            "query IssueNodeId($owner: String!, $name: String!, $number: Int!) {
                repository(owner: $owner, name: $name) { issue(number: $number) { id state stateReason } }
            }").await
    }

    pub(super) async fn issue_id(&self, location: &IssueLocation) -> Result<String, Error> {
        Ok(self.verified_issue(location).await?.id)
    }

    pub(crate) async fn comment_on_issue(
        &self,
        location: &IssueLocation,
        body: &str,
    ) -> Result<(), Error> {
        self.verified_issue(location).await?;
        let repo = &location.repo;
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::POST,
                body: Some(&json!({"body": body})),
                ..RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "issues",
                    &location.number.to_string(),
                    "comments",
                ])
            },
        )
        .await?;
        Ok(())
    }

    async fn planning_statuses(
        &self,
        location: &IssueLocation,
    ) -> Result<Vec<PlanningStatus>, Error> {
        if !location.repo.host.cloud() {
            return Ok(Vec::new());
        }
        let query = format!("query IssueStatuses($owner: String!, $name: String!, $number: Int!) {{
            repository(owner: $owner, name: $name) {{
                planningStatuses(first: 50) {{ nodes {{ {STATUS_FIELDS} }} }} issue(number: $number) {{ id }}
            }}
        }}");
        let answer: Result<RepositoryAnswer<Value>, _> = self
            .graphql(
                &location.repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: &query,
                    operation_name: "IssueStatuses",
                    variables: location.variables(),
                },
            )
            .await;
        match answer {
            Ok(value) => Ok(value
                .repository
                .and_then(|repo| repo.planning_statuses)
                .into_iter()
                .flat_map(Connection::nodes)
                .collect()),
            Err(Error::IssueStatusesUnavailable) => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn set_issue_state(
        &self,
        location: &IssueLocation,
        name: &str,
    ) -> Result<(), SetStateError> {
        let issue = self.verified_issue(location).await?;
        let statuses = self.planning_statuses(location).await?;
        let status = statuses.iter().find(|status| status.name == name);
        let repo = &location.repo;
        let wanted = if let Some(status) = status {
            if status.category.key != "duplicate" {
                let answer: StatusChange = self.graphql(&repo.host, Priority::Interactive,
                    &GraphQlRequest {
                        query: "mutation SetIssueStatus($issueId: ID!, $statusId: ID!) {
                            setIssueStatus(input: { issueId: $issueId, statusId: $statusId }) { clientMutationId }
                        }",
                        operation_name: "SetIssueStatus",
                        variables: json!({"issueId": issue.id, "statusId": status.id}),
                    }).await?;
                return answer.result.map(|_| ()).ok_or(Error::Invalid.into());
            }
            IssueState::from(status)
        } else {
            legacy_states()
                .into_iter()
                .find(|state| statuses.is_empty() && state.name == name)
                .ok_or_else(|| SetStateError::UnknownState(name.to_owned()))?
        };
        let reason = wanted.close_reason.as_deref();
        if reason.is_some()
            && issue.state == Category::Closed
            && issue.state_reason.and_then(StateReason::close_reason) != reason
        {
            return Err(SetStateError::ClosedReason);
        }
        let mut body = json!({"state": wanted.category});
        if let Some(reason) = reason {
            body["state_reason"] = json!(reason.replace('-', "_"));
        }
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::PATCH,
                body: Some(&body),
                ..RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "issues",
                    &location.number.to_string(),
                ])
            },
        )
        .await?;
        Ok(())
    }
}

impl RawDetail {
    fn decode(
        mut self,
        planning: Option<Connection<PlanningStatus>>,
    ) -> Result<(String, IssueDetail), Error> {
        let states: Vec<_> = planning
            .into_iter()
            .flat_map(Connection::nodes)
            .map(|status| IssueState::from(&status))
            .collect();
        let legacy_can_set = match self.row.state {
            Category::Open => self.viewer_can_close,
            Category::Closed => self.viewer_can_reopen,
        };
        let can_set_state = if states.is_empty() {
            legacy_can_set
        } else {
            self.viewer_can_set_status.unwrap_or(legacy_can_set)
        };
        let connection = self.row.comments.take();
        let avatars = self
            .row
            .author
            .iter()
            .chain(shown(self.row.assignees.as_ref()))
            .chain(shown(connection.as_ref()).filter_map(|comment| comment.author.as_ref()))
            .filter_map(Actor::avatar)
            .collect();
        let comments_cursor = connection
            .as_ref()
            .map(Connection::previous)
            .transpose()?
            .flatten();
        let comments_truncated = comments_cursor.is_some() || connection.is_none();
        let comment_count = connection
            .as_ref()
            .and_then(|page| page.total_count)
            .unwrap_or_default();
        let comments = connection
            .into_iter()
            .flat_map(Connection::nodes)
            .map(Into::into)
            .collect();
        let refs = self
            .closed_by_pull_requests_references
            .into_iter()
            .flat_map(Connection::nodes)
            .map(|pr| (pr, true));
        let mentions = self
            .timeline_items
            .nodes()
            .filter_map(|reference| match reference.source {
                CrossReferencedSource::PullRequest(pr) => Some((pr, false)),
                CrossReferencedSource::Issue => None,
            });
        let mut seen = HashSet::new();
        let linked_pull_requests = refs
            .chain(mentions)
            .filter(|(pr, _)| seen.insert(pr.url.to_ascii_lowercase()))
            .map(|(pr, closes_issue)| {
                let state = PullRequestState::parse(&pr.state.to_ascii_lowercase())
                    .ok_or(Error::Invalid)?;
                Ok(IssuePullRequest {
                    url: pr.url,
                    title: pr.title,
                    state,
                    closes_issue,
                })
            })
            .collect::<Result<_, Error>>()?;
        let url = self.row.meta.url.clone();
        let mut summary = self.row.summary();
        summary.comment_count = comment_count;
        Ok((
            url,
            IssueDetail {
                summary,
                states: if states.is_empty() {
                    legacy_states().into()
                } else {
                    states
                },
                can_set_state,
                created_at: self.created_at,
                closed_at: self.closed_at,
                body: self.body.unwrap_or_default(),
                comments,
                comments_truncated,
                comments_cursor,
                linked_pull_requests,
                avatars,
            },
        ))
    }
}

fn shown<T>(connection: Option<&Connection<T>>) -> impl Iterator<Item = &T> {
    connection
        .into_iter()
        .flat_map(|page| page.nodes.iter().flatten().flatten())
}

fn next_page<T>(connection: &Option<Connection<T>>) -> Result<Option<String>, Error> {
    connection.as_ref().map_or(Ok(None), Connection::next)
}

fn extend_page<T>(
    connection: &mut Option<Connection<T>>,
    page: Option<Connection<T>>,
    needed: bool,
) -> Result<(), Error> {
    if needed {
        let existing = connection.as_mut().ok_or(Error::Invalid)?;
        let page = page.ok_or(Error::Invalid)?;
        existing
            .nodes
            .get_or_insert_with(Vec::new)
            .extend(page.nodes.into_iter().flatten());
        existing.page_info = page.page_info;
    }
    Ok(())
}

fn search_query(repo: &Repository, state: IssueListState, query: Option<&str>) -> String {
    let mut words = vec![
        "is:issue".to_owned(),
        format!("repo:{}", repo.name_with_owner()),
    ];
    if state != IssueListState::All {
        words.push(format!("is:{}", state.as_str()));
    }
    words.push("sort:updated-desc".to_owned());
    words.extend(
        query
            .unwrap_or_default()
            .split_whitespace()
            .map(|word| format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))),
    );
    words.join(" ")
}
