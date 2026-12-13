use std::num::NonZeroU32;

use nsh_core::prelude::*;
use s1_protocol::ops::{GitPreparePullRequestThread, GitResolvePullRequest, WorkspaceStrategy};
use s1_protocol::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadMode, GitPullRequestRefInput,
    GitResolvedPullRequest,
};

use crate::codes::{FailureCode, PullRequestState};
use crate::rpc::{self, Failure};

#[derive(Debug, Clone, JsObject)]
pub struct ResolvedPullRequestView {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub base_branch: String,
    pub head_branch: String,
    pub state: PullRequestState,
}

impl From<GitResolvedPullRequest> for ResolvedPullRequestView {
    fn from(pr: GitResolvedPullRequest) -> Self {
        Self {
            number: pr.number.get(),
            title: pr.title,
            url: pr.url,
            base_branch: pr.base_branch,
            head_branch: pr.head_branch,
            state: pr.state.into(),
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct PullRequestCheckoutView {
    pub pull_request: ResolvedPullRequestView,
    pub branch: String,
    pub worktree_path: Option<String>,
    pub is_on_pull_request_head: bool,
}

impl TryFrom<PullRequestCheckoutView> for WorkspaceStrategy {
    type Error = FailureCode;

    fn try_from(checkout: PullRequestCheckoutView) -> Result<Self, FailureCode> {
        let pr = checkout.pull_request;
        Ok(Self::PullRequest {
            branch: checkout.branch,
            worktree_path: checkout.worktree_path,
            pull_request: Box::new(GitResolvedPullRequest {
                number: NonZeroU32::new(pr.number).ok_or(FailureCode::InvalidParams)?,
                title: pr.title,
                url: pr.url,
                base_branch: pr.base_branch,
                head_branch: pr.head_branch,
                state: pr.state.into(),
            }),
        })
    }
}

#[derive(Debug, Clone, Copy, PropEnum)]
pub enum PullRequestCheckoutMode {
    Local,
    Worktree,
}

#[derive(Debug, Clone, Copy, PropEnum)]
pub enum PullRequestThreadFailure {
    InvalidReference,
    WrongRepository,
    TrackedChanges,
    BranchInUse,
    HeadUnavailable,
    MissingTool,
    Unauthenticated,
}

impl PullRequestThreadFailure {
    fn of(failure: &Failure) -> Option<Self> {
        match failure.text("reason") {
            Some("invalid_reference") => Some(Self::InvalidReference),
            Some("wrong_repository") => Some(Self::WrongRepository),
            Some("tracked_changes") => Some(Self::TrackedChanges),
            Some("branch_in_use") => Some(Self::BranchInUse),
            Some("head_unavailable") => Some(Self::HeadUnavailable),
            Some("missing-tool") => Some(Self::MissingTool),
            Some("unauthenticated") => Some(Self::Unauthenticated),
            Some(_) | None => None,
        }
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct PullRequestResolutionView {
    pub checkout_threads: Vec<String>,
    pub head_sha: Option<String>,
    pub pull_request: Option<ResolvedPullRequestView>,
    pub error: Option<FailureCode>,
    pub reason: Option<PullRequestThreadFailure>,
}

#[derive(Debug, Clone, JsObject)]
pub struct PullRequestPreparationView {
    pub head_sha: Option<String>,
    pub checkout: Option<PullRequestCheckoutView>,
    pub error: Option<FailureCode>,
    pub reason: Option<PullRequestThreadFailure>,
}

pub async fn resolve(env_id: &str, cwd: String, reference: String) -> PullRequestResolutionView {
    match rpc::call::<GitResolvePullRequest>(env_id, &GitPullRequestRefInput { cwd, reference })
        .await
    {
        Ok(resolved) => PullRequestResolutionView {
            checkout_threads: crate::state::with_store(env_id, |store| {
                s1_client_core::forge_list::checkout_threads(store.env().threads(), &resolved)
                    .into_iter()
                    .map(|thread| thread.thread_id.to_string())
                    .collect()
            })
            .unwrap_or_default(),
            head_sha: resolved.head_sha,
            pull_request: Some(resolved.pull_request.into()),
            error: None,
            reason: None,
        },
        Err(failure) => PullRequestResolutionView {
            checkout_threads: Vec::new(),
            head_sha: None,
            pull_request: None,
            error: Some(failure.code),
            reason: PullRequestThreadFailure::of(&failure),
        },
    }
}

pub async fn prepare(
    env_id: &str,
    cwd: String,
    reference: String,
    mode: PullRequestCheckoutMode,
) -> PullRequestPreparationView {
    let mode = match mode {
        PullRequestCheckoutMode::Local => GitPreparePullRequestThreadMode::Local,
        PullRequestCheckoutMode::Worktree => GitPreparePullRequestThreadMode::Worktree,
    };
    let params = GitPreparePullRequestThreadInput {
        target: GitPullRequestRefInput { cwd, reference },
        mode,
        thread_id: None,
    };
    match rpc::call::<GitPreparePullRequestThread>(env_id, &params).await {
        Ok(result) => PullRequestPreparationView {
            head_sha: result.head_sha,
            checkout: Some(PullRequestCheckoutView {
                pull_request: result.pull_request.into(),
                branch: result.branch,
                worktree_path: result.worktree_path,
                is_on_pull_request_head: result.is_on_pull_request_head,
            }),
            error: None,
            reason: None,
        },
        Err(failure) => PullRequestPreparationView {
            head_sha: None,
            checkout: None,
            error: Some(failure.code),
            reason: PullRequestThreadFailure::of(&failure),
        },
    }
}
