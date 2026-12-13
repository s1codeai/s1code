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

crate::string_enum! {
    pub enum ForgeFilterKind { Authors => "authors", Labels => "labels", Assignees => "assignees" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeFilterInput {
    pub project_id: ProjectId,
    pub host: String,
    pub repository: String,
    pub kind: ForgeFilterKind,
    pub query: String,
}

pub const PULL_REQUEST_LIMIT: usize = 500;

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

impl ForgeListFilters {
    pub fn grouped(&self) -> bool {
        self.kind == ForgeListKind::PullRequests
            && self.involvement == ForgeListInvolvement::All
            && self.query.trim().is_empty()
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<crate::model::Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPullRequest {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cross_repository: bool,
    pub identity: PullRequestIdentity,
    pub snapshot: ThreadPullRequestSnapshot,
    #[serde(default)]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub stack_number: Option<NonZeroU32>,
    pub requested_viewer: bool,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub label_colors: std::collections::BTreeMap<String, String>,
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
    #[serde(default)]
    pub viewers: BTreeMap<String, String>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn viewer_logins_round_trip_and_older_pages_still_decode() {
        let mut old = json!({"project_count": 0, "repositories": [], "entries": [], "failures": [], "next_cursors": {}});
        serde_json::from_value::<ForgeListPage>(old.clone()).unwrap();
        old["failures"] = json!([{"repository":{"project_id":"p","project_name":"repo","host":"github.com","name":"a/b"},"reason":"rate-limited","retry_at":1900000000000_i64}]);
        old["viewers"] = json!({"github.com":"me"});
        let page: ForgeListPage = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(page).unwrap(), old);
    }
}
