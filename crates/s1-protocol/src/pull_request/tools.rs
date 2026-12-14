use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use super::{
    PullRequestCheck, PullRequestChecksState, PullRequestIdentity, PullRequestMergeMethod,
    PullRequestMergeability, PullRequestState, PullRequestWatchUntil, ThreadPullRequestKey,
    ThreadPullRequestLinkSource,
};
use crate::ThreadId;
use crate::source_control::SourceControlFailureReason;

crate::string_enum! {
    pub enum PullRequestForgeFailureCode {
        Unspecified => "PullRequestForgeError",
        ToolMissing => "PullRequestForgeToolMissing",
        Unauthenticated => "PullRequestForgeUnauthenticated",
        Forbidden => "PullRequestForgeForbidden",
        RateLimited => "PullRequestForgeRateLimited",
        NotFound => "PullRequestForgeNotFound",
        Unreachable => "PullRequestForgeUnreachable",
        Invalid => "PullRequestForgeInvalid",
        PushHookApprovalUnavailable => "push_hook_approval_unavailable",
    }
}

impl From<Option<SourceControlFailureReason>> for PullRequestForgeFailureCode {
    fn from(reason: Option<SourceControlFailureReason>) -> Self {
        match reason {
            None => Self::Unspecified,
            Some(SourceControlFailureReason::MissingTool) => Self::ToolMissing,
            Some(SourceControlFailureReason::Unauthenticated) => Self::Unauthenticated,
            Some(SourceControlFailureReason::Forbidden) => Self::Forbidden,
            Some(SourceControlFailureReason::RateLimited) => Self::RateLimited,
            Some(SourceControlFailureReason::NotFound) => Self::NotFound,
            Some(SourceControlFailureReason::Unreachable) => Self::Unreachable,
            Some(SourceControlFailureReason::Invalid) => Self::Invalid,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadTarget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestTargetInput {
    #[serde(flatten)]
    pub thread: ThreadTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPullRequestsInput {
    #[serde(flatten)]
    pub thread: ThreadTarget,
    pub urls: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlinkPullRequestsInput {
    #[serde(flatten)]
    pub thread: ThreadTarget,
    pub states: Vec<PullRequestState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListThreadPullRequestsInput {
    #[serde(flatten)]
    pub thread: ThreadTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<PullRequestState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub already_linked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkPullRequestResult {
    #[serde(flatten)]
    pub key: ThreadPullRequestKey,
    pub was_linked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestNumbersByRepository {
    pub host: String,
    pub repository: String,
    pub numbers: Vec<NonZeroU32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPullRequestsResult {
    pub linked: Vec<PullRequestNumbersByRepository>,
    pub already_linked: Vec<PullRequestNumbersByRepository>,
    pub linked_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalid_urls: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlinkedPullRequests {
    #[serde(flatten)]
    pub repository: PullRequestNumbersByRepository,
    pub state: PullRequestState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkPullRequestsResult {
    pub unlinked: Vec<UnlinkedPullRequests>,
    pub unlinked_count: u32,
    pub remaining: u32,
}

crate::string_enum! {
    pub enum PullRequestChainKind { Native => "native", Derived => "derived" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestChainPosition {
    pub kind: PullRequestChainKind,
    pub position: NonZeroU32,
    pub size: NonZeroU32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestChain {
    pub kind: PullRequestChainKind,
    pub numbers: Vec<NonZeroU32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPullRequestEntry {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub source: ThreadPullRequestLinkSource,
    pub watching: bool,
    pub state: Option<PullRequestState>,
    pub title: Option<String>,
    pub head_branch: Option<String>,
    pub base_branch: Option<String>,
    pub is_draft: Option<bool>,
    pub stack: Option<PullRequestChainPosition>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListThreadPullRequestsResult {
    pub pull_requests: Vec<ThreadPullRequestEntry>,
    pub chains: Vec<PullRequestChain>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchPullRequestInput {
    #[serde(flatten)]
    pub target: PullRequestTargetInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<PullRequestWatchUntil>,
}

crate::string_enum! {
    pub enum EndedPullRequestState { Closed => "closed", Merged => "merged" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchPullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub watching: bool,
    pub was_watching: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<EndedPullRequestState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks_state: Option<PullRequestChecksState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPullRequestInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
}

crate::string_enum! {
    pub enum PullRequestReadSection {
        Body => "body", Checks => "checks", Threads => "threads", Comments => "comments", Diff => "diff",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include: Option<Vec<PullRequestReadSection>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_resolved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

crate::string_enum! {
    pub enum PullRequestVisibility { Public => "public", Private => "private" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestCheckCounts {
    pub passed: u32,
    pub pending: u32,
    pub failed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestComment {
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<String>,
}

crate::string_enum! {
    pub enum PullRequestCommentKind {
        IssueComment => "issue-comment", ReviewComment => "review-comment", Review => "review",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestConversationComment {
    #[serde(flatten)]
    pub comment: ReadPullRequestComment,
    pub id: String,
    pub kind: PullRequestCommentKind,
    pub path: Option<String>,
    pub review_state: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestReviewThread {
    pub id: String,
    pub path: String,
    pub line: Option<NonZeroU32>,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub comments: Vec<ReadPullRequestComment>,
    pub more_comments: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestConversation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_threads: Option<Vec<ReadPullRequestReviewThread>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<ReadPullRequestConversationComment>>,
    pub truncated: bool,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestDiff {
    pub patch: String,
    pub truncated: bool,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub title: String,
    pub state: PullRequestState,
    pub is_draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<PullRequestVisibility>,
    pub author: Option<String>,
    pub head_branch: String,
    pub base_branch: String,
    pub head_sha: Option<String>,
    pub mergeability: PullRequestMergeability,
    pub behind_by: Option<u32>,
    pub auto_merge_enabled: Option<bool>,
    pub checks: PullRequestCheckCounts,
    pub unresolved_threads: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved_threads_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_runs: Option<Vec<PullRequestCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ReadPullRequestConversation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<ReadPullRequestDiff>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePullRequestInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    pub title: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub head_branch: String,
    pub created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

crate::string_enum! {
    pub enum PullRequestUpdateState { Open => "open", Closed => "closed" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePullRequestInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<PullRequestUpdateState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_labels: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_labels: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_reviewers: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePullRequestInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    pub expected_head_sha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<PullRequestMergeMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergePullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub state: Option<PullRequestState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondToPullRequestInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_thread_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespondToPullRequestResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub replied: bool,
    pub resolved: Option<bool>,
}

crate::string_enum! {
    pub enum PullRequestReviewVerdict {
        Comment => "comment", Approve => "approve", RequestChanges => "request-changes",
    }
}

crate::string_enum! {
    pub enum ReviewLineSide { New => "new", Old => "old" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLineComment {
    pub path: String,
    pub line: NonZeroU32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_line: Option<NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<ReviewLineSide>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPullRequestInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    pub verdict: PullRequestReviewVerdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_head_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<ReviewLineComment>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RerunChecksInput {
    #[serde(flatten)]
    pub target: ThreadPullRequestInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckLogsInput {
    #[serde(flatten)]
    pub target: RerunChecksInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail_lines: Option<NonZeroU32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLog {
    pub name: String,
    pub url: Option<String>,
    pub log: Option<String>,
    pub truncated: bool,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLogsResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub checks: Vec<CheckLog>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RerunCheck {
    pub name: String,
    pub rerun: bool,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RerunChecksResult {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    pub checks: Vec<RerunCheck>,
}
