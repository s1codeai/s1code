use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    IssueComment, IssueDetail, IssuePullRequest, IssueState, IssueStateCategory, IssueSummary,
    ThreadIssueKey, ThreadIssueLink, ThreadIssueLinkSource,
};
use crate::pull_request::PullRequestState;
use crate::{ProjectId, ThreadId};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueTargetInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLinkInput {
    #[serde(flatten)]
    pub target: IssueTargetInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetIssueStateInput {
    #[serde(flatten)]
    pub target: IssueTargetInput,
    pub state: String,
}

crate::string_enum! {
    pub enum IssueListState { All => "all", Open => "open", Closed => "closed" }
}

crate::string_enum! {
    pub enum IssueCommentAudience { Internal => "internal", Public => "public" }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueThreadInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListIssuesInput {
    pub project_id: Option<ProjectId>,
    pub state: Option<IssueListState>,
    pub query: Option<String>,
    pub limit: Option<u32>,
    pub cursors: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateIssueInput {
    pub project_id: Option<ProjectId>,
    pub scope: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentOnIssueInput {
    #[serde(flatten)]
    pub target: IssueTargetInput,
    pub body: String,
    pub audience: Option<IssueCommentAudience>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueToolIdentity {
    pub project_id: ProjectId,
    #[serde(flatten)]
    pub key: ThreadIssueKey,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkIssueResult {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub already_linked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkIssueResult {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub was_linked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateIssueResult {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub display_key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListIssuesResult {
    pub issues: Vec<IssueEntry>,
    pub next_cursors: BTreeMap<String, String>,
    pub errors: Vec<IssueListError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueListError {
    pub project_id: ProjectId,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListThreadIssuesResult {
    pub issues: Vec<ThreadIssueEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadIssueEntry {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub source: ThreadIssueLinkSource,
    pub display_key: String,
    pub title: String,
}

impl From<ThreadIssueLink> for ThreadIssueEntry {
    fn from(link: ThreadIssueLink) -> Self {
        Self {
            identity: IssueToolIdentity {
                project_id: link.project_id,
                key: link.key,
                url: Some(link.url),
            },
            source: link.source,
            display_key: link.display_key,
            title: link.title,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueToolState {
    pub category: IssueStateCategory,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
}

impl From<IssueState> for IssueToolState {
    fn from(state: IssueState) -> Self {
        Self {
            category: state.category,
            name: state.name,
            close_reason: state.close_reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueEntry {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub display_key: String,
    pub title: String,
    pub state: IssueToolState,
    pub author: Option<String>,
    pub assignees: Vec<String>,
    pub labels: Vec<String>,
    pub updated_at: String,
    pub comment_count: u32,
}

impl IssueEntry {
    pub fn new(identity: IssueToolIdentity, summary: IssueSummary) -> Self {
        Self {
            identity,
            display_key: summary.display_key,
            title: summary.title,
            state: summary.state.into(),
            author: summary.author,
            assignees: summary.assignees,
            labels: summary.labels,
            updated_at: summary.updated_at,
            comment_count: summary.comment_count,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueCapabilities {
    pub create: bool,
    pub edit: bool,
    pub comment: bool,
    pub labels: bool,
    pub assignees: bool,
    pub reactions: bool,
    pub templates: bool,
    pub linked_pull_requests: bool,
    pub events: bool,
    pub search: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadIssueResult {
    #[serde(flatten)]
    pub identity: IssueToolIdentity,
    pub display_key: String,
    pub title: String,
    pub state: IssueToolState,
    pub author: Option<String>,
    pub assignees: Vec<String>,
    pub labels: Vec<String>,
    pub updated_at: String,
    pub writable: bool,
    pub capabilities: IssueCapabilities,
    pub states: Vec<IssueToolState>,
    pub created_at: String,
    pub closed_at: Option<String>,
    pub body: String,
    pub comments: Vec<IssueToolComment>,
    pub comments_truncated: bool,
    pub linked_pull_requests: Vec<IssueToolPullRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueToolComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueToolPullRequest {
    pub url: String,
    pub title: String,
    pub state: PullRequestState,
    pub closes_issue: bool,
}

impl ReadIssueResult {
    pub fn new(
        identity: IssueToolIdentity,
        detail: IssueDetail,
        writable: bool,
        capabilities: IssueCapabilities,
    ) -> Self {
        Self {
            identity,
            display_key: detail.summary.display_key,
            title: detail.summary.title,
            state: detail.summary.state.into(),
            author: detail.summary.author,
            assignees: detail.summary.assignees,
            labels: detail.summary.labels,
            updated_at: detail.summary.updated_at,
            writable,
            capabilities,
            states: detail.states.into_iter().map(Into::into).collect(),
            created_at: detail.created_at,
            closed_at: detail.closed_at,
            body: detail.body,
            comments: detail
                .comments
                .into_iter()
                .map(
                    |IssueComment {
                         id,
                         author,
                         body,
                         created_at,
                         ..
                     }| IssueToolComment {
                        id,
                        author,
                        body,
                        created_at,
                    },
                )
                .collect(),
            comments_truncated: detail.comments_truncated,
            linked_pull_requests: detail
                .linked_pull_requests
                .into_iter()
                .map(
                    |IssuePullRequest {
                         url,
                         title,
                         state,
                         closes_issue,
                     }| IssueToolPullRequest {
                        url,
                        title,
                        state,
                        closes_issue,
                    },
                )
                .collect(),
        }
    }
}
