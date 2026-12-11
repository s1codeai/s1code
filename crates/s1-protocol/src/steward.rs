use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ProposalId, ThreadId};
use crate::model::Timestamp;
use crate::schedule::TaskSchedule;
use crate::settings::deserialize_nullable_update;
use crate::string_enum;

pub const DEFAULT_PATROL_INTERVAL_MINUTES: u32 = 15;
pub const MIN_PATROL_INTERVAL_MINUTES: u32 = 5;
pub const DEFAULT_IDLE_THRESHOLD_MINUTES: u32 = 30;
pub const MIN_IDLE_THRESHOLD_MINUTES: u32 = 5;
pub const MAX_IDLE_THRESHOLD_MINUTES: u32 = 1440;
pub const DEFAULT_WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

string_enum! {
    pub enum StewardWatchCategory {
        UncommittedThreads => "uncommitted_threads",
        FileOverlaps => "file_overlaps",
        UnpushedBranches => "unpushed_branches",
        StalledThreads => "stalled_threads",
        PullRequestAlerts => "pull_request_alerts",
        RepoCleanup => "repo_cleanup",
        PullRequestInbox => "pull_request_inbox",
        IssueTriage => "issue_triage",
        LocalHealth => "local_health",
    }
}

impl StewardWatchCategory {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self::UncommittedThreads,
            Self::FileOverlaps,
            Self::UnpushedBranches,
            Self::StalledThreads,
            Self::PullRequestAlerts,
            Self::RepoCleanup,
        ]
    }
}

string_enum! {
    #[derive(Default)]
    pub enum StewardBriefingMode {
        #[default]
        Deterministic => "deterministic",
        Synthesized => "synthesized",
    }
}

string_enum! {
    pub enum StalledReason {
        WaitingApproval => "waiting_approval",
        WaitingQuestion => "waiting_question",
        FailedTurn => "failed_turn",
    }
}

string_enum! {
    pub enum StewardParserMode {
        Model => "model",
        RuleFallback => "rule_fallback",
    }
}

string_enum! {
    #[derive(Default)]
    pub enum StewardStatus {
        #[default]
        Disabled => "disabled",
        Idle => "idle",
        Patrolling => "patrolling",
        NeedsAttention => "needs_attention",
        McpUnsupported => "mcp_unsupported",
    }
}

string_enum! {
    pub enum ProposalActionKind {
        DeleteMergedBranch => "delete_merged_branch",
        RemoveStaleWorktree => "remove_stale_worktree",
        ClearBuildCaches => "clear_build_caches",
        CloseStalePullRequest => "close_stale_pull_request",
        FixFailedCi => "fix_failed_ci",
        RebaseConflictingPullRequest => "rebase_conflicting_pull_request",
        ReviewRequestedPullRequest => "review_requested_pull_request",
        TriageNewIssue => "triage_new_issue",
        CheckLocalHealth => "check_local_health",
        ReviewUncommittedThread => "review_uncommitted_thread",
        ResolveFileOverlap => "resolve_file_overlap",
        PublishUnpushedBranch => "publish_unpushed_branch",
        ResumeStalledThread => "resume_stalled_thread",
    }
}

impl ProposalActionKind {
    pub fn allows_auto_approve(self) -> bool {
        match self {
            Self::DeleteMergedBranch | Self::RemoveStaleWorktree | Self::ClearBuildCaches => true,
            Self::CloseStalePullRequest
            | Self::FixFailedCi
            | Self::RebaseConflictingPullRequest
            | Self::ReviewRequestedPullRequest
            | Self::TriageNewIssue
            | Self::CheckLocalHealth
            | Self::ReviewUncommittedThread
            | Self::ResolveFileOverlap
            | Self::PublishUnpushedBranch
            | Self::ResumeStalledThread => false,
        }
    }

    pub fn is_code_action(self) -> bool {
        match self {
            Self::FixFailedCi | Self::RebaseConflictingPullRequest => true,
            Self::DeleteMergedBranch
            | Self::RemoveStaleWorktree
            | Self::ClearBuildCaches
            | Self::CloseStalePullRequest
            | Self::ReviewRequestedPullRequest
            | Self::TriageNewIssue
            | Self::CheckLocalHealth
            | Self::ReviewUncommittedThread
            | Self::ResolveFileOverlap
            | Self::PublishUnpushedBranch
            | Self::ResumeStalledThread => false,
        }
    }
}

string_enum! {
    pub enum ProposalStatus {
        Open => "open",
        Executing => "executing",
        Executed => "executed",
        AutoExecuted => "auto_executed",
        Dismissed => "dismissed",
        Snoozed => "snoozed",
        Resolved => "resolved",
        Failed => "failed",
    }
}

string_enum! {
    pub enum LocalHealthCode {
        DiskPressure => "disk_pressure",
        AgentUpdateAvailable => "agent_update_available",
        ActiveTerminals => "active_terminals",
    }
}

string_enum! {
    pub enum TriagePriority {
        Low => "low",
        Medium => "medium",
        High => "high",
        Urgent => "urgent",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueTriage {
    pub priority: TriagePriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<u32>,
    pub summary: String,
    pub triaged_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlappingThreadRef {
    pub thread_id: ThreadId,
    pub thread_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProposalPayload {
    MergedBranch {
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
        remote_deleted: bool,
    },
    StaleWorktree {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        bytes: u64,
        reason: String,
    },
    BuildCaches {
        path: String,
        bytes: u64,
    },
    FailedCi {
        pr_number: u32,
        title: String,
        url: String,
        head_sha: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        failed_checks: Vec<String>,
    },
    StalePullRequest {
        pr_number: u32,
        title: String,
        url: String,
        inactive_days: u32,
    },
    ConflictingPullRequest {
        pr_number: u32,
        title: String,
        url: String,
        head_ref: String,
    },
    ReviewRequested {
        pr_number: u32,
        title: String,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
    },
    NewIssue {
        issue_number: u32,
        title: String,
        url: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        triage: Option<IssueTriage>,
    },
    LocalHealth {
        code: LocalHealthCode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        free_bytes: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current_version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        latest_version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal_count: Option<u32>,
    },
    UncommittedThread {
        thread_id: ThreadId,
        thread_title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worktree_path: Option<String>,
        dirty_files: u32,
        insertions: u32,
        deletions: u32,
        idle_minutes: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sample_paths: Vec<String>,
    },
    FileOverlap {
        paths: Vec<String>,
        total_overlap_files: u32,
        threads: Vec<OverlappingThreadRef>,
    },
    UnpushedBranch {
        thread_id: ThreadId,
        thread_title: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worktree_path: Option<String>,
        ahead_commits: u32,
        has_upstream: bool,
        idle_minutes: u32,
    },
    StalledThread {
        thread_id: ThreadId,
        thread_title: String,
        reason: StalledReason,
        stalled_minutes: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardBriefingEntry {
    pub proposal_id: ProposalId,
    pub action_kind: ProposalActionKind,
    pub payload: ProposalPayload,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardInterpretParams {
    pub project_id: ProjectId,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardSetupPreview {
    pub instruction: String,
    pub watch_categories: Vec<StewardWatchCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_schedule: Option<TaskSchedule>,
    pub timezone: String,
    pub idle_threshold_minutes: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_approve: Vec<ProposalActionKind>,
    pub briefing_mode: StewardBriefingMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soul_directives: Vec<String>,
    pub parser_mode: StewardParserMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub proposal_id: ProposalId,
    pub project_id: ProjectId,
    pub fingerprint: String,
    pub action_kind: ProposalActionKind,
    pub payload: ProposalPayload,
    pub status: ProposalStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub first_seen_at: Timestamp,
    pub last_seen_at: Timestamp,
    pub updated_at: Timestamp,
}

fn default_idle_threshold_minutes() -> u32 {
    DEFAULT_IDLE_THRESHOLD_MINUTES
}

fn default_timezone_utc() -> String {
    "UTC".to_owned()
}

fn instruction_preview(instruction: Option<&str>) -> Option<String> {
    let trimmed = instruction?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() {
        let clipped: String = head.chars().take(79).collect();
        Some(format!("{clipped}…"))
    } else {
        Some(head)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardRecord {
    pub project_id: ProjectId,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub patrol_interval_minutes: u32,
    pub weekdays: Vec<u8>,
    pub triage_enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_approve: Vec<ProposalActionKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_patrol_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_patrol_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_digest_at: Option<Timestamp>,
    pub status: StewardStatus,
    pub open_proposal_count: u32,
    pub updated_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
    #[serde(default = "StewardWatchCategory::defaults")]
    pub watch_categories: Vec<StewardWatchCategory>,
    #[serde(default = "default_idle_threshold_minutes")]
    pub idle_threshold_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_schedule: Option<TaskSchedule>,
    #[serde(default = "default_timezone_utc")]
    pub timezone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_report_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_report_scheduled_for: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reported_digest_hash: Option<String>,
    #[serde(default)]
    pub briefing_mode: StewardBriefingMode,
}

impl StewardRecord {
    pub fn disabled(project_id: ProjectId, updated_at: Timestamp) -> Self {
        Self {
            project_id,
            enabled: false,
            agent_id: None,
            patrol_interval_minutes: DEFAULT_PATROL_INTERVAL_MINUTES,
            weekdays: DEFAULT_WEEKDAYS.to_vec(),
            triage_enabled: false,
            auto_approve: Vec::new(),
            thread_id: None,
            last_patrol_at: None,
            next_patrol_at: None,
            last_digest_at: None,
            status: StewardStatus::Disabled,
            open_proposal_count: 0,
            updated_at,
            instruction: None,
            watch_categories: StewardWatchCategory::defaults(),
            idle_threshold_minutes: DEFAULT_IDLE_THRESHOLD_MINUTES,
            report_schedule: None,
            timezone: default_timezone_utc(),
            next_report_at: None,
            last_report_scheduled_for: None,
            last_reported_digest_hash: None,
            briefing_mode: StewardBriefingMode::Deterministic,
        }
    }

    pub fn summary(&self, last_digest: Option<StewardDigest>) -> StewardSummary {
        StewardSummary {
            project_id: self.project_id.clone(),
            enabled: self.enabled,
            status: self.status,
            open_proposal_count: self.open_proposal_count,
            thread_id: self.thread_id.clone(),
            last_patrol_at: self.last_patrol_at,
            next_patrol_at: self.next_patrol_at,
            next_report_at: self.next_report_at,
            instruction_preview: instruction_preview(self.instruction.as_deref()),
            last_digest,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardDigest {
    pub project_id: ProjectId,
    pub generated_at: Timestamp,
    pub open_count: u32,
    pub auto_executed_count: u32,
    pub failed_ci_count: u32,
    pub reclaimable_bytes: u64,
    pub stale_branch_count: u32,
    pub stale_worktree_count: u32,
    pub review_requested_count: u32,
    pub new_issue_count: u32,
    #[serde(default)]
    pub uncommitted_thread_count: u32,
    #[serde(default)]
    pub file_overlap_count: u32,
    #[serde(default)]
    pub unpushed_branch_count: u32,
    #[serde(default)]
    pub stalled_thread_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardSummary {
    pub project_id: ProjectId,
    pub enabled: bool,
    pub status: StewardStatus,
    pub open_proposal_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_patrol_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_patrol_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_report_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_digest: Option<StewardDigest>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardMemoryFiles {
    pub soul: String,
    pub memory: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardState {
    pub record: StewardRecord,
    #[serde(default)]
    pub proposals: Vec<Proposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<StewardDigest>,
    pub memory: StewardMemoryFiles,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardPatrolReport {
    pub project_id: ProjectId,
    pub ran_at: Timestamp,
    pub discovered: u32,
    pub resolved: u32,
    pub auto_executed: u32,
    pub triaged: u32,
    pub open_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<StewardDigest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardGetParams {
    pub project_id: ProjectId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardConfigureParams {
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub agent_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patrol_interval_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_approve: Option<Vec<ProposalActionKind>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub instruction: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_categories: Option<Vec<StewardWatchCategory>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_threshold_minutes: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub report_schedule: Option<Option<TaskSchedule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub briefing_mode: Option<StewardBriefingMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soul_directives: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardPatrolRunParams {
    pub project_id: ProjectId,
    #[serde(default)]
    pub deliver_briefing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum StewardProposalAction {
    Approve,
    Dismiss {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Snooze {
        until: Timestamp,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardProposalActParams {
    pub proposal_id: ProposalId,
    #[serde(flatten)]
    pub action: StewardProposalAction,
}

string_enum! {
    pub enum StewardMemoryTarget {
        Soul => "soul",
        Memory => "memory",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardMemoryUpdateParams {
    pub project_id: ProjectId,
    pub target: StewardMemoryTarget,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardAskParams {
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_approve_allows_only_safe_deterministic_actions() {
        for kind in ProposalActionKind::ALL {
            let expected = matches!(
                kind,
                ProposalActionKind::DeleteMergedBranch
                    | ProposalActionKind::RemoveStaleWorktree
                    | ProposalActionKind::ClearBuildCaches
            );
            assert_eq!(kind.allows_auto_approve(), expected, "{kind}");
        }
    }

    #[test]
    fn code_actions_match_worktree_dispatch_kinds() {
        for kind in ProposalActionKind::ALL {
            let expected = matches!(
                kind,
                ProposalActionKind::FixFailedCi | ProposalActionKind::RebaseConflictingPullRequest
            );
            assert_eq!(kind.is_code_action(), expected, "{kind}");
        }
    }

    #[test]
    fn configure_params_distinguishes_omitted_and_null_agent_id() {
        let omitted: StewardConfigureParams =
            serde_json::from_value(serde_json::json!({ "project_id": "prj_1" })).unwrap();
        assert_eq!(omitted.agent_id, None);
        let cleared: StewardConfigureParams =
            serde_json::from_value(serde_json::json!({ "project_id": "prj_1", "agent_id": null }))
                .unwrap();
        assert_eq!(cleared.agent_id, Some(None));
        let set: StewardConfigureParams = serde_json::from_value(
            serde_json::json!({ "project_id": "prj_1", "agent_id": "claude" }),
        )
        .unwrap();
        assert_eq!(set.agent_id, Some(Some("claude".to_owned())));
    }
}
