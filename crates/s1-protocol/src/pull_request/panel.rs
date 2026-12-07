use serde::{Deserialize, Serialize};

use super::{
    PullRequestCheck, PullRequestMergeMethod, PullRequestState, ThreadPullRequestKey,
    ThreadPullRequestSnapshot,
};
use crate::ThreadId;

crate::string_enum! {
    pub enum PullRequestPanelTab {
        Description => "description", Changes => "changes", Commits => "commits",
        Checks => "checks", Reviews => "reviews",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelTarget {
    pub thread_id: ThreadId,
    #[serde(flatten)]
    pub key: ThreadPullRequestKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelRequest {
    #[serde(flatten)]
    pub target: PullRequestPanelTarget,
    pub tab: PullRequestPanelTab,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelCommit {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelReview {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    pub state: Option<String>,
    pub path: Option<String>,
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanel {
    pub snapshot: ThreadPullRequestSnapshot,
    pub body: Option<String>,
    pub head_sha: Option<String>,
    pub merge_methods: Vec<PullRequestMergeMethod>,
    pub can_mark_ready: bool,
    pub checks: Vec<PullRequestCheck>,
    pub patch: Option<String>,
    pub commits: Vec<PullRequestPanelCommit>,
    pub reviews: Vec<PullRequestPanelReview>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PullRequestPanelAction {
    Merge {
        method: PullRequestMergeMethod,
        expected_head_sha: String,
    },
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelActionRequest {
    #[serde(flatten)]
    pub target: PullRequestPanelTarget,
    #[serde(flatten)]
    pub action: PullRequestPanelAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelActionResult {
    pub state: PullRequestState,
    pub is_draft: bool,
}
