use std::borrow::Cow;
use std::collections::BTreeSet;
use std::num::NonZeroU32;

use reqwest::Url;
use s1_protocol::pull_request::tools::{
    PullRequestCheckCounts, PullRequestCommentKind, PullRequestReadSection, ReadPullRequestComment,
    ReadPullRequestConversation, ReadPullRequestConversationComment, ReadPullRequestDiff,
    ReadPullRequestInput, ReadPullRequestResult, ReadPullRequestReviewThread,
};
use s1_protocol::pull_request::{
    GitResolvedPullRequest, GitStatusPullRequest, PullRequestActor, PullRequestCheck,
    PullRequestCheckStatus, PullRequestChecksState, PullRequestIdentity, PullRequestMergeMethod,
    PullRequestMergeability, PullRequestReviewDecision, PullRequestState, ThreadPullRequestKey,
    ThreadPullRequestSnapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Error, Forge, GitHubHost, GraphQlRequest, Priority, RestRequest};

mod actions;
pub(crate) use actions::MergeOptions;
mod activity;
mod ci;
mod listing;
mod merge_message;
mod mutations;
mod panel;
mod patches;
pub(super) use patches::Patches;
pub(super) mod review;
mod stack;
mod watch;
pub(crate) use stack::{PinnedStack, StackError, StackScope};
pub(crate) use watch::{WatchObservation, WatchRemark};

pub(crate) use mutations::{NewPullRequest, OpenPullRequest};

const BRANCH_QUERY: &str =
    "query PullRequestsByHead($owner: String!, $name: String!, $head: String!) {
  repository(owner: $owner, name: $name) {
    pullRequests(first: 20, headRefName: $head, orderBy: {field: UPDATED_AT, direction: DESC}) {
      pageInfo { hasNextPage }
      nodes { number title url state isDraft isCrossRepository baseRefName headRefName headRefOid updatedAt mergedAt }
    }
  }
}";
const CORE_QUERY: &str = reaction_document!("query PullRequestCore($owner: String!, $name: String!, $number: Int!,
    $headRef: String!, $threads: Boolean!, $comments: Boolean!,
    $reviews: Boolean!, $afterThreads: String, $afterComments: String, $afterReviews: String) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerPermission autoMergeAllowed
    defaultBranchRef { name }
    pullRequest(number: $number) {
      id number title url body state isDraft baseRefName headRefName headRefOid updatedAt closedAt mergedAt
      viewerCanUpdate viewerDidAuthor maintainerCanModify
      headRepository { id viewerPermission defaultBranchRef { name } }
      headRef { target { oid } }
      totalCommentsCount labels(first:100) { nodes {name color} }
      reviewRequests(first:100) {nodes {requestedReviewer {... on User {login} ... on Team {combinedSlug} ... on Bot {login}}}}
      ...ReviewReactions @include(if:$comments)
      isCrossRepository headRepositoryOwner { login }
      author { login avatarUrl ... on User { name } }
      additions deletions changedFiles mergeable mergeStateStatus isInMergeQueue isMergeQueueEnabled viewerCanUpdateBranch reviewDecision autoMergeRequest { mergeMethod }
      baseRef { compare(headRef: $headRef) { behindBy } }
      reviewThreads(first: 100, after: $afterThreads) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id path line diffSide isResolved isOutdated
          comments(first: 20) @include(if: $threads) {
            pageInfo { hasNextPage endCursor }
            nodes { id body createdAt lastEditedAt author { login avatarUrl } ...ReviewReactions }
          }
        }
      }
      comments(first: 100, after: $afterComments) @include(if: $comments) {
        pageInfo { hasNextPage endCursor }
        nodes { id body createdAt lastEditedAt author { login avatarUrl } ...ReviewReactions }
      }
      reviews(first: 100, after: $afterReviews) @include(if: $reviews) {
        pageInfo { hasNextPage endCursor }
        nodes { id body submittedAt lastEditedAt state author { login avatarUrl } commit {oid} ...ReviewReactions }
      }
      commits(last: 1) {
        totalCount
        nodes { commit { oid statusCheckRollup { contexts(first: 100) {
          pageInfo { hasNextPage endCursor }
          nodes { __typename
            ... on CheckRun { id name status conclusion startedAt completedAt detailsUrl isRequired(pullRequestNumber: $number) }
            ... on StatusContext { id context state targetUrl description isRequired(pullRequestNumber: $number) }
          }
        } } } }
      }
    }
  }
}");

#[derive(Clone)]
pub(crate) struct Repository {
    pub host: GitHubHost,
    pub owner: String,
    pub name: String,
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !matches!(value, "." | "..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

impl Repository {
    pub fn new(host: &str, repository: &str) -> Option<Self> {
        let host = GitHubHost::parse(host).ok()?;
        let (owner, name) = repository.split_once('/')?;
        let name = name.strip_suffix(".git").unwrap_or(name);
        (valid_segment(owner) && valid_segment(name)).then(|| Self {
            host,
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    pub fn from_remote(remote: &str) -> Option<Self> {
        let repo = if remote.contains("://") {
            let url = Url::parse(remote).ok()?;
            if !matches!(url.scheme(), "https" | "http" | "ssh" | "git") {
                return None;
            }
            Self::new(url.host_str()?, url.path().trim_matches('/'))?
        } else {
            let (host, path) = remote.split_once(':')?;
            let (_, host) = host.rsplit_once('@')?;
            Self::new(host, path.trim_matches('/'))?
        };
        recognizes_github(&repo.host).then_some(repo)
    }

    pub fn name_with_owner(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    pub fn identity(&self, number: NonZeroU32) -> PullRequestIdentity {
        let host = self.host.as_str().to_owned();
        let repository = self.name_with_owner();
        let url = format!("https://{host}/{repository}/pull/{number}");
        PullRequestIdentity {
            key: ThreadPullRequestKey {
                host,
                repository,
                number,
            },
            url,
        }
    }
}

fn recognizes_github(host: &GitHubHost) -> bool {
    host.cloud() || host.as_str().split('.').any(|label| label == "github")
}

pub(crate) fn parse_identity(value: &str) -> Option<PullRequestIdentity> {
    let (repo, number) = pull_page(value)?;
    recognizes_github(&repo.host).then(|| repo.identity(number))
}

pub(crate) fn identity_on_any_host(value: &str) -> Option<PullRequestIdentity> {
    let (repo, number) = pull_page(value)?;
    Some(repo.identity(number))
}

fn pull_page(value: &str) -> Option<(Repository, NonZeroU32)> {
    let url = Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut segments = url.path_segments()?;
    let owner = segments.next()?;
    let name = segments.next()?;
    if segments.next()? != "pull" {
        return None;
    }
    let number = segments.next()?.parse().ok()?;
    let host = url.host_str()?;
    let repo = Repository::new(
        host.strip_prefix("www.").unwrap_or(host),
        &format!("{owner}/{name}"),
    )?;
    Some((repo, number))
}

pub(crate) fn custom_identity(
    url: &str,
    repository: &Repository,
    number: NonZeroU32,
) -> Option<PullRequestIdentity> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.host_str()? != repository.host.as_str()
    {
        return None;
    }
    let mut identity = repository.identity(number);
    identity.url = parsed.into();
    Some(identity)
}

pub(crate) fn same_key(a: &ThreadPullRequestKey, b: &ThreadPullRequestKey) -> bool {
    a.matches(b)
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum State {
    Open,
    Closed,
    Merged,
}

impl From<State> for PullRequestState {
    fn from(state: State) -> Self {
        match state {
            State::Open => Self::Open,
            State::Closed => Self::Closed,
            State::Merged => Self::Merged,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: Option<String>,
    number: NonZeroU32,
    title: String,
    url: String,
    state: State,
    is_draft: bool,
    viewer_can_update: Option<bool>,
    viewer_did_author: Option<bool>,
    is_cross_repository: Option<bool>,
    head_repository_owner: Option<Actor>,
    head_repository: Option<review::HeadRepository>,
    head_ref: Option<review::HeadRef>,
    maintainer_can_modify: Option<bool>,
    #[serde(rename = "labels")]
    review_labels: Option<Nodes<super::review::Label>>,
    total_comments_count: Option<u32>,
    #[serde(rename = "reviewRequests")]
    requests: Option<Nodes<review::Requested>>,
    #[serde(default, deserialize_with = "super::review::reactions::decode")]
    reaction_groups: Vec<s1_protocol::review::ForgeReaction>,
    base_ref_name: String,
    head_ref_name: String,
    updated_at: Option<String>,
    body: Option<String>,
    author: Option<Actor>,
    head_ref_oid: Option<String>,
    mergeable: Option<String>,
    merge_state_status: Option<String>,
    is_in_merge_queue: Option<bool>,
    is_merge_queue_enabled: Option<bool>,
    viewer_can_update_branch: Option<bool>,
    review_decision: Option<String>,
    additions: Option<u32>,
    deletions: Option<u32>,
    changed_files: Option<u32>,
    closed_at: Option<String>,
    merged_at: Option<String>,
    auto_merge_request: Option<serde_json::Value>,
    base_ref: Option<BaseRef>,
    commits: Option<Nodes<Commit>>,
    comments: Option<Nodes<Comment>>,
    reviews: Option<Nodes<Comment>>,
    review_threads: Option<Nodes<ReviewThread>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Nodes<T> {
    nodes: Vec<T>,
    total_count: Option<u32>,
    page_info: Option<Page>,
}

impl<T> Nodes<T> {
    fn has_more(&self) -> bool {
        self.page_info
            .as_ref()
            .is_some_and(|page| page.has_next_page)
    }

    fn cursor(&self) -> Option<String> {
        self.page_info
            .as_ref()
            .filter(|page| page.has_next_page)?
            .end_cursor
            .clone()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
struct BranchAnswer {
    repository: Option<BranchRepo>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BranchRepo {
    pull_requests: Nodes<Node>,
}

#[derive(Deserialize)]
struct DetailAnswer {
    repository: Option<DetailRepo>,
    viewer: Option<Actor>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetailRepo {
    pull_request: Option<Node>,
    merge_commit_allowed: Option<bool>,
    squash_merge_allowed: Option<bool>,
    rebase_merge_allowed: Option<bool>,
    viewer_permission: Option<String>,
    auto_merge_allowed: Option<bool>,
    default_branch_ref: Option<DefaultRef>,
}

#[derive(Deserialize)]
struct DefaultRef {
    name: String,
}

impl DetailRepo {
    fn merge_methods(&self) -> Vec<PullRequestMergeMethod> {
        if !review::can_write(self.viewer_permission.as_deref()) {
            return Vec::new();
        }
        [
            (self.merge_commit_allowed, PullRequestMergeMethod::Merge),
            (self.squash_merge_allowed, PullRequestMergeMethod::Squash),
            (self.rebase_merge_allowed, PullRequestMergeMethod::Rebase),
        ]
        .into_iter()
        .filter_map(|(allowed, method)| (allowed == Some(true)).then_some(method))
        .collect()
    }
}

#[derive(Deserialize, Serialize)]
struct ActivityCursor {
    threads: Option<String>,
    comments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reviews: Option<String>,
}

impl ActivityCursor {
    fn encode(self) -> Result<Option<String>, Error> {
        (self.threads.is_some() || self.comments.is_some() || self.reviews.is_some())
            .then(|| serde_json::to_string(&self).map(|json| format!("conversation:{json}")))
            .transpose()
            .map_err(|_| Error::Invalid)
    }

    fn read(cursor: Option<&str>) -> Result<Option<Self>, Error> {
        match cursor {
            None => Ok(None),
            Some(value) if value.starts_with("diff:") => Ok(None),
            Some(value) => {
                let payload = value.strip_prefix("conversation:").ok_or(Error::Invalid)?;
                serde_json::from_str(payload)
                    .map(Some)
                    .map_err(|_| Error::Invalid)
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Actor {
    login: String,
    name: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct BaseRef {
    compare: Option<Comparison>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comparison {
    behind_by: u32,
}

#[derive(Deserialize)]
struct Commit {
    commit: CommitChecks,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitChecks {
    oid: Option<String>,
    status_check_rollup: Option<Rollup>,
}
#[derive(Deserialize)]
struct Rollup {
    contexts: Nodes<Check>,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum CheckState {
    Success,
    #[serde(
        alias = "ERROR",
        alias = "TIMED_OUT",
        alias = "STARTUP_FAILURE",
        alias = "STALE"
    )]
    Failure,
    ActionRequired,
    Skipped,
    Neutral,
    Cancelled,
    Expected,
    #[serde(
        alias = "IN_PROGRESS",
        alias = "QUEUED",
        alias = "REQUESTED",
        alias = "WAITING",
        alias = "COMPLETED"
    )]
    Pending,
}

impl From<CheckState> for PullRequestCheckStatus {
    fn from(state: CheckState) -> Self {
        match state {
            CheckState::Success => Self::Success,
            CheckState::Failure => Self::Failure,
            CheckState::ActionRequired => Self::ActionRequired,
            CheckState::Skipped => Self::Skipped,
            CheckState::Neutral => Self::Neutral,
            CheckState::Cancelled => Self::Cancelled,
            CheckState::Expected | CheckState::Pending => Self::Pending,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Check {
    CheckRun {
        id: Option<String>,
        name: String,
        status: CheckState,
        conclusion: Option<CheckState>,
        started_at: Option<String>,
        completed_at: Option<String>,
        details_url: Option<String>,
        is_required: Option<bool>,
    },
    StatusContext {
        id: Option<String>,
        context: String,
        state: CheckState,
        target_url: Option<String>,
        description: Option<String>,
        is_required: Option<bool>,
    },
}

fn placeholder(state: &CheckState) -> Option<bool> {
    matches!(state, CheckState::Expected).then_some(true)
}

impl From<Check> for PullRequestCheck {
    fn from(value: Check) -> Self {
        match value {
            Check::CheckRun {
                id,
                name,
                status,
                conclusion,
                started_at,
                completed_at,
                details_url,
                is_required,
            } => {
                let state = conclusion.unwrap_or(status);
                Self {
                    name,
                    placeholder: placeholder(&state),
                    status: state.into(),
                    description: None,
                    url: details_url,
                    required: is_required,
                    run_id: id,
                    started_at,
                    completed_at,
                }
            }
            Check::StatusContext {
                id,
                context,
                state,
                target_url,
                description,
                is_required,
            } => Self {
                name: context,
                placeholder: placeholder(&state),
                status: state.into(),
                description,
                url: target_url,
                required: is_required,
                run_id: id,
                started_at: None,
                completed_at: None,
            },
        }
    }
}

fn untimed(checks: &[PullRequestCheck]) -> Vec<PullRequestCheck> {
    checks
        .iter()
        .map(|check| PullRequestCheck {
            started_at: None,
            completed_at: None,
            ..check.clone()
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    #[serde(default, deserialize_with = "super::review::reactions::decode")]
    reaction_groups: Vec<s1_protocol::review::ForgeReaction>,
    commit: Option<review::Oid>,
    id: String,
    body: String,
    author: Option<Actor>,
    created_at: Option<String>,
    submitted_at: Option<String>,
    last_edited_at: Option<String>,
    state: Option<String>,
}

impl Comment {
    fn read(self) -> ReadPullRequestComment {
        ReadPullRequestComment {
            author: self.author.map(|actor| actor.login),
            body: self.body,
            created_at: self.created_at.or(self.submitted_at).unwrap_or_default(),
            edited_at: self.last_edited_at,
        }
    }

    fn conversation(self, kind: PullRequestCommentKind) -> ReadPullRequestConversationComment {
        let id = self.id.clone();
        let review_state = self.state.clone();
        ReadPullRequestConversationComment {
            comment: self.read(),
            id,
            kind,
            path: None,
            review_state,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThread {
    diff_side: Option<String>,
    id: String,
    path: String,
    line: Option<NonZeroU32>,
    is_resolved: bool,
    is_outdated: bool,
    comments: Option<Nodes<Comment>>,
}

impl From<ReviewThread> for ReadPullRequestReviewThread {
    fn from(value: ReviewThread) -> Self {
        let more_comments = value.comments.as_ref().is_some_and(Nodes::has_more);
        let comments = value
            .comments
            .into_iter()
            .flat_map(|items| items.nodes)
            .map(Comment::read)
            .collect();
        Self {
            id: value.id,
            path: value.path,
            line: value.line,
            is_resolved: value.is_resolved,
            is_outdated: value.is_outdated,
            comments,
            more_comments,
        }
    }
}

pub(crate) struct PullRequest {
    pub status: GitStatusPullRequest,
    pub snapshot: ThreadPullRequestSnapshot,
    node: Node,
    merge_methods: Vec<PullRequestMergeMethod>,
    viewer: Option<String>,
    default_branch: Option<String>,
    can_write: bool,
    can_triage: bool,
    auto_merge_allowed: bool,
}

pub(crate) struct CheckoutPullRequest {
    pub(crate) pull_request: GitResolvedPullRequest,
    pub(crate) head_sha: String,
    pub(crate) fork: bool,
    pub(crate) fork_owner: Option<String>,
    pub(crate) default_branch: Option<String>,
}

impl PullRequest {
    pub(crate) fn checkout(self) -> Result<CheckoutPullRequest, Error> {
        Ok(CheckoutPullRequest {
            head_sha: self.node.head_ref_oid.ok_or(Error::Invalid)?,
            fork: self.node.is_cross_repository.unwrap_or(false),
            fork_owner: self.node.head_repository_owner.map(|owner| owner.login),
            default_branch: self.default_branch,
            pull_request: GitResolvedPullRequest {
                number: self.status.number,
                title: self.status.title,
                url: self.status.url,
                base_branch: self.status.base_ref,
                head_branch: self.status.head_ref,
                state: self.status.state,
            },
        })
    }

    pub(crate) fn linked_snapshot(mut self) -> ThreadPullRequestSnapshot {
        let (checks, incomplete) = self.node.checks();
        panel::summarize_checks(&mut self.snapshot, &checks, incomplete);
        self.snapshot
    }

    fn can_mark_ready(&self) -> bool {
        self.status.state == PullRequestState::Open
            && self.snapshot.is_draft
            && (self.node.viewer_can_update == Some(true)
                || self.node.viewer_did_author == Some(true))
    }
}

fn read_status(node: &Node) -> PullRequestState {
    match node.state {
        State::Open => PullRequestState::Open,
        State::Closed => PullRequestState::Closed,
        State::Merged => PullRequestState::Merged,
    }
}

impl Node {
    fn check_contexts(&mut self) -> Option<Nodes<Check>> {
        self.commits
            .take()
            .and_then(|commits| commits.nodes.into_iter().last())
            .and_then(|last| last.commit.status_check_rollup)
            .map(|rollup| rollup.contexts)
    }

    fn checks(&mut self) -> (Vec<PullRequestCheck>, bool) {
        let contexts = self.check_contexts();
        let truncated = contexts.as_ref().is_some_and(Nodes::has_more);
        let runs = contexts
            .into_iter()
            .flat_map(|items| items.nodes)
            .map(Into::into)
            .collect();
        (runs, truncated)
    }

    fn mergeability(&self) -> Option<PullRequestMergeability> {
        match self.mergeable.as_deref() {
            Some("MERGEABLE") => Some(PullRequestMergeability::Mergeable),
            Some("CONFLICTING") => Some(PullRequestMergeability::Conflicting),
            Some("UNKNOWN") => Some(PullRequestMergeability::Unknown),
            _ => None,
        }
    }

    fn status(&self, repo: &Repository) -> GitStatusPullRequest {
        GitStatusPullRequest {
            number: self.number,
            title: self.title.clone(),
            url: parse_identity(&self.url)
                .filter(|url| same_key(&url.key, &repo.identity(self.number).key))
                .map_or_else(|| repo.identity(self.number).url, |url| url.url),
            base_ref: self.base_ref_name.clone(),
            head_ref: self.head_ref_name.clone(),
            head_sha: self.head_ref_oid.clone(),
            state: read_status(self),
            is_draft: Some(self.is_draft),
            merged_at: self.merged_at.clone(),
            updated_at: self.updated_at.clone(),
        }
    }

    fn detail(
        self,
        repo: &Repository,
        observed_at: String,
        merge_methods: Vec<PullRequestMergeMethod>,
    ) -> PullRequest {
        let status = self.status(repo);
        let snapshot = ThreadPullRequestSnapshot {
            state: status.state,
            title: self.title.clone(),
            head_branch: self.head_ref_name.clone(),
            head_sha: self.head_ref_oid.clone(),
            base_branch: self.base_ref_name.clone(),
            is_draft: self.is_draft,
            updated_at: self.updated_at.clone(),
            synced_at: observed_at,
            author: self.author.as_ref().map(|actor| PullRequestActor {
                is_bot: None,
                login: actor.login.clone(),
                name: actor.name.clone(),
                avatar_url: actor.avatar_url.clone(),
            }),
            closed_at: self.closed_at.clone(),
            merged_at: self.merged_at.clone(),
            additions: self.additions,
            deletions: self.deletions,
            changed_files: self.changed_files,
            comment_count: self.total_comments_count,
            review_decision: match self.review_decision.as_deref() {
                Some("APPROVED") => Some(PullRequestReviewDecision::Approved),
                Some("CHANGES_REQUESTED") => Some(PullRequestReviewDecision::ChangesRequested),
                Some("REVIEW_REQUIRED") => Some(PullRequestReviewDecision::ReviewRequired),
                _ => None,
            },
            checks_state: None::<PullRequestChecksState>,
            check_statuses: None,
            mergeability: self.mergeability(),
            rebase_required: None,
        };
        PullRequest {
            status,
            snapshot,
            node: self,
            merge_methods,
            viewer: None,
            default_branch: None,
            can_write: false,
            can_triage: false,
            auto_merge_allowed: false,
        }
    }
}

pub(crate) use s1_protocol::model::format_timestamp as timestamp;

impl Forge {
    pub(crate) async fn branch_pull_request(
        &self,
        repo: &Repository,
        branch: &str,
    ) -> Result<Option<GitStatusPullRequest>, Error> {
        let answer: BranchAnswer = self
            .graphql(
                &repo.host,
                Priority::Background,
                &GraphQlRequest {
                    query: BRANCH_QUERY,
                    operation_name: "PullRequestsByHead",
                    variables: json!({"owner": repo.owner, "name": repo.name, "head": branch}),
                },
            )
            .await?;
        let pulls = answer.repository.ok_or(Error::NotFound)?.pull_requests;
        let incomplete = pulls.has_more()
            || pulls
                .nodes
                .iter()
                .any(|node| node.head_ref_name == branch && node.is_cross_repository.is_none());
        let mut nodes = pulls
            .nodes
            .into_iter()
            .filter(|node| node.head_ref_name == branch && node.is_cross_repository == Some(false));
        let first = nodes.next();
        let selected = match first {
            Some(node) if matches!(node.state, State::Open) => Some(node),
            node => nodes
                .find(|node| matches!(node.state, State::Open))
                .or(node),
        };
        if incomplete
            && !selected
                .as_ref()
                .is_some_and(|node| matches!(node.state, State::Open))
        {
            return Err(Error::Invalid);
        }
        Ok(selected.map(|node| node.status(repo)))
    }

    pub(crate) async fn pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        input: &ReadPullRequestInput,
    ) -> Result<PullRequest, Error> {
        self.pull_request_at(repo, number, input, Priority::Interactive)
            .await
    }

    pub(crate) async fn pull_request_at(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        input: &ReadPullRequestInput,
        priority: Priority,
    ) -> Result<PullRequest, Error> {
        let cursor = ActivityCursor::read(input.cursor.as_deref())?;
        let sections = input.include.as_deref().unwrap_or_default();
        let threads = sections.contains(&PullRequestReadSection::Threads)
            && cursor
                .as_ref()
                .is_none_or(|cursor| cursor.threads.is_some());
        let comments = sections.contains(&PullRequestReadSection::Comments)
            && cursor
                .as_ref()
                .is_none_or(|cursor| cursor.comments.is_some());
        let reviews = sections.contains(&PullRequestReadSection::Comments)
            && cursor
                .as_ref()
                .is_none_or(|cursor| cursor.reviews.is_some());
        let query = if repo.host.cloud() {
            Cow::Borrowed(CORE_QUERY)
        } else {
            Cow::Owned(
                CORE_QUERY
                    .replace("isRequired(pullRequestNumber: $number)", "")
                    .replace(
                        "isInMergeQueue isMergeQueueEnabled viewerCanUpdateBranch",
                        "",
                    ),
            )
        };
        let answer: DetailAnswer = self.graphql(&repo.host, priority, &GraphQlRequest {
            query: &query, operation_name: "PullRequestCore",
            variables: json!({
                "owner": repo.owner, "name": repo.name, "number": number,
                "headRef": format!("refs/pull/{number}/head"),
                "threads": threads, "comments": comments, "reviews": reviews,
                "afterThreads": cursor.as_ref().and_then(|cursor| cursor.threads.as_deref()),
                "afterComments": cursor.as_ref().and_then(|cursor| cursor.comments.as_deref()),
                "afterReviews": cursor.as_ref().and_then(|cursor| cursor.reviews.as_deref()),
            }),
        }).await?;
        let repository = answer.repository.ok_or(Error::NotFound)?;
        let merge_methods = repository.merge_methods();
        let node = repository
            .pull_request
            .filter(|node| node.number == number)
            .ok_or(Error::NotFound)?;
        let mut pull = node.detail(repo, timestamp(self.clock.now_ms()), merge_methods);
        pull.can_write = review::can_write(repository.viewer_permission.as_deref());
        pull.can_triage =
            pull.can_write || repository.viewer_permission.as_deref() == Some("TRIAGE");
        pull.auto_merge_allowed = repository.auto_merge_allowed == Some(true);
        pull.viewer = answer.viewer.map(|viewer| viewer.login);
        pull.default_branch = repository
            .default_branch_ref
            .map(|reference| reference.name);
        Ok(pull)
    }

    pub(crate) async fn read_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        input: &ReadPullRequestInput,
    ) -> Result<ReadPullRequestResult, Error> {
        let sections: BTreeSet<_> = input
            .include
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|section| section.as_str())
            .collect();
        let mut detail = self.pull_request(repo, number, input).await?;
        let diff = if sections.contains("diff") {
            Some(
                self.pull_request_diff(repo, number, input.cursor.as_deref(), DiffFor::Tool)
                    .await?,
            )
        } else {
            None
        };
        let body = sections
            .contains("body")
            .then(|| detail.node.body.take().unwrap_or_default());
        let unresolved_threads = detail.unresolved_threads().unwrap_or_default();
        let unresolved_threads_truncated = detail
            .node
            .review_threads
            .as_ref()
            .is_some_and(Nodes::has_more);
        let (runs, incomplete) = detail.node.checks();
        let checks = check_counts(&runs, incomplete);
        let conversation = conversation(
            &mut detail.node,
            &sections,
            input.include_resolved.unwrap_or(false),
            ActivityCursor::read(input.cursor.as_deref())?.as_ref(),
        )?;
        Ok(ReadPullRequestResult {
            identity: repo.identity(number),
            title: detail.status.title,
            state: detail.status.state,
            is_draft: detail.snapshot.is_draft,
            visibility: None,
            author: detail.node.author.map(|author| author.login),
            head_branch: detail.status.head_ref,
            base_branch: detail.status.base_ref,
            head_sha: detail.node.head_ref_oid,
            mergeability: detail
                .snapshot
                .mergeability
                .unwrap_or(PullRequestMergeability::Unknown),
            behind_by: detail
                .node
                .base_ref
                .and_then(|base| base.compare)
                .map(|compare| compare.behind_by),
            auto_merge_enabled: Some(detail.node.auto_merge_request.is_some()),
            checks,
            unresolved_threads,
            unresolved_threads_truncated: unresolved_threads_truncated.then_some(true),
            body,
            check_runs: sections.contains("checks").then(|| untimed(&runs)),
            conversation,
            diff,
        })
    }

    async fn pull_request_diff(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        cursor: Option<&str>,
        reader: DiffFor,
    ) -> Result<ReadPullRequestDiff, Error> {
        let page = DiffCursor::read(cursor)?;
        if let Some(page) = &page
            && let Some(patch) = self.patches.get(repo, number, &page.tag)
        {
            return diff_page(&patch, &page.tag, page.start, reader);
        }
        let bytes = self
            .rest_with_accept(
                &repo.host,
                RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "pulls",
                    &number.to_string(),
                ]),
                "application/vnd.github.diff",
            )
            .await?;
        let patch: std::sync::Arc<str> =
            String::from_utf8(bytes).map_err(|_| Error::Invalid)?.into();
        let tag = patches::tag(&patch);
        if page.as_ref().is_some_and(|page| page.tag != tag) {
            return Err(Error::Invalid);
        }
        self.patches.put(repo, number, &tag, patch.clone());
        diff_page(&patch, &tag, page.map_or(0, |page| page.start), reader)
    }
}

enum DiffFor {
    Tool,
    Panel,
}

fn panel_patch_bytes(patch: &str) -> usize {
    let mut room = super::MAX_RESPONSE;
    if patch.len() <= room / 6 {
        return patch.len();
    }
    for (at, byte) in patch.bytes().enumerate() {
        let size = match byte {
            b'\n' | b'\r' | b'\t' | b'"' | b'\\' => 2,
            0..=31 => 6,
            _ => 1,
        };
        if size > room {
            return patch.floor_char_boundary(at);
        }
        room -= size;
    }
    patch.len()
}

struct DiffCursor {
    start: usize,
    tag: String,
}

impl DiffCursor {
    fn read(cursor: Option<&str>) -> Result<Option<Self>, Error> {
        let Some(cursor) = cursor else {
            return Ok(None);
        };
        let (start, tag) = cursor
            .strip_prefix("diff:")
            .and_then(|rest| rest.split_once(':'))
            .ok_or(Error::Invalid)?;
        let start = start.parse::<usize>().map_err(|_| Error::Invalid)?;
        if tag.is_empty() || !tag.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(Error::Invalid);
        }
        Ok(Some(Self {
            start,
            tag: tag.to_owned(),
        }))
    }
}

fn diff_page(
    patch: &str,
    tag: &str,
    start: usize,
    reader: DiffFor,
) -> Result<ReadPullRequestDiff, Error> {
    if !patch.is_char_boundary(start) {
        return Err(Error::Invalid);
    }
    let end = match reader {
        DiffFor::Tool => patch.floor_char_boundary((start + 32_000).min(patch.len())),
        DiffFor::Panel => start + panel_patch_bytes(&patch[start..]),
    };
    let truncated = end < patch.len();
    Ok(ReadPullRequestDiff {
        patch: patch[start..end].to_owned(),
        truncated,
        next_cursor: truncated.then(|| format!("diff:{end}:{tag}")),
    })
}

fn check_counts(checks: &[PullRequestCheck], incomplete: bool) -> PullRequestCheckCounts {
    let mut counts = PullRequestCheckCounts {
        passed: 0,
        pending: 0,
        failed: Vec::new(),
        incomplete: incomplete.then_some(true),
    };
    for check in checks {
        match check.status {
            PullRequestCheckStatus::Success
            | PullRequestCheckStatus::Skipped
            | PullRequestCheckStatus::Neutral => counts.passed += 1,
            PullRequestCheckStatus::Pending | PullRequestCheckStatus::ActionRequired => {
                counts.pending += 1
            }
            PullRequestCheckStatus::Failure | PullRequestCheckStatus::Cancelled => {
                counts.failed.push(check.name.clone())
            }
        }
    }
    counts
}

fn conversation(
    node: &mut Node,
    sections: &BTreeSet<&str>,
    include_resolved: bool,
    cursor: Option<&ActivityCursor>,
) -> Result<Option<ReadPullRequestConversation>, Error> {
    if !sections.contains("threads") && !sections.contains("comments") {
        return Ok(None);
    }
    let threads = (sections.contains("threads")
        && cursor.is_none_or(|cursor| cursor.threads.is_some()))
    .then(|| node.review_threads.take())
    .flatten();
    let comments = (sections.contains("comments")
        && cursor.is_none_or(|cursor| cursor.comments.is_some()))
    .then(|| node.comments.take())
    .flatten();
    let next = ActivityCursor {
        threads: threads.as_ref().and_then(Nodes::cursor),
        comments: comments.as_ref().and_then(Nodes::cursor),
        reviews: sections
            .contains("comments")
            .then(|| node.reviews.as_ref().and_then(Nodes::cursor))
            .flatten(),
    };
    let next_cursor = next.encode()?;
    let review_threads = sections.contains("threads").then(|| {
        threads
            .into_iter()
            .flat_map(|page| page.nodes)
            .filter(|thread| include_resolved || !thread.is_resolved)
            .map(Into::into)
            .collect()
    });
    let comments = sections.contains("comments").then(|| {
        comments
            .into_iter()
            .flat_map(|page| page.nodes)
            .map(|comment| comment.conversation(PullRequestCommentKind::IssueComment))
            .chain(
                node.reviews
                    .take()
                    .into_iter()
                    .flat_map(|page| page.nodes)
                    .map(|review| review.conversation(PullRequestCommentKind::Review)),
            )
            .collect()
    });
    Ok(Some(ReadPullRequestConversation {
        review_threads,
        comments,
        truncated: next_cursor.is_some(),
        next_cursor,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_patch_pages_fit_the_panel_and_resume_on_a_character_boundary() {
        let text = format!("x{}🦀end", "\n".repeat(super::super::MAX_RESPONSE / 2 - 1));
        let tag = patches::tag(&text);
        let page = diff_page(&text, &tag, 0, DiffFor::Panel).unwrap();
        assert!(page.truncated);
        assert!(serde_json::to_vec(&page.patch).unwrap().len() <= super::super::MAX_RESPONSE + 2);
        let next = DiffCursor::read(page.next_cursor.as_deref())
            .unwrap()
            .unwrap();
        assert_eq!(next.tag, tag);
        let tail = diff_page(&text, &next.tag, next.start, DiffFor::Panel).unwrap();
        assert_eq!(tail.patch, "🦀end");
        assert!(!tail.truncated);
    }

    #[test]
    fn a_pull_request_has_one_address_however_its_link_is_written() {
        for host in ["github.com", "acme.ghe.com", "git.acme.example"] {
            let own = format!("https://{host}/s1-test/demo/pull/31");
            for link in [
                own.clone(),
                format!(" http://www.{host}/s1-test/demo/pull/31/files?w=1#diff-1 "),
                format!("https://{}/s1-test/demo.git/pull/31/", host.to_uppercase()),
            ] {
                let pull = identity_on_any_host(&link).map(|pull| pull.url);
                assert_eq!(pull.as_ref(), Some(&own), "{link}");
                let listed = parse_identity(&link).is_some();
                assert_eq!(listed, host != "git.acme.example", "{link}");
            }
            for page in ["issues/31", "pull/new", "pulls"] {
                let page = format!("https://{host}/s1-test/demo/{page}");
                assert!(identity_on_any_host(&page).is_none(), "{page}");
            }
        }
    }

    #[test]
    fn diff_cursors_carry_the_patch_they_page() {
        assert!(DiffCursor::read(None).unwrap().is_none());
        for cursor in [
            "diff:10",
            "diff:10:",
            "diff:x:ab",
            "diff:10:zz",
            "page:10:ab",
        ] {
            assert!(DiffCursor::read(Some(cursor)).is_err(), "{cursor}");
        }
        let cursor = DiffCursor::read(Some("diff:10:0a1b")).unwrap().unwrap();
        assert_eq!((cursor.start, cursor.tag.as_str()), (10, "0a1b"));
    }
}
