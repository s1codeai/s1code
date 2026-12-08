use std::collections::BTreeMap;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::ProjectId;
use crate::issue::{IssueSummary, ThreadIssueKey};
use crate::pull_request::panel::PullRequestPanelTab;
use crate::pull_request::{PullRequestIdentity, ThreadPullRequestSnapshot};
use crate::source_control::SourceControlFailureReason;

crate::string_enum! {
    pub enum ForgeListKind { PullRequests => "pull_requests", Issues => "issues" }
}

crate::string_enum! {
    pub enum ForgeListState { Open => "open", Closed => "closed", Merged => "merged", All => "all" }
}

crate::string_enum! {
    pub enum ForgeListInvolvement {
        All => "all", Authored => "authored", Reviewing => "reviewing",
        Assigned => "assigned", Mentioned => "mentioned",
    }
}

crate::string_enum! {
    pub enum ForgeListSort {
        Ready => "ready", Blocked => "blocked", Updated => "updated", Newest => "newest",
        Oldest => "oldest", Largest => "largest", Smallest => "smallest",
    }
}

pub type ForgeListCursors = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListFilters {
    pub kind: ForgeListKind,
    pub state: ForgeListState,
    pub involvement: ForgeListInvolvement,
    pub sort: ForgeListSort,
    pub query: String,
    pub project_id: Option<ProjectId>,
    #[serde(default)]
    pub excluded_projects: Vec<ProjectId>,
    pub host: Option<String>,
    pub draft: Option<bool>,
    pub review: Option<String>,
    pub checks: Option<String>,
    pub author: Option<String>,
    pub assignee: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListInput {
    pub filters: ForgeListFilters,
    pub cursors: Option<ForgeListCursors>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListRepository {
    pub project_id: ProjectId,
    pub project_name: String,
    pub host: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListFailure {
    pub repository: ForgeListRepository,
    pub reason: SourceControlFailureReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPullRequest {
    pub identity: PullRequestIdentity,
    pub snapshot: ThreadPullRequestSnapshot,
    pub requested_viewer: bool,
    pub created_at: String,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedIssue {
    pub number: NonZeroU32,
    pub key: ThreadIssueKey,
    pub url: String,
    pub summary: IssueSummary,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ForgeListItem {
    PullRequest(Box<ListedPullRequest>),
    Issue(Box<ListedIssue>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListEntry {
    pub repository: ForgeListRepository,
    pub item: ForgeListItem,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListPage {
    pub project_count: u32,
    pub repositories: Vec<ForgeListRepository>,
    pub entries: Vec<ForgeListEntry>,
    pub failures: Vec<ForgeListFailure>,
    pub next_cursors: ForgeListCursors,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeListTarget {
    pub project_id: ProjectId,
    pub host: String,
    pub repository: String,
    pub number: NonZeroU32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgePullRequestInput {
    pub target: ForgeListTarget,
    pub tab: PullRequestPanelTab,
    pub cursor: Option<String>,
}
