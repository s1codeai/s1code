use crate::forge_list::ForgeListTarget;
use crate::pull_request::tools::{
    PullRequestReviewVerdict, PullRequestUpdateState, ReviewLineComment,
};
use crate::pull_request::{PullRequestCheckStatus, PullRequestMergeMethod};
use crate::{ProjectId, ThreadId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestWrite<T> {
    pub target: ForgeListTarget,
    pub expected_head_sha: String,
    #[serde(flatten)]
    pub change: T,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueWrite<T> {
    pub target: ForgeListTarget,
    #[serde(flatten)]
    pub change: T,
}

crate::string_enum! { pub enum ReviewAction { Merge => "merge", EnableAutoMerge => "enable-auto-merge", DisableAutoMerge => "disable-auto-merge", Ready => "ready", Draft => "draft", Close => "close", Reopen => "reopen", DeleteBranch => "delete-branch" } }
crate::string_enum! { pub enum ReactionContent { ThumbsUp => "thumbs-up", ThumbsDown => "thumbs-down", Laugh => "laugh", Hooray => "hooray", Confused => "confused", Heart => "heart", Rocket => "rocket", Eyes => "eyes" } }
crate::string_enum! { pub enum FileViewedState { Unviewed => "unviewed", Viewed => "viewed", Dismissed => "dismissed" } }
crate::string_enum! { pub enum IssueEventKind { Closed => "closed", Reopened => "reopened", Labeled => "labeled", Unlabeled => "unlabeled", Assigned => "assigned", Unassigned => "unassigned", Renamed => "renamed", Referenced => "referenced" } }
crate::string_enum! { pub enum ReviewSide { Left => "left", Right => "right" } }
crate::string_enum! { pub enum ReviewCommentKind { IssueComment => "issue-comment", Review => "review", ReviewComment => "review-comment" } }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAction {
    pub action: ReviewAction,
    pub merge_method: Option<PullRequestMergeMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestUpdate {
    pub title: Option<String>,
    pub body: Option<String>,
    pub maintainer_can_modify: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestComment {
    pub body: String,
    pub state: Option<PullRequestUpdateState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitReview {
    pub verdict: PullRequestReviewVerdict,
    pub body: String,
    pub comments: Vec<ReviewLineComment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReply {
    pub thread_id: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadResolution {
    pub thread_id: String,
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetReaction {
    pub subject_id: Option<String>,
    pub content: ReactionContent,
    pub reacted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestReviewers {
    pub reviewers: Vec<String>,
    pub requested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLabels {
    pub labels: Vec<String>,
    pub applied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewedChange {
    pub path: String,
    pub viewed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetFilesViewed {
    pub files: Vec<ViewedChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueCommentInput {
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueUpdate {
    pub title: Option<String>,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSetState {
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidatesInput {
    pub target: ForgeListTarget,
    pub query: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLogsInput {
    pub target: ForgeListTarget,
    pub expected_head_sha: String,
    pub name: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLogs {
    pub checks: Vec<crate::pull_request::tools::CheckLog>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityInput {
    pub target: ForgeListTarget,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffInput {
    pub target: ForgeListTarget,
    pub commit: Option<String>,
    pub cursor: Option<String>,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgePerson {
    pub login: String,
    pub name: Option<String>,
    pub team: bool,
    pub requested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeLabel {
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
    pub applied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeCandidates {
    pub people: Vec<ForgePerson>,
    pub labels: Vec<ForgeLabel>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeReaction {
    pub content: ReactionContent,
    pub count: u32,
    pub viewer_has_reacted: bool,
    pub actors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewedFile {
    pub path: String,
    pub state: FileViewedState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesViewed {
    pub files: Vec<ViewedFile>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewComment {
    pub id: String,
    pub kind: ReviewCommentKind,
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    pub body: String,
    pub created_at: String,
    pub review_state: Option<String>,
    pub commit_sha: Option<String>,
    pub reactions: Vec<ForgeReaction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewThread {
    pub id: String,
    pub path: String,
    pub line: Option<u32>,
    pub side: ReviewSide,
    pub resolved: bool,
    pub outdated: bool,
    pub comments: Vec<ReviewComment>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewCommit {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
    pub committed_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewCheckRun {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    pub id: String,
    pub suite_id: String,
    pub name: String,
    pub status: PullRequestCheckStatus,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRequestEvent {
    pub id: String,
    pub actor: Option<String>,
    pub reviewer: Option<String>,
    pub requested: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestActivity {
    pub comments: Vec<ReviewComment>,
    pub threads: Vec<ReviewThread>,
    pub commits: Vec<ReviewCommit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_runs: Vec<ReviewCheckRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review_requests: Vec<ReviewRequestEvent>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub events_truncated: bool,
    pub reactions: Vec<ForgeReaction>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestFile {
    pub path: String,
    pub previous_path: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    pub patch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestDiff {
    pub files: Vec<PullRequestFile>,
    pub next_cursor: Option<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueEvent {
    pub id: String,
    pub kind: IssueEventKind,
    pub actor: Option<String>,
    pub created_at: String,
    pub detail: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueTimeline {
    pub events: Vec<IssueEvent>,
    pub reactions: Vec<ForgeReaction>,
    pub viewer: Option<String>,
    pub can_edit: bool,
    pub can_label: bool,
    pub can_assign: bool,
    pub can_comment: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub avatars: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeLinkedThread {
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    pub title: String,
    pub archived: bool,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeLinkedThreads {
    pub threads: Vec<ForgeLinkedThread>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPermissions {
    pub viewer: Option<String>,
    pub can_edit: bool,
    pub can_edit_maintainers: bool,
    pub can_request_reviewers: bool,
    pub can_label: bool,
    pub can_resolve: bool,
    pub can_approve: bool,
    pub can_delete_branch: bool,
    pub can_enable_auto_merge: bool,
    pub auto_merge_enabled: bool,
    pub auto_merge_method: Option<PullRequestMergeMethod>,
    pub maintainer_can_modify: Option<bool>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub label_colors: std::collections::BTreeMap<String, String>,
    pub labels: Vec<String>,
    pub reviewers: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn every_pull_write_requires_a_head_and_review_ranges_preserve_the_side() {
        let target = json!({"project_id":"p","host":"github.com","repository":"a/b","number":7});
        let mut input = json!({"target":target,"verdict":"request-changes","body":"","comments":[
            {"body":"wrong","path":"a.rs","line":4,"startLine":2,"side":"old"}
        ]});
        assert!(serde_json::from_value::<PullRequestWrite<SubmitReview>>(input.clone()).is_err());
        input["expected_head_sha"] = json!("abc");
        let parsed: PullRequestWrite<SubmitReview> = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), input);
        input["comments"][0]["line"] = json!(0);
        assert!(serde_json::from_value::<PullRequestWrite<SubmitReview>>(input).is_err());
        assert!(
            serde_json::from_value::<IssueWrite<IssueUpdate>>(
                json!({"target":target,"labels":[],"assignees":[]})
            )
            .is_ok()
        );
    }
}
