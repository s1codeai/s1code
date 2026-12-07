use serde::{Deserialize, Serialize};

use crate::{ProjectId, RpcError, ThreadId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitStackedAction {
    Commit,
    Push,
    CreatePr,
    CommitPush,
    CommitPushPr,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRunStackedActionParams {
    pub action_id: String,
    pub cwd: String,
    pub action: GitStackedAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_branch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_branch: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm_default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_destination: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_paths: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRunStackedActionResult {
    pub action: GitStackedAction,
    pub branch: GitBranchStep,
    pub commit: GitCommitStep,
    pub push: GitPushStep,
    #[serde(default, skip_serializing_if = "GitPrStep::skipped")]
    pub pr: GitPrStep,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GitPrStep {
    Created {
        url: String,
        number: std::num::NonZeroU32,
        base_branch: String,
        head_branch: String,
        title: String,
    },
    OpenedExisting {
        url: String,
        number: std::num::NonZeroU32,
        base_branch: String,
        head_branch: String,
        title: String,
    },
    #[default]
    SkippedNotRequested,
}

impl GitPrStep {
    pub fn skipped(&self) -> bool {
        matches!(self, Self::SkippedNotRequested)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum GitBranchStep {
    Created { name: String },
    SkippedNotRequested,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GitCommitStep {
    Created { commit_sha: String, subject: String },
    SkippedNoChanges,
    SkippedNotRequested,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GitPushStep {
    Pushed {
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upstream_branch: Option<String>,
        set_upstream: bool,
    },
    SkippedNotRequested,
    SkippedUpToDate {
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upstream_branch: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitActionProgressPhase {
    Branch,
    Commit,
    Push,
    Pr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitActionProgressStream {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitActionProgressLabel {
    PreparingFeatureBranch,
    GeneratingCommitMessage,
    Committing,
    Pushing,
    GeneratingPrContent,
    CreatingPr,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitActionProgressEvent {
    pub action_id: String,
    pub cwd: String,
    pub action: GitStackedAction,
    #[serde(flatten)]
    pub progress: GitActionProgressKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum GitActionProgressKind {
    ActionStarted {
        phases: Vec<GitActionProgressPhase>,
    },
    PhaseStarted {
        phase: GitActionProgressPhase,
        label: GitActionProgressLabel,
    },
    HookStarted {
        hook_name: String,
    },
    HookOutput {
        hook_name: Option<String>,
        stream: GitActionProgressStream,
        text: String,
    },
    HookFinished {
        hook_name: String,
        exit_code: Option<i32>,
        duration_ms: Option<u64>,
    },
    ActionFinished {
        result: GitRunStackedActionResult,
    },
    ActionFailed {
        phase: Option<GitActionProgressPhase>,
        error: RpcError,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        created_branch: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsInitParams {
    pub cwd: String,
}
