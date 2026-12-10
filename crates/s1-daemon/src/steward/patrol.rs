use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::forge_list::{ForgeListItem, ListedPullRequest};
use s1_protocol::ids::ProjectId;
use s1_protocol::model::{ProjectSummary, Timestamp};
use s1_protocol::pull_request::panel::PullRequestPanelTab;
use s1_protocol::pull_request::{
    PullRequestCheckStatus, PullRequestChecksState, PullRequestMergeability,
};
use s1_protocol::steward::{
    LocalHealthCode, Proposal, ProposalActionKind, ProposalPayload, ProposalStatus, StewardDigest,
    StewardPatrolReport, StewardRecord, StewardStatus,
};
use s1_protocol::update::VersionStatus;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::schedule::next_patrol_at;
use crate::engine::Engine;
use crate::forge::pull_requests::Repository;
use crate::git::process::GitCommand;
use crate::git::{RemoteLookup, repo};
use crate::store::steward::{DiscoveredProposal, UpsertProposalOutcome};
use crate::sync::LockExt;
use crate::worktree::registration;

const DAY_MS: i64 = 86_400_000;
const STALE_PR_DAYS: i64 = 14;
const ACTIVE_TERMINAL_THRESHOLD: u32 = 3;

struct DiscoveryBatch {
    items: Vec<DiscoveredProposal>,
    reconcile_prefixes: Vec<&'static str>,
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
    now_ms: Timestamp,
) -> Vec<DiscoveredProposal> {
    let mut out = Vec::new();
    let pr_num = pr.identity.key.number;
    let pr_number = pr_num.get();
    let title = pr.snapshot.title.clone();
    let url = pr.identity.url.clone();
    if pr.snapshot.checks_state == Some(PullRequestChecksState::Failing) {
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
    if pr.snapshot.mergeability == Some(PullRequestMergeability::Conflicting) {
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
    if let Some(days) = inactive_days_since(pr.snapshot.updated_at.as_deref(), now_ms)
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
    if pr.requested_viewer {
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
    batch
        .reconcile_prefixes
        .extend(["failed_ci:", "conflicting_pr:", "stale_pr:", "review_pr:"]);
    for row in rows {
        if let ForgeListItem::PullRequest(pr) = row {
            batch
                .items
                .extend(proposals_for_pr(engine, repo, *pr, now_ms).await);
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
    }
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
        project_id: &ProjectId,
        root: &Path,
        now: Timestamp,
    ) -> Vec<DiscoveryBatch> {
        let mut batches = vec![
            collect_merged_branches(self, root).await,
            collect_worktrees_and_caches(self, project_id).await,
            collect_local_health(self, project_id),
        ];
        if let Some(repo) = self.git_at(root).github_repository().await {
            batches.push(collect_github_prs(self, &repo, now).await);
            batches.push(collect_github_issues(self, &repo).await);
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

    fn finalize_patrol(
        &self,
        project: &ProjectSummary,
        record: StewardRecord,
        mut last_digest: Option<StewardDigest>,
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
        let digest_due = record
            .last_digest_at
            .is_none_or(|last| now.saturating_sub(last) >= DAY_MS);
        let emitted_digest = if digest_due && (open_count > 0 || outcome.auto_executed > 0) {
            let digest = build_digest(project_id, &proposals, outcome.auto_executed, now);
            last_digest = Some(digest.clone());
            self.hub().publish_env(&EnvEvent::StewardDigestReady {
                digest: digest.clone(),
            });
            Some(digest)
        } else {
            None
        };
        let mut finished = self
            .store()
            .steward(project_id)?
            .map(|stored| stored.record)
            .unwrap_or(record);
        finished.last_patrol_at = Some(now);
        finished.next_patrol_at = if finished.enabled {
            next_patrol_at(now, finished.patrol_interval_minutes, &finished.weekdays)
        } else {
            None
        };
        if let Some(digest) = &emitted_digest {
            finished.last_digest_at = Some(digest.generated_at);
        }
        let agent_id = self.resolve_steward_agent(project, &finished);
        finished.open_proposal_count = open_count;
        finished.status = self.compute_steward_status(&finished, &agent_id, open_count);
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
            digest: emitted_digest,
        })
    }

    pub(crate) async fn run_steward_patrol(
        self: &Arc<Self>,
        project_id: &ProjectId,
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

        let batches = self
            .collect_all_batches(project_id, Path::new(&project.workspace_root), now)
            .await;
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
        let triaged = self
            .triage_new_issues(project_id, &record, &agent_id, mcp_supported, now)
            .await?;

        let outcome = PatrolOutcome {
            discovered: recorded.discovered,
            resolved: recorded.resolved,
            auto_executed,
            triaged,
            ran_at: now,
        };
        self.finalize_patrol(&project, record, last_digest, &outcome)
    }
}
