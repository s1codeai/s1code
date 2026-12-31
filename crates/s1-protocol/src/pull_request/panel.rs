use serde::{Deserialize, Serialize};

use super::{
    PullRequestCheck, PullRequestMergeMethod, PullRequestStackHead, PullRequestStackLayer,
    PullRequestState, PullRequestUpdateMethod, ThreadPullRequestKey, ThreadPullRequestSnapshot,
};
use crate::ThreadId;
use std::num::NonZeroU32;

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
#[serde(untagged)]
pub enum PanelStackTarget {
    Thread(PullRequestPanelTarget),
    Project {
        #[serde(flatten)]
        target: crate::forge_list::ForgeListTarget,
        base_branch: String,
        head_branch: String,
    },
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<crate::review::ReviewPermissions>,
    pub snapshot: ThreadPullRequestSnapshot,
    pub body: Option<String>,
    pub head_sha: Option<String>,
    pub merge_methods: Vec<PullRequestMergeMethod>,
    pub can_mark_ready: bool,
    pub checks: Vec<PullRequestCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks_complete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_allows_merge: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_merge_queue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_wait_to_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_update_branch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_by: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_threads: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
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
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        delete_branch: bool,
    },
    MergeWhenReady {
        method: PullRequestMergeMethod,
        expected_head_sha: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        delete_branch: bool,
    },
    CancelMergeWait,
    UpdateBranch {
        method: PullRequestUpdateMethod,
        expected_head_sha: String,
    },
    RerunFailedChecks,
    Ready,
    MergeStack {
        method: PullRequestMergeMethod,
        expected_head_sha: String,
        stack_number: NonZeroU32,
        expected_stack_heads: Vec<PullRequestStackHead>,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_stack_base: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelActionRequest {
    #[serde(flatten)]
    pub target: PullRequestPanelTarget,
    #[serde(flatten)]
    pub action: PullRequestPanelAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelActionResult {
    pub state: PullRequestState,
    pub is_draft: bool,
}

crate::string_enum! {
    pub enum PullRequestPanelStackKind { Native => "native", Derived => "derived" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelStackLayer {
    #[serde(flatten)]
    pub layer: PullRequestStackLayer,
    pub depth: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPanelStack {
    pub kind: PullRequestPanelStackKind,
    pub number: Option<NonZeroU32>,
    pub base: String,
    pub layers: Vec<PullRequestPanelStackLayer>,
    pub fresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestStackRebaseRequest {
    #[serde(flatten)]
    pub target: PullRequestPanelTarget,
    pub stack_number: NonZeroU32,
    pub expected_stack_heads: Vec<PullRequestStackHead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_stack_base: Option<String>,
}
