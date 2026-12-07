use std::num::NonZeroU32;

use nsh_core::prelude::*;
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{PullRequestPanelAct, PullRequestPanelGet};
use s1_protocol::pull_request::panel::{
    PullRequestPanel, PullRequestPanelAction, PullRequestPanelActionRequest,
    PullRequestPanelCommit, PullRequestPanelRequest, PullRequestPanelReview,
    PullRequestPanelTarget,
};
use s1_protocol::pull_request::{PullRequestCheck, ThreadPullRequestKey};

use crate::actions;
use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{
    FailureCode, PullRequestCheckStatus, PullRequestChecksState, PullRequestMergeMethod,
    PullRequestMergeability, PullRequestPanelTab, PullRequestState,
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
}

view_from!(PullRequestCheck => PanelCheckView { name, status, description, url });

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
    pub title: String,
    pub body: Option<String>,
    pub state: PullRequestState,
    pub is_draft: bool,
    pub head_branch: String,
    pub base_branch: String,
    pub checks_state: Option<PullRequestChecksState>,
    pub mergeability: Option<PullRequestMergeability>,
    pub head_sha: Option<String>,
    pub merge_methods: Vec<PullRequestMergeMethod>,
    pub can_mark_ready: bool,
    pub checks: Vec<PanelCheckView>,
    pub patch: Option<String>,
    pub commits: Vec<PanelCommitView>,
    pub reviews: Vec<PanelReviewView>,
    pub next_cursor: Option<String>,
}

impl From<PullRequestPanel> for PullRequestPanelView {
    fn from(panel: PullRequestPanel) -> Self {
        Self {
            title: panel.snapshot.title,
            body: panel.body,
            state: panel.snapshot.state.into(),
            is_draft: panel.snapshot.is_draft,
            head_branch: panel.snapshot.head_branch,
            base_branch: panel.snapshot.base_branch,
            checks_state: panel.snapshot.checks_state.bridge(),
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
    pub panel: Option<PullRequestPanelView>,
    pub error: Option<FailureCode>,
}

pub async fn load(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    tab: PullRequestPanelTab,
    cursor: Option<String>,
) -> PullRequestPanelLoad {
    let Some(target) = key.target(thread_id) else {
        return PullRequestPanelLoad {
            panel: None,
            error: Some(FailureCode::InvalidParams),
        };
    };
    match rpc::call::<PullRequestPanelGet>(
        env_id,
        &PullRequestPanelRequest {
            target,
            tab: tab.into(),
            cursor,
        },
    )
    .await
    {
        Ok(panel) => PullRequestPanelLoad {
            panel: Some((*panel).into()),
            error: None,
        },
        Err(error) => PullRequestPanelLoad {
            panel: None,
            error: Some(error.code),
        },
    }
}

pub async fn act(
    env_id: &str,
    thread_id: String,
    key: PullRequestPanelKey,
    action: PullRequestPanelAction,
) -> ActionResult {
    let Some(target) = key.target(thread_id) else {
        return ActionResult::failed(FailureCode::InvalidParams);
    };
    actions::perform::<PullRequestPanelAct>(
        env_id,
        &PullRequestPanelActionRequest { target, action },
    )
    .await
}
