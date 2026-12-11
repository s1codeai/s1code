use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProposalId, ThreadId};
use s1_protocol::model::{Actor, CreationSource};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::steward::{Proposal, ProposalPayload, ProposalStatus};
use s1_protocol::task::InteractionMode;
use s1_protocol::worktree::{WorktreeCacheTarget, WorktreeRemovalOutcome};
use s1_protocol::{ErrorCode, RpcError};

use super::memory::append_memory_note;
use crate::engine::Engine;
use crate::git::process::GitCommand;
use crate::git::{DefaultBranchUnavailable, RemoteLookup, repo};
use crate::store::NewThread;
use crate::worktree::registration;

fn default_branch_error(err: DefaultBranchUnavailable) -> RpcError {
    let reason = match err {
        DefaultBranchUnavailable::AmbiguousRemote => "ambiguous_remote",
        DefaultBranchUnavailable::LocalHead => "local_head_missing",
        DefaultBranchUnavailable::RemoteHead => "remote_head_missing",
    };
    RpcError::new(ErrorCode::NotARepository).with("reason", reason)
}

fn protection_label(reason: s1_protocol::worktree::WorktreeProtection) -> String {
    serde_json::to_value(reason)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{reason:?}"))
}

async fn is_ancestor(root: &Path, branch: &str, base: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    GitCommand::new(root)
        .args(["merge-base", "--is-ancestor", &reference, base])
        .allow_non_zero_exit()
        .run()
        .await
        .is_ok_and(|out| out.code == 0)
}

async fn has_unique_commits(root: &Path, branch: &str, base: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    let Ok(out) = repo::git(root, &["cherry", base, &reference]).await else {
        return true;
    };
    out.lines().any(|line| line.starts_with('+'))
}

impl Engine {
    pub(super) async fn execute_proposal(
        self: &Arc<Self>,
        proposal: &Proposal,
        auto: bool,
    ) -> Result<Proposal, RpcError> {
        let now = self.clock().now_ms();
        let executing = self.store().update_proposal_state(
            &proposal.proposal_id,
            ProposalStatus::Executing,
            None,
            None,
            None,
            now,
        )?;
        self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
            proposal: Box::new(executing),
        });
        let outcome = self.run_proposal_action(proposal).await;
        let done_at = self.clock().now_ms();
        match outcome {
            Ok(child_thread_id) => {
                let status = if auto {
                    ProposalStatus::AutoExecuted
                } else {
                    ProposalStatus::Executed
                };
                let updated = self.store().update_proposal_state(
                    &proposal.proposal_id,
                    status,
                    None,
                    child_thread_id.as_ref(),
                    None,
                    done_at,
                )?;
                self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
                    proposal: Box::new(updated.clone()),
                });
                self.refresh_steward_summary(&proposal.project_id, done_at)?;
                Ok(updated)
            }
            Err(error) => {
                let code = error.code.as_str().to_owned();
                let failed = self.store().update_proposal_state(
                    &proposal.proposal_id,
                    ProposalStatus::Failed,
                    None,
                    None,
                    Some(&code),
                    done_at,
                )?;
                self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
                    proposal: Box::new(failed),
                });
                self.refresh_steward_summary(&proposal.project_id, done_at)?;
                Err(error)
            }
        }
    }

    async fn run_proposal_action(
        self: &Arc<Self>,
        proposal: &Proposal,
    ) -> Result<Option<ThreadId>, RpcError> {
        match &proposal.payload {
            ProposalPayload::MergedBranch {
                branch,
                remote_deleted,
                ..
            } => {
                self.execute_merged_branch(&proposal.project_id, branch, *remote_deleted)
                    .await?;
                Ok(None)
            }
            ProposalPayload::StaleWorktree { path, .. } => {
                let removal = self.remove_managed_worktree(Path::new(path)).await?;
                if removal.outcome != WorktreeRemovalOutcome::Removed {
                    return Err(RpcError::new(ErrorCode::CheckoutBusy).with(
                        "reason",
                        removal
                            .reason
                            .map(protection_label)
                            .unwrap_or_else(|| "worktree_protected".to_owned()),
                    ));
                }
                Ok(None)
            }
            ProposalPayload::BuildCaches { path, .. } => {
                let report = self
                    .clear_worktree_caches(WorktreeCacheTarget::Path { path: path.clone() })
                    .await?;
                if let Some(reason) = report.entries.iter().find_map(|entry| entry.reason) {
                    return Err(RpcError::new(ErrorCode::CheckoutBusy)
                        .with("reason", protection_label(reason)));
                }
                Ok(None)
            }
            ProposalPayload::StalePullRequest { pr_number, .. } => {
                self.execute_close_stale_pr(&proposal.project_id, *pr_number)
                    .await?;
                Ok(None)
            }
            ProposalPayload::FailedCi {
                pr_number,
                title,
                url,
                head_sha,
                failed_checks,
            } => {
                let prompt = format!(
                    "Fix the failing CI checks on pull request #{pr_number} ({title}).\nURL: {url}\nHead SHA: {head_sha}\nFailed checks: {}\nInspect the failures, apply minimal fixes in this isolated worktree, verify tests pass, and summarize.",
                    if failed_checks.is_empty() {
                        "unknown".to_owned()
                    } else {
                        failed_checks.join(", ")
                    }
                );
                let title = format!("Fix CI for PR #{pr_number}");
                let child = self
                    .dispatch_code_thread(&proposal.project_id, &title, &prompt)
                    .await?;
                Ok(Some(child))
            }
            ProposalPayload::ConflictingPullRequest {
                pr_number,
                title,
                url,
                head_ref,
            } => {
                let prompt = format!(
                    "Rebase conflicting pull request #{pr_number} ({title}) on branch `{head_ref}`.\nURL: {url}\nResolve merge conflicts in this isolated worktree, verify tests pass, and summarize."
                );
                let title = format!("Rebase PR #{pr_number}");
                let child = self
                    .dispatch_code_thread(&proposal.project_id, &title, &prompt)
                    .await?;
                Ok(Some(child))
            }
            ProposalPayload::ReviewRequested { .. }
            | ProposalPayload::NewIssue { .. }
            | ProposalPayload::LocalHealth { .. }
            | ProposalPayload::UncommittedThread { .. }
            | ProposalPayload::FileOverlap { .. }
            | ProposalPayload::UnpushedBranch { .. }
            | ProposalPayload::StalledThread { .. } => Ok(None),
        }
    }

    async fn execute_merged_branch(
        &self,
        project_id: &s1_protocol::ids::ProjectId,
        branch: &str,
        remote_deleted: bool,
    ) -> Result<(), RpcError> {
        let project = self.store().project(project_id)?;
        let root = Path::new(&project.workspace_root);
        let common = repo::common_dir(root)
            .await
            .map_err(|_| RpcError::new(ErrorCode::NotARepository))?;
        let _lock = self.checkout_lock(&common).lock_owned().await;
        let default = self
            .git_at(root)
            .default_branch(RemoteLookup::LocalRefs)
            .await
            .map_err(default_branch_error)?;
        if branch == default.name {
            return Err(RpcError::invalid_params("cannot delete default branch"));
        }
        if repo::current_branch(root).await.as_deref() == Some(branch) {
            return Err(RpcError::new(ErrorCode::CheckoutBusy));
        }
        if let Ok(entries) = registration::registered(root).await
            && entries
                .iter()
                .any(|entry| entry.branch.as_deref() == Some(branch))
        {
            return Err(RpcError::new(ErrorCode::CheckoutBusy));
        }
        let base_ref = default.reference();
        if is_ancestor(root, branch, &base_ref).await {
            repo::git(root, &["branch", "-d", "--", branch])
                .await
                .map_err(|err| RpcError::internal(err.to_string()))?;
        } else if remote_deleted && !has_unique_commits(root, branch, &base_ref).await {
            repo::git(root, &["branch", "-D", "--", branch])
                .await
                .map_err(|err| RpcError::internal(err.to_string()))?;
        } else {
            return Err(RpcError::invalid_params("branch has unmerged commits"));
        }
        self.ref_snapshots.invalidate(&common);
        Ok(())
    }

    async fn execute_close_stale_pr(
        &self,
        project_id: &s1_protocol::ids::ProjectId,
        pr_number: u32,
    ) -> Result<(), RpcError> {
        let project = self.store().project(project_id)?;
        let repo = self
            .git_at(Path::new(&project.workspace_root))
            .github_repository()
            .await
            .ok_or_else(|| RpcError::new(ErrorCode::NotFound).with("kind", "repository"))?;
        let number =
            NonZeroU32::new(pr_number).ok_or_else(|| RpcError::invalid_params("pr_number"))?;
        self.forge()
            .close_pull_request(&repo, number)
            .await
            .map_err(|error| error.rpc("steward.proposal.act"))
    }

    async fn dispatch_code_thread(
        self: &Arc<Self>,
        project_id: &s1_protocol::ids::ProjectId,
        title: &str,
        prompt: &str,
    ) -> Result<ThreadId, RpcError> {
        let now = self.clock().now_ms();
        let steward_thread = self.ensure_steward_thread(project_id, now).await?;
        let project = self.store().project(project_id)?;
        let root = Path::new(&project.workspace_root);
        let default = self
            .git_at(root)
            .default_branch(RemoteLookup::LocalRefs)
            .await
            .map_err(default_branch_error)?;
        let strategy = WorkspaceStrategy::Worktree {
            base_ref: default.name.into(),
            branch: None,
            start_from_origin: Some(false),
        };
        let new = NewThread {
            title: title.to_owned(),
            ..NewThread::child_of(&steward_thread, Actor::System, CreationSource::Server)
        };
        let new = NewThread {
            interaction_mode: InteractionMode::Default,
            ..new
        };
        let (_, setup_task) = self.begin_provision(new, strategy, Some(prompt))?;
        let child = setup_task
            .await
            .map_err(RpcError::internal)?
            .map_err(RpcError::from)?;
        Ok(child.thread_id)
    }

    pub(super) fn dismiss_proposal(
        &self,
        proposal_id: &ProposalId,
        reason: Option<&str>,
    ) -> Result<Proposal, RpcError> {
        let proposal = self.store().proposal(proposal_id)?;
        let now = self.clock().now_ms();
        let updated = self.store().update_proposal_state(
            proposal_id,
            ProposalStatus::Dismissed,
            None,
            None,
            None,
            now,
        )?;
        let note = match reason.map(str::trim).filter(|r| !r.is_empty()) {
            Some(reason) => format!(
                "dismissed {} ({}): {}",
                proposal.action_kind.as_str(),
                proposal.fingerprint,
                reason
            ),
            None => format!(
                "dismissed {} ({})",
                proposal.action_kind.as_str(),
                proposal.fingerprint
            ),
        };
        append_memory_note(&self.home(), &proposal.project_id, &note)?;
        self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
            proposal: Box::new(updated.clone()),
        });
        self.refresh_steward_summary(&proposal.project_id, now)?;
        Ok(updated)
    }

    pub(super) fn snooze_proposal(
        &self,
        proposal_id: &ProposalId,
        until: s1_protocol::model::Timestamp,
    ) -> Result<Proposal, RpcError> {
        let now = self.clock().now_ms();
        if until <= now {
            return Err(RpcError::invalid_params(
                "snooze until must be in the future",
            ));
        }
        let proposal = self.store().proposal(proposal_id)?;
        let updated = self.store().update_proposal_state(
            proposal_id,
            ProposalStatus::Snoozed,
            Some(until),
            None,
            None,
            now,
        )?;
        let note = format!(
            "snoozed {} ({}) until {}",
            proposal.action_kind.as_str(),
            proposal.fingerprint,
            until
        );
        append_memory_note(&self.home(), &proposal.project_id, &note)?;
        self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
            proposal: Box::new(updated.clone()),
        });
        self.refresh_steward_summary(&proposal.project_id, now)?;
        Ok(updated)
    }
}
