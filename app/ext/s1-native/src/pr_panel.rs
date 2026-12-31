use std::num::NonZeroU32;

use nsh_core::prelude::*;
use s1_client_core::links::LinkChange;
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    PullRequestPanelAct, PullRequestPanelGet, PullRequestPanelStackGet, PullRequestStackRebase,
    ThreadWatchPullRequest,
};
use s1_protocol::pull_request::panel::{
    PullRequestPanel, PullRequestPanelAction, PullRequestPanelActionRequest,
    PullRequestPanelCommit, PullRequestPanelRequest, PullRequestPanelReview, PullRequestPanelStack,
    PullRequestPanelStackLayer, PullRequestPanelTarget, PullRequestStackRebaseRequest,
};
use s1_protocol::pull_request::{PullRequestCheck, PullRequestStackHead, ThreadPullRequestKey};

use crate::actions;
use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{
    FailureCode, PullRequestCheckStatus, PullRequestChecksState, PullRequestMergeMethod,
    PullRequestMergeability, PullRequestPanelStackKind, PullRequestPanelTab, PullRequestState,
};
use crate::rpc;

#[derive(Debug, Clone, JsObject)]
pub struct PullRequestPanelKey {
    pub host: String,
    pub repository: String,
    pub number: u32,
}

impl PullRequestPanelKey {
    fn target(self, thread_id: String) -> Option<PullRequestPanelTarget> {
        Some(PullRequestPanelTarget {
            thread_id: ThreadId::from_raw(thread_id),
            key: ThreadPullRequestKey {
                host: self.host,
                repository: self.repository,
                number: NonZeroU32::new(self.number)?,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PanelCheckView {
    pub name: String,
    pub status: PullRequestCheckStatus,
    pub description: Option<String>,
    pub url: Option<String>,
    pub required: Option<bool>,
    pub placeholder: Option<bool>,
    pub run_id: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

view_from!(PullRequestCheck => PanelCheckView { name, status, description, url, required, placeholder, run_id, started_at, completed_at });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PanelCommitView {
    pub sha: String,
    pub title: String,
    pub author: Option<String>,
}

view_from!(PullRequestPanelCommit => PanelCommitView { sha, title, author });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PanelReviewView {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    pub state: Option<String>,
    pub path: Option<String>,
    pub line: Option<u32>,
}

view_from!(PullRequestPanelReview => PanelReviewView { id, author, body, created_at, state, path, line });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestPanelView {
    pub permissions: Option<crate::review::ReviewPermissionsView>,
    pub author: Option<String>,
    pub avatar_url: Option<String>,
    pub updated_at: Option<String>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub changed_files: Option<u32>,
    pub comment_count: Option<u32>,

    pub title: String,
    pub body: Option<String>,
    pub state: PullRequestState,
    pub is_draft: bool,
    pub head_branch: String,
    pub base_branch: String,
    pub checks_state: Option<PullRequestChecksState>,
    pub review_decision: Option<crate::codes::PullRequestReviewDecision>,
    pub mergeability: Option<PullRequestMergeability>,
    pub head_sha: Option<String>,
    pub merge_methods: Vec<PullRequestMergeMethod>,
    pub can_mark_ready: bool,
    pub can_merge: Option<bool>,
    pub checks: Vec<PanelCheckView>,
    pub checks_complete: Option<bool>,
    pub in_merge_queue: Option<bool>,
    pub can_wait_to_merge: Option<bool>,
    pub can_update_branch: Option<bool>,
    pub behind_by: Option<u32>,
    pub commit_count: Option<u32>,
    pub unresolved_threads: Option<u32>,
    pub focus: Option<crate::codes::PullRequestFocus>,
    pub reasons: Vec<crate::codes::PullRequestFocus>,
    pub version: Option<String>,
    pub patch: Option<String>,
    pub commits: Vec<PanelCommitView>,
    pub reviews: Vec<PanelReviewView>,
    pub next_cursor: Option<String>,
}

impl From<PullRequestPanel> for PullRequestPanelView {
    fn from(panel: PullRequestPanel) -> Self {
        let reasons = s1_client_core::pull_requests::panel_reasons(&panel);
        let can_merge = s1_client_core::pull_requests::can_merge(&panel);
        let (author, avatar_url) = panel
            .snapshot
            .author
            .map(|actor| (actor.login, actor.avatar_url))
            .unzip();
        Self {
            can_merge: Some(can_merge),
            focus: reasons.first().copied().bridge(),
            reasons: reasons.bridge(),
            version: panel.version,
            checks_complete: panel.checks_complete,
            in_merge_queue: panel.in_merge_queue,
            can_wait_to_merge: panel.can_wait_to_merge,
            can_update_branch: panel.can_update_branch,
            behind_by: panel.behind_by,
            commit_count: panel.commit_count,
            unresolved_threads: panel.unresolved_threads,
            permissions: panel.permissions.bridge(),
            author,
            avatar_url: avatar_url.flatten(),
            updated_at: panel.snapshot.updated_at,
            additions: panel.snapshot.additions,
            deletions: panel.snapshot.deletions,
            changed_files: panel.snapshot.changed_files,
            comment_count: panel.snapshot.comment_count,
            title: panel.snapshot.title,
            body: panel.body,
            state: panel.snapshot.state.into(),
            is_draft: panel.snapshot.is_draft,
            head_branch: panel.snapshot.head_branch,
            base_branch: panel.snapshot.base_branch,
            checks_state: panel.snapshot.checks_state.bridge(),
            review_decision: panel.snapshot.review_decision.bridge(),
            mergeability: panel.snapshot.mergeability.bridge(),
            head_sha: panel.head_sha,
            merge_methods: panel.merge_methods.bridge(),
            can_mark_ready: panel.can_mark_ready,
            checks: panel.checks.bridge(),
            patch: panel.patch,
            commits: panel.commits.bridge(),
            reviews: panel.reviews.bridge(),
            next_cursor: panel.next_cursor,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestPanelLoad {
    pub reason: Option<crate::codes::ForgeListFailureReason>,
    pub retry_at: Option<f64>,
    pub panel: Option<PullRequestPanelView>,
    pub error: Option<FailureCode>,
}

impl PullRequestPanelLoad {
    pub fn result(result: Result<Box<PullRequestPanel>, rpc::Failure>) -> Self {
        match result {
            Ok(panel) => Self {
                panel: Some((*panel).into()),
                error: None,
                reason: None,
                retry_at: None,
            },
            Err(error) => Self {
                panel: None,
                error: Some(error.code),
                retry_at: error.retry_at(),
                reason: error
                    .text("reason")
                    .and_then(s1_protocol::source_control::SourceControlFailureReason::parse)
                    .bridge(),
            },
        }
    }
}

pub async fn load(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    tab: PullRequestPanelTab,
    cursor: Option<String>,
    cache_key: Option<String>,
) -> PullRequestPanelLoad {
    let Some(target) = key.target(thread_id) else {
        return PullRequestPanelLoad::result(Err(FailureCode::InvalidParams.into()));
    };
    crate::reads::load_panel::<PullRequestPanelGet>(
        cache_key,
        env_id,
        PullRequestPanelRequest {
            target,
            tab: tab.into(),
            cursor,
        },
    )
    .await
}

pub async fn watch(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    watching: bool,
) -> ActionResult {
    let Some(target) = key.target(thread_id) else {
        return ActionResult::failed(FailureCode::InvalidParams);
    };
    let thread_id = target.thread_id.clone();
    let change = LinkChange::Watch {
        key: target.key.clone(),
        watching,
    };
    let params = s1_protocol::pull_request::ThreadWatchPullRequestParams { target, watching };
    actions::done(
        actions::change_link::<ThreadWatchPullRequest>(env_id, &thread_id, Some(change), &params)
            .await,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum PullRequestActionOutcome {
    Completed,
    Queued,
    Verify,
    Changed,
    Failed,
}

pub async fn act(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    action: PullRequestPanelAction,
    version: Option<String>,
) -> PullRequestActionOutcome {
    use PullRequestActionOutcome as Outcome;
    use s1_protocol::pull_request::PullRequestState;
    let Some(target) = key.target(thread_id) else {
        return Outcome::Failed;
    };
    let stack = matches!(action, PullRequestPanelAction::MergeStack { .. });
    let ready = matches!(action, PullRequestPanelAction::Ready);
    let merges = stack || matches!(action, PullRequestPanelAction::Merge { .. });
    let _merge = if !merges {
        None
    } else {
        let key = &target.key;
        let Some(flight) = s1_client_core::pull_requests::MergeFlight::start(
            env_id,
            &key.host,
            &key.repository,
            key.number,
        ) else {
            return Outcome::Verify;
        };
        Some(flight)
    };
    let request = PullRequestPanelActionRequest {
        target,
        action,
        expected_version: version,
    };
    let result = crate::review::call_write::<PullRequestPanelAct>(env_id, &request).await;
    crate::forge_list::invalidate(crate::codes::ForgeListKind::PullRequests);
    match result {
        Ok(result) if ready && !result.is_draft => Outcome::Completed,
        Ok(_) if !merges && !ready => Outcome::Completed,
        Ok(result) if result.state == PullRequestState::Merged => Outcome::Completed,
        Ok(result) if stack && result.state == PullRequestState::Open => Outcome::Queued,
        Ok(_) => Outcome::Verify,
        Err(error) if error.text("reason") == Some("stack_merge_pending") => Outcome::Verify,
        Err(error)
            if matches!(
                error.code,
                FailureCode::InsufficientScope | FailureCode::NotFound
            ) || matches!(
                error.text("reason"),
                Some("stack_merge_rejected" | "stack_permission" | "forbidden")
            ) =>
        {
            Outcome::Failed
        }
        Err(error) if error.code == FailureCode::InvalidParams => Outcome::Changed,
        Err(error)
            if error.text("reason").is_some_and(|reason| {
                reason != "unreachable"
                    && s1_protocol::source_control::SourceControlFailureReason::parse(reason)
                        .is_some()
            }) =>
        {
            Outcome::Failed
        }
        Err(_) => Outcome::Verify,
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestStackLayerView {
    pub number: u32,
    pub head_branch: String,
    pub state: PullRequestState,
    pub title: Option<String>,
    pub is_draft: bool,
    pub draft_known: bool,
    pub head_sha: Option<String>,
    pub depth: u32,
}

impl From<PullRequestPanelStackLayer> for PullRequestStackLayerView {
    fn from(entry: PullRequestPanelStackLayer) -> Self {
        Self {
            number: entry.layer.number.get(),
            head_branch: entry.layer.head_branch,
            state: entry.layer.state.into(),
            title: entry.layer.title,
            is_draft: entry.layer.is_draft == Some(true),
            draft_known: entry.layer.is_draft.is_some(),
            head_sha: entry.layer.head_sha,
            depth: entry.depth,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestPanelStackView {
    pub kind: PullRequestPanelStackKind,
    pub number: Option<u32>,
    pub base: String,
    pub layers: Vec<PullRequestStackLayerView>,
    pub fresh: bool,
}

impl From<PullRequestPanelStack> for PullRequestPanelStackView {
    fn from(stack: PullRequestPanelStack) -> Self {
        Self {
            kind: stack.kind.into(),
            number: stack.number.map(NonZeroU32::get),
            base: stack.base,
            layers: stack.layers.into_iter().map(Into::into).collect(),
            fresh: stack.fresh,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PullRequestStackLoad {
    pub stack: Option<PullRequestPanelStackView>,
    pub error: Option<FailureCode>,
}

rpc::fallible!(PullRequestStackLoad);

pub async fn load_stack(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
) -> PullRequestStackLoad {
    use rpc::Fallible;
    let Some(target) = key.target(thread_id) else {
        return PullRequestStackLoad::failed(FailureCode::InvalidParams.into());
    };
    read_stack(
        env_id,
        s1_protocol::pull_request::panel::PanelStackTarget::Thread(target),
    )
    .await
}

pub async fn read_stack(
    env_id: &str,
    target: s1_protocol::pull_request::panel::PanelStackTarget,
) -> PullRequestStackLoad {
    use rpc::Fallible;
    match rpc::call::<PullRequestPanelStackGet>(env_id, &target).await {
        Ok(stack) => PullRequestStackLoad {
            stack: stack.map(Into::into),
            error: None,
        },
        Err(error) => PullRequestStackLoad::failed(error),
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StackHeadView {
    pub number: u32,
    pub head_sha: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct MergePlanView {
    pub method: crate::codes::PullRequestMergeMethod,
    pub head_sha: String,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StackPinView {
    pub number: u32,
    pub base: String,
    pub heads: Vec<StackHeadView>,
}

impl StackPinView {
    pub fn into_pin(self) -> Option<(NonZeroU32, String, Vec<PullRequestStackHead>)> {
        let heads = self.heads.into_iter().map(|head| {
            Some(PullRequestStackHead {
                number: NonZeroU32::new(head.number)?,
                head_sha: head.head_sha,
            })
        });
        Some((
            NonZeroU32::new(self.number)?,
            self.base,
            heads.collect::<Option<_>>()?,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum StackRebaseError {
    Changed,
    Permission,
    Conflict,
    Git,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StackRebaseResult {
    pub completed: u32,
    pub number: Option<u32>,
    pub error: Option<StackRebaseError>,
}

pub async fn rebase_stack(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    pin: StackPinView,
) -> StackRebaseResult {
    let (Some(target), Some((stack_number, base, expected_stack_heads))) =
        (key.target(thread_id), pin.into_pin())
    else {
        return StackRebaseResult {
            error: Some(StackRebaseError::Failed),
            ..StackRebaseResult::default()
        };
    };
    let request = PullRequestStackRebaseRequest {
        target,
        stack_number,
        expected_stack_base: Some(base),
        expected_stack_heads,
    };
    let result = rpc::call::<PullRequestStackRebase>(env_id, &request).await;
    crate::forge_list::invalidate(crate::codes::ForgeListKind::PullRequests);
    match result {
        Ok(completed) => StackRebaseResult {
            completed,
            ..StackRebaseResult::default()
        },
        Err(error) => StackRebaseResult {
            completed: error.number("completed").unwrap_or_default(),
            number: error.number("number"),
            error: Some(match error.text("reason") {
                Some("stack_changed") => StackRebaseError::Changed,
                Some("stack_permission") => StackRebaseError::Permission,
                Some("stack_conflict") => StackRebaseError::Conflict,
                Some("stack_git") => StackRebaseError::Git,
                Some(_) | None => StackRebaseError::Failed,
            }),
        },
    }
}
