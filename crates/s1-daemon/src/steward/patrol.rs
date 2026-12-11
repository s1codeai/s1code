use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::forge_list::{ForgeListItem, ListedPullRequest};
use s1_protocol::ids::{ProjectId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{ProjectSummary, Timestamp};
use s1_protocol::pull_request::panel::PullRequestPanelTab;
use s1_protocol::pull_request::{
    PullRequestCheckStatus, PullRequestChecksState, PullRequestMergeability,
};
use s1_protocol::steward::{
    LocalHealthCode, Proposal, ProposalActionKind, ProposalPayload, ProposalStatus,
    StewardBriefingEntry, StewardBriefingMode, StewardDigest, StewardPatrolReport, StewardRecord,
    StewardStatus, StewardWatchCategory,
};
use s1_protocol::update::VersionStatus;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::activity;
use super::schedule::next_patrol_at;
use crate::engine::Engine;
use crate::forge::pull_requests::Repository;
use crate::git::process::GitCommand;
use crate::git::text_generation::TextGenerator;
use crate::git::{RemoteLookup, repo};
use crate::store::steward::{DiscoveredProposal, UpsertProposalOutcome};
use crate::sync::LockExt;
use crate::worktree::registration;

const DAY_MS: i64 = 86_400_000;
const STALE_PR_DAYS: i64 = 14;
const ACTIVE_TERMINAL_THRESHOLD: u32 = 3;
const BRIEFING_NARRATIVE_TIMEOUT: Duration = Duration::from_secs(12);
const BRIEFING_NARRATIVE_MAX_ENTRIES: usize = 20;

pub(super) struct DiscoveryBatch {
    pub(super) items: Vec<DiscoveredProposal>,
    pub(super) reconcile_prefixes: Vec<&'static str>,
}

async fn collect_merged_branches(engine: &Engine, root: &Path) -> DiscoveryBatch {
    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: Vec::new(),
    };
    if !engine.git_at(root).is_repo().await {
        return batch;
    }
    let Ok(default) = engine
        .git_at(root)
        .default_branch(RemoteLookup::LocalRefs)
        .await
    else {
        return batch;
    };
    let default_ref = default.reference();
    let current = repo::current_branch(root).await;
    let worktree_branches: BTreeSet<String> = registration::registered(root)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| entry.branch)
        .collect();
    let Ok(output) = GitCommand::new(root)
        .env("LC_ALL", "C")
        .args([
            "for-each-ref",
            "--format=%(refname:short)\t%(upstream:track)\t.",
            "refs/heads",
        ])
        .run()
        .await
        .map(|out| out.stdout_text())
    else {
        return batch;
    };
    batch.reconcile_prefixes.push("merged_branch:");
    for line in output.lines() {
        let mut parts = line.split('\t');
        let Some(branch) = parts.next().map(str::trim).filter(|b| !b.is_empty()) else {
            continue;
        };
        let track = parts.next().unwrap_or("").trim();
        if branch == default.name
            || current.as_deref() == Some(branch)
            || worktree_branches.contains(branch)
        {
            continue;
        }
        let remote_deleted = track == "[gone]";
        let merged = GitCommand::new(root)
            .args([
                "merge-base",
                "--is-ancestor",
                &format!("refs/heads/{branch}"),
                &default_ref,
            ])
            .allow_non_zero_exit()
            .run()
            .await
            .is_ok_and(|out| out.code == 0);
        if merged || remote_deleted {
            batch.items.push(DiscoveredProposal {
                fingerprint: format!("merged_branch:{branch}"),
                action_kind: ProposalActionKind::DeleteMergedBranch,
                payload: ProposalPayload::MergedBranch {
                    branch: branch.to_owned(),
                    base_ref: Some(default_ref.clone()),
                    remote_deleted,
                },
            });
        }
    }
    batch
}

async fn collect_worktrees_and_caches(engine: &Engine, project_id: &ProjectId) -> DiscoveryBatch {
    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: Vec::new(),
    };
    let Ok(list) = engine.managed_worktrees().await else {
        return batch;
    };
    batch.reconcile_prefixes.push("stale_worktree:");
    batch.reconcile_prefixes.push("build_caches:");
    for entry in list
        .worktrees
        .into_iter()
        .filter(|item| item.project_id.as_ref() == Some(project_id))
    {
        if entry.unmerged == Some(false) && entry.protection.is_none() && !entry.removal_incomplete
        {
            batch.items.push(DiscoveredProposal {
                fingerprint: format!("stale_worktree:{}", entry.path),
                action_kind: ProposalActionKind::RemoveStaleWorktree,
                payload: ProposalPayload::StaleWorktree {
                    path: entry.path.clone(),
                    branch: entry.branch.clone(),
                    bytes: entry.allocated_bytes.unwrap_or(0),
                    reason: "merged".to_owned(),
                },
            });
        }
        if let Some(bytes) = entry.reclaimable_bytes.filter(|bytes| *bytes > 0)
            && entry.cache_protection.is_none()
        {
            batch.items.push(DiscoveredProposal {
                fingerprint: format!("build_caches:{}", entry.path),
                action_kind: ProposalActionKind::ClearBuildCaches,
                payload: ProposalPayload::BuildCaches {
                    path: entry.path,
                    bytes,
                },
            });
        }
    }
    batch
}

fn inactive_days_since(updated_at: Option<&str>, now_ms: Timestamp) -> Option<u32> {
    let raw = updated_at?;
    let parsed = OffsetDateTime::parse(raw, &Rfc3339).ok()?;
    let updated_ms = parsed.unix_timestamp().saturating_mul(1000);
    let elapsed_days = now_ms.saturating_sub(updated_ms) / DAY_MS;
    u32::try_from(elapsed_days.max(0)).ok()
}

async fn proposals_for_pr(
    engine: &Engine,
    repo: &Repository,
    pr: ListedPullRequest,
    watch_alerts: bool,
    watch_inbox: bool,
    now_ms: Timestamp,
) -> Vec<DiscoveredProposal> {
    let mut out = Vec::new();
    let pr_num = pr.identity.key.number;
    let pr_number = pr_num.get();
    let title = pr.snapshot.title.clone();
    let url = pr.identity.url.clone();
    if watch_alerts && pr.snapshot.checks_state == Some(PullRequestChecksState::Failing) {
        let (head_sha, failed_checks) = match engine
            .forge()
            .pull_request_panel(repo, pr_num, PullRequestPanelTab::Checks, None)
            .await
        {
            Ok(panel) => {
                let sha = panel.head_sha.unwrap_or_default();
                let failed = panel
                    .checks
                    .into_iter()
                    .filter(|check| {
                        matches!(
                            check.status,
                            PullRequestCheckStatus::Failure
                                | PullRequestCheckStatus::ActionRequired
                        )
                    })
                    .map(|check| check.name)
                    .collect();
                (sha, failed)
            }
            Err(_) => (String::new(), Vec::new()),
        };
        out.push(DiscoveredProposal {
            fingerprint: format!("failed_ci:{pr_number}:{head_sha}"),
            action_kind: ProposalActionKind::FixFailedCi,
            payload: ProposalPayload::FailedCi {
                pr_number,
                title: title.clone(),
                url: url.clone(),
                head_sha,
                failed_checks,
            },
        });
    }
    if watch_alerts && pr.snapshot.mergeability == Some(PullRequestMergeability::Conflicting) {
        out.push(DiscoveredProposal {
            fingerprint: format!("conflicting_pr:{pr_number}"),
            action_kind: ProposalActionKind::RebaseConflictingPullRequest,
            payload: ProposalPayload::ConflictingPullRequest {
                pr_number,
                title: title.clone(),
                url: url.clone(),
                head_ref: pr.snapshot.head_branch.clone(),
            },
        });
    }
    if watch_inbox
        && let Some(days) = inactive_days_since(pr.snapshot.updated_at.as_deref(), now_ms)
        && i64::from(days) >= STALE_PR_DAYS
    {
        out.push(DiscoveredProposal {
            fingerprint: format!("stale_pr:{pr_number}"),
            action_kind: ProposalActionKind::CloseStalePullRequest,
            payload: ProposalPayload::StalePullRequest {
                pr_number,
                title: title.clone(),
                url: url.clone(),
                inactive_days: days,
            },
        });
    }
    if watch_inbox && pr.requested_viewer {
        out.push(DiscoveredProposal {
            fingerprint: format!("review_pr:{pr_number}"),
            action_kind: ProposalActionKind::ReviewRequestedPullRequest,
            payload: ProposalPayload::ReviewRequested {
                pr_number,
                title,
                url,
                author: pr
                    .snapshot
                    .author
                    .as_ref()
                    .map(|author| author.login.clone()),
            },
        });
    }
    out
}

async fn collect_github_prs(
    engine: &Engine,
    repo: &Repository,
    watch_alerts: bool,
    watch_inbox: bool,
    now_ms: Timestamp,
) -> DiscoveryBatch {
    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: Vec::new(),
    };
    let query = format!(
        "is:pr repo:{} is:open sort:updated-desc",
        repo.name_with_owner()
    );
    let Ok((rows, _)) = engine
        .forge()
        .list_pull_requests(repo, &query, 50, None)
        .await
    else {
        return batch;
    };
    if watch_alerts {
        batch
            .reconcile_prefixes
            .extend(["failed_ci:", "conflicting_pr:"]);
    }
    if watch_inbox {
        batch.reconcile_prefixes.extend(["stale_pr:", "review_pr:"]);
    }
    for row in rows {
        if let ForgeListItem::PullRequest(pr) = row {
            batch.items.extend(
                proposals_for_pr(engine, repo, *pr, watch_alerts, watch_inbox, now_ms).await,
            );
        }
    }
    batch
}

async fn collect_github_issues(engine: &Engine, repo: &Repository) -> DiscoveryBatch {
    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: Vec::new(),
    };
    let query = format!(
        "is:issue repo:{} is:open sort:created-desc",
        repo.name_with_owner()
    );
    let Ok((rows, _)) = engine.forge().list_issues(repo, &query, 50, None).await else {
        return batch;
    };
    batch.reconcile_prefixes.push("new_issue:");
    for row in rows {
        if let ForgeListItem::Issue(issue) = row {
            let issue_number = issue.number.get();
            batch.items.push(DiscoveredProposal {
                fingerprint: format!("new_issue:{issue_number}"),
                action_kind: ProposalActionKind::TriageNewIssue,
                payload: ProposalPayload::NewIssue {
                    issue_number,
                    title: issue.summary.title,
                    url: issue.url,
                    labels: issue.summary.labels,
                    triage: None,
                },
            });
        }
    }
    batch
}

fn collect_local_health(engine: &Engine, project_id: &ProjectId) -> DiscoveryBatch {
    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: vec!["local_health:"],
    };
    if let Some(pressure) = engine.disk_pressure.locked().clone() {
        batch.items.push(DiscoveredProposal {
            fingerprint: "local_health:disk_pressure".to_owned(),
            action_kind: ProposalActionKind::CheckLocalHealth,
            payload: ProposalPayload::LocalHealth {
                code: LocalHealthCode::DiskPressure,
                free_bytes: Some(pressure.free_bytes),
                agent_id: None,
                current_version: None,
                latest_version: None,
                terminal_count: None,
            },
        });
    }
    for agent in engine.agents() {
        if let Some(advisory) = agent.version_advisory
            && advisory.status == VersionStatus::BehindLatest
        {
            batch.items.push(DiscoveredProposal {
                fingerprint: format!("local_health:agent_update:{}", agent.agent_id),
                action_kind: ProposalActionKind::CheckLocalHealth,
                payload: ProposalPayload::LocalHealth {
                    code: LocalHealthCode::AgentUpdateAvailable,
                    free_bytes: None,
                    agent_id: Some(agent.agent_id),
                    current_version: advisory.current_version,
                    latest_version: advisory.latest_version,
                    terminal_count: None,
                },
            });
        }
    }
    if let Ok(threads) = engine.store().threads() {
        let active_terminals: u32 = threads
            .into_iter()
            .filter(|thread| &thread.project_id == project_id)
            .map(|thread| {
                engine
                    .terminals()
                    .list(&thread.thread_id)
                    .into_iter()
                    .filter(|term| term.exited.is_none())
                    .count() as u32
            })
            .sum();
        if active_terminals >= ACTIVE_TERMINAL_THRESHOLD {
            batch.items.push(DiscoveredProposal {
                fingerprint: "local_health:active_terminals".to_owned(),
                action_kind: ProposalActionKind::CheckLocalHealth,
                payload: ProposalPayload::LocalHealth {
                    code: LocalHealthCode::ActiveTerminals,
                    free_bytes: None,
                    agent_id: None,
                    current_version: None,
                    latest_version: None,
                    terminal_count: Some(active_terminals),
                },
            });
        }
    }
    batch
}

fn build_digest(
    project_id: &ProjectId,
    proposals: &[Proposal],
    auto_executed_count: u32,
    now: Timestamp,
) -> StewardDigest {
    let mut open_count = 0u32;
    let mut failed_ci_count = 0u32;
    let mut reclaimable_bytes = 0u64;
    let mut stale_branch_count = 0u32;
    let mut stale_worktree_count = 0u32;
    let mut review_requested_count = 0u32;
    let mut new_issue_count = 0u32;
    let mut uncommitted_thread_count = 0u32;
    let mut file_overlap_count = 0u32;
    let mut unpushed_branch_count = 0u32;
    let mut stalled_thread_count = 0u32;
    for proposal in proposals
        .iter()
        .filter(|proposal| proposal.status == ProposalStatus::Open)
    {
        open_count += 1;
        match &proposal.payload {
            ProposalPayload::MergedBranch { .. } => stale_branch_count += 1,
            ProposalPayload::StaleWorktree { bytes, .. } => {
                stale_worktree_count += 1;
                reclaimable_bytes = reclaimable_bytes.saturating_add(*bytes);
            }
            ProposalPayload::BuildCaches { bytes, .. } => {
                reclaimable_bytes = reclaimable_bytes.saturating_add(*bytes);
            }
            ProposalPayload::FailedCi { .. } => failed_ci_count += 1,
            ProposalPayload::ReviewRequested { .. } => review_requested_count += 1,
            ProposalPayload::NewIssue { .. } => new_issue_count += 1,
            ProposalPayload::UncommittedThread { .. } => uncommitted_thread_count += 1,
            ProposalPayload::FileOverlap { .. } => file_overlap_count += 1,
            ProposalPayload::UnpushedBranch { .. } => unpushed_branch_count += 1,
            ProposalPayload::StalledThread { .. } => stalled_thread_count += 1,
            ProposalPayload::StalePullRequest { .. }
            | ProposalPayload::ConflictingPullRequest { .. }
            | ProposalPayload::LocalHealth { .. } => {}
        }
    }
    StewardDigest {
        project_id: project_id.clone(),
        generated_at: now,
        open_count,
        auto_executed_count,
        failed_ci_count,
        reclaimable_bytes,
        stale_branch_count,
        stale_worktree_count,
        review_requested_count,
        new_issue_count,
        uncommitted_thread_count,
        file_overlap_count,
        unpushed_branch_count,
        stalled_thread_count,
    }
}

fn stable_state_token(payload: &ProposalPayload) -> String {
    match payload {
        ProposalPayload::MergedBranch {
            branch,
            base_ref,
            remote_deleted,
        } => format!(
            "merged_branch:{branch}:{}:{remote_deleted}",
            base_ref.as_deref().unwrap_or("")
        ),
        ProposalPayload::StaleWorktree {
            path,
            branch,
            bytes,
            reason,
        } => format!(
            "stale_worktree:{path}:{}:{bytes}:{reason}",
            branch.as_deref().unwrap_or("")
        ),
        ProposalPayload::BuildCaches { path, bytes } => format!("build_caches:{path}:{bytes}"),
        ProposalPayload::FailedCi {
            pr_number,
            head_sha,
            failed_checks,
            ..
        } => format!(
            "failed_ci:{pr_number}:{head_sha}:{}",
            failed_checks.join(",")
        ),
        ProposalPayload::StalePullRequest { pr_number, .. } => format!("stale_pr:{pr_number}"),
        ProposalPayload::ConflictingPullRequest {
            pr_number,
            head_ref,
            ..
        } => format!("conflicting_pr:{pr_number}:{head_ref}"),
        ProposalPayload::ReviewRequested {
            pr_number, author, ..
        } => format!("review_pr:{pr_number}:{}", author.as_deref().unwrap_or("")),
        ProposalPayload::NewIssue {
            issue_number,
            labels,
            triage,
            ..
        } => format!(
            "new_issue:{issue_number}:{}:{}",
            labels.join(","),
            triage.as_ref().map(|t| t.priority.as_str()).unwrap_or("")
        ),
        ProposalPayload::LocalHealth {
            code,
            free_bytes,
            agent_id,
            current_version,
            latest_version,
            terminal_count,
        } => format!(
            "local_health:{}:{}:{}:{}:{}:{}",
            code.as_str(),
            free_bytes.unwrap_or(0),
            agent_id.as_deref().unwrap_or(""),
            current_version.as_deref().unwrap_or(""),
            latest_version.as_deref().unwrap_or(""),
            terminal_count.unwrap_or(0)
        ),
        ProposalPayload::UncommittedThread {
            thread_id,
            branch,
            dirty_files,
            insertions,
            deletions,
            sample_paths,
            ..
        } => format!(
            "uncommitted:{thread_id}:{}:{dirty_files}:{insertions}:{deletions}:{}",
            branch.as_deref().unwrap_or(""),
            sample_paths.join(",")
        ),
        ProposalPayload::FileOverlap {
            paths,
            total_overlap_files,
            threads,
        } => {
            let thread_ids: Vec<&str> = threads.iter().map(|t| t.thread_id.as_str()).collect();
            format!(
                "file_overlap:{total_overlap_files}:{}:{}",
                paths.join(","),
                thread_ids.join(",")
            )
        }
        ProposalPayload::UnpushedBranch {
            thread_id,
            branch,
            ahead_commits,
            has_upstream,
            ..
        } => format!("unpushed:{thread_id}:{branch}:{ahead_commits}:{has_upstream}"),
        ProposalPayload::StalledThread {
            thread_id, reason, ..
        } => format!("stalled:{thread_id}:{}", reason.as_str()),
    }
}

fn stable_digest_hash(open_proposals: &[&Proposal], auto_executed: u32) -> String {
    let mut tokens: Vec<(&str, String)> = open_proposals
        .iter()
        .map(|proposal| {
            (
                proposal.fingerprint.as_str(),
                stable_state_token(&proposal.payload),
            )
        })
        .collect();
    tokens.sort_unstable();
    let mut hasher = Sha256::new();
    for (fingerprint, state) in tokens {
        hasher.update(fingerprint.as_bytes());
        hasher.update(b"\0");
        hasher.update(state.as_bytes());
        hasher.update(b"\n");
    }
    if open_proposals.is_empty() && auto_executed > 0 {
        hasher.update(format!("auto_executed:{auto_executed}\n").as_bytes());
    }
    format!("{:x}", hasher.finalize())
}

fn format_briefing_entry(entry: &StewardBriefingEntry) -> String {
    let kind = entry.action_kind.as_str();
    let id = &entry.proposal_id;
    match &entry.payload {
        ProposalPayload::UncommittedThread {
            thread_id,
            thread_title,
            dirty_files,
            idle_minutes,
            ..
        } => format!(
            "- [{kind}] ({id}) {} — {dirty_files} dirty files, idle {idle_minutes}m",
            crate::mcp::thread_link(thread_id, Some(thread_title))
        ),
        ProposalPayload::FileOverlap {
            paths,
            total_overlap_files,
            threads,
        } => {
            let links: Vec<String> = threads
                .iter()
                .map(|t| crate::mcp::thread_link(&t.thread_id, Some(&t.thread_title)))
                .collect();
            format!(
                "- [{kind}] ({id}) {total_overlap_files} shared files ({}) across {}",
                paths.join(", "),
                links.join(", ")
            )
        }
        ProposalPayload::UnpushedBranch {
            thread_id,
            thread_title,
            branch,
            ahead_commits,
            ..
        } => format!(
            "- [{kind}] ({id}) {} — branch `{branch}` ahead by {ahead_commits}",
            crate::mcp::thread_link(thread_id, Some(thread_title))
        ),
        ProposalPayload::StalledThread {
            thread_id,
            thread_title,
            reason,
            stalled_minutes,
        } => format!(
            "- [{kind}] ({id}) {} — {} for {stalled_minutes}m",
            crate::mcp::thread_link(thread_id, Some(thread_title)),
            reason.as_str()
        ),
        ProposalPayload::MergedBranch { branch, .. } => {
            format!("- [{kind}] ({id}) merged branch `{branch}`")
        }
        ProposalPayload::StaleWorktree { path, bytes, .. } => {
            format!("- [{kind}] ({id}) stale worktree `{path}` ({bytes} bytes)")
        }
        ProposalPayload::BuildCaches { path, bytes } => {
            format!("- [{kind}] ({id}) build caches `{path}` ({bytes} bytes)")
        }
        ProposalPayload::FailedCi {
            pr_number, title, ..
        } => format!("- [{kind}] ({id}) PR #{pr_number} CI failing: {title}"),
        ProposalPayload::StalePullRequest {
            pr_number, title, ..
        } => format!("- [{kind}] ({id}) PR #{pr_number} stale: {title}"),
        ProposalPayload::ConflictingPullRequest {
            pr_number, title, ..
        } => format!("- [{kind}] ({id}) PR #{pr_number} conflicting: {title}"),
        ProposalPayload::ReviewRequested {
            pr_number, title, ..
        } => format!("- [{kind}] ({id}) PR #{pr_number} review requested: {title}"),
        ProposalPayload::NewIssue {
            issue_number,
            title,
            ..
        } => format!("- [{kind}] ({id}) issue #{issue_number}: {title}"),
        ProposalPayload::LocalHealth { code, .. } => {
            format!("- [{kind}] ({id}) local health: {}", code.as_str())
        }
    }
}

pub(crate) fn format_briefing_text(
    digest: &StewardDigest,
    entries: &[StewardBriefingEntry],
    narrative: Option<&str>,
) -> String {
    let mut lines = vec![format!(
        "Steward briefing: {} open, {} auto-executed",
        digest.open_count, digest.auto_executed_count
    )];
    if let Some(summary) = narrative.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(summary.to_owned());
    }
    for entry in entries {
        lines.push(format_briefing_entry(entry));
    }
    lines.join("\n")
}

fn briefing_narrative_prompt(
    digest: &StewardDigest,
    entries: &[StewardBriefingEntry],
    soul: &str,
) -> String {
    let summary_lines: Vec<String> = entries
        .iter()
        .take(BRIEFING_NARRATIVE_MAX_ENTRIES)
        .map(format_briefing_entry)
        .collect();
    let soul_excerpt: String = soul.lines().take(40).collect::<Vec<_>>().join("\n");
    format!(
        "Write a concise 2-3 sentence Project Steward briefing summary matching the tone of SOUL.md.\n\
         Report only facts from the structured counts and items below; never invent checks or file states.\n\
         Counts: open={}, auto_executed={}, uncommitted_threads={}, file_overlaps={}, unpushed_branches={}, stalled_threads={}, failed_ci={}, stale_branches={}, stale_worktrees={}, review_requested={}, new_issues={}\n\
         SOUL.md:\n{}\n\n\
         Items:\n{}",
        digest.open_count,
        digest.auto_executed_count,
        digest.uncommitted_thread_count,
        digest.file_overlap_count,
        digest.unpushed_branch_count,
        digest.stalled_thread_count,
        digest.failed_ci_count,
        digest.stale_branch_count,
        digest.stale_worktree_count,
        digest.review_requested_count,
        digest.new_issue_count,
        soul_excerpt.trim(),
        summary_lines.join("\n"),
    )
}

struct PatrolOutcome {
    discovered: u32,
    resolved: u32,
    auto_executed: u32,
    triaged: u32,
    ran_at: Timestamp,
}

struct RecordedBatch {
    discovered: u32,
    resolved: u32,
    newly_open: Vec<Proposal>,
}

impl Engine {
    fn patrol_lock(&self, project_id: &ProjectId) -> Arc<tokio::sync::Mutex<()>> {
        self.steward_locks
            .locked()
            .entry(project_id.clone())
            .or_default()
            .clone()
    }

    async fn collect_all_batches(
        &self,
        project: &ProjectSummary,
        record: &StewardRecord,
        now: Timestamp,
    ) -> Vec<DiscoveryBatch> {
        let project_id = &project.project_id;
        let root = Path::new(&project.workspace_root);
        let mut batches = vec![activity::collect_activity_batch(self, project, record, now).await];
        if record
            .watch_categories
            .contains(&StewardWatchCategory::RepoCleanup)
        {
            batches.push(collect_merged_branches(self, root).await);
            batches.push(collect_worktrees_and_caches(self, project_id).await);
        } else {
            batches.push(DiscoveryBatch {
                items: Vec::new(),
                reconcile_prefixes: vec!["merged_branch:", "stale_worktree:", "build_caches:"],
            });
        }
        if record
            .watch_categories
            .contains(&StewardWatchCategory::LocalHealth)
        {
            batches.push(collect_local_health(self, project_id));
        } else {
            batches.push(DiscoveryBatch {
                items: Vec::new(),
                reconcile_prefixes: vec!["local_health:"],
            });
        }
        let watch_alerts = record
            .watch_categories
            .contains(&StewardWatchCategory::PullRequestAlerts);
        let watch_inbox = record
            .watch_categories
            .contains(&StewardWatchCategory::PullRequestInbox);
        let watch_issues = record
            .watch_categories
            .contains(&StewardWatchCategory::IssueTriage);
        if !watch_alerts {
            batches.push(DiscoveryBatch {
                items: Vec::new(),
                reconcile_prefixes: vec!["failed_ci:", "conflicting_pr:"],
            });
        }
        if !watch_inbox {
            batches.push(DiscoveryBatch {
                items: Vec::new(),
                reconcile_prefixes: vec!["stale_pr:", "review_pr:"],
            });
        }
        if !watch_issues {
            batches.push(DiscoveryBatch {
                items: Vec::new(),
                reconcile_prefixes: vec!["new_issue:"],
            });
        }
        if (watch_alerts || watch_inbox || watch_issues)
            && let Some(repo) = self.git_at(root).github_repository().await
        {
            if watch_alerts || watch_inbox {
                batches.push(collect_github_prs(self, &repo, watch_alerts, watch_inbox, now).await);
            }
            if watch_issues {
                batches.push(collect_github_issues(self, &repo).await);
            }
        }
        batches
    }

    fn record_patrol_batches(
        &self,
        project_id: &ProjectId,
        batches: Vec<DiscoveryBatch>,
        now: Timestamp,
    ) -> Result<RecordedBatch, RpcError> {
        let mut seen = BTreeSet::new();
        let mut prefixes = Vec::new();
        let mut discovered = 0u32;
        let mut newly_open = Vec::new();
        for batch in batches {
            prefixes.extend(batch.reconcile_prefixes);
            for item in batch.items {
                seen.insert(item.fingerprint.clone());
                let (proposal, outcome) = self
                    .store()
                    .upsert_discovered_proposal(project_id, &item, now)?;
                if matches!(
                    outcome,
                    UpsertProposalOutcome::Created | UpsertProposalOutcome::Reopened
                ) {
                    discovered += 1;
                }
                if outcome != UpsertProposalOutcome::Suppressed {
                    self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
                        proposal: Box::new(proposal.clone()),
                    });
                }
                if proposal.status == ProposalStatus::Open {
                    newly_open.push(proposal);
                }
            }
        }
        let resolved_list = self
            .store()
            .reconcile_disappeared_proposals(project_id, &seen, &prefixes, now)?;
        let resolved = u32::try_from(resolved_list.len()).unwrap_or(u32::MAX);
        for proposal in resolved_list {
            self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
                proposal: Box::new(proposal),
            });
        }
        Ok(RecordedBatch {
            discovered,
            resolved,
            newly_open,
        })
    }

    pub(super) async fn deliver_steward_briefing(
        &self,
        project_id: &ProjectId,
        auto_executed: u32,
        next_report_at: Option<Option<Timestamp>>,
        scheduled_for: Option<Timestamp>,
        force: bool,
        now: Timestamp,
    ) -> Result<Option<StewardDigest>, RpcError> {
        let lock = self.patrol_lock(project_id);
        let _guard = lock.lock().await;
        self.deliver_steward_briefing_locked(
            project_id,
            auto_executed,
            next_report_at,
            scheduled_for,
            force,
            now,
        )
        .await
    }

    async fn deliver_steward_briefing_locked(
        &self,
        project_id: &ProjectId,
        auto_executed: u32,
        next_report_at: Option<Option<Timestamp>>,
        scheduled_for: Option<Timestamp>,
        force: bool,
        now: Timestamp,
    ) -> Result<Option<StewardDigest>, RpcError> {
        let stored = self.store().ensure_steward(project_id, now)?;
        let proposals = self.store().list_proposals(project_id)?;
        let open_proposals: Vec<&Proposal> = proposals
            .iter()
            .filter(|proposal| proposal.status == ProposalStatus::Open)
            .collect();
        if open_proposals.is_empty() && auto_executed == 0 {
            let saved = self.store().update_steward_report_state(
                project_id,
                next_report_at,
                scheduled_for,
                Some(None),
                None,
                now,
            )?;
            self.hub().publish_env(&EnvEvent::StewardUpdated {
                summary: saved.record.summary(saved.last_digest),
            });
            return Ok(None);
        }
        let digest_hash = stable_digest_hash(&open_proposals, auto_executed);
        if !force
            && stored.record.last_reported_digest_hash.as_deref() == Some(digest_hash.as_str())
        {
            let saved = self.store().update_steward_report_state(
                project_id,
                next_report_at,
                scheduled_for,
                None,
                None,
                now,
            )?;
            self.hub().publish_env(&EnvEvent::StewardUpdated {
                summary: saved.record.summary(saved.last_digest),
            });
            return Ok(None);
        }
        let digest = build_digest(project_id, &proposals, auto_executed, now);
        let entries: Vec<StewardBriefingEntry> = open_proposals
            .into_iter()
            .map(|proposal| StewardBriefingEntry {
                proposal_id: proposal.proposal_id.clone(),
                action_kind: proposal.action_kind,
                payload: proposal.payload.clone(),
            })
            .collect();
        let narrative = self
            .synthesize_briefing_narrative(project_id, &stored.record, &digest, &entries, now)
            .await;
        let thread = self.ensure_steward_thread(project_id, now).await?;
        let item = Item::new(
            TurnId::new(),
            ItemStatus::Completed,
            ItemBody::StewardBriefing {
                generated_at: now,
                digest: digest.clone(),
                entries,
                narrative,
            },
            now,
        );
        let event = ThreadEvent::for_item(item);
        let seq = self.store().append(&thread.thread_id, &event, now)?;
        self.hub().publish_thread(&thread.thread_id, seq, &event);
        if let Ok(updated_thread) = self.store().thread(&thread.thread_id) {
            self.hub().thread_upserted(&updated_thread);
        }
        let saved = self.store().update_steward_report_state(
            project_id,
            next_report_at,
            scheduled_for,
            Some(Some(&digest_hash)),
            Some(&digest),
            now,
        )?;
        self.hub().publish_env(&EnvEvent::StewardDigestReady {
            digest: digest.clone(),
        });
        self.hub().publish_env(&EnvEvent::StewardUpdated {
            summary: saved.record.summary(saved.last_digest),
        });
        Ok(Some(digest))
    }

    async fn synthesize_briefing_narrative(
        &self,
        project_id: &ProjectId,
        record: &StewardRecord,
        digest: &StewardDigest,
        entries: &[StewardBriefingEntry],
        now: Timestamp,
    ) -> Option<String> {
        if record.briefing_mode != StewardBriefingMode::Synthesized {
            return None;
        }
        let project = self.store().project(project_id).ok()?;
        let agent_id = self.resolve_steward_agent(&project, record);
        if !self.triage_quota_ok(project_id, &agent_id, now) {
            return None;
        }
        let settings = self.settings();
        let generator = TextGenerator::resolve(
            self.launcher(),
            settings.text_generation_model_selection.as_ref(),
            Some(agent_id.as_str()),
        )?;
        let soul = super::memory::read_memory_files(&self.home(), project_id)
            .map(|files| files.soul)
            .unwrap_or_default();
        let prompt = briefing_narrative_prompt(digest, entries, &soul);
        let cwd = PathBuf::from(&project.workspace_root);
        generator
            .field(cwd, prompt, "narrative", BRIEFING_NARRATIVE_TIMEOUT)
            .await
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    }

    fn finalize_patrol(
        &self,
        project: &ProjectSummary,
        record: StewardRecord,
        last_digest: Option<StewardDigest>,
        outcome: &PatrolOutcome,
    ) -> Result<StewardPatrolReport, RpcError> {
        let project_id = &project.project_id;
        let now = outcome.ran_at;
        let proposals = self.store().list_proposals(project_id)?;
        let open_count = u32::try_from(
            proposals
                .iter()
                .filter(|proposal| proposal.status == ProposalStatus::Open)
                .count(),
        )
        .unwrap_or(u32::MAX);
        let mut finished = self
            .store()
            .steward(project_id)?
            .map(|stored| stored.record)
            .unwrap_or(record);
        finished.last_patrol_at = Some(now);
        finished.next_patrol_at = if finished.enabled {
            next_patrol_at(
                now,
                finished.patrol_interval_minutes,
                &finished.weekdays,
                &finished.timezone,
            )
        } else {
            None
        };
        finished.open_proposal_count = open_count;
        finished.status = self.compute_steward_status(&finished, open_count);
        finished.updated_at = now;
        let saved = self
            .store()
            .upsert_steward(&finished, last_digest.as_ref())?;
        self.hub().publish_env(&EnvEvent::StewardUpdated {
            summary: saved.record.summary(saved.last_digest),
        });
        Ok(StewardPatrolReport {
            project_id: project_id.clone(),
            ran_at: now,
            discovered: outcome.discovered,
            resolved: outcome.resolved,
            auto_executed: outcome.auto_executed,
            triaged: outcome.triaged,
            open_count,
            digest: None,
        })
    }

    pub(crate) async fn run_steward_patrol(
        self: &Arc<Self>,
        project_id: &ProjectId,
        deliver_briefing: bool,
    ) -> Result<StewardPatrolReport, RpcError> {
        let project = self.store().project(project_id)?;
        if project.is_scratch() {
            return Err(RpcError::invalid_params(
                "scratch project cannot be patrolled",
            ));
        }
        let lock = self.patrol_lock(project_id);
        let _guard = lock.lock().await;
        let now = self.clock().now_ms();
        let stored = self.store().ensure_steward(project_id, now)?;
        let record = stored.record;
        let last_digest = stored.last_digest;

        let mut patrolling = record.clone();
        patrolling.status = StewardStatus::Patrolling;
        patrolling.updated_at = now;
        let patrolling = self
            .store()
            .upsert_steward(&patrolling, last_digest.as_ref())?
            .record;
        self.hub().publish_env(&EnvEvent::StewardUpdated {
            summary: patrolling.summary(last_digest.clone()),
        });

        let batches = self.collect_all_batches(&project, &record, now).await;
        let recorded = self.record_patrol_batches(project_id, batches, now)?;

        let mut auto_executed = 0u32;
        for proposal in &recorded.newly_open {
            if record.auto_approve.contains(&proposal.action_kind)
                && proposal.action_kind.allows_auto_approve()
                && self.execute_proposal(proposal, true).await.is_ok()
            {
                auto_executed += 1;
            }
        }

        let agent_id = self.resolve_steward_agent(&project, &record);
        let mcp_supported = self.agent_supports_mcp(&agent_id);
        let triaged = if record
            .watch_categories
            .contains(&StewardWatchCategory::IssueTriage)
        {
            self.triage_new_issues(project_id, &record, &agent_id, mcp_supported, now)
                .await?
        } else {
            0
        };

        let outcome = PatrolOutcome {
            discovered: recorded.discovered,
            resolved: recorded.resolved,
            auto_executed,
            triaged,
            ran_at: now,
        };
        let mut report = self.finalize_patrol(&project, record, last_digest, &outcome)?;
        if deliver_briefing {
            report.digest = self
                .deliver_steward_briefing_locked(
                    project_id,
                    outcome.auto_executed,
                    None,
                    None,
                    true,
                    now,
                )
                .await?;
        }
        Ok(report)
    }
}
