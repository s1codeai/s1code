use crate::bridge::{Bridge, view_from};
use crate::codes::{
    FailureCode, FileViewedState, IssueEventKind, PullRequestCheckStatus, PullRequestMergeMethod,
    PullRequestReviewVerdict, PullRequestUpdateState, ReactionContent, ReviewAction,
    ReviewCommentKind, ReviewLineSide, ReviewSide,
};
use crate::forge_list::{ForgeTargetView, invalidate};
use crate::rpc;
use nsh_core::prelude::*;
use s1_client_core::pull_requests::{CheckEvent, check_events};
use s1_protocol::pull_request::tools::ReviewLineComment;
use s1_protocol::{Op, ops, review as r};

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgePersonView {
    pub login: String,
    pub name: Option<String>,
    pub team: bool,
    pub requested: bool,
}

view_from!(r::ForgePerson => ForgePersonView { login, name, team, requested });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LabelColorView {
    pub name: String,
    pub color: String,
}

impl Bridge<Vec<LabelColorView>> for std::collections::BTreeMap<String, String> {
    fn bridge(self) -> Vec<LabelColorView> {
        self.into_iter()
            .map(|(name, color)| LabelColorView { name, color })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AvatarView {
    pub login: String,
    pub url: String,
}

impl Bridge<Vec<AvatarView>> for std::collections::BTreeMap<String, String> {
    fn bridge(self) -> Vec<AvatarView> {
        self.into_iter()
            .map(|(login, url)| AvatarView { login, url })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeLabelView {
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
    pub applied: bool,
}

view_from!(r::ForgeLabel => ForgeLabelView { name, color, description, applied });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeCandidatesView {
    pub people: Vec<ForgePersonView>,
    pub labels: Vec<ForgeLabelView>,
    pub truncated: bool,
}

view_from!(r::ForgeCandidates => ForgeCandidatesView { people, labels, truncated });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeReactionView {
    pub content: ReactionContent,
    pub count: u32,
    pub viewer_has_reacted: bool,
    pub actors: Vec<String>,
}

view_from!(r::ForgeReaction => ForgeReactionView { content, count, viewer_has_reacted, actors });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ViewedFileView {
    pub path: String,
    pub state: FileViewedState,
}

view_from!(r::ViewedFile => ViewedFileView { path, state });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct FilesViewedView {
    pub files: Vec<ViewedFileView>,
    pub truncated: bool,
}

view_from!(r::FilesViewed => FilesViewedView { files, truncated });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewCommentView {
    pub id: String,
    pub kind: ReviewCommentKind,
    pub author: Option<String>,
    pub avatar_url: Option<String>,
    pub body: String,
    pub created_at: String,
    pub review_state: Option<String>,
    pub commit_sha: Option<String>,
    pub reactions: Vec<ForgeReactionView>,
}

view_from!(r::ReviewComment => ReviewCommentView { id, kind, author, avatar_url, body, created_at, review_state, commit_sha, reactions });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewThreadView {
    pub id: String,
    pub path: String,
    pub line: Option<u32>,
    pub side: ReviewSide,
    pub resolved: bool,
    pub outdated: bool,
    pub comments: Vec<ReviewCommentView>,
    pub truncated: bool,
}

view_from!(r::ReviewThread => ReviewThreadView { id, path, line, side, resolved, outdated, comments, truncated });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewCommitView {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
    pub committed_at: String,
}

view_from!(r::ReviewCommit => ReviewCommitView { sha, title, author, committed_at });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewCheckEventView {
    pub head_sha: Option<String>,
    pub suite_id: String,
    pub id: String,
    pub name: String,
    pub status: PullRequestCheckStatus,
    pub at: String,
    pub url: Option<String>,
    pub recovered: bool,
}

view_from!(CheckEvent => ReviewCheckEventView { id, name, head_sha, suite_id, status, at, url, recovered });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewRequestEventView {
    pub id: String,
    pub actor: Option<String>,
    pub reviewer: Option<String>,
    pub requested: bool,
    pub created_at: String,
}

view_from!(r::ReviewRequestEvent => ReviewRequestEventView { id, actor, reviewer, requested, created_at });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestActivityView {
    pub comments: Vec<ReviewCommentView>,
    pub threads: Vec<ReviewThreadView>,
    pub commits: Vec<ReviewCommitView>,
    pub check_events: Vec<ReviewCheckEventView>,
    pub review_requests: Vec<ReviewRequestEventView>,
    pub events_truncated: bool,
    pub reactions: Vec<ForgeReactionView>,
    pub next_cursor: Option<String>,
}

impl From<r::PullRequestActivity> for PullRequestActivityView {
    fn from(activity: r::PullRequestActivity) -> Self {
        Self {
            comments: activity.comments.bridge(),
            threads: activity.threads.bridge(),
            commits: activity.commits.bridge(),
            check_events: check_events(activity.check_runs).bridge(),
            review_requests: activity.review_requests.bridge(),
            events_truncated: activity.events_truncated,
            reactions: activity.reactions.bridge(),
            next_cursor: activity.next_cursor,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestFileView {
    pub path: String,
    pub previous_path: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    pub patch: Option<String>,
}

view_from!(r::PullRequestFile => PullRequestFileView { path, previous_path, status, additions, deletions, patch });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestDiffView {
    pub files: Vec<PullRequestFileView>,
    pub next_cursor: Option<String>,
    pub truncated: bool,
}

view_from!(r::PullRequestDiff => PullRequestDiffView { files, next_cursor, truncated });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueEventView {
    pub id: String,
    pub kind: IssueEventKind,
    pub actor: Option<String>,
    pub created_at: String,
    pub detail: Option<String>,
    pub url: Option<String>,
}

view_from!(r::IssueEvent => IssueEventView { id, kind, actor, created_at, detail, url });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueTimelineView {
    pub events: Vec<IssueEventView>,
    pub reactions: Vec<ForgeReactionView>,
    pub viewer: Option<String>,
    pub can_edit: bool,
    pub can_label: bool,
    pub can_assign: bool,
    pub can_comment: bool,
    pub avatars: Vec<AvatarView>,
}

view_from!(r::IssueTimeline => IssueTimelineView { events, reactions, viewer, can_edit, can_label, can_assign, can_comment, avatars });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeLinkedThreadView {
    pub thread_id: String,
    pub project_id: String,
    pub title: String,
    pub archived: bool,
    pub url: String,
}

view_from!(r::ForgeLinkedThread => ForgeLinkedThreadView { thread_id, project_id, title, archived, url });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ForgeLinkedThreadsView {
    pub threads: Vec<ForgeLinkedThreadView>,
}

view_from!(r::ForgeLinkedThreads => ForgeLinkedThreadsView { threads });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewPermissionsView {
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
    pub labels: Vec<String>,
    pub label_colors: Vec<LabelColorView>,
    pub reviewers: Vec<String>,
}

view_from!(r::ReviewPermissions => ReviewPermissionsView { viewer, can_edit, can_edit_maintainers, can_request_reviewers, can_label, can_resolve, can_approve, can_delete_branch, can_enable_auto_merge, auto_merge_enabled, auto_merge_method, maintainer_can_modify, labels, label_colors, reviewers });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ReviewLineCommentView {
    pub path: String,
    pub line: u32,
    pub start_line: Option<u32>,
    pub side: Option<ReviewLineSide>,
    pub body: String,
}

impl TryFrom<ReviewLineCommentView> for ReviewLineComment {
    type Error = FailureCode;
    fn try_from(v: ReviewLineCommentView) -> Result<Self, FailureCode> {
        let line = |n| std::num::NonZeroU32::new(n).ok_or(FailureCode::InvalidParams);
        Ok(Self {
            path: v.path,
            line: line(v.line)?,
            start_line: v.start_line.map(line).transpose()?,
            side: v.side.map(Into::into),
            body: v.body,
        })
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RunActionView {
    pub action: ReviewAction,
    pub merge_method: Option<PullRequestMergeMethod>,
    pub expected_version: Option<String>,
}

impl From<RunActionView> for r::RunAction {
    fn from(v: RunActionView) -> Self {
        Self {
            action: v.action.into(),
            merge_method: v.merge_method.map(Into::into),
            expected_version: v.expected_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestUpdateView {
    pub title: Option<String>,
    pub body: Option<String>,
    pub maintainer_can_modify: Option<bool>,
}

impl From<PullRequestUpdateView> for r::PullRequestUpdate {
    fn from(v: PullRequestUpdateView) -> Self {
        Self {
            title: v.title,
            body: v.body,
            maintainer_can_modify: v.maintainer_can_modify,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestCommentView {
    pub body: String,
    pub state: Option<PullRequestUpdateState>,
}

impl From<PullRequestCommentView> for r::PullRequestComment {
    fn from(v: PullRequestCommentView) -> Self {
        Self {
            body: v.body,
            state: v.state.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SubmitReviewView {
    pub verdict: PullRequestReviewVerdict,
    pub body: String,
    pub comments: Vec<ReviewLineCommentView>,
}

impl TryFrom<SubmitReviewView> for r::SubmitReview {
    type Error = FailureCode;
    fn try_from(v: SubmitReviewView) -> Result<Self, FailureCode> {
        Ok(Self {
            verdict: v.verdict.into(),
            body: v.body,
            comments: v
                .comments
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadReplyView {
    pub thread_id: String,
    pub body: String,
}

impl From<ThreadReplyView> for r::ThreadReply {
    fn from(v: ThreadReplyView) -> Self {
        Self {
            thread_id: v.thread_id,
            body: v.body,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadResolutionView {
    pub thread_id: String,
    pub resolved: bool,
}

impl From<ThreadResolutionView> for r::ThreadResolution {
    fn from(v: ThreadResolutionView) -> Self {
        Self {
            thread_id: v.thread_id,
            resolved: v.resolved,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SetReactionView {
    pub subject_id: Option<String>,
    pub content: ReactionContent,
    pub reacted: bool,
}

impl From<SetReactionView> for r::SetReaction {
    fn from(v: SetReactionView) -> Self {
        Self {
            subject_id: v.subject_id,
            content: v.content.into(),
            reacted: v.reacted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RequestReviewersView {
    pub reviewers: Vec<String>,
    pub requested: bool,
}

impl From<RequestReviewersView> for r::RequestReviewers {
    fn from(v: RequestReviewersView) -> Self {
        Self {
            reviewers: v.reviewers,
            requested: v.requested,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SetLabelsView {
    pub labels: Vec<String>,
    pub applied: bool,
}

impl From<SetLabelsView> for r::SetLabels {
    fn from(v: SetLabelsView) -> Self {
        Self {
            labels: v.labels,
            applied: v.applied,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ViewedChangeView {
    pub path: String,
    pub viewed: bool,
}

impl From<ViewedChangeView> for r::ViewedChange {
    fn from(v: ViewedChangeView) -> Self {
        Self {
            path: v.path,
            viewed: v.viewed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SetFilesViewedView {
    pub files: Vec<ViewedChangeView>,
}

impl From<SetFilesViewedView> for r::SetFilesViewed {
    fn from(v: SetFilesViewedView) -> Self {
        Self {
            files: v.files.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueCommentInputView {
    pub body: String,
}

impl From<IssueCommentInputView> for r::IssueCommentInput {
    fn from(v: IssueCommentInputView) -> Self {
        Self { body: v.body }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueUpdateView {
    pub title: Option<String>,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
}

impl From<IssueUpdateView> for r::IssueUpdate {
    fn from(v: IssueUpdateView) -> Self {
        Self {
            title: v.title,
            body: v.body,
            labels: v.labels,
            assignees: v.assignees,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueSetStateView {
    pub state: String,
}

impl From<IssueSetStateView> for r::IssueSetState {
    fn from(v: IssueSetStateView) -> Self {
        Self { state: v.state }
    }
}

#[derive(Debug, Clone, PartialEq, Default, JsObject)]
pub struct ReviewWriteResult {
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
    pub failure: Option<crate::codes::ForgeListFailureReason>,
    pub retry_at: Option<f64>,
}

pub async fn run_action(
    target: ForgeTargetView,
    expected_head_sha: String,
    change: RunActionView,
) -> ReviewWriteResult {
    let _merge = if change.action == ReviewAction::Merge {
        let Some(number) = std::num::NonZeroU32::new(target.number) else {
            return ReviewWriteResult {
                error: Some(FailureCode::InvalidParams),
                ..Default::default()
            };
        };
        let Some(flight) = s1_client_core::pull_requests::MergeFlight::start(
            &target.env_id,
            &target.host,
            &target.repository,
            number,
        ) else {
            return ReviewWriteResult {
                error: Some(FailureCode::ServerBusy),
                ..Default::default()
            };
        };
        Some(flight)
    } else {
        None
    };
    write_pull::<ops::ForgePullRequestRunAction, _>(target, expected_head_sha, Ok(change.into()))
        .await
}

pub async fn write_pull<O: Op<Params = r::PullRequestWrite<T>, Output = ops::Empty>, T>(
    target: ForgeTargetView,
    expected_head_sha: String,
    change: Result<T, FailureCode>,
) -> ReviewWriteResult {
    write::<O>(
        target,
        crate::codes::ForgeListKind::PullRequests,
        |target| {
            Ok(r::PullRequestWrite {
                target,
                expected_head_sha,
                change: change?,
            })
        },
    )
    .await
}

pub async fn write_issue<O: Op<Params = r::IssueWrite<T>, Output = ops::Empty>, T>(
    target: ForgeTargetView,
    change: T,
) -> ReviewWriteResult {
    write::<O>(target, crate::codes::ForgeListKind::Issues, |target| {
        Ok(r::IssueWrite { target, change })
    })
    .await
}

pub async fn call_write<O: Op>(env: &str, params: &O::Params) -> Result<O::Output, rpc::Failure> {
    use futures::FutureExt;
    let receipt = rpc::call::<O>(env, params).fuse();
    let deadline = nsh_core::element::timer(std::time::Duration::from_secs(60)).fuse();
    futures::pin_mut!(receipt, deadline);
    futures::select_biased! {
        result = receipt => result,
        () = deadline => Err(FailureCode::RequestTimeout.into()),
    }
}

async fn write<O: Op<Output = ops::Empty>>(
    target: ForgeTargetView,
    kind: crate::codes::ForgeListKind,
    params: impl FnOnce(s1_protocol::forge_list::ForgeListTarget) -> Result<O::Params, FailureCode>,
) -> ReviewWriteResult {
    let env = target.env_id.clone();
    let fail = |code| ReviewWriteResult {
        error: Some(code),
        ..Default::default()
    };
    if !crate::topics::environment_list()
        .iter()
        .any(|e| e.env_id == env && e.source_control_write)
    {
        return fail(FailureCode::InsufficientScope);
    }
    let input = target
        .target()
        .ok_or(FailureCode::InvalidParams)
        .and_then(params);
    let input = match input {
        Ok(input) => input,
        Err(code) => return fail(code),
    };
    let answer = match kind {
        crate::codes::ForgeListKind::PullRequests => call_write::<O>(&env, &input).await,
        crate::codes::ForgeListKind::Issues => rpc::call::<O>(&env, &input).await,
    };
    invalidate(kind);
    match answer {
        Ok(_) => ReviewWriteResult::default(),
        Err(failure) => ReviewWriteResult {
            error: Some(failure.code),
            reason: failure.text("reason").map(str::to_owned),
            failure: failure
                .text("reason")
                .and_then(s1_protocol::source_control::SourceControlFailureReason::parse)
                .bridge(),
            retry_at: failure.retry_at(),
        },
    }
}

pub async fn read<O: Op, V: rpc::Fallible + From<O::Output>>(
    target: ForgeTargetView,
    params: impl FnOnce(s1_protocol::forge_list::ForgeListTarget) -> O::Params,
) -> V {
    let env = target.env_id.clone();
    let Some(target) = target.target() else {
        return V::failed(FailureCode::InvalidParams.into());
    };
    rpc::read::<O, V>(&env, &params(target), V::from).await
}

pub async fn checked<O, V>(
    target: ForgeTargetView,
    params: impl FnOnce(s1_protocol::forge_list::ForgeListTarget) -> O::Params,
    table: &'static crate::reads::Table<V>,
    key: Option<String>,
    weight: impl FnOnce(&V) -> Option<usize>,
) -> V
where
    O: s1_protocol::Op + 'static,
    V: rpc::Fallible + From<O::Output> + Clone + 'static,
{
    let env = target.env_id.clone();
    let Some(target) = target.target() else {
        return V::failed(FailureCode::InvalidParams.into());
    };
    crate::reads::checked::<O, _>(
        table,
        key,
        &env,
        params(target),
        |result| result.map(V::from).unwrap_or_else(V::failed),
        weight,
    )
    .await
}

macro_rules! review_load {
    ($name:ident, $source:ident, $view:ident) => {
        #[derive(Debug, Clone, PartialEq, Default, JsObject)]
        pub struct $name {
            pub error: Option<FailureCode>,
            pub value: Option<$view>,
        }
        rpc::fallible!($name);
        impl From<r::$source> for $name {
            fn from(value: r::$source) -> Self {
                Self {
                    error: None,
                    value: Some(value.into()),
                }
            }
        }
    };
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CheckLogView {
    pub name: String,
    pub url: Option<String>,
    pub log: Option<String>,
}

view_from!(s1_protocol::pull_request::tools::CheckLog => CheckLogView { name, url, log });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CheckLogsView {
    pub checks: Vec<CheckLogView>,
}

view_from!(r::CheckLogs => CheckLogsView { checks });
review_load!(CheckLogsLoad, CheckLogs, CheckLogsView);
review_load!(FilesViewedLoad, FilesViewed, FilesViewedView);
review_load!(ForgeCandidatesLoad, ForgeCandidates, ForgeCandidatesView);
review_load!(
    ForgeLinkedThreadsLoad,
    ForgeLinkedThreads,
    ForgeLinkedThreadsView
);
review_load!(IssueTimelineLoad, IssueTimeline, IssueTimelineView);
review_load!(
    PullRequestActivityLoad,
    PullRequestActivity,
    PullRequestActivityView
);
review_load!(PullRequestDiffLoad, PullRequestDiff, PullRequestDiffView);
