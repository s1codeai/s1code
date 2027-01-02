use nsh_core::prelude::*;
use s1_client_core::TurnState;
use s1_protocol::checkpoint::CheckpointFile;
use s1_protocol::model::{
    DelegationResult, GitBranchChanges, GitLineChanges, GitStatus, PendingPermission, RemoteParent,
    ThreadSummary,
};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::pull_request::{
    GitStatusPullRequest, PullRequestMergeWait, ThreadPullRequestLink,
};
use s1_protocol::worktree::{ExactWorktreeBase, WorktreeBaseRef};

use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{
    ActionCode, BackgroundKind, CreationSource, DelegationStatus, InteractionMode,
    PendingRequestKind, PermissionMode, PullRequestChecksState, PullRequestPanelStackKind,
    PullRequestReviewDecision, PullRequestState, ThreadStatus, WorktreeRecovery, WorktreeSetup,
};
use crate::issues::ThreadIssueView;
use crate::workbench::GitRefView;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum WorkspaceMode {
    Root,
    Worktree,
    ExistingWorktree,
}

#[derive(Debug, Clone, JsObject)]
pub struct WorkspaceRequest {
    pub mode: WorkspaceMode,
    pub path: Option<String>,
    pub branch: Option<String>,
    pub base_ref: Option<GitRefView>,
    pub start_from_origin: Option<bool>,
    pub pull_request_checkout: Option<crate::pr_thread::PullRequestCheckoutView>,
}

fn exact_base(base: GitRefView) -> WorktreeBaseRef {
    WorktreeBaseRef::Exact(if base.remote {
        ExactWorktreeBase::Remote {
            ref_name: format!("refs/remotes/{}", base.name),
        }
    } else {
        ExactWorktreeBase::Local {
            ref_name: format!("refs/heads/{}", base.name),
        }
    })
}

impl TryFrom<WorkspaceRequest> for WorkspaceStrategy {
    type Error = crate::codes::FailureCode;

    fn try_from(workspace: WorkspaceRequest) -> Result<Self, Self::Error> {
        let WorkspaceRequest {
            mode,
            path,
            branch,
            base_ref,
            start_from_origin,
            pull_request_checkout,
        } = workspace;
        if let Some(checkout) = pull_request_checkout {
            return checkout.try_into();
        }
        Ok(match mode {
            WorkspaceMode::Root => Self::Root { branch },
            WorkspaceMode::Worktree => Self::Worktree {
                base_ref: base_ref.map_or_else(|| "".into(), exact_base),
                branch,
                start_from_origin,
            },
            WorkspaceMode::ExistingWorktree => Self::ExistingWorktree {
                worktree_path: path.unwrap_or_default(),
                branch,
            },
        })
    }
}

#[derive(Debug, Clone, Default, JsObject)]
pub struct MessageOptions {
    pub selection: Option<super::env::ModelSelectionView>,
    pub fresh_context: bool,
    pub title_seed: Option<String>,
    pub follow_up: Option<crate::codes::FollowUp>,
    pub draft_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WithdrawnMessage {
    pub result: ActionResult,
    pub fresh_context: bool,
}

#[derive(Debug, Clone, JsObject)]
pub struct ThreadOptions {
    pub command_id: Option<String>,
    pub initial_message: Option<String>,
    pub workspace: Option<WorkspaceRequest>,
    pub permission_mode: PermissionMode,
    pub interaction_mode: InteractionMode,
    pub model: String,
    pub effort: String,
    pub service_tier: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitStatusView {
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub dirty_files: u32,
    pub ahead: u32,
    pub behind: u32,
    pub has_upstream: bool,
    pub working_tree: Option<GitLineChangesView>,
    pub branch_changes: Option<GitBranchChangesView>,
    pub pr: Option<PullRequestView>,
    pub pr_lookup_failed: bool,
    pub refs_revision: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitLineChangesView {
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitBranchChangesView {
    pub base_ref: Option<String>,
    pub lines: GitLineChangesView,
}

view_from!(GitLineChanges => GitLineChangesView { insertions, deletions });
view_from!(GitBranchChanges => GitBranchChangesView { base_ref, lines });
impl Bridge<GitStatusView> for GitStatus {
    fn bridge(self) -> GitStatusView {
        GitStatusView {
            branch: self.branch,
            head_sha: self.head_sha,
            dirty_files: self.dirty_files,
            ahead: self.ahead,
            behind: self.behind,
            has_upstream: self.has_upstream,
            working_tree: self.working_tree.bridge(),
            branch_changes: self.branch_changes.bridge(),
            pr_lookup_failed: self.pr_lookup_failed,
            refs_revision: self.refs_revision.bridge(),
            pr: self
                .pr
                .as_deref()
                .and_then(GitStatusPullRequest::branch_link)
                .map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestView {
    pub host: String,
    pub repository: String,
    pub number: u32,
    pub url: String,
    pub title: Option<String>,
    pub state: Option<PullRequestState>,
    pub is_draft: bool,
    pub watching: bool,
    pub watched_head_sha: Option<String>,
    pub repairs: u32,
    pub focus: Option<crate::codes::PullRequestFocus>,
    pub synced_at: Option<String>,
    pub updated_at: Option<String>,
    pub comment_count: Option<u32>,
    pub checks_state: Option<PullRequestChecksState>,
    pub review_decision: Option<PullRequestReviewDecision>,
    pub source: Option<crate::codes::PullRequestLinkSource>,
    pub stack_kind: Option<PullRequestPanelStackKind>,
    pub stack_depth: Option<u32>,
    pub author: Option<String>,
    pub base_branch: Option<String>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub merge_wait: Option<PullRequestMergeWaitView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PullRequestMergeWaitView {
    pub method: crate::codes::PullRequestMergeMethod,
    pub head_sha: String,
    pub delete_branch: bool,
    pub stopped: Option<crate::codes::PullRequestMergeStop>,
}

view_from!(PullRequestMergeWait => PullRequestMergeWaitView { method, head_sha, delete_branch, stopped });

impl From<ThreadPullRequestLink> for PullRequestView {
    fn from(link: ThreadPullRequestLink) -> Self {
        Self {
            host: link.identity.key.host,
            repository: link.identity.key.repository,
            number: link.identity.key.number.get(),
            url: link.identity.url,
            state: link.snapshot.as_ref().map(|snapshot| snapshot.state.into()),
            is_draft: link
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.is_draft),
            watching: link.watch.is_some(),
            watched_head_sha: link
                .watch
                .as_ref()
                .or(link.ended_watch.as_ref())
                .and_then(|watch| watch.head_sha.clone()),
            repairs: link
                .watch
                .as_ref()
                .and_then(|watch| watch.repairs)
                .unwrap_or_default(),
            focus: link
                .snapshot
                .as_ref()
                .and_then(s1_client_core::pull_requests::snapshot_focus)
                .bridge(),
            updated_at: link.snapshot.as_ref().and_then(|s| s.updated_at.clone()),
            comment_count: link.snapshot.as_ref().and_then(|s| s.comment_count),
            synced_at: link
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.synced_at.clone()),
            checks_state: link.snapshot.as_ref().and_then(|s| s.checks_state).bridge(),
            review_decision: link
                .snapshot
                .as_ref()
                .and_then(|s| s.review_decision)
                .bridge(),
            author: link
                .snapshot
                .as_ref()
                .and_then(|s| s.author.as_ref())
                .map(|actor| actor.login.clone()),
            base_branch: link.snapshot.as_ref().map(|s| s.base_branch.clone()),
            additions: link.snapshot.as_ref().and_then(|s| s.additions),
            deletions: link.snapshot.as_ref().and_then(|s| s.deletions),
            title: link.snapshot.map(|snapshot| snapshot.title),
            source: Some(link.source.into()),
            stack_kind: None,
            stack_depth: None,
            merge_wait: link.merge_wait.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BranchDriftView {
    pub previous: String,
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DelegationResultView {
    pub status: DelegationStatus,
    pub preview: Option<String>,
    pub completed_at: f64,
}

view_from!(DelegationResult => DelegationResultView { status, preview, completed_at });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BackgroundWorkView {
    pub task_id: String,
    pub item_id: Option<String>,
    pub kind: BackgroundKind,
    pub label: Option<String>,
    pub command: Option<String>,
    pub progress: Option<String>,
    pub child_thread_id: Option<String>,
    pub pull_request_number: Option<f64>,
    pub started_at: Option<f64>,
    pub scheduled_at: Option<f64>,
    pub holds: bool,
    pub needs_user_action: bool,
}

impl From<s1_protocol::task::BackgroundWork> for BackgroundWorkView {
    fn from(work: s1_protocol::task::BackgroundWork) -> Self {
        Self {
            holds: work.holds(),
            needs_user_action: work.needs_user_action,
            task_id: work.task_id,
            item_id: work.item_id.map(s1_protocol::ids::ItemId::into_string),
            kind: work.kind.into(),
            label: work.label,
            command: work.command,
            progress: work.progress,
            child_thread_id: work.child_thread_id.bridge(),
            pull_request_number: work.pull_request_number.map(|number| number as f64),
            started_at: work.started_at.bridge(),
            scheduled_at: work.scheduled_at.bridge(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadListUpdate {
    pub reset: bool,
    pub threads: Vec<ThreadView>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectChatView {
    pub after: Vec<String>,
    pub quiet: bool,
    pub result: Option<String>,
    pub work: Option<crate::workstream::WorkPickView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RemoteParentView {
    pub environment_id: String,
    pub thread_id: String,
}

view_from!(RemoteParent => RemoteParentView { environment_id, thread_id });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ThreadView {
    pub configuring: bool,
    pub env_id: String,
    pub thread_id: String,
    pub project_id: String,
    pub parent_thread_id: Option<String>,
    pub remote_parent: Option<RemoteParentView>,
    pub delegation_result: Option<DelegationResultView>,
    pub workstream: Option<crate::workstream::WorkstreamView>,
    pub awaiting_slot: bool,
    pub project_chat: Option<ProjectChatView>,
    pub cloud: bool,
    pub cloud_url: Option<String>,
    pub title: String,
    pub agent_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
    pub permission_mode: PermissionMode,
    pub interaction_mode: InteractionMode,
    pub status: ThreadStatus,
    pub busy: bool,
    pub has_activity: bool,
    pub worktree_path: Option<String>,
    pub worktree_members: u32,
    pub worktree_removed: bool,
    pub worktree_setup: Option<WorktreeSetup>,
    pub handoff: Option<crate::peers::handoff::MoveView>,
    pub worktree_recovery: Option<WorktreeRecovery>,
    pub branch: Option<String>,
    pub branch_picker_available: bool,
    pub branch_picker_enabled: bool,
    pub branch_picker_name: Option<String>,
    pub branch_drift: Option<BranchDriftView>,
    pub git_status: Option<GitStatusView>,
    pub pull_requests: Vec<PullRequestView>,
    pub can_watch_pull_requests: bool,
    pub issues: Vec<ThreadIssueView>,
    pub context_updated_at: Option<f64>,
    pub pending_request: Option<PendingRequestKind>,
    pub pending_request_id: Option<String>,
    pub pending_question_preview: Option<String>,
    pub background: Vec<BackgroundWorkView>,
    pub background_waiting: bool,
    pub background_running: bool,
    pub waiting_on_user: bool,
    pub running_subagents: u32,
    pub relayed_children: Vec<String>,
    pub archived: bool,
    pub archived_at: Option<f64>,
    pub done: bool,
    pub pinned: bool,
    pub pinned_at: Option<f64>,
    pub creation_source: CreationSource,
    pub created_at: f64,
    pub latest_user_message_at: Option<f64>,
    pub run_started_at: Option<f64>,
    pub news_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ApprovalView {
    pub env_id: String,
    pub request_id: String,
    pub thread_id: String,
    pub item_id: Option<String>,
    pub action: ActionCode,
    pub title: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub cwd: Option<String>,
    pub offers_session: bool,
    pub scope_label: Option<String>,
    pub created_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TurnView {
    pub stop_reason: Option<crate::codes::StopReason>,
    pub turn_id: String,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub context_tokens: Option<f64>,
    pub context_window: Option<f64>,
    pub output_tokens: Option<f64>,
    pub stream_ms: Option<f64>,
    pub stream_tokens: Option<f64>,
    pub model_id: Option<String>,
    pub checkpoint_files: Option<Vec<CheckpointFileView>>,
}

view_from!(TurnState => TurnView {
    stop_reason,
    turn_id,
    started_at,
    ended_at,
    context_tokens,
    context_window,
    output_tokens,
    stream_ms,
    stream_tokens,
    model_id,
    checkpoint_files,
});

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct CheckpointFileView {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

view_from!(CheckpointFile => CheckpointFileView { path, additions, deletions });

pub fn thread(
    env_id: &str,
    t: &ThreadSummary,
    status: s1_protocol::model::ThreadStatus,
    worktree_members: u32,
) -> ThreadView {
    let background = s1_client_core::background::pending(t, status);
    ThreadView {
        background_waiting: s1_client_core::background::waiting(&background),
        background_running: s1_client_core::background::runs_agent(&background),
        waiting_on_user: s1_client_core::background::waits_on_user(&background),
        running_subagents: s1_client_core::background::running_subagents(t),
        relayed_children: s1_client_core::background::relayed_children(t)
            .into_iter()
            .map(s1_protocol::ids::ThreadId::into_string)
            .collect(),
        background: background.into_iter().map(Into::into).collect(),
        env_id: env_id.to_owned(),
        thread_id: t.thread_id.to_string(),
        project_id: t.project_id.to_string(),
        parent_thread_id: t.parent_thread_id.clone().bridge(),
        remote_parent: t.remote_parent.clone().bridge(),
        delegation_result: t.delegation_result.clone().bridge(),
        workstream: t.workstream.as_deref().cloned().map(Into::into),
        awaiting_slot: t.awaiting_slot,
        project_chat: t.project_chat.as_ref().map(|chat| ProjectChatView {
            after: chat.after.iter().map(ToString::to_string).collect(),
            quiet: chat.quiet,
            result: chat.result.clone(),
            work: chat.work.map(|work| crate::workstream::WorkPickView {
                row: work.row.into(),
                reason: work.reason.into(),
            }),
        }),
        cloud: t.cloud.is_some(),
        cloud_url: t.cloud.as_ref().map(|run| run.page().to_owned()),
        title: s1_protocol::context::plain_context_text(&t.title).into_owned(),
        agent_id: t.agent_id.clone(),
        model_id: t.model_id.clone(),
        effort: t.effort.clone(),
        service_tier: t.service_tier.clone(),
        permission_mode: t.permission_mode.into(),
        interaction_mode: t.interaction_mode.into(),
        status: status.into(),
        busy: status.is_busy(),
        has_activity: t.last_seq > 0,
        worktree_path: t.worktree_path.clone().filter(|path| !path.is_empty()),
        worktree_members,
        worktree_removed: t.worktree_removed,
        worktree_setup: t.worktree_setup.bridge(),
        handoff: t.handoff.as_deref().map(Into::into),
        worktree_recovery: s1_client_core::workspace::worktree_recovery(t).bridge(),
        branch: t.branch.clone(),
        branch_picker_available: s1_client_core::branch_picker::available(t),
        branch_picker_enabled: s1_client_core::branch_picker::can_pick(t, status),
        branch_picker_name: s1_client_core::branch_picker::displayed_branch(t).map(str::to_owned),
        branch_drift: s1_client_core::branch_picker::local_checkout_drift(t).map(
            |(previous, current)| BranchDriftView {
                previous: previous.to_owned(),
                current: current.to_owned(),
            },
        ),
        git_status: t.git_status.clone().bridge(),
        can_watch_pull_requests: t.can_watch_pull_requests(),
        pull_requests: s1_client_core::pull_requests::for_thread(t)
            .into_iter()
            .map(|entry| PullRequestView {
                stack_kind: entry.stack.bridge(),
                stack_depth: entry.stack.map(|_| entry.depth),
                ..entry.link.into()
            })
            .collect(),
        context_updated_at: t.context_updated_at.bridge(),
        issues: t.issues.iter().cloned().map(Into::into).collect(),
        pending_request: t
            .pending_request
            .as_ref()
            .map(|request| request.kind.into()),
        pending_request_id: t
            .pending_request
            .as_ref()
            .map(|request| request.request_id.to_string()),
        pending_question_preview: t
            .pending_request
            .as_ref()
            .and_then(|request| request.preview.clone()),
        archived: t.archived,
        archived_at: t.archived_at.bridge(),
        done: t.organization.is_done(),
        configuring: false,
        pinned: t.organization.pinned_at.is_some(),
        pinned_at: t.organization.pinned_at.bridge(),
        creation_source: t.creation_source.into(),
        created_at: t.created_at as f64,
        latest_user_message_at: t.latest_user_message_at.bridge(),
        run_started_at: t.run_started_at.bridge(),
        news_at: s1_client_core::background::news_at(t) as f64,
        updated_at: t.updated_at as f64,
    }
}

pub fn approval(env_id: &str, p: &PendingPermission) -> ApprovalView {
    ApprovalView {
        env_id: env_id.to_owned(),
        request_id: p.request_id.to_string(),
        thread_id: p.thread_id.to_string(),
        item_id: p.item_id.as_ref().map(ToString::to_string),
        action: p.action.into(),
        title: p.title.clone(),
        command: p.command.clone(),
        path: p.path.clone(),
        cwd: p.cwd.clone(),
        offers_session: p.scope.is_some(),
        scope_label: p.scope.as_ref().and_then(|s| s.label.clone()),
        created_at: p.created_at as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_command_keeps_the_transcript_id_separate_from_the_task() {
        let work = serde_json::from_value::<s1_protocol::task::BackgroundWork>(serde_json::json!({
            "task_id":"shell-1","kind":"command","item_id":"item-2"
        }))
        .unwrap();
        let view = BackgroundWorkView::from(work);
        assert_eq!(view.task_id, "shell-1");
        assert_eq!(view.item_id.as_deref(), Some("item-2"));
    }

    #[test]
    fn the_branch_can_be_changed_as_soon_as_the_chat_shows_its_turn_as_over() {
        use s1_protocol::model::ThreadStatus::{Completed, Running};
        let summary = serde_json::from_value::<ThreadSummary>(serde_json::json!({
            "thread_id":"thr_1", "project_id":"prj_1", "title":"Parser", "agent_id":"fake",
            "permission_mode":"approval-required", "status":"running", "last_seq":3,
            "branch":"main", "created_at":1, "updated_at":1
        }))
        .unwrap();
        for (shown, can_change) in [(Running, false), (Completed, true)] {
            let view = thread("local", &summary, shown, 0);
            assert_eq!(view.busy, !can_change);
            assert_eq!(view.branch_picker_enabled, can_change);
        }
    }
}
