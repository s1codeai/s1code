use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ProposalId, ThreadId};
use crate::model::Timestamp;
use crate::settings::deserialize_nullable_update;
use crate::string_enum;

pub const DEFAULT_PATROL_INTERVAL_MINUTES: u32 = 60;
pub const MIN_PATROL_INTERVAL_MINUTES: u32 = 5;
pub const DEFAULT_WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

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
            | Self::CheckLocalHealth => false,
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
            | Self::CheckLocalHealth => false,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StewardPatrolRunParams {
    pub project_id: ProjectId,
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
