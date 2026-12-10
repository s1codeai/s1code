use std::path::Path;

use s1_protocol::project_clone::ProjectCloneProtocol;
use s1_protocol::source_control::{
    SourceControlPublishRepositoryInput, SourceControlPublishRepositoryResult,
    SourceControlPublishStatus, SourceControlRepositoryInfo, SourceControlRepositoryLookupInput,
};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;

use super::actions::{GitActionFailure, classify_push_failure, failure};
use super::{Git, repo, thread_status};
use crate::engine::Engine;

impl Engine {
    pub(crate) async fn lookup_source_repository(
        &self,
        input: SourceControlRepositoryLookupInput,
    ) -> Result<SourceControlRepositoryInfo, RpcError> {
        let checkout = match input
            .cwd
            .as_deref()
            .map(Path::new)
            .filter(|path| path.is_absolute())
        {
            Some(path) => self.git_at(path).github_repository().await,
            None => None,
        };
        self.forge()
            .lookup_repository(&input.repository, checkout.as_ref().map(|repo| &repo.host))
            .await
            .map_err(|error| error.rpc("source_control_repository"))
    }

    pub(crate) async fn publish_repository(
        &self,
        input: SourceControlPublishRepositoryInput,
    ) -> Result<SourceControlPublishRepositoryResult, RpcError> {
        let path = Path::new(&input.cwd);
        if !path.is_absolute() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "cwd"));
        }
        let root = repo::toplevel(path)
            .await
            .ok_or(ErrorCode::NotARepository)?;
        let _remote = self.runtime_shared().reserve_remote_checkout(&root).await;
        let checkout = self.checkout_lock(&root).lock_owned().await;
        self.assert_checkout_idle(&root, None).await?;
        let git = self.git_at(&root);
        let branch = repo::current_branch(&root)
            .await
            .ok_or_else(|| failure(GitActionFailure::DetachedHead))?;
        let preferred = input
            .remote_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("origin");
        git.validate_publish_remote(preferred).await?;
        let repository = self
            .forge()
            .create_repository(&input.repository, input.visibility)
            .await
            .map_err(|error| error.rpc("source_control_repository"))?;
        let repository_url = repository.url.clone();
        let result = git
            .publish_new_remote(repository, preferred, branch.clone(), input.protocol)
            .await
            .map_err(|error| {
                error
                    .with("repository_url", repository_url)
                    .with("branch", branch)
            });
        let shared = self.runtime_shared();
        let head = thread_status::publish_checkout_branch(shared, &root, &git).await;
        drop(checkout);
        if let Err(error) = match head {
            Ok(head) => thread_status::refresh_checkout(shared, &root, &git, &head, None).await,
            Err(error) => Err(error),
        } {
            tracing::warn!(%error, "could not refresh checkout after repository publication");
        }
        match self.store().projects() {
            Ok(projects) => {
                for project in projects.into_iter().filter(|project| !project.is_scratch()) {
                    let workspace = Path::new(&project.workspace_root);
                    if workspace.starts_with(&root) {
                        self.refresh_project_repository_identity(&project.project_id, workspace)
                            .await;
                    }
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not read projects after repository publication")
            }
        }
        result
    }
}

impl Git {
    async fn validate_publish_remote(&self, name: &str) -> Result<(), RpcError> {
        let reference = format!("refs/remotes/{name}/HEAD");
        let args = ["check-ref-format", &reference];
        if name.starts_with('-') || self.run(&args, self.command(&args)).await.is_err() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "remoteName"));
        }
        Ok(())
    }

    async fn publish_new_remote(
        &self,
        repository: SourceControlRepositoryInfo,
        preferred: &str,
        branch: String,
        protocol: Option<ProjectCloneProtocol>,
    ) -> Result<SourceControlPublishRepositoryResult, RpcError> {
        let mut remote_url = match protocol {
            Some(ProjectCloneProtocol::Https) => repository.url.clone(),
            None | Some(ProjectCloneProtocol::Auto | ProjectCloneProtocol::Ssh) => {
                repository.ssh_url.clone()
            }
        };
        let remote_name = self
            .add_publish_remote(preferred, &remote_url)
            .await
            .map_err(|error| error.with("remote_url", remote_url.clone()))?;
        let status = if self.head().await.is_some() {
            if let Err(error) = self.push_published_branch(&remote_name, &branch).await {
                let reason = error.params.get("reason").and_then(Value::as_str);
                let ssh_denied = matches!(
                    reason,
                    Some("authentication_failed" | "host_key_unverified")
                );
                if protocol == Some(ProjectCloneProtocol::Ssh)
                    || remote_url != repository.ssh_url
                    || !ssh_denied
                {
                    return Err(push_error(error, &remote_name, &remote_url));
                }
                let args = ["remote", "set-url", "--", &remote_name, &repository.url];
                self.run(&args, self.command(&args))
                    .await
                    .map_err(|_| push_error(error, &remote_name, &remote_url))?;
                remote_url.clone_from(&repository.url);
                self.push_published_branch(&remote_name, &branch)
                    .await
                    .map_err(|err| push_error(err, &remote_name, &remote_url))?;
            }
            SourceControlPublishStatus::Pushed
        } else {
            SourceControlPublishStatus::RemoteAdded
        };
        Ok(SourceControlPublishRepositoryResult {
            repository,
            remote_name,
            remote_url,
            branch,
            status,
        })
    }

    async fn add_publish_remote(&self, preferred: &str, url: &str) -> Result<String, RpcError> {
        let names = repo::remotes(&self.root).await;
        let name = std::iter::once(preferred.to_owned())
            .chain((2..=100).map(|suffix| format!("{preferred}-{suffix}")))
            .find(|name| !names.contains(name))
            .ok_or(ErrorCode::AlreadyExists)?;
        let args = ["remote", "add", "--", &name, url];
        self.run(&args, self.command(&args)).await?;
        Ok(name)
    }

    async fn push_published_branch(&self, remote: &str, branch: &str) -> Result<(), RpcError> {
        let reference = format!("refs/heads/{branch}");
        let args = [
            "push",
            "--porcelain",
            "--set-upstream",
            "--",
            remote,
            &reference,
        ];
        let output = self
            .hook_command(&args)
            .allow_non_zero_exit()
            .run()
            .await
            .map_err(|error| {
                tracing::warn!(%error, "could not push a published repository");
                failure(GitActionFailure::CommandFailed)
            })?;
        if output.success() {
            Ok(())
        } else {
            Err(classify_push_failure(output))
        }
    }
}

fn push_error(error: RpcError, name: &str, url: &str) -> RpcError {
    error.with("remote_name", name).with("remote_url", url)
}
