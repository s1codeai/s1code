use nsh_core::prelude::*;
use s1_client_core::links::LinkChange;
use s1_protocol::issue::{
    IssueComment, IssueCommentsRequest, IssueCommentsTarget, IssueDetail, IssuePullRequest,
    IssueState, LinkThreadIssueParams, SetThreadIssueStateParams, ThreadIssueKey, ThreadIssueLink,
    ThreadIssueRef,
};
use s1_protocol::ops::{
    Empty, IssueCommentsGet, ThreadIssueGet, ThreadIssueSetState, ThreadLinkIssue,
    ThreadUnlinkIssue,
};
use s1_protocol::source_control::SourceControlProviderKind;

use crate::actions::change_link;
use crate::bridge::{Bridge, view_from};
use crate::codes::{FailureCode, IssueLinkSource, IssueStateCategory};
use crate::rpc;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueKeyView {
    pub host: String,
    pub scope: String,
    pub key: String,
}

impl IssueKeyView {
    fn target(self, thread_id: String) -> ThreadIssueRef {
        ThreadIssueRef {
            thread_id: s1_protocol::ThreadId::from_raw(thread_id),
            key: ThreadIssueKey {
                tracker: SourceControlProviderKind::GitHub,
                host: self.host,
                scope: self.scope,
                key: self.key,
            },
        }
    }
}

view_from!(ThreadIssueKey => IssueKeyView { host, scope, key });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadIssueView {
    pub key: IssueKeyView,
    pub source: IssueLinkSource,
    pub url: String,
    pub display_key: String,
    pub title: String,
}

view_from!(ThreadIssueLink => ThreadIssueView { key, source, url, display_key, title });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueStateView {
    pub category: IssueStateCategory,
    pub name: String,
}

view_from!(IssueState => IssueStateView { category, name });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueCommentView {
    pub reactions: Vec<crate::review::ForgeReactionView>,
    pub created_at: String,
    pub id: String,
    pub author: Option<String>,
    pub body: String,
}

view_from!(IssueComment => IssueCommentView { id, author, body, created_at,reactions });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssuePullRequestView {
    pub url: String,
    pub title: String,
    pub state: crate::codes::PullRequestState,
    pub closes_issue: bool,
}

view_from!(IssuePullRequest => IssuePullRequestView { url, title, state, closes_issue });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueDetailView {
    pub title: String,
    pub state: IssueStateView,
    pub states: Vec<IssueStateView>,
    pub can_set_state: bool,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub label_colors: Vec<crate::review::LabelColorView>,
    pub updated_at: String,
    pub assignees: Vec<String>,
    pub body: String,
    pub comments: Vec<IssueCommentView>,
    pub comments_truncated: bool,
    pub comment_count: u32,
    pub comments_cursor: Option<String>,
    pub linked_pull_requests: Vec<IssuePullRequestView>,
    pub created_at: String,
    pub avatars: Vec<crate::review::AvatarView>,
}

impl From<IssueDetail> for IssueDetailView {
    fn from(detail: IssueDetail) -> Self {
        Self {
            title: detail.summary.title,
            state: detail.summary.state.into(),
            states: detail.states.bridge(),
            can_set_state: detail.can_set_state,
            author: detail.summary.author,
            labels: detail.summary.labels,
            label_colors: detail.summary.label_colors.bridge(),
            updated_at: detail.summary.updated_at,
            assignees: detail.summary.assignees,
            body: detail.body,
            comments: detail.comments.bridge(),
            comments_truncated: detail.comments_truncated,
            comment_count: detail.summary.comment_count,
            comments_cursor: detail.comments_cursor,
            linked_pull_requests: detail.linked_pull_requests.bridge(),
            created_at: detail.created_at,
            avatars: detail.avatars.bridge(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum IssueFailure {
    Reference,
    Tracker,
    ReadOnly,
    State,
    ClosedReason,
    MissingTool,
    Unauthenticated,
    RateLimited,
    NotFound,
    Disconnected,
    Failed,
}

impl From<rpc::Failure> for IssueFailure {
    fn from(error: rpc::Failure) -> Self {
        match error.text("reason") {
            Some("issue_reference") => Self::Reference,
            Some("issue_tracker") => Self::Tracker,
            Some("issue_read_only") => Self::ReadOnly,
            Some("issue_state") => Self::State,
            Some("issue_closed_reason") => Self::ClosedReason,
            Some("missing-tool") => Self::MissingTool,
            Some("unauthenticated") => Self::Unauthenticated,
            Some("rate-limited") => Self::RateLimited,
            Some("not-found" | "issue_link") => Self::NotFound,
            Some(_) | None if error.code == FailureCode::Disconnected => Self::Disconnected,
            Some(_) | None => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueActionResult {
    pub error: Option<IssueFailure>,
}

impl From<Result<Empty, rpc::Failure>> for IssueActionResult {
    fn from(result: Result<Empty, rpc::Failure>) -> Self {
        Self {
            error: result.err().map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueLoad {
    pub retry_at: Option<f64>,
    pub detail: Option<IssueDetailView>,
    pub error: Option<IssueFailure>,
}

pub async fn load(
    env_id: &str,
    thread_id: String,
    key: IssueKeyView,
    cache_key: Option<String>,
) -> IssueLoad {
    checked::<ThreadIssueGet>(env_id, key.target(thread_id), cache_key).await
}

pub async fn checked<O: s1_protocol::Op<Output = Box<IssueDetail>> + 'static>(
    env_id: &str,
    target: O::Params,
    cache_key: Option<String>,
) -> IssueLoad {
    crate::reads::checked::<O, _>(
        &crate::reads::ISSUES,
        cache_key,
        env_id,
        target,
        |result| match result {
            Ok(detail) => IssueLoad {
                retry_at: None,
                detail: Some((*detail).into()),
                error: None,
            },
            Err(error) => IssueLoad {
                retry_at: error.retry_at(),
                detail: None,
                error: Some(error.into()),
            },
        },
        |result| result.detail.is_some().then_some(1),
    )
    .await
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueCommentsLoad {
    pub comments: Vec<IssueCommentView>,
    pub next_cursor: Option<String>,
    pub error: Option<IssueFailure>,
}

pub async fn comments(
    env_id: &str,
    target: IssueCommentsTarget,
    cursor: String,
) -> IssueCommentsLoad {
    match rpc::call::<IssueCommentsGet>(env_id, &IssueCommentsRequest { target, cursor }).await {
        Ok(page) => IssueCommentsLoad {
            comments: page.comments.bridge(),
            next_cursor: page.next_cursor,
            error: None,
        },
        Err(error) => IssueCommentsLoad {
            comments: Vec::new(),
            next_cursor: None,
            error: Some(error.into()),
        },
    }
}

pub async fn thread_comments(
    env_id: &str,
    thread_id: String,
    key: IssueKeyView,
    cursor: String,
) -> IssueCommentsLoad {
    comments(
        env_id,
        IssueCommentsTarget::Thread(key.target(thread_id)),
        cursor,
    )
    .await
}

pub async fn link(env_id: &str, thread_id: String, url: String) -> IssueActionResult {
    let thread_id = s1_protocol::ThreadId::from_raw(thread_id);
    let change = ThreadIssueKey::read(&url).map(|key| LinkChange::AddIssue {
        key,
        url: url.trim().to_owned(),
    });
    let params = LinkThreadIssueParams {
        thread_id: thread_id.clone(),
        url,
    };
    change_link::<ThreadLinkIssue>(env_id, &thread_id, change, &params)
        .await
        .into()
}

pub async fn unlink(env_id: &str, thread_id: String, key: IssueKeyView) -> IssueActionResult {
    let target = key.target(thread_id);
    let change = LinkChange::DropIssue(target.key.clone());
    let result =
        change_link::<ThreadUnlinkIssue>(env_id, &target.thread_id, Some(change), &target).await;
    crate::reads::invalidate(crate::codes::ForgeListKind::Issues);
    result.into()
}

pub async fn set_state(
    env_id: &str,
    thread_id: String,
    key: IssueKeyView,
    state: String,
) -> IssueActionResult {
    let result = rpc::call::<ThreadIssueSetState>(
        env_id,
        &SetThreadIssueStateParams {
            target: key.target(thread_id),
            state,
        },
    )
    .await;
    crate::forge_list::invalidate(crate::codes::ForgeListKind::Issues);
    result.into()
}
