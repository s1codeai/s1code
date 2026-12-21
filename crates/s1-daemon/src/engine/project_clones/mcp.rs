use std::path::Path;
use std::sync::Arc;

use s1_protocol::model::{ProjectTrackedFolder, ThreadSummary};
use s1_protocol::project_clone::{ProjectCloneToolInput, ProjectCloneToolResult};
use s1_protocol::source_control::{
    SourceControlRepositoryInfo, SourceControlRepositoryLookupInput,
};
use s1_protocol::task::InteractionMode;
use s1_protocol::{ErrorCode, PermissionMode, ProjectId, RpcError, ThreadId};
use tokio::sync::{oneshot, watch};

use super::{Attempt, destination_path, finish_clone, validate_tracked_folders};
use crate::engine::Engine;
use crate::git::clone::{CloneFailure, CloneRemote};
use crate::git::process::{GitProcessError, SETUP_CANCEL};
use crate::sync::LockExt;

struct CancelOnDrop(watch::Sender<bool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

struct AgentClone {
    id: ProjectId,
    cwd: String,
    tracked_folders: Vec<ProjectTrackedFolder>,
    repository: Option<SourceControlRepositoryInfo>,
    remote: CloneRemote,
    caller: ThreadId,
}

impl Engine {
    pub(crate) fn may_change_environment(thread: &ThreadSummary) -> bool {
        !thread.archived
            && thread.permission_mode == PermissionMode::FullAccess
            && thread.interaction_mode == InteractionMode::Default
    }

    fn check_agent_clone(&self, caller: &ThreadId) -> Result<(), RpcError> {
        if self
            .store()
            .thread(caller)
            .is_ok_and(|thread| Self::may_change_environment(&thread))
        {
            Ok(())
        } else {
            Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "environment_write_denied"))
        }
    }

    pub(crate) async fn clone_for_agent(
        self: &Arc<Self>,
        caller: &ThreadId,
        input: ProjectCloneToolInput,
    ) -> Result<ProjectCloneToolResult, RpcError> {
        let root = destination_path(&input.destination_path)?;
        let (remote, repository) = self.resolve_tool_clone(&root, &input).await?;
        let action = self.project_clones.action.lock().await;
        self.check_agent_clone(caller)?;
        let cwd = root.to_string_lossy().into_owned();
        if self.store().project_at(&cwd)?.is_some() {
            return Err(
                RpcError::new(ErrorCode::AlreadyExists).with("reason", "clone_project_exists")
            );
        }
        let tracked_folders = validate_tracked_folders(&cwd, input.tracked_folders)?;
        let (active, attempt) = self.clone_attempt(root)?;
        let _cancel = CancelOnDrop(active.cancel.clone());
        let id = ProjectId::new();
        self.project_clones
            .state
            .locked()
            .unregistered
            .insert(id.clone(), active);
        let job = AgentClone {
            id,
            cwd,
            tracked_folders,
            repository,
            remote,
            caller: caller.clone(),
        };
        let (result, response) = oneshot::channel();
        let engine = self.clone();
        tokio::spawn(async move {
            let outcome = engine.complete_agent_clone(&job, &attempt).await;
            let Attempt {
                closed, _checkout, ..
            } = attempt;
            drop(_checkout);
            closed.send_replace(true);
            engine
                .project_clones
                .state
                .locked()
                .unregistered
                .remove(&job.id);
            let _ = result.send(outcome);
        });
        drop(action);
        response.await.map_err(RpcError::internal)?
    }

    async fn resolve_tool_clone(
        &self,
        root: &Path,
        input: &ProjectCloneToolInput,
    ) -> Result<(CloneRemote, Option<SourceControlRepositoryInfo>), RpcError> {
        let Some((provider, repository)) = input.provider.zip(input.repository.as_deref()) else {
            let raw = input.remote_url.as_deref().ok_or_else(|| {
                RpcError::new(ErrorCode::InvalidParams).with("reason", "invalid_clone_url")
            })?;
            return Ok((CloneRemote::parse(raw, input.protocol)?, None));
        };
        let repository = self
            .lookup_source_repository(SourceControlRepositoryLookupInput {
                provider,
                repository: repository.to_owned(),
                cwd: root
                    .parent()
                    .map(|parent| parent.to_string_lossy().into_owned()),
            })
            .await?;
        let remote = CloneRemote::from_repository(&repository, input.protocol)?;
        Ok((remote, Some(repository)))
    }

    async fn complete_agent_clone(
        &self,
        job: &AgentClone,
        attempt: &Attempt,
    ) -> Result<ProjectCloneToolResult, RpcError> {
        let transfer = SETUP_CANCEL
            .scope(
                attempt.cancel.clone(),
                job.remote
                    .run(&attempt.destination, self.path_env(), &|_| {}),
            )
            .await;
        let transfer = if *attempt.cancel.borrow() {
            Err(CloneFailure::Process(GitProcessError::Cancelled))
        } else {
            transfer
        };
        let remote_url = match transfer {
            Ok(url) => url.to_owned(),
            Err(error) => {
                let (_, failure) =
                    finish_clone(&job.remote, &attempt.destination, Err(error)).await;
                return Err(failure
                    .unwrap_or_else(|| CloneFailure::Process(GitProcessError::Cancelled).rpc()));
            }
        };
        if let Err(error) = self.check_agent_clone(&job.caller) {
            job.remote
                .discard(&attempt.destination)
                .await
                .map_err(CloneFailure::rpc)?;
            return Err(error);
        }
        if !job.tracked_folders.is_empty() {
            let name = attempt
                .destination
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&job.cwd);
            let project = self.store().insert_project(
                job.id.clone(),
                &job.cwd,
                name,
                None,
                job.tracked_folders.clone(),
                self.clock().now_ms(),
            )?;
            self.publish_project(&project);
            self.refresh_project_repository_identity(
                &project.project_id,
                &attempt.destination.path,
            )
            .await;
        }
        Ok(ProjectCloneToolResult {
            cwd: job.cwd.clone(),
            remote_url,
            repository: job.repository.clone(),
        })
    }
}
