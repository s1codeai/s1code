use serde::{Deserialize, Serialize};

use crate::source_control::SourceControlProviderKind;

pub mod tools;
use crate::{ProjectId, ThreadId};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadIssueKey {
    pub tracker: SourceControlProviderKind,
    pub host: String,
    pub scope: String,
    pub key: String,
}

impl ThreadIssueKey {
    pub fn read(url: &str) -> Option<Self> {
        let (host, scope, number) = crate::pull_request::numbered_page(url, "/issues/")?;
        Some(Self {
            tracker: SourceControlProviderKind::GitHub,
            host: host.to_owned(),
            scope: scope.to_owned(),
            key: number.to_string(),
        })
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.tracker == other.tracker
            && self.host.eq_ignore_ascii_case(&other.host)
            && self.scope.eq_ignore_ascii_case(&other.scope)
            && self.key == other.key
    }
}

crate::string_enum! {
    #[derive(Default)]
    pub enum ThreadIssueLinkSource {
        #[default]
        Manual => "manual",
        Agent => "agent",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadIssueLink {
    #[serde(flatten)]
    pub key: ThreadIssueKey,
    pub project_id: ProjectId,
    pub url: String,
    #[serde(default)]
    pub source: ThreadIssueLinkSource,
    pub linked_at: String,
    pub display_key: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkThreadIssueParams {
    pub thread_id: ThreadId,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadIssueRef {
    pub thread_id: ThreadId,
    #[serde(flatten)]
    pub key: ThreadIssueKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetThreadIssueStateParams {
    #[serde(flatten)]
    pub target: ThreadIssueRef,
    pub state: String,
}

crate::string_enum! {
    pub enum IssueStateCategory { Open => "open", Closed => "closed" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueState {
    pub category: IssueStateCategory,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueComment {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<crate::review::ForgeReaction>,
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuePullRequest {
    pub url: String,
    pub title: String,
    pub state: crate::pull_request::PullRequestState,
    pub closes_issue: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSummary {
    pub display_key: String,
    pub title: String,
    pub state: IssueState,
    pub author: Option<String>,
    pub assignees: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub label_colors: std::collections::BTreeMap<String, String>,
    pub labels: Vec<String>,
    pub updated_at: String,
    pub comment_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueDetail {
    #[serde(flatten)]
    pub summary: IssueSummary,
    pub states: Vec<IssueState>,
    pub can_set_state: bool,
    pub created_at: String,
    pub closed_at: Option<String>,
    pub body: String,
    pub comments: Vec<IssueComment>,
    pub comments_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments_cursor: Option<String>,
    pub linked_pull_requests: Vec<IssuePullRequest>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub avatars: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueCommentsTarget {
    Thread(ThreadIssueRef),
    Project(crate::forge_list::ForgeListTarget),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueCommentsRequest {
    pub target: IssueCommentsTarget,
    pub cursor: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueCommentsPage {
    pub comments: Vec<IssueComment>,
    pub next_cursor: Option<String>,
}
