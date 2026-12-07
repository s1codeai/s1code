use std::collections::BTreeSet;
use std::path::Path;

use s1_protocol::git_action::{
    GitActionProgressLabel, GitActionProgressPhase, GitBranchStep, GitCommitStep, GitPushStep,
    GitRunStackedActionResult, GitStackedAction,
};
use s1_protocol::ids::ThreadId;
use s1_protocol::workbench::{
    DiffScope, GitActionInfo, GitCommitMessage, GitCommitMessageParams, GitCommitParams,
    GitCommitResult, GitDiffParams, GitPushParams, GitPushResult, GitPushStatus,
};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;
use tokio::sync::OwnedMutexGuard;

use crate::checkpoint::snapshot::TempIndex;
use crate::engine::Engine;
use crate::git::{
    Git, RemoteLookup,
    action_progress::ActionProgress,
    branch_name,
    process::{GitCommand, GitOutput, Reporter},
    repo,
    text_generation::{self, TextGenerator},
    thread_status,
};

s1_protocol::string_enum! {
    pub enum GitActionFailure {
        AuthenticationFailed => "authentication_failed",
        BranchChanged => "branch_changed",
        BranchExists => "branch_exists",
        CommandFailed => "command_failed",
        CommitResultUnknown => "commit_result_unknown",
        DefaultBranchConfirmation => "default_branch_confirmation",
        DefaultBranchUnknown => "default_branch_unknown",
        DetachedHead => "detached_head",
        FeatureBranchRetained => "feature_branch_retained",
        FeatureBranchRollbackFailed => "feature_branch_rollback_failed",
        GenerationFailed => "generation_failed",
        GenerationUnavailable => "generation_unavailable",
        HostKeyUnverified => "host_key_unverified",
        IndexLocked => "index_locked",
        IndexSyncFailed => "index_sync_failed",
        IndexUnavailable => "index_unavailable",
        InvalidCommitMessage => "invalid_commit_message",
        InvalidFileSelection => "invalid_file_selection",
        MergeRequiresFullIndex => "merge_requires_full_index",
        NoRemote => "no_remote",
        NothingToCommit => "nothing_to_commit",
        PullUnavailable => "pull_unavailable",
        PushDestinationDiffers => "push_destination_differs",
        PushRejectedByRemote => "push_rejected_by_remote",
        PushRejectedNonFastForward => "push_rejected_non_fast_forward",
        RemoteUnreachable => "remote_unreachable",
        UnresolvedConflicts => "unresolved_conflicts",
    }
}

fn failure(reason: GitActionFailure) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason.as_str())
}

fn commit_oid(output: &GitOutput) -> Option<&str> {
    let output = std::str::from_utf8(&output.stdout).ok()?;
    let mut found = output.lines().filter_map(|line| {
        let (summary, _) = line.strip_prefix('[')?.split_once("] ")?;
        let oid = summary.split_whitespace().last()?;
        (matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then_some(oid)
    });
    let oid = found.next()?;
    found.next().is_none().then_some(oid)
}

fn command_failure(output: GitOutput) -> RpcError {
    if let Some(hook) = &output.commit_hook_failure {
        return RpcError::new(ErrorCode::GitCommitHookFailed)
            .with("hook_name", hook.name.clone())
            .with("exit_code", hook.exit_code)
            .with("stdout", output.public_stdout())
            .with("stderr", output.public_stderr());
    }
    let stderr = output.stderr_text();
    let reason = if stderr.lines().any(|line| {
        line.starts_with("fatal:") && line.contains("index.lock") && line.contains("File exists")
    }) {
        GitActionFailure::IndexLocked
    } else {
        GitActionFailure::CommandFailed
    };
    failure(reason)
        .with("exit_code", output.code)
        .with("stdout", output.public_stdout())
        .with("stderr", output.public_stderr())
}

struct PushTarget {
    remote: String,
    branch: String,
    default: Option<String>,
    configured: bool,
    set_tracking: bool,
}

impl PushTarget {
    fn needs_confirmation(&self, source: &str) -> bool {
        self.default
            .as_deref()
            .is_none_or(|default| default == self.branch || default == source)
    }
}

impl Git {
    async fn mutation(&self, args: &[&str]) -> Result<GitOutput, RpcError> {
        self.index_mutation(self.command(args), None, None).await
    }

    fn hook_command(&self, args: &[&str]) -> GitCommand {
        self.command(args)
            .without_credential_prompts()
            .env("SSH_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .unbounded()
    }

    async fn index_mutation(
        &self,
        mut command: GitCommand,
        index: Option<&TempIndex>,
        reporter: Option<Reporter<'_>>,
    ) -> Result<GitOutput, RpcError> {
        if let Some(index) = index {
            command = command.env("GIT_INDEX_FILE", &index.0);
        }
        let output = command
            .max_output_bytes(1_000_000)
            .allow_non_zero_exit()
            .run_with_progress(reporter)
            .await
            .map_err(|error| {
                tracing::warn!("git action failed: {error}");
                failure(GitActionFailure::CommandFailed)
            })?;
        if output.success() {
            Ok(output)
        } else {
            Err(command_failure(output))
        }
    }

    async fn changed_paths(
        &self,
        thread_id: &ThreadId,
        selected: &[String],
    ) -> Result<Vec<String>, RpcError> {
        let diff = self
            .diff(
                &GitDiffParams {
                    thread_id: thread_id.clone(),
                    scope: DiffScope::Uncommitted,
                    base: None,
                    commit: None,
                    turn_id: None,
                    ignore_whitespace: false,
                    path: None,
                },
                None,
            )
            .await?;
        let mut paths = BTreeSet::new();
        for path in selected {
            let file = diff
                .files
                .iter()
                .find(|file| &file.path == path)
                .ok_or_else(|| {
                    failure(GitActionFailure::InvalidFileSelection).with("path", path.clone())
                })?;
            paths.insert(file.path.clone());
            paths.extend(file.old_path.iter().cloned());
        }
        Ok(paths.into_iter().collect())
    }

    async fn push_remote(&self, branch: &str) -> Option<String> {
        let remotes = repo::remotes(&self.root).await;
        for key in [
            format!("branch.{branch}.pushRemote"),
            "remote.pushDefault".to_owned(),
            format!("branch.{branch}.remote"),
        ] {
            if let Some(remote) = self.config(&key).await {
                if remote == "." && key == format!("branch.{branch}.remote") {
                    continue;
                }
                return remotes.contains(&remote).then_some(remote);
            }
        }
        remotes
            .iter()
            .find(|remote| *remote == "origin")
            .cloned()
            .or_else(|| (remotes.len() == 1).then(|| remotes[0].clone()))
    }

    async fn push_target(&self, branch: &str) -> Result<PushTarget, RpcError> {
        let remote = self
            .push_remote(branch)
            .await
            .ok_or_else(|| failure(GitActionFailure::NoRemote))?;
        let tracked_remote = self.config(&format!("branch.{branch}.remote")).await;
        let merge = self.config(&format!("branch.{branch}.merge")).await;
        let base = self
            .config(&format!("branch.{branch}.s1codeBaseUpstream"))
            .await;
        let tracked_branch = merge
            .as_deref()
            .and_then(|reference| reference.strip_prefix("refs/heads/"));
        let set_tracking = tracked_remote.is_none() || tracked_branch.is_none();
        if let (Some(tracked_remote), Some(tracked_branch)) = (tracked_remote, tracked_branch)
            && tracked_remote == remote
        {
            let upstream = format!("refs/remotes/{tracked_remote}/{tracked_branch}");
            let default = self
                .remote_default(&tracked_remote, RemoteLookup::AskRemote)
                .await;
            let own_name =
                branch == tracked_branch || branch == format!("{tracked_remote}/{tracked_branch}");
            let recorded_base = base.as_deref() == Some(&upstream);
            if !recorded_base && (own_name || default.as_deref() != Some(tracked_branch)) {
                return Ok(PushTarget {
                    remote: tracked_remote,
                    branch: tracked_branch.to_owned(),
                    default,
                    configured: true,
                    set_tracking: false,
                });
            }
            return Ok(PushTarget {
                remote,
                branch: branch.to_owned(),
                default,
                configured: false,
                set_tracking: true,
            });
        }
        let default = self.remote_default(&remote, RemoteLookup::AskRemote).await;
        Ok(PushTarget {
            remote,
            branch: branch.to_owned(),
            default,
            configured: false,
            set_tracking,
        })
    }

    async fn unresolved_conflicts(&self) -> Result<bool, RpcError> {
        let args = ["ls-files", "--unmerged", "-z"];
        let output = self.run(&args, self.command(&args)).await?;
        Ok(!output.stdout.is_empty() || output.stdout_truncated)
    }

    async fn prepare_commit_index(&self, paths: &[String]) -> Result<TempIndex, RpcError> {
        let path = self
            .line(&["rev-parse", "--path-format=absolute", "--git-path", "index"])
            .await
            .ok_or_else(|| failure(GitActionFailure::IndexUnavailable))?;
        let parent = Path::new(&path)
            .parent()
            .ok_or_else(|| failure(GitActionFailure::IndexUnavailable))?;
        let index = TempIndex::new(parent);
        if let Err(error) = tokio::fs::copy(path, &index.0).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(failure(GitActionFailure::IndexUnavailable));
        }
        let mut stage = vec![
            "--literal-pathspecs",
            "-c",
            "splitIndex.sharedIndexExpire=never",
            "add",
            "-A",
            "--",
        ];
        stage.extend(paths.iter().map(String::as_str));
        self.index_mutation(self.command(&stage), Some(&index), None)
            .await?;
        Ok(index)
    }

    async fn require_branch(&self, branch: &str) -> Result<(), RpcError> {
        if repo::current_branch(&self.root).await.as_deref() != Some(branch) {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        Ok(())
    }

    async fn selected_commit(
        &self,
        branch: &str,
        message: &str,
        paths: &[String],
        index: Option<&TempIndex>,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<(GitOutput, String), RpcError> {
        let mut args = vec![
            "--literal-pathspecs",
            "-c",
            "core.abbrev=no",
            "commit",
            "-m",
            message,
        ];
        if index.is_some() {
            args.extend(["--only", "--"]);
            args.extend(paths.iter().map(String::as_str));
        }
        self.require_branch(branch).await?;
        if let Some(progress) = progress {
            progress.phase(
                GitActionProgressPhase::Commit,
                GitActionProgressLabel::Committing,
            );
        }
        let report = |event| {
            if let Some(progress) = progress {
                progress.emit(event);
            }
        };
        let output = self
            .index_mutation(self.hook_command(&args), index, Some(&report))
            .await?;
        let commit = commit_oid(&output)
            .map(str::to_owned)
            .or(self
                .line(&["rev-parse", "--verify", &format!("refs/heads/{branch}")])
                .await)
            .ok_or_else(|| {
                failure(GitActionFailure::CommitResultUnknown).with("branch", branch.to_owned())
            })?;
        if index.is_some() {
            let mut sync = vec!["--literal-pathspecs", "reset", "--quiet", &commit, "--"];
            sync.extend(paths.iter().map(String::as_str));
            if self.require_branch(branch).await.is_err() || self.mutation(&sync).await.is_err() {
                return Err(failure(GitActionFailure::IndexSyncFailed)
                    .with("branch", branch.to_owned())
                    .with("commit_sha", commit));
            }
        }
        Ok((output, commit))
    }

    async fn rollback_feature_branch(
        &self,
        original: &str,
        created: &str,
        old_head: Option<&str>,
        error: RpcError,
    ) -> RpcError {
        let current = repo::current_branch(&self.root).await;
        if current.as_deref() == Some(original) {
            return error;
        }
        if current.as_deref() == Some(created)
            && self.head().await.as_deref() == old_head
            && self.mutation(&["switch", "--", original]).await.is_ok()
        {
            if self
                .mutation(&["branch", "-d", "--", created])
                .await
                .is_ok()
            {
                return error;
            }
            return error
                .with("reason", GitActionFailure::FeatureBranchRetained.as_str())
                .with("branch", created.to_owned());
        }
        error
            .with(
                "reason",
                GitActionFailure::FeatureBranchRollbackFailed.as_str(),
            )
            .with("branch", created.to_owned())
    }

    async fn merge_in_progress(&self) -> bool {
        self.line(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "MERGE_HEAD",
        ])
        .await
        .is_some_and(|path| Path::new(&path).is_file())
    }
}

impl Engine {
    pub(crate) async fn assert_checkout_idle(
        &self,
        path: &Path,
        except: Option<&ThreadId>,
    ) -> Result<(), RpcError> {
        let root = repo::toplevel(path).await;
        let Some(root) = root.and_then(|root| root.canonicalize().ok()) else {
            return Err(ErrorCode::NotARepository.into());
        };
        for thread in self.store().threads()? {
            if except == Some(&thread.thread_id) {
                continue;
            }
            if !thread.status.is_busy() && self.store().queue_len(&thread.thread_id)? == 0 {
                continue;
            }
            let project = self.store().project(&thread.project_id)?;
            let cwd = crate::runtime::checkout_of(&thread, &project.workspace_root);
            let checkout = repo::toplevel(&cwd)
                .await
                .and_then(|root| root.canonicalize().ok());
            if checkout.as_ref() == Some(&root)
                || checkout.is_none()
                    && crate::worktree::directory::real_location(&cwd)
                        .is_some_and(|path| path.starts_with(&root))
            {
                return Err(RpcError::new(ErrorCode::ThreadBusy)
                    .with("thread_id", thread.thread_id.to_string()));
            }
        }
        Ok(())
    }

    pub(crate) async fn git_action_info(
        &self,
        thread_id: &ThreadId,
    ) -> Result<GitActionInfo, RpcError> {
        let thread = self.store().thread(thread_id)?;
        let root = self.thread_workspace(thread_id)?;
        let git = self.git_at(&root);
        let Some(status) = git.live_status().await? else {
            return Ok(GitActionInfo::default());
        };
        let has_remote = match status.branch.as_deref() {
            Some(branch) => git.push_remote(branch).await.is_some(),
            None => false,
        };
        let can_generate = text_generation::can_generate(self.launcher(), &thread.agent_id);
        Ok(GitActionInfo {
            repo: true,
            branch: status.branch,
            dirty_files: status.dirty_files,
            ahead: status.ahead,
            behind: status.behind,
            has_upstream: status.has_upstream,
            has_remote,
            is_default_branch: status.is_default_ref,
            ahead_of_default: status.ahead_of_default,
            can_generate,
            merging: git.merge_in_progress().await,
            unresolved_conflicts: git.unresolved_conflicts().await?,
            busy: thread.status.is_busy(),
        })
    }

    pub(crate) async fn generate_commit_message(
        &self,
        params: GitCommitMessageParams,
    ) -> Result<GitCommitMessage, RpcError> {
        let thread = self.store().thread(&params.thread_id)?;
        let root = self.thread_workspace(&params.thread_id)?;
        let git = self.git_at(&root);
        let merging = git.merge_in_progress().await;
        if git.unresolved_conflicts().await? {
            return Err(failure(GitActionFailure::UnresolvedConflicts));
        }
        let paths = git
            .changed_paths(&params.thread_id, &params.file_paths)
            .await?;
        if merging && !paths.is_empty() {
            return Err(failure(GitActionFailure::MergeRequiresFullIndex));
        }
        if paths.is_empty() && !merging {
            return Err(failure(GitActionFailure::NothingToCommit));
        }
        let Some(generator) = TextGenerator::for_agent(self.launcher(), &thread.agent_id) else {
            return Err(failure(GitActionFailure::GenerationUnavailable));
        };
        let diff = ["diff", "--cached", "--no-ext-diff", "--no-textconv"];
        let command = git.command(&diff).max_output_bytes(50_000);
        let index = if merging {
            None
        } else {
            let common = repo::common_dir(&root)
                .await
                .map_err(|_| failure(GitActionFailure::CommandFailed))?;
            let index = TempIndex::new(&common);
            let read = if git.head().await.is_some() {
                ["read-tree", "HEAD"]
            } else {
                ["read-tree", "--empty"]
            };
            git.index_mutation(git.command(&read), Some(&index), None)
                .await?;
            let mut stage = vec!["--literal-pathspecs", "add", "-A", "--"];
            stage.extend(paths.iter().map(String::as_str));
            git.index_mutation(git.command(&stage), Some(&index), None)
                .await?;
            Some(index)
        };
        let command = if let Some(index) = &index {
            command.env("GIT_INDEX_FILE", &index.0)
        } else {
            command
        };
        let output = git.run(&diff, command).await?;
        let patch = String::from_utf8_lossy(&output.stdout);
        let selected = paths.join("\n");
        let prompt = format!(
            "Write a concise Git commit message for the selected files. Use an imperative subject and add a body only if needed.\nSelected files:\n{}\nDiff:\n{}",
            crate::titles::limit_message(&selected, 8_000),
            crate::titles::limit_message(&patch, 50_000)
        );
        let generated = generator
            .field(root, prompt, "message", std::time::Duration::from_secs(30))
            .await;
        let message = generated
            .as_deref()
            .map(str::trim)
            .filter(|message| !message.is_empty() && message.len() <= 10_000)
            .ok_or_else(|| failure(GitActionFailure::GenerationFailed))?;
        Ok(GitCommitMessage {
            message: message.to_owned(),
        })
    }

    pub(crate) async fn commit_checkout(
        &self,
        params: GitCommitParams,
    ) -> Result<GitCommitResult, RpcError> {
        let root = self.thread_workspace(&params.thread_id)?;
        let mut phases = Vec::new();
        if params.feature_branch {
            phases.push(GitActionProgressPhase::Branch);
        }
        phases.push(GitActionProgressPhase::Commit);
        let progress = ActionProgress::start(
            self,
            &params.thread_id,
            &root,
            params.action_id.as_deref(),
            GitStackedAction::Commit,
            phases,
        )?;
        let result = self.commit_at(&params, &root, progress.as_ref()).await;
        if let Some(progress) = progress {
            progress.finish(&result, |commit| GitRunStackedActionResult {
                action: GitStackedAction::Commit,
                branch: if params.feature_branch {
                    GitBranchStep::Created {
                        name: commit.branch.clone(),
                    }
                } else {
                    GitBranchStep::SkippedNotRequested
                },
                commit: GitCommitStep::Created {
                    commit_sha: commit.commit_sha.clone(),
                    subject: params
                        .message
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                },
                push: GitPushStep::SkippedNotRequested,
            });
        }
        result
    }

    async fn commit_at(
        &self,
        params: &GitCommitParams,
        root: &Path,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<GitCommitResult, RpcError> {
        let message = params.message.trim();
        if message.is_empty() || message.len() > 10_000 || message.contains('\0') {
            return Err(failure(GitActionFailure::InvalidCommitMessage));
        }
        let git = self.git_at(root);
        let default = if !params.confirm_default && !params.feature_branch {
            Some(
                git.default_branch(RemoteLookup::AskRemote)
                    .await
                    .map_err(|_| failure(GitActionFailure::DefaultBranchUnknown))?,
            )
        } else {
            None
        };
        let (current, guard) = self.reserve_thread(&params.thread_id).await?;
        if current != root || self.thread_workspace(&params.thread_id)? != root {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        self.assert_checkout_idle(root, None).await?;
        let original = expected_branch(root, params.expected_branch.as_ref()).await?;
        if default.is_some_and(|base| base.name == original) {
            return Err(failure(GitActionFailure::DefaultBranchConfirmation));
        }
        let paths = git.commit_paths(params).await?;
        let old_head = git.head().await;
        let index = if paths.is_empty() {
            None
        } else {
            Some(git.prepare_commit_index(&paths).await?)
        };
        let mut branch = original.clone();
        let result = async {
            if params.feature_branch {
                if let Some(progress) = progress {
                    progress.phase(
                        GitActionProgressPhase::Branch,
                        GitActionProgressLabel::PreparingFeatureBranch,
                    );
                }
                let (target, _repo) = self.feature_branch(&git, root, &original, message).await?;
                branch = target;
                git.mutation(&["switch", "-c", &branch]).await?;
            }
            git.selected_commit(&branch, message, &paths, index.as_ref(), progress)
                .await
        }
        .await;
        let result = match result {
            Err(error) if branch != original && !keeps_feature_branch(&error) => {
                let common = repo::common_dir(root)
                    .await
                    .map_err(|_| ErrorCode::NotARepository)?;
                let _repo = self.checkout_lock(&common).lock_owned().await;
                Err(git
                    .rollback_feature_branch(&original, &branch, old_head.as_deref(), error)
                    .await)
            }
            other => other,
        };
        drop(guard);
        let _ = thread_status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
        let (output, commit_sha) = result?;
        Ok(GitCommitResult {
            branch,
            commit_sha,
            stdout: output.public_stdout(),
            stderr: output.public_stderr(),
        })
    }

    async fn feature_branch(
        &self,
        git: &Git,
        root: &Path,
        original: &str,
        message: &str,
    ) -> Result<(String, OwnedMutexGuard<()>), RpcError> {
        let subject = message.lines().next().unwrap_or_default();
        let desired = format!("feature/{}", branch_name::sanitize_fragment(subject));
        let common = repo::common_dir(root)
            .await
            .map_err(|_| ErrorCode::NotARepository)?;
        let repo = self.checkout_lock(&common).lock_owned().await;
        let names = repo::local_branches(root).await;
        let target = branch_name::resolve_available(&desired, &names)
            .ok_or_else(|| failure(GitActionFailure::BranchExists))?;
        git.require_branch(original).await?;
        Ok((target, repo))
    }
}

fn keeps_feature_branch(error: &RpcError) -> bool {
    matches!(
        error
            .params
            .get("reason")
            .and_then(Value::as_str)
            .and_then(GitActionFailure::parse),
        Some(GitActionFailure::IndexSyncFailed | GitActionFailure::CommitResultUnknown)
    )
}

async fn expected_branch(root: &Path, expected: Option<&String>) -> Result<String, RpcError> {
    let branch = repo::current_branch(root)
        .await
        .ok_or_else(|| failure(GitActionFailure::DetachedHead))?;
    if expected.is_some_and(|expected| expected != &branch) {
        return Err(failure(GitActionFailure::BranchChanged));
    }
    Ok(branch)
}

impl Git {
    async fn commit_paths(&self, params: &GitCommitParams) -> Result<Vec<String>, RpcError> {
        let merging = self.merge_in_progress().await;
        if self.unresolved_conflicts().await? {
            return Err(failure(GitActionFailure::UnresolvedConflicts));
        }
        if merging && (!params.file_paths.is_empty() || params.feature_branch) {
            return Err(failure(GitActionFailure::MergeRequiresFullIndex));
        }
        if merging {
            return Ok(Vec::new());
        }
        let paths = self
            .changed_paths(&params.thread_id, &params.file_paths)
            .await?;
        if paths.is_empty() {
            return Err(failure(GitActionFailure::NothingToCommit));
        }
        Ok(paths)
    }
}

impl Engine {
    pub(crate) async fn pull_checkout(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        let (root, guard) = self.reserve_thread(thread_id).await?;
        self.thread_workspace(thread_id)?;
        let git = self.git_at(&root);
        self.assert_checkout_idle(&root, None).await?;
        let status = git
            .live_status()
            .await?
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let branch = status
            .branch
            .filter(|_| status.ahead == 0 && status.dirty_files == 0)
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let head = git
            .head()
            .await
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let remote_key = format!("branch.{branch}.remote");
        let merge_key = format!("branch.{branch}.merge");
        let remote = git
            .config(&remote_key)
            .await
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let merge = git
            .config(&merge_key)
            .await
            .filter(|merge| merge.starts_with("refs/heads/"))
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        drop(guard);

        let fetched_ref = format!("refs/s1/pull/{}", uuid::Uuid::new_v4());
        let refspec = format!("{merge}:{fetched_ref}");
        let fetch = git.hook_command(&["fetch", "--no-write-fetch-head", "--", &remote, &refspec]);
        let result = async {
            git.index_mutation(fetch, None, None).await?;
            let oid = repo::resolve_commit(&root, &fetched_ref)
                .await
                .map_err(|_| failure(GitActionFailure::PullUnavailable))?;
            let (current, _guard) = self.reserve_thread(thread_id).await?;
            if current != root
                || self.thread_workspace(thread_id)? != root
                || git.head().await.as_deref() != Some(&head)
                || git.config(&remote_key).await.as_deref() != Some(&remote)
                || git.config(&merge_key).await.as_deref() != Some(&merge)
            {
                return Err(failure(GitActionFailure::BranchChanged));
            }
            git.require_branch(&branch).await?;
            self.assert_checkout_idle(&root, None).await?;
            if git
                .live_status()
                .await?
                .is_none_or(|status| status.dirty_files != 0)
            {
                return Err(failure(GitActionFailure::PullUnavailable));
            }
            let integrate = git.hook_command(&["merge", "--ff-only", "--", &oid]);
            git.index_mutation(integrate, None, None).await.map(|_| ())
        }
        .await;
        if let Err(error) = git.mutation(&["update-ref", "-d", &fetched_ref]).await {
            tracing::warn!(?error, "could not clear temporary pull ref");
        }
        let _ = thread_status::refresh_thread(self.runtime_shared(), thread_id).await;
        result
    }
}

fn classify_push_failure(output: GitOutput) -> RpcError {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let rejected = stdout.lines().filter(|line| line.starts_with("!\t"));
    let reason = if rejected.clone().any(|line| {
        line.contains("[rejected]")
            && (line.contains("(non-fast-forward)") || line.contains("(fetch first)"))
    }) {
        GitActionFailure::PushRejectedNonFastForward
    } else if rejected
        .clone()
        .any(|line| line.contains("[remote rejected]"))
    {
        GitActionFailure::PushRejectedByRemote
    } else if stderr.lines().any(|line| {
        line == "Host key verification failed."
            || line.starts_with("fatal: Host key verification failed")
    }) {
        GitActionFailure::HostKeyUnverified
    } else if stderr.lines().any(|line| {
        line.starts_with("fatal: Authentication failed")
            || line.starts_with("fatal: could not read Username")
            || line.ends_with("Permission denied (publickey).")
    }) {
        GitActionFailure::AuthenticationFailed
    } else if rejected
        .clone()
        .any(|line| line.contains("[remote failure]"))
        || stderr.lines().any(|line| {
            line.starts_with("fatal:")
                && (line.contains("Could not resolve host")
                    || line.contains("Failed to connect")
                    || line.contains("does not appear to be a git repository")
                    || line.contains("Could not read from remote repository"))
        })
    {
        GitActionFailure::RemoteUnreachable
    } else {
        GitActionFailure::CommandFailed
    };
    failure(reason)
        .with("exit_code", output.code)
        .with("stdout", output.public_stdout())
        .with("stderr", output.public_stderr())
}

struct PushPlan {
    target: PushTarget,
    destination: String,
    remote_ref: String,
    publish_key: String,
    upstream_branch: String,
}

impl Engine {
    pub(crate) async fn push_checkout(
        &self,
        params: GitPushParams,
    ) -> Result<GitPushResult, RpcError> {
        let root = self.thread_workspace(&params.thread_id)?;
        let progress = ActionProgress::start(
            self,
            &params.thread_id,
            &root,
            params.action_id.as_deref(),
            GitStackedAction::Push,
            vec![GitActionProgressPhase::Push],
        )?;
        let result = self.push_at(&params, progress.as_ref()).await;
        if let Some(progress) = progress {
            progress.finish(&result, |push| GitRunStackedActionResult {
                action: GitStackedAction::Push,
                branch: GitBranchStep::SkippedNotRequested,
                commit: GitCommitStep::SkippedNotRequested,
                push: match push.status {
                    GitPushStatus::Pushed => GitPushStep::Pushed {
                        branch: push.branch.clone(),
                        upstream_branch: push.upstream_branch.clone(),
                        set_upstream: push.set_upstream,
                    },
                    GitPushStatus::SkippedUpToDate => GitPushStep::SkippedUpToDate {
                        branch: push.branch.clone(),
                        upstream_branch: push.upstream_branch.clone(),
                    },
                },
            });
        }
        result
    }

    async fn push_at(
        &self,
        params: &GitPushParams,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<GitPushResult, RpcError> {
        let (root, guard) = self.reserve_thread(&params.thread_id).await?;
        self.thread_workspace(&params.thread_id)?;
        let git = self.git_at(&root);
        self.assert_checkout_idle(&root, None).await?;
        let branch = expected_branch(&root, params.expected_branch.as_ref()).await?;
        drop(guard);
        let plan = self.plan_push(&git, &root, &branch, params).await?;
        let (current, guard) = self.reserve_thread(&params.thread_id).await?;
        if current != root || repo::current_branch(&root).await.as_deref() != Some(&branch) {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        self.assert_checkout_idle(&root, None).await?;
        let reference = format!("refs/heads/{branch}");
        let oid = repo::resolve_commit(&root, &reference)
            .await
            .map_err(|_| failure(GitActionFailure::BranchChanged))?;
        let refspec = format!("{reference}:{}", plan.destination);
        drop(guard);
        if let Some(progress) = progress {
            progress.phase(
                GitActionProgressPhase::Push,
                GitActionProgressLabel::Pushing,
            );
        }
        let report = |event| {
            if let Some(progress) = progress {
                progress.emit(event);
            }
        };
        let output = git
            .hook_command(&["push", "--porcelain", "--", &plan.target.remote, &refspec])
            .allow_non_zero_exit()
            .run_with_progress(progress.map(|_| &report as Reporter<'_>))
            .await
            .map_err(|error| {
                tracing::warn!("git push failed: {error}");
                failure(GitActionFailure::CommandFailed)
            })?;
        if !output.success() {
            let _ = thread_status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
            return Err(classify_push_failure(output));
        }
        let set_upstream = self
            .record_push(&git, &root, &branch, &reference, &oid, &plan)
            .await;
        let _ = thread_status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
        let stdout = output.stdout_text();
        let up_to_date = stdout
            .lines()
            .any(|line| line.starts_with(&format!("=\t{refspec}\t")));
        Ok(GitPushResult {
            status: if up_to_date {
                GitPushStatus::SkippedUpToDate
            } else {
                GitPushStatus::Pushed
            },
            branch,
            upstream_branch: (plan.target.configured || set_upstream)
                .then_some(plan.upstream_branch),
            set_upstream,
            stdout: output.public_stdout(),
            stderr: output.public_stderr(),
        })
    }

    async fn plan_push(
        &self,
        git: &Git,
        root: &Path,
        branch: &str,
        params: &GitPushParams,
    ) -> Result<PushPlan, RpcError> {
        let target = git.push_target(branch).await?;
        let destination = format!("refs/heads/{}", target.branch);
        let remote_ref = format!("{}:{destination}", target.remote);
        let publish_key = format!("branch.{branch}.s1codePublishTarget");
        let upstream_branch = format!("{}/{}", target.remote, target.branch);
        let confirmed_destination = params.confirm_destination.as_deref() == Some(&remote_ref);
        if target.branch != branch
            && !confirmed_destination
            && git.config(&publish_key).await.as_deref() != Some(&remote_ref)
            && self
                .store()
                .worktree_provision(root)?
                .and_then(|provision| provision.published_ref)
                .as_deref()
                != Some(&format!("refs/remotes/{upstream_branch}"))
        {
            return Err(
                failure(GitActionFailure::PushDestinationDiffers).with("remote_ref", remote_ref)
            );
        }
        if !params.confirm_default && !confirmed_destination && target.needs_confirmation(branch) {
            let reason = if target.default.is_none() {
                GitActionFailure::DefaultBranchUnknown
            } else {
                GitActionFailure::DefaultBranchConfirmation
            };
            return Err(failure(reason).with("branch", target.branch));
        }
        Ok(PushPlan {
            target,
            destination,
            remote_ref,
            publish_key,
            upstream_branch,
        })
    }

    async fn record_push(
        &self,
        git: &Git,
        root: &Path,
        branch: &str,
        reference: &str,
        oid: &str,
        plan: &PushPlan,
    ) -> bool {
        let guard = self.checkout_lock(root).lock_owned().await;
        if let Err(error) = self
            .store()
            .record_worktree_publish(root, &format!("refs/remotes/{}", plan.upstream_branch))
        {
            tracing::warn!(%error, "could not record the published worktree branch");
        }
        let common = repo::common_dir(root).await.ok();
        let _repo = match &common {
            Some(common) => Some(self.checkout_lock(common).lock_owned().await),
            None => None,
        };
        let same_branch = repo::current_branch(root).await.as_deref() == Some(branch)
            && repo::resolve_commit(root, reference).await.as_deref().ok() == Some(oid);
        if same_branch
            && plan.target.branch != branch
            && let Err(error) = git
                .mutation(&["config", &plan.publish_key, &plan.remote_ref])
                .await
        {
            tracing::warn!(?error, "could not persist the confirmed push destination");
        }
        let set_upstream = plan.target.set_tracking
            && same_branch
            && git
                .mutation(&[
                    "branch",
                    "--set-upstream-to",
                    &plan.upstream_branch,
                    "--",
                    branch,
                ])
                .await
                .is_ok();
        drop(_repo);
        drop(guard);
        set_upstream
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_mutations_have_no_short_deadline() {
        let git = Git::new(Path::new("."), None);
        for args in [
            &[
                "--literal-pathspecs",
                "-c",
                "core.abbrev=no",
                "commit",
                "-m",
                "subject",
            ][..],
            &["fetch", "origin", "refs/heads/main"],
            &["merge", "--ff-only", "FETCH_HEAD"],
        ] {
            assert_eq!(git.hook_command(args).deadline(), None);
        }
        assert!(
            git.command(&["reset", "--quiet", "HEAD"])
                .deadline()
                .is_some()
        );
    }

    #[test]
    fn push_reports_git_diagnostics_and_keeps_the_original_output() {
        for (stdout, stderr, reason) in [
            (
                "!\trefs/heads/main:refs/heads/main\t[rejected] (non-fast-forward)\n",
                "hook output\n",
                "push_rejected_non_fast_forward",
            ),
            (
                "!\trefs/heads/main:refs/heads/main\t[rejected] (fetch first)\n",
                "",
                "push_rejected_non_fast_forward",
            ),
            (
                "",
                "fatal: Authentication failed for 'remote'\n",
                "authentication_failed",
            ),
            ("", "Host key verification failed.\n", "host_key_unverified"),
            (
                "",
                "fatal: Could not resolve host: test.invalid\n",
                "remote_unreachable",
            ),
        ] {
            let error = classify_push_failure(GitOutput {
                code: 1,
                stdout: stdout.as_bytes().to_vec(),
                stderr: stderr.as_bytes().to_vec(),
                stdout_truncated: false,
                stderr_truncated: false,
                commit_hook_failure: None,
            });
            assert_eq!(error.params["reason"], reason);
            assert_eq!(error.params["stdout"], stdout);
            assert_eq!(error.params["stderr"], stderr);
        }
    }
}
