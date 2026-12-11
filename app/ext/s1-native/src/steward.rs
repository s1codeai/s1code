use nsh_core::prelude::*;
use s1_protocol::ids::{ProjectId, ProposalId};
use s1_protocol::ops::{
    StewardAsk, StewardConfigure, StewardGet, StewardInterpret, StewardMemoryUpdate,
    StewardPatrolRun, StewardProposalAct,
};
use s1_protocol::schedule::TaskSchedule;
use s1_protocol::steward::{
    IssueTriage, LocalHealthCode, OverlappingThreadRef, Proposal, ProposalActionKind,
    ProposalPayload, ProposalStatus, StalledReason, StewardAskParams, StewardBriefingEntry,
    StewardBriefingMode, StewardConfigureParams, StewardDigest, StewardGetParams,
    StewardInterpretParams, StewardMemoryFiles, StewardMemoryTarget, StewardMemoryUpdateParams,
    StewardParserMode, StewardPatrolReport, StewardPatrolRunParams, StewardRecord,
    StewardSetupPreview, StewardState, StewardStatus, StewardSummary, StewardWatchCategory,
    TriagePriority,
};

use crate::actions;
use crate::bridge::{ActionResult, Bridge};
use crate::codes::{FailureCode, ScheduleKind};
use crate::rpc;

macro_rules! steward_enum {
    ($(#[$meta:meta])* $view:ident = $proto:ident { $($(#[$vmeta:meta])* $variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
        pub enum $view {
            $($(#[$vmeta])* $variant,)+
        }

        impl From<$proto> for $view {
            fn from(value: $proto) -> Self {
                match value {
                    $($proto::$variant => Self::$variant),+
                }
            }
        }

        impl From<$view> for $proto {
            fn from(value: $view) -> Self {
                match value {
                    $($view::$variant => Self::$variant),+
                }
            }
        }

        impl Bridge<$view> for $proto {
            fn bridge(self) -> $view {
                self.into()
            }
        }
    };
}

steward_enum!(
    StewardStatusView = StewardStatus {
        Disabled,
        Idle,
        Patrolling,
        NeedsAttention,
        McpUnsupported,
    }
);

steward_enum!(
    #[derive(Default)]
    ProposalActionKindView = ProposalActionKind {
        #[default]
        DeleteMergedBranch,
        RemoveStaleWorktree,
        ClearBuildCaches,
        CloseStalePullRequest,
        FixFailedCi,
        RebaseConflictingPullRequest,
        ReviewRequestedPullRequest,
        TriageNewIssue,
        CheckLocalHealth,
        ReviewUncommittedThread,
        ResolveFileOverlap,
        PublishUnpushedBranch,
        ResumeStalledThread,
    }
);

steward_enum!(
    #[derive(Default)]
    ProposalStatusView = ProposalStatus {
        #[default]
        Open,
        Executing,
        Executed,
        AutoExecuted,
        Dismissed,
        Snoozed,
        Resolved,
        Failed,
    }
);

steward_enum!(
    LocalHealthCodeView = LocalHealthCode {
        DiskPressure,
        AgentUpdateAvailable,
        ActiveTerminals,
    }
);

steward_enum!(
    TriagePriorityView = TriagePriority {
        Low,
        Medium,
        High,
        Urgent,
    }
);

steward_enum!(
    StewardWatchCategoryView = StewardWatchCategory {
        UncommittedThreads,
        FileOverlaps,
        UnpushedBranches,
        StalledThreads,
        PullRequestAlerts,
        RepoCleanup,
        PullRequestInbox,
        IssueTriage,
        LocalHealth,
    }
);

steward_enum!(
    #[derive(Default)]
    StewardBriefingModeView = StewardBriefingMode {
        #[default]
        Deterministic,
        Synthesized,
    }
);

steward_enum!(
    StalledReasonView = StalledReason {
        WaitingApproval,
        WaitingQuestion,
        FailedTurn,
    }
);

steward_enum!(
    #[derive(Default)]
    StewardParserModeView = StewardParserMode {
        Model,
        #[default]
        RuleFallback,
    }
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PropEnum)]
pub enum ProposalPayloadKindView {
    #[default]
    MergedBranch,
    StaleWorktree,
    BuildCaches,
    FailedCi,
    StalePullRequest,
    ConflictingPullRequest,
    ReviewRequested,
    NewIssue,
    LocalHealth,
    UncommittedThread,
    FileOverlap,
    UnpushedBranch,
    StalledThread,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardReportScheduleView {
    pub kind: ScheduleKind,
    pub run_at: Option<f64>,
    pub every_ms: Option<f64>,
    pub time_of_day: Option<String>,
    pub weekdays: Vec<u32>,
}

impl From<TaskSchedule> for StewardReportScheduleView {
    fn from(value: TaskSchedule) -> Self {
        match value {
            TaskSchedule::Once { run_at } => Self {
                kind: ScheduleKind::Once,
                run_at: Some(run_at as f64),
                every_ms: None,
                time_of_day: None,
                weekdays: Vec::new(),
            },
            TaskSchedule::Interval { every_ms } => Self {
                kind: ScheduleKind::Interval,
                run_at: None,
                every_ms: Some(every_ms as f64),
                time_of_day: None,
                weekdays: Vec::new(),
            },
            TaskSchedule::FixedTime {
                time_of_day,
                weekdays,
            } => Self {
                kind: ScheduleKind::FixedTime,
                run_at: None,
                every_ms: None,
                time_of_day: Some(time_of_day),
                weekdays: weekdays.into_iter().map(u32::from).collect(),
            },
        }
    }
}

impl TryFrom<StewardReportScheduleView> for TaskSchedule {
    type Error = FailureCode;

    fn try_from(value: StewardReportScheduleView) -> Result<Self, Self::Error> {
        match value.kind {
            ScheduleKind::Once => {
                let run_at = value
                    .run_at
                    .filter(|ms| ms.is_finite() && *ms >= 0.0 && *ms <= i64::MAX as f64)
                    .ok_or(FailureCode::InvalidParams)?;
                Ok(TaskSchedule::Once {
                    run_at: run_at.round() as i64,
                })
            }
            ScheduleKind::Interval => {
                let every_ms = value
                    .every_ms
                    .filter(|ms| ms.is_finite() && *ms >= 0.0 && *ms <= u64::MAX as f64)
                    .ok_or(FailureCode::InvalidParams)?;
                Ok(TaskSchedule::Interval {
                    every_ms: every_ms.round() as u64,
                })
            }
            ScheduleKind::FixedTime => {
                let time_of_day = value.time_of_day.ok_or(FailureCode::InvalidParams)?;
                let weekdays = parse_weekdays(value.weekdays)?;
                Ok(TaskSchedule::FixedTime {
                    time_of_day,
                    weekdays,
                })
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct OverlappingThreadRefView {
    pub thread_id: String,
    pub thread_title: String,
    pub branch: Option<String>,
}

impl From<OverlappingThreadRef> for OverlappingThreadRefView {
    fn from(value: OverlappingThreadRef) -> Self {
        Self {
            thread_id: value.thread_id.bridge(),
            thread_title: value.thread_title,
            branch: value.branch,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StewardDigestView {
    pub env_id: String,
    pub project_id: String,
    pub generated_at: f64,
    pub open_count: u32,
    pub auto_executed_count: u32,
    pub failed_ci_count: u32,
    pub reclaimable_bytes: f64,
    pub stale_branch_count: u32,
    pub stale_worktree_count: u32,
    pub review_requested_count: u32,
    pub new_issue_count: u32,
    pub uncommitted_thread_count: u32,
    pub file_overlap_count: u32,
    pub unpushed_branch_count: u32,
    pub stalled_thread_count: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StewardSummaryView {
    pub env_id: String,
    pub project_id: String,
    pub enabled: bool,
    pub status: StewardStatusView,
    pub open_proposal_count: u32,
    pub thread_id: Option<String>,
    pub last_patrol_at: Option<f64>,
    pub next_patrol_at: Option<f64>,
    pub next_report_at: Option<f64>,
    pub instruction_preview: Option<String>,
    pub last_digest: Option<StewardDigestView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct IssueTriageView {
    pub priority: TriagePriorityView,
    pub duplicate_of: Option<u32>,
    pub summary: String,
    pub triaged_at: f64,
}

impl From<IssueTriage> for IssueTriageView {
    fn from(value: IssueTriage) -> Self {
        Self {
            priority: value.priority.into(),
            duplicate_of: value.duplicate_of,
            summary: value.summary,
            triaged_at: value.triaged_at.bridge(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ProposalPayloadView {
    pub payload_kind: ProposalPayloadKindView,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub remote_deleted: Option<bool>,
    pub path: Option<String>,
    pub bytes: Option<f64>,
    pub reason: Option<String>,
    pub pr_number: Option<u32>,
    pub issue_number: Option<u32>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub head_sha: Option<String>,
    pub head_ref: Option<String>,
    pub failed_checks: Vec<String>,
    pub inactive_days: Option<u32>,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub triage: Option<IssueTriageView>,
    pub health_code: Option<LocalHealthCodeView>,
    pub free_bytes: Option<f64>,
    pub agent_id: Option<String>,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub terminal_count: Option<u32>,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    pub dirty_files: Option<u32>,
    pub insertions: Option<u32>,
    pub deletions: Option<u32>,
    pub idle_minutes: Option<u32>,
    pub sample_paths: Vec<String>,
    pub paths: Vec<String>,
    pub total_overlap_files: Option<u32>,
    pub threads: Vec<OverlappingThreadRefView>,
    pub ahead_commits: Option<u32>,
    pub has_upstream: Option<bool>,
    pub stalled_reason: Option<StalledReasonView>,
    pub stalled_minutes: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ProposalView {
    pub proposal_id: String,
    pub env_id: String,
    pub project_id: String,
    pub fingerprint: String,
    pub action_kind: ProposalActionKindView,
    pub payload_kind: ProposalPayloadKindView,
    pub status: ProposalStatusView,
    pub snoozed_until: Option<f64>,
    pub child_thread_id: Option<String>,
    pub error_code: Option<String>,
    pub first_seen_at: f64,
    pub last_seen_at: f64,
    pub updated_at: f64,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub remote_deleted: Option<bool>,
    pub path: Option<String>,
    pub bytes: Option<f64>,
    pub reason: Option<String>,
    pub pr_number: Option<u32>,
    pub issue_number: Option<u32>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub head_sha: Option<String>,
    pub head_ref: Option<String>,
    pub failed_checks: Vec<String>,
    pub inactive_days: Option<u32>,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub triage: Option<IssueTriageView>,
    pub health_code: Option<LocalHealthCodeView>,
    pub free_bytes: Option<f64>,
    pub agent_id: Option<String>,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub terminal_count: Option<u32>,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    pub dirty_files: Option<u32>,
    pub insertions: Option<u32>,
    pub deletions: Option<u32>,
    pub idle_minutes: Option<u32>,
    pub sample_paths: Vec<String>,
    pub paths: Vec<String>,
    pub total_overlap_files: Option<u32>,
    pub threads: Vec<OverlappingThreadRefView>,
    pub ahead_commits: Option<u32>,
    pub has_upstream: Option<bool>,
    pub stalled_reason: Option<StalledReasonView>,
    pub stalled_minutes: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardBriefingEntryView {
    pub proposal_id: String,
    pub action_kind: ProposalActionKindView,
    pub payload: ProposalPayloadView,
}

impl From<StewardBriefingEntry> for StewardBriefingEntryView {
    fn from(value: StewardBriefingEntry) -> Self {
        Self {
            proposal_id: value.proposal_id.bridge(),
            action_kind: value.action_kind.into(),
            payload: value.payload.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StewardRecordView {
    pub env_id: String,
    pub project_id: String,
    pub enabled: bool,
    pub agent_id: Option<String>,
    pub patrol_interval_minutes: u32,
    pub weekdays: Vec<u32>,
    pub triage_enabled: bool,
    pub auto_approve: Vec<ProposalActionKindView>,
    pub thread_id: Option<String>,
    pub last_patrol_at: Option<f64>,
    pub next_patrol_at: Option<f64>,
    pub last_digest_at: Option<f64>,
    pub status: StewardStatusView,
    pub open_proposal_count: u32,
    pub updated_at: f64,
    pub instruction: Option<String>,
    pub watch_categories: Vec<StewardWatchCategoryView>,
    pub idle_threshold_minutes: u32,
    pub report_schedule: Option<StewardReportScheduleView>,
    pub timezone: String,
    pub next_report_at: Option<f64>,
    pub last_report_scheduled_for: Option<f64>,
    pub last_reported_digest_hash: Option<String>,
    pub briefing_mode: StewardBriefingModeView,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardMemoryView {
    pub soul: String,
    pub memory: String,
}

impl From<StewardMemoryFiles> for StewardMemoryView {
    fn from(value: StewardMemoryFiles) -> Self {
        Self {
            soul: value.soul,
            memory: value.memory,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardStateView {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub record: Option<StewardRecordView>,
    pub proposals: Vec<ProposalView>,
    pub digest: Option<StewardDigestView>,
    pub memory: Option<StewardMemoryView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardPatrolReportView {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub project_id: String,
    pub ran_at: f64,
    pub discovered: u32,
    pub resolved: u32,
    pub auto_executed: u32,
    pub triaged: u32,
    pub open_count: u32,
    pub digest: Option<StewardDigestView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardAskResultView {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardProposalResultView {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub proposal: Option<ProposalView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardInterpretInput {
    pub instruction: String,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardSetupPreviewView {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub instruction: String,
    pub watch_categories: Vec<StewardWatchCategoryView>,
    pub report_schedule: Option<StewardReportScheduleView>,
    pub timezone: String,
    pub idle_threshold_minutes: u32,
    pub auto_approve: Vec<ProposalActionKindView>,
    pub briefing_mode: StewardBriefingModeView,
    pub soul_directives: Vec<String>,
    pub parser_mode: StewardParserModeView,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardConfigureOptions {
    pub enabled: Option<bool>,
    pub agent_id: Option<String>,
    pub patrol_interval_minutes: Option<u32>,
    pub weekdays: Option<Vec<u32>>,
    pub triage_enabled: Option<bool>,
    pub auto_approve: Option<Vec<ProposalActionKindView>>,
    pub instruction: Option<String>,
    pub watch_categories: Option<Vec<StewardWatchCategoryView>>,
    pub idle_threshold_minutes: Option<u32>,
    pub report_schedule: Option<StewardReportScheduleView>,
    pub clear_report_schedule: Option<bool>,
    pub timezone: Option<String>,
    pub briefing_mode: Option<StewardBriefingModeView>,
    pub soul_directives: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct StewardPatrolInput {
    pub deliver_briefing: Option<bool>,
}

pub fn digest(env_id: &str, value: StewardDigest) -> StewardDigestView {
    StewardDigestView {
        env_id: env_id.to_owned(),
        project_id: value.project_id.bridge(),
        generated_at: value.generated_at.bridge(),
        open_count: value.open_count,
        auto_executed_count: value.auto_executed_count,
        failed_ci_count: value.failed_ci_count,
        reclaimable_bytes: value.reclaimable_bytes.bridge(),
        stale_branch_count: value.stale_branch_count,
        stale_worktree_count: value.stale_worktree_count,
        review_requested_count: value.review_requested_count,
        new_issue_count: value.new_issue_count,
        uncommitted_thread_count: value.uncommitted_thread_count,
        file_overlap_count: value.file_overlap_count,
        unpushed_branch_count: value.unpushed_branch_count,
        stalled_thread_count: value.stalled_thread_count,
    }
}

pub fn summary(env_id: &str, value: StewardSummary) -> StewardSummaryView {
    StewardSummaryView {
        env_id: env_id.to_owned(),
        project_id: value.project_id.bridge(),
        enabled: value.enabled,
        status: value.status.into(),
        open_proposal_count: value.open_proposal_count,
        thread_id: value.thread_id.bridge(),
        last_patrol_at: value.last_patrol_at.bridge(),
        next_patrol_at: value.next_patrol_at.bridge(),
        next_report_at: value.next_report_at.bridge(),
        instruction_preview: value.instruction_preview,
        last_digest: value.last_digest.map(|item| digest(env_id, item)),
    }
}

fn record(env_id: &str, value: StewardRecord) -> StewardRecordView {
    StewardRecordView {
        env_id: env_id.to_owned(),
        project_id: value.project_id.bridge(),
        enabled: value.enabled,
        agent_id: value.agent_id,
        patrol_interval_minutes: value.patrol_interval_minutes,
        weekdays: value.weekdays.into_iter().map(u32::from).collect(),
        triage_enabled: value.triage_enabled,
        auto_approve: value.auto_approve.into_iter().map(Into::into).collect(),
        thread_id: value.thread_id.bridge(),
        last_patrol_at: value.last_patrol_at.bridge(),
        next_patrol_at: value.next_patrol_at.bridge(),
        last_digest_at: value.last_digest_at.bridge(),
        status: value.status.into(),
        open_proposal_count: value.open_proposal_count,
        updated_at: value.updated_at.bridge(),
        instruction: value.instruction,
        watch_categories: value.watch_categories.into_iter().map(Into::into).collect(),
        idle_threshold_minutes: value.idle_threshold_minutes,
        report_schedule: value.report_schedule.map(Into::into),
        timezone: value.timezone,
        next_report_at: value.next_report_at.bridge(),
        last_report_scheduled_for: value.last_report_scheduled_for.bridge(),
        last_reported_digest_hash: value.last_reported_digest_hash,
        briefing_mode: value.briefing_mode.into(),
    }
}

fn set_pull_request_payload(
    view: &mut ProposalPayloadView,
    kind: ProposalPayloadKindView,
    pr_number: u32,
    title: String,
    url: String,
) {
    view.payload_kind = kind;
    view.pr_number = Some(pr_number);
    view.title = Some(title);
    view.url = Some(url);
}

fn apply_pull_request_payload(view: &mut ProposalPayloadView, payload: ProposalPayload) {
    match payload {
        ProposalPayload::FailedCi {
            pr_number,
            title,
            url,
            head_sha,
            failed_checks,
        } => {
            set_pull_request_payload(
                view,
                ProposalPayloadKindView::FailedCi,
                pr_number,
                title,
                url,
            );
            view.head_sha = Some(head_sha);
            view.failed_checks = failed_checks;
        }
        ProposalPayload::StalePullRequest {
            pr_number,
            title,
            url,
            inactive_days,
        } => {
            set_pull_request_payload(
                view,
                ProposalPayloadKindView::StalePullRequest,
                pr_number,
                title,
                url,
            );
            view.inactive_days = Some(inactive_days);
        }
        ProposalPayload::ConflictingPullRequest {
            pr_number,
            title,
            url,
            head_ref,
        } => {
            set_pull_request_payload(
                view,
                ProposalPayloadKindView::ConflictingPullRequest,
                pr_number,
                title,
                url,
            );
            view.head_ref = Some(head_ref);
        }
        ProposalPayload::ReviewRequested {
            pr_number,
            title,
            url,
            author,
        } => {
            set_pull_request_payload(
                view,
                ProposalPayloadKindView::ReviewRequested,
                pr_number,
                title,
                url,
            );
            view.author = author;
        }
        ProposalPayload::MergedBranch { .. }
        | ProposalPayload::StaleWorktree { .. }
        | ProposalPayload::BuildCaches { .. }
        | ProposalPayload::NewIssue { .. }
        | ProposalPayload::LocalHealth { .. }
        | ProposalPayload::UncommittedThread { .. }
        | ProposalPayload::FileOverlap { .. }
        | ProposalPayload::UnpushedBranch { .. }
        | ProposalPayload::StalledThread { .. } => {}
    }
}

fn apply_activity_payload(view: &mut ProposalPayloadView, payload: ProposalPayload) {
    match payload {
        ProposalPayload::UncommittedThread {
            thread_id,
            thread_title,
            branch,
            worktree_path,
            dirty_files,
            insertions,
            deletions,
            idle_minutes,
            sample_paths,
        } => {
            view.payload_kind = ProposalPayloadKindView::UncommittedThread;
            view.thread_id = Some(thread_id.bridge());
            view.thread_title = Some(thread_title);
            view.branch = branch;
            view.path = worktree_path;
            view.dirty_files = Some(dirty_files);
            view.insertions = Some(insertions);
            view.deletions = Some(deletions);
            view.idle_minutes = Some(idle_minutes);
            view.sample_paths = sample_paths;
        }
        ProposalPayload::FileOverlap {
            paths,
            total_overlap_files,
            threads,
        } => {
            view.payload_kind = ProposalPayloadKindView::FileOverlap;
            view.paths = paths;
            view.total_overlap_files = Some(total_overlap_files);
            view.threads = threads.into_iter().map(Into::into).collect();
        }
        ProposalPayload::UnpushedBranch {
            thread_id,
            thread_title,
            branch,
            worktree_path,
            ahead_commits,
            has_upstream,
            idle_minutes,
        } => {
            view.payload_kind = ProposalPayloadKindView::UnpushedBranch;
            view.thread_id = Some(thread_id.bridge());
            view.thread_title = Some(thread_title);
            view.branch = Some(branch);
            view.path = worktree_path;
            view.ahead_commits = Some(ahead_commits);
            view.has_upstream = Some(has_upstream);
            view.idle_minutes = Some(idle_minutes);
        }
        ProposalPayload::StalledThread {
            thread_id,
            thread_title,
            reason,
            stalled_minutes,
        } => {
            view.payload_kind = ProposalPayloadKindView::StalledThread;
            view.thread_id = Some(thread_id.bridge());
            view.thread_title = Some(thread_title);
            view.stalled_reason = Some(reason.into());
            view.stalled_minutes = Some(stalled_minutes);
        }
        ProposalPayload::MergedBranch { .. }
        | ProposalPayload::StaleWorktree { .. }
        | ProposalPayload::BuildCaches { .. }
        | ProposalPayload::FailedCi { .. }
        | ProposalPayload::StalePullRequest { .. }
        | ProposalPayload::ConflictingPullRequest { .. }
        | ProposalPayload::ReviewRequested { .. }
        | ProposalPayload::NewIssue { .. }
        | ProposalPayload::LocalHealth { .. } => {}
    }
}

impl From<ProposalPayload> for ProposalPayloadView {
    fn from(payload: ProposalPayload) -> Self {
        let mut view = Self::default();
        match payload {
            ProposalPayload::MergedBranch {
                branch,
                base_ref,
                remote_deleted,
            } => {
                view.payload_kind = ProposalPayloadKindView::MergedBranch;
                view.branch = Some(branch);
                view.base_ref = base_ref;
                view.remote_deleted = Some(remote_deleted);
            }
            ProposalPayload::StaleWorktree {
                path,
                branch,
                bytes,
                reason,
            } => {
                view.payload_kind = ProposalPayloadKindView::StaleWorktree;
                view.path = Some(path);
                view.branch = branch;
                view.bytes = Some(bytes.bridge());
                view.reason = Some(reason);
            }
            ProposalPayload::BuildCaches { path, bytes } => {
                view.payload_kind = ProposalPayloadKindView::BuildCaches;
                view.path = Some(path);
                view.bytes = Some(bytes.bridge());
            }
            ProposalPayload::NewIssue {
                issue_number,
                title,
                url,
                labels,
                triage,
            } => {
                view.payload_kind = ProposalPayloadKindView::NewIssue;
                view.issue_number = Some(issue_number);
                view.title = Some(title);
                view.url = Some(url);
                view.labels = labels;
                view.triage = triage.map(Into::into);
            }
            ProposalPayload::LocalHealth {
                code,
                free_bytes,
                agent_id,
                current_version,
                latest_version,
                terminal_count,
            } => {
                view.payload_kind = ProposalPayloadKindView::LocalHealth;
                view.health_code = Some(code.into());
                view.free_bytes = free_bytes.bridge();
                view.agent_id = agent_id;
                view.current_version = current_version;
                view.latest_version = latest_version;
                view.terminal_count = terminal_count;
            }
            activity @ (ProposalPayload::UncommittedThread { .. }
            | ProposalPayload::FileOverlap { .. }
            | ProposalPayload::UnpushedBranch { .. }
            | ProposalPayload::StalledThread { .. }) => apply_activity_payload(&mut view, activity),
            pr @ (ProposalPayload::FailedCi { .. }
            | ProposalPayload::StalePullRequest { .. }
            | ProposalPayload::ConflictingPullRequest { .. }
            | ProposalPayload::ReviewRequested { .. }) => apply_pull_request_payload(&mut view, pr),
        }
        view
    }
}

pub fn proposal(env_id: &str, value: Proposal) -> ProposalView {
    let payload = ProposalPayloadView::from(value.payload);
    ProposalView {
        proposal_id: value.proposal_id.bridge(),
        env_id: env_id.to_owned(),
        project_id: value.project_id.bridge(),
        fingerprint: value.fingerprint,
        action_kind: value.action_kind.into(),
        payload_kind: payload.payload_kind,
        status: value.status.into(),
        snoozed_until: value.snoozed_until.bridge(),
        child_thread_id: value.child_thread_id.bridge(),
        error_code: value.error_code,
        first_seen_at: value.first_seen_at.bridge(),
        last_seen_at: value.last_seen_at.bridge(),
        updated_at: value.updated_at.bridge(),
        branch: payload.branch,
        base_ref: payload.base_ref,
        remote_deleted: payload.remote_deleted,
        path: payload.path,
        bytes: payload.bytes,
        reason: payload.reason,
        pr_number: payload.pr_number,
        issue_number: payload.issue_number,
        title: payload.title,
        url: payload.url,
        head_sha: payload.head_sha,
        head_ref: payload.head_ref,
        failed_checks: payload.failed_checks,
        inactive_days: payload.inactive_days,
        author: payload.author,
        labels: payload.labels,
        triage: payload.triage,
        health_code: payload.health_code,
        free_bytes: payload.free_bytes,
        agent_id: payload.agent_id,
        current_version: payload.current_version,
        latest_version: payload.latest_version,
        terminal_count: payload.terminal_count,
        thread_id: payload.thread_id,
        thread_title: payload.thread_title,
        dirty_files: payload.dirty_files,
        insertions: payload.insertions,
        deletions: payload.deletions,
        idle_minutes: payload.idle_minutes,
        sample_paths: payload.sample_paths,
        paths: payload.paths,
        total_overlap_files: payload.total_overlap_files,
        threads: payload.threads,
        ahead_commits: payload.ahead_commits,
        has_upstream: payload.has_upstream,
        stalled_reason: payload.stalled_reason,
        stalled_minutes: payload.stalled_minutes,
    }
}

fn state_view(env_id: &str, state: StewardState) -> StewardStateView {
    StewardStateView {
        ok: true,
        code: None,
        record: Some(record(env_id, state.record)),
        proposals: state
            .proposals
            .into_iter()
            .map(|item| proposal(env_id, item))
            .collect(),
        digest: state.digest.map(|item| digest(env_id, item)),
        memory: Some(state.memory.into()),
    }
}

fn state_failed(code: FailureCode) -> StewardStateView {
    StewardStateView {
        ok: false,
        code: Some(code),
        ..StewardStateView::default()
    }
}

fn patrol_view(env_id: &str, report: StewardPatrolReport) -> StewardPatrolReportView {
    StewardPatrolReportView {
        ok: true,
        code: None,
        project_id: report.project_id.bridge(),
        ran_at: report.ran_at.bridge(),
        discovered: report.discovered,
        resolved: report.resolved,
        auto_executed: report.auto_executed,
        triaged: report.triaged,
        open_count: report.open_count,
        digest: report.digest.map(|item| digest(env_id, item)),
    }
}

fn preview_view(preview: StewardSetupPreview) -> StewardSetupPreviewView {
    StewardSetupPreviewView {
        ok: true,
        code: None,
        instruction: preview.instruction,
        watch_categories: preview
            .watch_categories
            .into_iter()
            .map(Into::into)
            .collect(),
        report_schedule: preview.report_schedule.map(Into::into),
        timezone: preview.timezone,
        idle_threshold_minutes: preview.idle_threshold_minutes,
        auto_approve: preview.auto_approve.into_iter().map(Into::into).collect(),
        briefing_mode: preview.briefing_mode.into(),
        soul_directives: preview.soul_directives,
        parser_mode: preview.parser_mode.into(),
    }
}

fn parse_weekdays(days: Vec<u32>) -> Result<Vec<u8>, FailureCode> {
    days.into_iter()
        .map(|day| u8::try_from(day).ok().filter(|value| *value <= 6))
        .collect::<Option<Vec<u8>>>()
        .ok_or(FailureCode::InvalidParams)
}

fn optional_trimmed(value: Option<String>) -> Option<Option<String>> {
    value.map(|text| {
        let trimmed = text.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

pub async fn get(env_id: &str, project_id: String) -> StewardStateView {
    match rpc::call::<StewardGet>(
        env_id,
        &StewardGetParams {
            project_id: ProjectId::from_raw(project_id),
        },
    )
    .await
    {
        Ok(state) => state_view(env_id, state),
        Err(failure) => state_failed(failure.code),
    }
}

pub async fn interpret(
    env_id: &str,
    project_id: String,
    input: StewardInterpretInput,
) -> StewardSetupPreviewView {
    let params = StewardInterpretParams {
        project_id: ProjectId::from_raw(project_id),
        instruction: input.instruction,
        timezone: input
            .timezone
            .map(|tz| tz.trim().to_owned())
            .filter(|tz| !tz.is_empty()),
    };
    match rpc::call::<StewardInterpret>(env_id, &params).await {
        Ok(preview) => preview_view(preview),
        Err(failure) => StewardSetupPreviewView {
            ok: false,
            code: Some(failure.code),
            ..StewardSetupPreviewView::default()
        },
    }
}

pub async fn configure(
    env_id: &str,
    project_id: String,
    options: StewardConfigureOptions,
) -> StewardStateView {
    if let Err(failure) = rpc::environment(env_id) {
        return state_failed(failure.code);
    }
    let weekdays = match options.weekdays.map(parse_weekdays).transpose() {
        Ok(days) => days,
        Err(code) => return state_failed(code),
    };
    let report_schedule = if options.clear_report_schedule == Some(true) {
        Some(None)
    } else {
        match options
            .report_schedule
            .map(TaskSchedule::try_from)
            .transpose()
        {
            Ok(schedule) => schedule.map(Some),
            Err(code) => return state_failed(code),
        }
    };
    let params = StewardConfigureParams {
        project_id: ProjectId::from_raw(project_id),
        enabled: options.enabled,
        agent_id: optional_trimmed(options.agent_id),
        patrol_interval_minutes: options.patrol_interval_minutes,
        weekdays,
        triage_enabled: options.triage_enabled,
        auto_approve: options
            .auto_approve
            .map(|list| list.into_iter().map(Into::into).collect()),
        instruction: optional_trimmed(options.instruction),
        watch_categories: options
            .watch_categories
            .map(|list| list.into_iter().map(Into::into).collect()),
        idle_threshold_minutes: options.idle_threshold_minutes,
        report_schedule,
        timezone: options.timezone,
        briefing_mode: options.briefing_mode.map(Into::into),
        soul_directives: options.soul_directives,
    };
    match rpc::call::<StewardConfigure>(env_id, &params).await {
        Ok(state) => state_view(env_id, state),
        Err(failure) => state_failed(failure.code),
    }
}

pub async fn patrol(
    env_id: &str,
    project_id: String,
    options: Option<StewardPatrolInput>,
) -> StewardPatrolReportView {
    let deliver_briefing = options
        .and_then(|input| input.deliver_briefing)
        .unwrap_or(false);
    match rpc::call::<StewardPatrolRun>(
        env_id,
        &StewardPatrolRunParams {
            project_id: ProjectId::from_raw(project_id),
            deliver_briefing,
        },
    )
    .await
    {
        Ok(report) => patrol_view(env_id, report),
        Err(failure) => StewardPatrolReportView {
            ok: false,
            code: Some(failure.code),
            ..StewardPatrolReportView::default()
        },
    }
}

pub async fn act_proposal(
    env_id: &str,
    proposal_id: String,
    action: s1_protocol::steward::StewardProposalAction,
) -> StewardProposalResultView {
    let params = s1_protocol::steward::StewardProposalActParams {
        proposal_id: ProposalId::from_raw(proposal_id),
        action,
    };
    match rpc::call::<StewardProposalAct>(env_id, &params).await {
        Ok(item) => StewardProposalResultView {
            ok: true,
            code: None,
            proposal: Some(proposal(env_id, item)),
        },
        Err(failure) => StewardProposalResultView {
            ok: false,
            code: Some(failure.code),
            proposal: None,
        },
    }
}

pub async fn snooze_proposal(
    env_id: &str,
    proposal_id: String,
    until: f64,
) -> StewardProposalResultView {
    if let Err(failure) = rpc::environment(env_id) {
        return StewardProposalResultView {
            ok: false,
            code: Some(failure.code),
            proposal: None,
        };
    }
    if !until.is_finite() || until < 0.0 || until > i64::MAX as f64 {
        return StewardProposalResultView {
            ok: false,
            code: Some(FailureCode::InvalidParams),
            proposal: None,
        };
    }
    act_proposal(
        env_id,
        proposal_id,
        s1_protocol::steward::StewardProposalAction::Snooze {
            until: until.round() as i64,
        },
    )
    .await
}

pub async fn update_memory(
    env_id: &str,
    project_id: String,
    target: String,
    content: String,
) -> ActionResult {
    if let Err(failure) = rpc::environment(env_id) {
        return ActionResult::failed(failure.code);
    }
    let target = match target.as_str() {
        "soul" => StewardMemoryTarget::Soul,
        "memory" => StewardMemoryTarget::Memory,
        _ => return ActionResult::failed(FailureCode::InvalidParams),
    };
    let params = StewardMemoryUpdateParams {
        project_id: ProjectId::from_raw(project_id),
        target,
        content,
    };
    actions::perform::<StewardMemoryUpdate>(env_id, &params).await
}

pub async fn ask(env_id: &str, project_id: String, prompt: Option<String>) -> StewardAskResultView {
    let params = StewardAskParams {
        project_id: ProjectId::from_raw(project_id),
        prompt,
    };
    match rpc::call::<StewardAsk>(env_id, &params).await {
        Ok(thread) => StewardAskResultView {
            ok: true,
            code: None,
            thread_id: Some(thread.thread_id.into_string()),
        },
        Err(failure) => StewardAskResultView {
            ok: false,
            code: Some(failure.code),
            thread_id: None,
        },
    }
}
