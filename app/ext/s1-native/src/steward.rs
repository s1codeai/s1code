use nsh_core::prelude::*;
use s1_protocol::ids::{ProjectId, ProposalId};
use s1_protocol::ops::{
    StewardAsk, StewardConfigure, StewardGet, StewardMemoryUpdate, StewardPatrolRun,
    StewardProposalAct,
};
use s1_protocol::steward::{
    IssueTriage, LocalHealthCode, Proposal, ProposalActionKind, ProposalPayload, ProposalStatus,
    StewardAskParams, StewardConfigureParams, StewardDigest, StewardGetParams, StewardMemoryFiles,
    StewardMemoryTarget, StewardMemoryUpdateParams, StewardPatrolReport, StewardPatrolRunParams,
    StewardRecord, StewardState, StewardStatus, StewardSummary, TriagePriority,
};

use crate::actions;
use crate::bridge::{ActionResult, Bridge};
use crate::codes::FailureCode;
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
pub struct StewardConfigureOptions {
    pub enabled: Option<bool>,
    pub agent_id: Option<String>,
    pub patrol_interval_minutes: Option<u32>,
    pub weekdays: Option<Vec<u32>>,
    pub triage_enabled: Option<bool>,
    pub auto_approve: Option<Vec<ProposalActionKindView>>,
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
    }
}

fn set_pull_request_payload(
    view: &mut ProposalView,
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

fn apply_pull_request_payload(view: &mut ProposalView, payload: ProposalPayload) {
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
        | ProposalPayload::LocalHealth { .. } => {}
    }
}

fn apply_payload(view: &mut ProposalView, payload: ProposalPayload) {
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
        pr @ (ProposalPayload::FailedCi { .. }
        | ProposalPayload::StalePullRequest { .. }
        | ProposalPayload::ConflictingPullRequest { .. }
        | ProposalPayload::ReviewRequested { .. }) => apply_pull_request_payload(view, pr),
    }
}

pub fn proposal(env_id: &str, value: Proposal) -> ProposalView {
    let mut view = ProposalView {
        proposal_id: value.proposal_id.bridge(),
        env_id: env_id.to_owned(),
        project_id: value.project_id.bridge(),
        fingerprint: value.fingerprint,
        action_kind: value.action_kind.into(),
        payload_kind: ProposalPayloadKindView::MergedBranch,
        status: value.status.into(),
        snoozed_until: value.snoozed_until.bridge(),
        child_thread_id: value.child_thread_id.bridge(),
        error_code: value.error_code,
        first_seen_at: value.first_seen_at.bridge(),
        last_seen_at: value.last_seen_at.bridge(),
        updated_at: value.updated_at.bridge(),
        ..ProposalView::default()
    };
    apply_payload(&mut view, value.payload);
    view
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

pub async fn configure(
    env_id: &str,
    project_id: String,
    options: StewardConfigureOptions,
) -> StewardStateView {
    if let Err(failure) = rpc::environment(env_id) {
        return state_failed(failure.code);
    }
    let weekdays = match options.weekdays {
        Some(days) => {
            let parsed: Option<Vec<u8>> = days
                .into_iter()
                .map(|day| u8::try_from(day).ok().filter(|value| *value <= 6))
                .collect();
            let Some(parsed) = parsed else {
                return state_failed(FailureCode::InvalidParams);
            };
            Some(parsed)
        }
        None => None,
    };
    let agent_id = options.agent_id.map(|id| {
        let trimmed = id.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });
    let params = StewardConfigureParams {
        project_id: ProjectId::from_raw(project_id),
        enabled: options.enabled,
        agent_id,
        patrol_interval_minutes: options.patrol_interval_minutes,
        weekdays,
        triage_enabled: options.triage_enabled,
        auto_approve: options
            .auto_approve
            .map(|list| list.into_iter().map(Into::into).collect()),
    };
    match rpc::call::<StewardConfigure>(env_id, &params).await {
        Ok(state) => state_view(env_id, state),
        Err(failure) => state_failed(failure.code),
    }
}

pub async fn patrol(env_id: &str, project_id: String) -> StewardPatrolReportView {
    match rpc::call::<StewardPatrolRun>(
        env_id,
        &StewardPatrolRunParams {
            project_id: ProjectId::from_raw(project_id),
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
