use std::path::{Path, PathBuf};

use s1_protocol::git_action::{
    GitActionProgressLabel, GitActionProgressPhase, GitBranchStep, GitCommitStep, GitPushStep,
    GitRunStackedActionParams, GitRunStackedActionResult, GitStackedAction,
};
use s1_protocol::{ErrorCode, RpcError, ThreadId};
use tokio::sync::OwnedMutexGuard;

use super::action_progress::ActionProgress;
use super::actions::{Committed, GitActionFailure, expected_branch, failure};
use super::{repo, thread_status};
use crate::engine::Engine;

pub(super) struct ActionCheckout {
    pub(super) root: PathBuf,
    pub(super) agent_id: Option<String>,
    thread_id: Option<ThreadId>,
}

impl ActionCheckout {
    pub(super) fn for_thread(engine: &Engine, id: &ThreadId) -> Result<Self, RpcError> {
        let root = engine.thread_workspace(id)?;
        let thread = engine.store().thread(id)?;
        Ok(Self {
            root,
            agent_id: Some(thread.agent_id),
            thread_id: Some(id.clone()),
        })
    }

    async fn for_request(
        engine: &Engine,
        params: &GitRunStackedActionParams,
    ) -> Result<Self, RpcError> {
        let cwd = Path::new(&params.cwd);
        if !cwd.is_absolute() {
            return Err(invalid("cwd"));
        }
        if let Some(id) = &params.thread_id {
            let checkout = Self::for_thread(engine, id)?;
            if let Some(project_id) = &params.project_id
                && &engine.store().thread(id)?.project_id != project_id
            {
                return Err(invalid("projectId"));
            }
            if crate::worktree::directory::real_location(cwd)
                != crate::worktree::directory::real_location(&checkout.root)
            {
                return Err(failure(GitActionFailure::BranchChanged));
            }
            return Ok(checkout);
        }
        let root = repo::toplevel(cwd).await.ok_or(ErrorCode::NotARepository)?;
        let mut agent_id = engine.settings().defaults.agent_id;
        if let Some(project_id) = &params.project_id {
            let project = engine.store().project(project_id)?;
            let project_root = Path::new(&project.workspace_root);
            let project_common = repo::common_dir(project_root)
                .await
                .map_err(|_| invalid("projectId"))?;
            let common = repo::common_dir(&root)
                .await
                .map_err(|_| ErrorCode::NotARepository)?;
            if crate::worktree::directory::real_location(&common)
                != crate::worktree::directory::real_location(&project_common)
            {
                return Err(invalid("projectId"));
            }
            agent_id = project.default_agent_id.or(agent_id);
        }
        Ok(Self {
            root,
            agent_id,
            thread_id: None,
        })
    }

    pub(super) async fn reserve(&self, engine: &Engine) -> Result<OwnedMutexGuard<()>, RpcError> {
        let guard = match &self.thread_id {
            Some(id) => {
                let (current, guard) = engine.reserve_thread(id).await?;
                if current != self.root || engine.thread_workspace(id)? != self.root {
                    return Err(failure(GitActionFailure::BranchChanged));
                }
                guard
            }
            None => engine.checkout_lock(&self.root).lock_owned().await,
        };
        engine.assert_checkout_idle(&self.root, None).await?;
        Ok(guard)
    }

    pub(super) async fn refresh(&self, engine: &Engine) {
        if let Some(id) = &self.thread_id
            && let Err(error) = thread_status::refresh_thread(engine.runtime_shared(), id).await
        {
            tracing::debug!(thread = %id, %error, "Git status refresh after action failed");
        }
    }
}

fn invalid(field: &str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("field", field)
}

impl Engine {
    pub(crate) async fn run_stacked_action(
        &self,
        params: GitRunStackedActionParams,
    ) -> Result<GitRunStackedActionResult, RpcError> {
        let (commit, push) = match params.action {
            GitStackedAction::Commit => (true, false),
            GitStackedAction::Push => (false, true),
            GitStackedAction::CommitPush => (true, true),
            GitStackedAction::CreatePr | GitStackedAction::CommitPushPr => {
                return Err(invalid("action"));
            }
        };
        let feature_branch = params.feature_branch.unwrap_or_default();
        if feature_branch && !commit {
            return Err(invalid("featureBranch"));
        }
        let checkout = ActionCheckout::for_request(self, &params).await?;
        let phases = [
            feature_branch.then_some(GitActionProgressPhase::Branch),
            commit.then_some(GitActionProgressPhase::Commit),
            push.then_some(GitActionProgressPhase::Push),
        ]
        .into_iter()
        .flatten()
        .collect();
        let progress = ActionProgress::start(
            self,
            checkout.thread_id.as_ref(),
            &checkout.root,
            &params.action_id,
            params.action,
            phases,
        )?;
        let result = self
            .stacked_steps(&checkout, &params, commit, push, progress.as_ref())
            .await;
        if let Some(progress) = progress {
            progress.finish(&result);
        }
        result
    }

    async fn stacked_steps(
        &self,
        checkout: &ActionCheckout,
        params: &GitRunStackedActionParams,
        commit: bool,
        push: bool,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<GitRunStackedActionResult, RpcError> {
        let branch = expected_branch(&checkout.root, params.expected_branch.as_deref()).await?;
        let (committed, commit) = if commit {
            match self
                .stacked_commit(checkout, params, &branch, progress)
                .await
            {
                Ok((committed, subject)) => {
                    let step = GitCommitStep::Created {
                        commit_sha: committed.sha.clone(),
                        subject,
                    };
                    (Some(committed), step)
                }
                Err(error)
                    if error
                        .params
                        .get("reason")
                        .and_then(serde_json::Value::as_str)
                        == Some(GitActionFailure::NothingToCommit.as_str()) =>
                {
                    (None, GitCommitStep::SkippedNoChanges)
                }
                Err(error) => return Err(error),
            }
        } else {
            (None, GitCommitStep::SkippedNotRequested)
        };
        let created_branch = committed.as_ref().filter(|commit| commit.branch != branch);
        let push = if push {
            let target = committed
                .as_ref()
                .map_or(branch.as_str(), |commit| commit.branch.as_str());
            let oid = committed.as_ref().map(|commit| commit.sha.as_str());
            self.push_at(checkout, params, target, oid, progress)
                .await
                .map_err(|mut error| {
                    if let Some(commit) = &committed {
                        error = error
                            .with("committed_branch", commit.branch.clone())
                            .with("commit_sha", commit.sha.clone());
                    }
                    if let Some(commit) = created_branch {
                        error = error.with("created_branch", commit.branch.clone());
                    }
                    error
                })?
        } else {
            GitPushStep::SkippedNotRequested
        };
        let branch = created_branch.map_or(GitBranchStep::SkippedNotRequested, |commit| {
            GitBranchStep::Created {
                name: commit.branch.clone(),
            }
        });
        Ok(GitRunStackedActionResult {
            action: params.action,
            branch,
            commit,
            push,
        })
    }

    async fn stacked_commit(
        &self,
        checkout: &ActionCheckout,
        params: &GitRunStackedActionParams,
        branch: &str,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<(Committed, String), RpcError> {
        let feature_branch = params.feature_branch.unwrap_or_default();
        let explicit_message = params
            .commit_message
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        if let Some(progress) = progress {
            let (phase, label) = if feature_branch {
                (
                    GitActionProgressPhase::Branch,
                    GitActionProgressLabel::PreparingFeatureBranch,
                )
            } else if explicit_message.is_some() {
                (
                    GitActionProgressPhase::Commit,
                    GitActionProgressLabel::Committing,
                )
            } else {
                (
                    GitActionProgressPhase::Commit,
                    GitActionProgressLabel::GeneratingCommitMessage,
                )
            };
            progress.phase(phase, label);
        }
        let generated;
        let message = match explicit_message {
            Some(message) => message,
            None => {
                generated = self
                    .generate_commit_for(checkout, params.file_paths.as_deref(), feature_branch)
                    .await?;
                &generated
            }
        };
        let commit = self
            .commit_at(checkout, params, branch, message, progress)
            .await?;
        Ok((
            commit,
            message.lines().next().unwrap_or_default().to_owned(),
        ))
    }
}
