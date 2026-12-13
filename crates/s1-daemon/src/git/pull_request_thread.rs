use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use s1_protocol::model::ProjectSummary;
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::platform::canonicalize;
use s1_protocol::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadMode,
    GitPreparePullRequestThreadResult, GitPullRequestLocation, GitPullRequestRefInput,
    GitResolvePullRequestResult, ThreadPullRequestKey, checkout_reference,
};
use s1_protocol::workbench::WorkspaceSearchRoot;
use s1_protocol::{ErrorCode, RpcError};

use super::{Git, repo};
use crate::engine::Engine;
use crate::forge::{
    Error,
    pull_requests::{CheckoutPullRequest, Repository, parse_identity},
};
use crate::worktree::{directory, registration};

struct Target {
    project: ProjectSummary,
    key: ThreadPullRequestKey,
    remote: Option<String>,
    detail: CheckoutPullRequest,
}

struct FetchedHead {
    sha: String,
    previous: Option<String>,
}

impl Engine {
    pub(crate) async fn resolve_pull_request(
        &self,
        input: GitPullRequestRefInput,
    ) -> Result<GitResolvePullRequestResult, RpcError> {
        let target = self.pull_request_target(input).await?;
        Ok(GitResolvePullRequestResult {
            checkout: self.locate_pull_request(&target).await,
            head_sha: Some(target.detail.head_sha),
            pull_request: target.detail.pull_request,
        })
    }

    async fn locate_pull_request(&self, target: &Target) -> Option<GitPullRequestLocation> {
        target.remote.as_ref()?;
        let root = Path::new(&target.project.workspace_root);
        let git = self.git_at(root);
        let branch = git.pr_branch(target, true).await.ok()?;
        let local = git.ref_worktree_root().await.ok()??;
        let reference = format!("refs/heads/{branch}");
        let tree = registration::registered(root)
            .await
            .ok()?
            .into_iter()
            .find(|entry| !entry.prunable && entry.branch.as_deref() == Some(&reference))?;
        let path = s1_provider::canonicalize_async(tree.path).await.ok()?;
        let _checkout = self.checkout_lock(&path).lock_owned().await;
        if repo::current_branch(&path).await.as_deref() != Some(&branch) {
            return None;
        }
        Some(GitPullRequestLocation {
            project_id: target.project.project_id.clone(),
            branch,
            head_sha: repo::resolve_commit(&path, "HEAD").await.ok()?,
            worktree_path: (path != local).then(|| path.to_string_lossy().into_owned()),
        })
    }

    pub(crate) async fn prepare_pull_request_thread(
        &self,
        input: GitPreparePullRequestThreadInput,
    ) -> Result<GitPreparePullRequestThreadResult, RpcError> {
        let target = self.pull_request_target(input.target).await?;
        let remote = target
            .remote
            .as_deref()
            .ok_or_else(|| invalid("wrong_repository"))?;
        let (branch, path, is_on_pull_request_head) = match input.mode {
            GitPreparePullRequestThreadMode::Local => {
                self.prepare_local_pr(&target, remote).await?
            }
            GitPreparePullRequestThreadMode::Worktree => {
                self.prepare_worktree_pr(&target, remote).await?
            }
        };
        let checkout = path
            .as_deref()
            .unwrap_or(Path::new(&target.project.workspace_root));
        let _checkout = self.checkout_lock(checkout).lock_owned().await;
        let head_sha = repo::resolve_commit(checkout, "HEAD").await.ok();
        let is_on_pull_request_head = is_on_pull_request_head
            && repo::current_branch(checkout).await.as_deref() == Some(&branch);
        Ok(GitPreparePullRequestThreadResult {
            head_sha,
            pull_request: target.detail.pull_request,
            branch,
            worktree_path: path.map(|path| path.to_string_lossy().into_owned()),
            is_on_pull_request_head,
        })
    }

    async fn pull_request_target(&self, input: GitPullRequestRefInput) -> Result<Target, RpcError> {
        let root = canonicalize(&input.cwd).map_err(|_| ErrorCode::NotARepository)?;
        let project = self
            .store()
            .projects()?
            .into_iter()
            .find(|project| !project.is_scratch() && Path::new(&project.workspace_root) == root)
            .ok_or_else(|| RpcError::not_found("workspace", &input.cwd))?;
        let reference =
            checkout_reference(&input.reference).ok_or_else(|| invalid("invalid_reference"))?;
        let git = self.git_at(&root);
        let remotes = git.github_remotes().await;
        let (repository, number) = if let Ok(number) = reference.parse::<NonZeroU32>() {
            let (_, repository) = remotes
                .iter()
                .min_by_key(|(name, _)| remote_priority(name))
                .ok_or_else(|| invalid("wrong_repository"))?;
            (repository.clone(), number)
        } else {
            let identity =
                parse_identity(&reference).ok_or_else(|| invalid("invalid_reference"))?;
            let repository = Repository::new(&identity.key.host, &identity.key.repository)
                .ok_or_else(|| invalid("invalid_reference"))?;
            (repository, identity.key.number)
        };
        let key = repository.identity(number).key;
        let remote = remotes
            .iter()
            .filter(|(_, repo)| repo.identity(number).key.matches(&key))
            .min_by_key(|(name, _)| remote_priority(name))
            .map(|(name, _)| name.clone());
        let detail = self
            .forge()
            .action_detail(&repository, number)
            .await
            .and_then(|pull| pull.checkout())
            .map_err(forge_failure)?;
        Ok(Target {
            project,
            key,
            remote,
            detail,
        })
    }

    async fn prepare_local_pr(
        &self,
        target: &Target,
        remote: &str,
    ) -> Result<(String, Option<PathBuf>, bool), RpcError> {
        let lease = self
            .reserve_ref_checkout(&WorkspaceSearchRoot::ProjectId(
                target.project.project_id.clone(),
            ))
            .await?;
        let result = async {
            let _common = lease.lock_common().await;
            let git = &lease.git;
            git.ensure_pr_clean().await?;
            let branch = git.pr_branch(target, false).await?;
            let head = git.fetch_pr_head(target, remote).await?;
            git.ensure_pr_clean().await?;
            if repo::has_commit(&git.root, &format!("refs/heads/{branch}")).await {
                git.pr_command(&["switch", "--", &branch]).await?;
            } else {
                git.pr_command(&["switch", "--no-track", "-c", &branch, &head.sha])
                    .await?;
            }
            let on_head = git.refresh_pr_checkout(&branch, &head).await;
            git.remember_pr_checkout(&branch, &target.detail.pull_request.url)
                .await?;
            Ok((branch, None, on_head))
        }
        .await;
        self.finish_ref_switch(lease).await;
        result
    }

    async fn prepare_worktree_pr(
        &self,
        target: &Target,
        remote: &str,
    ) -> Result<(String, Option<PathBuf>, bool), RpcError> {
        let root = Path::new(&target.project.workspace_root);
        let git = self.git_at(root);
        let common = git.ref_common_dir().await?;
        let reservation = self.checkout_lock(&common).lock_owned().await;
        let branch = git.pr_branch(target, true).await?;
        let local_ref = format!("refs/heads/{branch}");
        let listing = registration::registered(root)
            .await
            .map_err(|_| invalid("head_unavailable"))?;
        let existing = listing
            .into_iter()
            .find(|tree| tree.branch.as_deref() == Some(&local_ref));
        let head = git.fetch_pr_head(target, remote).await;
        if let Some(existing) = existing {
            let local = git
                .ref_worktree_root()
                .await?
                .ok_or(ErrorCode::NotARepository)?;
            let path = canonicalize(existing.path).map_err(|_| invalid("branch_in_use"))?;
            if path == local {
                return Err(invalid("branch_in_use"));
            }
            drop(reservation);
            let on_head = self
                .refresh_pr_worktree(&path, &branch, head.ok(), target)
                .await?;
            return Ok((branch, Some(path), on_head));
        }
        let head = head?;
        if repo::has_commit(root, &local_ref).await {
            let path = self
                .checkout_existing_pr_branch(
                    root,
                    &common,
                    &branch,
                    target.project.worktree_sparse_patterns_path.as_deref(),
                )
                .await?;
            drop(reservation);
            let on_head = self
                .refresh_pr_worktree(&path, &branch, Some(head), target)
                .await?;
            return Ok((branch, Some(path), on_head));
        }
        drop(reservation);
        self.prepare_new_pr_worktree(target, &branch, &head).await
    }

    async fn prepare_new_pr_worktree(
        &self,
        target: &Target,
        branch: &str,
        head: &FetchedHead,
    ) -> Result<(String, Option<PathBuf>, bool), RpcError> {
        use crate::worktree::PreparedWorkspace;
        let strategy = WorkspaceStrategy::Worktree {
            base_ref: head.sha.clone().into(),
            branch: Some(branch.to_owned()),
            start_from_origin: Some(false),
        };
        let prepared = self
            .prepare_workspace(&target.project, &strategy)
            .await
            .map_err(RpcError::from)?;
        let PreparedWorkspace::New { tree, .. } = &prepared else {
            return Err(RpcError::new(ErrorCode::Internal));
        };
        let path = tree.path.clone();
        let branch = tree.branch.clone();
        let git = self.git_at(&path);
        if let Err(error) = git
            .remember_pr_checkout(&branch, &target.detail.pull_request.url)
            .await
        {
            prepared.rollback(self).await;
            return Err(error);
        }
        let on_head = repo::resolve_commit(&path, "HEAD")
            .await
            .is_ok_and(|sha| sha == head.sha);
        prepared.release(self).await;
        Ok((branch, Some(path), on_head))
    }

    async fn checkout_existing_pr_branch(
        &self,
        root: &Path,
        common: &Path,
        branch: &str,
        sparse_patterns_path: Option<&str>,
    ) -> Result<PathBuf, RpcError> {
        let patterns =
            crate::worktree::sparse::read_patterns(root, branch, sparse_patterns_path).await?;
        let directory = directory::resolve(
            &self.settings().worktrees_directory,
            &self.default_worktrees_root(),
        )?;
        let candidate = registration::managed_path(&directory, root, common, branch);
        let path = directory::managed_location(&candidate, &directory)
            .ok_or(directory::DirectoryError::Unavailable)?;
        let tree = registration::Worktree::new(path.clone(), branch.to_owned());
        registration::add_registered(root, &tree, patterns.as_deref())
            .await
            .map_err(|_| invalid("branch_in_use"))?;
        if !registration::unlock(root, &tree).await {
            return Err(ErrorCode::CheckoutBusy.into());
        }
        Ok(path)
    }

    async fn refresh_pr_worktree(
        &self,
        path: &Path,
        branch: &str,
        head: Option<FetchedHead>,
        target: &Target,
    ) -> Result<bool, RpcError> {
        let _checkout = self.checkout_lock(path).lock_owned().await;
        if repo::current_branch(path).await.as_deref() != Some(branch) {
            return Err(ErrorCode::CheckoutBusy.into());
        }
        let git = self.git_at(path);
        let on_head = match head {
            Some(head) if self.assert_checkout_idle(path, None).await.is_ok() => {
                git.refresh_pr_checkout(branch, &head).await
            }
            Some(head) => repo::resolve_commit(path, "HEAD")
                .await
                .is_ok_and(|sha| sha == head.sha),
            None => repo::resolve_commit(path, "HEAD")
                .await
                .is_ok_and(|sha| sha == target.detail.head_sha),
        };
        git.remember_pr_checkout(branch, &target.detail.pull_request.url)
            .await?;
        Ok(on_head)
    }
}

impl Git {
    async fn pr_command(&self, args: &[&str]) -> Result<(), RpcError> {
        self.run(args, self.command(args)).await.map(|_| ())
    }

    async fn ensure_pr_clean(&self) -> Result<(), RpcError> {
        let args = ["status", "--porcelain", "--untracked-files=no"];
        let status = self.run(&args, self.command(&args)).await?;
        if !status.stdout.is_empty() {
            return Err(RpcError::new(ErrorCode::CheckoutBusy).with("reason", "tracked_changes"));
        }
        Ok(())
    }

    async fn pr_branch(&self, target: &Target, worktree: bool) -> Result<String, RpcError> {
        let head = &target.detail.pull_request.head_branch;
        if head.starts_with('-') {
            return Err(invalid("invalid_branch"));
        }
        self.pr_command(&["check-ref-format", "--branch", head])
            .await?;
        if !target.detail.fork {
            return Ok(head.clone());
        }
        if !worktree {
            let collision = target
                .detail
                .default_branch
                .as_ref()
                .is_none_or(|default| default == head);
            return match (&target.detail.fork_owner, collision) {
                (Some(owner), true) => {
                    let branch = format!("{owner}/{head}");
                    self.pr_command(&["check-ref-format", "--branch", &branch])
                        .await?;
                    Ok(branch)
                }
                _ => Ok(head.clone()),
            };
        }
        let existing = repo::local_branches(&self.root).await;
        let preferred = format!("s1code/pr-{}/{head}", target.key.number);
        let slot = |name: &str| {
            !existing.iter().any(|branch| {
                branch
                    .strip_prefix(name)
                    .is_some_and(|suffix| suffix.starts_with('/'))
                    || name
                        .strip_prefix(branch)
                        .is_some_and(|suffix| suffix.starts_with('/'))
            })
        };
        if slot(&preferred) {
            return Ok(preferred);
        }
        let flat = format!("s1code-pr-{}-{}", target.key.number, head.replace('/', "-"));
        if slot(&flat) {
            return Ok(flat);
        }
        (2..=existing.len().saturating_add(2))
            .map(|index| format!("{flat}-{index}"))
            .find(|name| slot(name))
            .ok_or_else(|| invalid("branch_in_use"))
    }

    async fn fetch_pr_head(&self, target: &Target, remote: &str) -> Result<FetchedHead, RpcError> {
        let reference = pr_ref(&target.key);
        let previous = repo::resolve_commit(&self.root, &reference).await.ok();
        let refspec = format!("+refs/pull/{}/head:{reference}", target.key.number);
        let args = [
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--",
            remote,
            &refspec,
        ];
        let sha = if self.pr_command(&args).await.is_ok() {
            repo::resolve_commit(&self.root, &reference)
                .await
                .map_err(|_| invalid("head_unavailable"))?
        } else {
            let recorded = &target.detail.head_sha;
            if !matches!(recorded.len(), 40 | 64)
                || !recorded.bytes().all(|b| b.is_ascii_hexdigit())
                || !repo::has_commit(&self.root, recorded).await
            {
                return Err(RpcError::new(ErrorCode::WorktreeFetchFailed)
                    .with("reason", "head_unavailable"));
            }
            self.pr_command(&["update-ref", &reference, recorded])
                .await?;
            recorded.clone()
        };
        Ok(FetchedHead { sha, previous })
    }

    async fn refresh_pr_checkout(&self, branch: &str, head: &FetchedHead) -> bool {
        let Ok(current) = repo::resolve_commit(&self.root, "HEAD").await else {
            return false;
        };
        if current == head.sha {
            return true;
        }
        if repo::current_branch(&self.root).await.as_deref() != Some(branch)
            || self.ensure_pr_clean().await.is_err()
        {
            return false;
        }
        let advanced = self
            .pr_command(&["merge", "--ff-only", "--no-edit", "--", &head.sha])
            .await
            .is_ok();
        if !advanced && head.previous.as_ref() == Some(&current) {
            let _ = self.pr_command(&["reset", "--keep", &head.sha]).await;
        }
        repo::resolve_commit(&self.root, "HEAD")
            .await
            .is_ok_and(|sha| sha == head.sha)
    }

    async fn remember_pr_checkout(&self, branch: &str, url: &str) -> Result<(), RpcError> {
        let key = format!("branch.{branch}.s1codePullRequest");
        self.pr_command(&["config", "--local", &key, url]).await
    }
}

fn pr_ref(key: &ThreadPullRequestKey) -> String {
    format!(
        "refs/s1code/pull-requests/{}/{}/{}",
        key.host, key.repository, key.number
    )
}

fn remote_priority(name: &str) -> u8 {
    match name {
        "origin" => 0,
        "upstream" => 1,
        _ => 2,
    }
}

fn invalid(reason: &str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason)
}

fn forge_failure(error: Error) -> RpcError {
    let code = match error {
        Error::NotFound => ErrorCode::NotFound,
        Error::Invalid | Error::IssueStatusesUnavailable => ErrorCode::InvalidParams,
        Error::CliMissing
        | Error::CliUnauthenticated
        | Error::Authentication
        | Error::Forbidden
        | Error::RateLimited { .. }
        | Error::Unreachable => ErrorCode::Internal,
    };
    RpcError::new(code).with("reason", error.reason().as_str())
}
