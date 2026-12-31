use serde::{Deserialize, Serialize};

use crate::ThreadId;
use crate::pull_request::PullRequestState;
use crate::workbench::GitCommit;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GitHistoryParams {
    pub thread_id: ThreadId,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct GitHistory {
    pub repo: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty_files: u32,
    pub commits: Vec<GitHistoryCommit>,
    pub next: Option<String>,
    pub reset: bool,
    pub limited: bool,
}

crate::string_enum! {
    pub enum GitHistoryRefKind {
        Branch => "branch",
        Remote => "remote",
        Tag => "tag",
    }
}

crate::string_enum! {
    pub enum GitHistorySync {
        Incoming => "incoming",
        Outgoing => "outgoing",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GitHistoryRef {
    pub name: String,
    pub kind: GitHistoryRefKind,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GitHistoryThread {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub title: String,
    pub worktree: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GitHistoryPullRequest {
    pub number: u32,
    pub state: PullRequestState,
    pub draft: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GitHistoryCommit {
    #[serde(flatten)]
    pub commit: GitCommit,
    pub message: String,
    pub parents: Vec<String>,
    pub refs: Vec<GitHistoryRef>,
    pub threads: Vec<GitHistoryThread>,
    pub pull_requests: Vec<GitHistoryPullRequest>,
    pub sync: Option<GitHistorySync>,
}
