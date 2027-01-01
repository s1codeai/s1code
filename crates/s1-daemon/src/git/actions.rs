use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use s1_protocol::git_action::{
    GitActionProgressLabel, GitActionProgressPhase, GitPushStep, GitRunStackedActionParams,
};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::GitStatus;
use s1_protocol::platform::canonicalize;
use s1_protocol::pull_request::PullRequestState;
use s1_protocol::workbench::{
    GitActionInfo, GitCommitMessage, GitCommitMessageParams, GitPullResult, GitPullStatus,
};
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;
use tokio::sync::OwnedMutexGuard;

use super::Patches;
use super::change_request::ChangeRequestTarget;
use super::push_guard::PushHooks;
use crate::checkpoint::snapshot::TempIndex;
use crate::engine::Engine;
use crate::git::{
    Git, RemoteLookup,
    action_progress::ActionProgress,
    branch_name, commit_writing,
    process::{GitCommand, GitOutput, Reporter},
    repo,
    stacked::ActionCheckout,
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
        IdentityMissing => "identity_missing",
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
        PushHooksUnapproved => "push_hooks_unapproved",
        PushHooksUnavailable => "push_hooks_unavailable",
        PullRequestUnavailable => "pull_request_unavailable",
        PullRequestBaseBranch => "pull_request_base_branch",
        PullRequestGenerationFailed => "pull_request_generation_failed",
        PullRequestPushDestinationChanged => "pull_request_push_destination_changed",
        PushRejectedByRemote => "push_rejected_by_remote",
        PushRejectedNonFastForward => "push_rejected_non_fast_forward",
        RemoteUnreachable => "remote_unreachable",
        UnresolvedConflicts => "unresolved_conflicts",
    }
}

pub(super) fn failure(reason: GitActionFailure) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason.as_str())
}

enum BranchPull {
    Unknown,
    Open,
    Absent,
    Merged,
}

fn own_upstream(
    branch: &str,
    remote: &str,
    tracked: &str,
    recorded_base: Option<&str>,
    default: Option<&str>,
) -> bool {
    let own_name = branch == tracked || branch == format!("{remote}/{tracked}");
    let is_base = recorded_base == Some(&format!("refs/remotes/{remote}/{tracked}"));
    !is_base && (own_name || default != Some(tracked))
}

async fn holds_checkout(git: &Git, status: &GitStatus, merged: Option<&str>) -> bool {
    let (Some(head), Some(merged)) = (status.head_sha.as_deref(), merged) else {
        return false;
    };
    head == merged
        || repo::is_ancestor(&git.root, head, merged)
            .await
            .unwrap_or(status.has_upstream && status.ahead == 0)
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

pub(super) fn lacks_identity(output: &GitOutput) -> bool {
    let stderr = output.stderr_text().to_ascii_lowercase();
    !output.success()
        && [
            "identity unknown",
            "tell me who you are",
            "no name was given",
            "no email was given",
        ]
        .iter()
        .any(|text| stderr.contains(text))
}

pub(super) fn command_failure(output: GitOutput) -> RpcError {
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
    } else if lacks_identity(&output) {
        GitActionFailure::IdentityMissing
    } else {
        GitActionFailure::CommandFailed
    };
    failure(reason)
        .with("exit_code", output.code)
        .with("stdout", output.public_stdout())
        .with("stderr", output.public_stderr())
}

pub(super) struct PushTarget {
    pub(super) remote: String,
    pub(super) branch: String,
    default: Option<String>,
    pub(super) configured: bool,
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
    pub(super) async fn mutation(&self, args: &[&str]) -> Result<GitOutput, RpcError> {
        self.index_mutation(self.command(args), None, None).await
    }

    pub(super) fn hook_command(&self, args: &[&str]) -> GitCommand {
        self.command(args)
            .without_credential_prompts()
            .env("SSH_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .unbounded()
    }

    pub(super) async fn index_mutation(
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

    async fn changed_paths(&self, selected: Option<&[String]>) -> Result<Vec<String>, RpcError> {
        let head = self.head_or_empty().await?;
        let (files, ..) = self
            .tracked(&[head], false, Patches::Skip, None, None)
            .await?;
        let mut remaining =
            selected.map(|paths| paths.iter().map(String::as_str).collect::<HashSet<_>>());
        let untracked = self
            .untracked_matching(Patches::Skip, |path| {
                remaining.as_ref().is_none_or(|names| names.contains(path))
            })
            .await?;
        let mut paths = BTreeSet::new();
        for file in files
            .into_iter()
            .chain(untracked.into_iter().map(|entry| entry.file))
        {
            if remaining
                .as_mut()
                .is_none_or(|names| names.remove(file.path.as_str()))
            {
                paths.insert(file.path);
                paths.extend(file.old_path);
            }
        }
        if let (Some(selected), Some(remaining)) = (selected, remaining)
            && let Some(path) = selected
                .iter()
                .find(|path| remaining.contains(path.as_str()))
        {
            return Err(failure(GitActionFailure::InvalidFileSelection).with("path", path.clone()));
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

    pub(super) async fn push_target(&self, branch: &str) -> Result<PushTarget, RpcError> {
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
            let default = self
                .remote_default(&tracked_remote, RemoteLookup::AskRemote)
                .await;
            if own_upstream(
                branch,
                &tracked_remote,
                tracked_branch,
                base.as_deref(),
                default.as_deref(),
            ) {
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

    async fn tracks_base(&self, branch: &str) -> bool {
        let Some(remote) = self.config(&format!("branch.{branch}.remote")).await else {
            return false;
        };
        let merge = self.config(&format!("branch.{branch}.merge")).await;
        let Some(tracked) = merge
            .as_deref()
            .and_then(|reference| reference.strip_prefix("refs/heads/"))
        else {
            return false;
        };
        let base = self
            .config(&format!("branch.{branch}.s1codeBaseUpstream"))
            .await;
        let default = self
            .remote_default(&remote, RemoteLookup::LocalRefs)
            .await
            .or_else(|| matches!(tracked, "main" | "master").then(|| tracked.to_owned()));
        !own_upstream(
            branch,
            &remote,
            tracked,
            base.as_deref(),
            default.as_deref(),
        )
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
        if self.head().await.is_some() {
            let mut restore = vec!["--literal-pathspecs", "reset", "--quiet", "--"];
            restore.extend(paths.iter().map(String::as_str));
            self.index_mutation(self.command(&restore), Some(&index), None)
                .await?;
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
    ) -> Result<String, RpcError> {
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
        Ok(commit)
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

    pub(super) async fn merge_in_progress(&self) -> bool {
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
        let Some(root) = root.and_then(|root| canonicalize(root).ok()) else {
            return Err(ErrorCode::NotARepository.into());
        };
        for thread in self.store().threads()? {
            if except == Some(&thread.thread_id) {
                continue;
            }
            if !thread.status.is_busy() && self.store().queue_len(&thread.thread_id)? == 0 {
                continue;
            }
            if self.store().works_on_cloud_machine(&thread.thread_id)? {
                continue;
            }
            let project = self.store().project(&thread.project_id)?;
            let cwd = crate::runtime::checkout_of(&thread, &project.workspace_root);
            let checkout = repo::toplevel(&cwd)
                .await
                .and_then(|root| canonicalize(root).ok());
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
        super::process::asking_once(self.read_action_info(thread_id)).await
    }

    async fn read_action_info(&self, thread_id: &ThreadId) -> Result<GitActionInfo, RpcError> {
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
        let behind_base = match status.branch.as_deref() {
            Some(branch) if status.behind > 0 => git.tracks_base(branch).await,
            _ => false,
        };
        let can_generate =
            commit_writing::generator(self.launcher(), &self.settings(), Some(&thread.agent_id))
                .is_some();
        let pull = if has_remote && !status.is_default_ref {
            self.branch_pull(&git, &status).await
        } else {
            BranchPull::Unknown
        };
        let branch_pr_absent = matches!(pull, BranchPull::Absent | BranchPull::Merged);
        Ok(GitActionInfo {
            repo: true,
            branch: status.branch,
            dirty_files: status.dirty_files,
            ahead: status.ahead,
            behind: status.behind,
            behind_base,
            has_upstream: status.has_upstream,
            has_remote,
            is_default_branch: status.is_default_ref,
            ahead_of_default: status.ahead_of_default,
            can_generate,
            can_create_pr: branch_pr_absent,
            branch_pr_absent,
            pr_merged: matches!(pull, BranchPull::Merged),
            merging: git.merge_in_progress().await,
            unresolved_conflicts: git.unresolved_conflicts().await?,
            busy: thread.status.is_busy(),
        })
    }

    async fn branch_pull(&self, git: &Git, status: &GitStatus) -> BranchPull {
        let Some(branch) = &status.branch else {
            return BranchPull::Unknown;
        };
        let Some(repo) = git.github_repository().await else {
            return BranchPull::Unknown;
        };
        let Ok(pull) = self.branch_pull_request(&repo, branch).await else {
            return BranchPull::Unknown;
        };
        let Some(pull) = pull else {
            return BranchPull::Absent;
        };
        match pull.state {
            PullRequestState::Open => BranchPull::Open,
            PullRequestState::Closed => BranchPull::Absent,
            PullRequestState::Merged => {
                if holds_checkout(git, status, pull.head_sha.as_deref()).await {
                    BranchPull::Merged
                } else {
                    BranchPull::Absent
                }
            }
        }
    }

    pub(crate) async fn generate_commit_message(
        &self,
        params: GitCommitMessageParams,
    ) -> Result<GitCommitMessage, RpcError> {
        let checkout = ActionCheckout::for_thread(self, &params.thread_id)?;
        let message = self
            .generate_commit_for(&checkout, Some(&params.file_paths), false)
            .await?;
        Ok(GitCommitMessage { message })
    }

    pub(super) async fn generate_commit_for(
        &self,
        checkout: &ActionCheckout,
        selected: Option<&[String]>,
        feature_branch: bool,
    ) -> Result<String, RpcError> {
        let root = &checkout.root;
        let git = self.git_at(root);
        let (paths, merging) = git.commit_paths(selected, feature_branch).await?;
        let settings = self.settings();
        let style = &settings.source_control_writing_style;
        let generator =
            commit_writing::generator(self.launcher(), &settings, checkout.agent_id.as_deref())
                .ok_or_else(|| failure(GitActionFailure::GenerationUnavailable))?;
        let diff = ["diff", "--cached", "--no-ext-diff", "--no-textconv"];
        let command = git.command(&diff).max_output_bytes(50_000);
        let index = if merging {
            None
        } else {
            let common = repo::common_dir(root)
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
        let instructions = git.commit_instructions(style, generator.kind).await;
        let prompt = commit_writing::prompt(&instructions, &selected, &patch);
        let generated = generator
            .field(
                root.clone(),
                prompt,
                "message",
                std::time::Duration::from_secs(30),
            )
            .await;
        let message = generated
            .as_deref()
            .map(str::trim)
            .filter(|message| !message.is_empty() && !message.contains('\0'))
            .map(|message| commit_writing::format_message(message, style.mode))
            .filter(|message| message.len() <= 10_000)
            .ok_or_else(|| failure(GitActionFailure::GenerationFailed))?;
        Ok(message)
    }

    pub(super) async fn commit_at(
        &self,
        checkout: &ActionCheckout,
        params: &GitRunStackedActionParams,
        expected: &str,
        message: &str,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<Committed, RpcError> {
        let root = &checkout.root;
        let feature_branch = params.feature_branch.unwrap_or_default();
        let message = message.trim();
        if message.is_empty() || message.len() > 10_000 || message.contains('\0') {
            return Err(failure(GitActionFailure::InvalidCommitMessage));
        }
        let git = self.git_at(root);
        let default = if !params.confirm_default && !feature_branch {
            Some(
                git.default_branch(RemoteLookup::AskRemote)
                    .await
                    .map_err(|_| failure(GitActionFailure::DefaultBranchUnknown))?,
            )
        } else {
            None
        };
        let guard = checkout.reserve(self).await?;
        let original = expected_branch(root, Some(expected)).await?;
        if default.is_some_and(|base| base.name == original) {
            return Err(failure(GitActionFailure::DefaultBranchConfirmation));
        }
        let (paths, _) = git
            .commit_paths(params.file_paths.as_deref(), feature_branch)
            .await?;
        let old_head = git.head().await;
        let index = if paths.is_empty() {
            None
        } else {
            Some(git.prepare_commit_index(&paths).await?)
        };
        let mut branch = original.clone();
        let result = async {
            if feature_branch {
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
        checkout.refresh(self).await;
        Ok(Committed {
            branch,
            sha: result?,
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

pub(super) async fn expected_branch(
    root: &Path,
    expected: Option<&str>,
) -> Result<String, RpcError> {
    let branch = repo::current_branch(root)
        .await
        .ok_or_else(|| failure(GitActionFailure::DetachedHead))?;
    if expected.is_some_and(|expected| expected != branch) {
        return Err(failure(GitActionFailure::BranchChanged));
    }
    Ok(branch)
}

impl Git {
    pub(super) async fn integrate_pull(
        &self,
        before: &str,
        oid: &str,
        ref_name: String,
        upstream_ref: String,
    ) -> Result<GitPullResult, RpcError> {
        let integrate = self.hook_command(&["merge", "--ff-only", "--", oid]);
        self.index_mutation(integrate, None, None).await?;
        let after = self
            .head()
            .await
            .ok_or_else(|| failure(GitActionFailure::CommandFailed))?;
        let status = if before == after {
            GitPullStatus::SkippedUpToDate
        } else {
            GitPullStatus::Pulled
        };
        Ok(GitPullResult {
            status,
            ref_name,
            upstream_ref: Some(upstream_ref),
        })
    }

    async fn commit_paths(
        &self,
        selected: Option<&[String]>,
        feature_branch: bool,
    ) -> Result<(Vec<String>, bool), RpcError> {
        let merging = self.merge_in_progress().await;
        if self.unresolved_conflicts().await? {
            return Err(failure(GitActionFailure::UnresolvedConflicts));
        }
        if merging {
            if selected.is_some_and(|files| !files.is_empty()) || feature_branch {
                return Err(failure(GitActionFailure::MergeRequiresFullIndex));
            }
            return Ok((Vec::new(), true));
        }
        let paths = self.changed_paths(selected).await?;
        if paths.is_empty() {
            return Err(failure(GitActionFailure::NothingToCommit));
        }
        Ok((paths, false))
    }
}

impl Engine {
    pub(crate) async fn pull_checkout(
        &self,
        thread_id: &ThreadId,
    ) -> Result<GitPullResult, RpcError> {
        let remote_root = self.thread_workspace(thread_id)?;
        let _remote = self
            .runtime_shared()
            .reserve_remote_checkout(&remote_root)
            .await;
        let (root, guard) = self.reserve_thread(thread_id).await?;
        if root != remote_root {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        self.thread_workspace(thread_id)?;
        let git = self.git_at(&root);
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
        let merge_ref = git
            .config(&merge_key)
            .await
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let merge_branch = merge_ref
            .strip_prefix("refs/heads/")
            .ok_or_else(|| failure(GitActionFailure::PullUnavailable))?;
        let upstream_ref = git
            .line(&[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ])
            .await
            .unwrap_or_else(|| {
                if remote == "." {
                    merge_branch.to_owned()
                } else {
                    format!("{remote}/{merge_branch}")
                }
            });
        drop(guard);

        let fetched_ref = format!("refs/s1/pull/{}", uuid::Uuid::new_v4());
        let refspec = format!("{merge_ref}:{fetched_ref}");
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
                || git.config(&merge_key).await.as_deref() != Some(&merge_ref)
            {
                return Err(failure(GitActionFailure::BranchChanged));
            }
            git.require_branch(&branch).await?;
            if git
                .live_status()
                .await?
                .is_none_or(|status| status.dirty_files != 0)
            {
                return Err(failure(GitActionFailure::PullUnavailable));
            }
            git.integrate_pull(&head, &oid, branch, upstream_ref).await
        }
        .await;
        if let Err(error) = git.mutation(&["update-ref", "-d", &fetched_ref]).await {
            tracing::warn!(?error, "could not clear temporary pull ref");
        }
        let _ = thread_status::refresh_thread(self.runtime_shared(), thread_id).await;
        result
    }
}

pub(super) fn classify_push_failure(output: GitOutput) -> RpcError {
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
    } else if let Some(reason) = remote_auth_failure(&stderr) {
        reason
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

pub(super) fn remote_auth_failure(stderr: &str) -> Option<GitActionFailure> {
    if stderr.lines().any(|line| {
        line == "Host key verification failed."
            || line.starts_with("fatal: Host key verification failed")
    }) {
        Some(GitActionFailure::HostKeyUnverified)
    } else if stderr.lines().any(|line| {
        line.starts_with("fatal: Authentication failed")
            || line.starts_with("fatal: could not read Username")
            || line.ends_with("Permission denied (publickey).")
    }) {
        Some(GitActionFailure::AuthenticationFailed)
    } else {
        None
    }
}

pub(super) struct Committed {
    pub(super) branch: String,
    pub(super) sha: String,
}

struct PushPlan {
    target: PushTarget,
    destination: String,
    remote_ref: String,
    publish_key: String,
    upstream_branch: String,
}

pub(super) struct PushSource<'a> {
    pub branch: &'a str,
    pub oid: Option<&'a str>,
    pub pr: Option<&'a ChangeRequestTarget>,
}

impl Engine {
    pub(super) async fn push_at(
        &self,
        checkout: &ActionCheckout,
        params: &GitRunStackedActionParams,
        source: PushSource<'_>,
        progress: Option<&ActionProgress<'_>>,
        hooks: PushHooks<'_>,
    ) -> Result<GitPushStep, RpcError> {
        if let Some(progress) = progress {
            progress.phase(
                GitActionProgressPhase::Push,
                GitActionProgressLabel::Pushing,
            );
        }
        let root = &checkout.root;
        let _remote = self.runtime_shared().reserve_remote_checkout(root).await;
        let git = self.git_at(root);
        let guard = checkout.reserve(self).await?;
        let branch = expected_branch(root, Some(source.branch)).await?;
        drop(guard);
        let plan = self.plan_push(&git, root, &branch, params).await?;
        if let Some(pr) = source.pr {
            pr.validate_destination(&git, &plan.target).await?;
        }
        let guard = checkout.reserve(self).await?;
        git.require_branch(&branch).await?;
        let reference = format!("refs/heads/{branch}");
        let oid = repo::resolve_commit(root, &reference)
            .await
            .map_err(|_| failure(GitActionFailure::BranchChanged))?;
        if source.oid.is_some_and(|expected| expected != oid) {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        let source = source.oid.unwrap_or(&reference);
        let refspec = format!("{source}:{}", plan.destination);
        let command = git
            .hook_command(&["push", "--porcelain", "--", &plan.target.remote, &refspec])
            .allow_non_zero_exit();
        let (command, _hooks) = git
            .guard_push(command, hooks, &[&plan.target.remote, &refspec])
            .await
            .map_err(|error| error.with("branch", branch.clone()))?;
        drop(guard);
        let report = |event| {
            if let Some(progress) = progress {
                progress.emit(event);
            }
        };
        let output = command
            .run_with_progress(progress.map(|_| &report as Reporter<'_>))
            .await
            .map_err(|error| {
                tracing::warn!("git push failed: {error}");
                failure(GitActionFailure::CommandFailed)
            })?;
        if !output.success() {
            checkout.refresh(self).await;
            return Err(classify_push_failure(output));
        }
        let set_upstream = self
            .record_push(&git, root, &branch, &oid, &plan, hooks)
            .await;
        checkout.refresh(self).await;
        let stdout = output.stdout_text();
        let up_to_date = stdout
            .lines()
            .any(|line| line.starts_with(&format!("=\t{refspec}\t")));
        let upstream_branch =
            (plan.target.configured || set_upstream).then_some(plan.upstream_branch);
        Ok(if up_to_date {
            GitPushStep::SkippedUpToDate {
                branch,
                upstream_branch,
            }
        } else {
            GitPushStep::Pushed {
                branch,
                upstream_branch,
                set_upstream,
            }
        })
    }

    async fn plan_push(
        &self,
        git: &Git,
        root: &Path,
        branch: &str,
        params: &GitRunStackedActionParams,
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
        oid: &str,
        plan: &PushPlan,
        hooks: PushHooks<'_>,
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
            && repo::resolve_commit(root, &format!("refs/heads/{branch}"))
                .await
                .as_deref()
                .ok()
                == Some(oid);
        if same_branch
            && plan.target.branch != branch
            && let Err(error) = git
                .record_push_config(&["config", &plan.publish_key, &plan.remote_ref], hooks)
                .await
        {
            tracing::warn!(?error, "could not persist the confirmed push destination");
        }
        let set_upstream = plan.target.set_tracking
            && same_branch
            && git
                .record_push_config(
                    &[
                        "branch",
                        "--set-upstream-to",
                        &plan.upstream_branch,
                        "--",
                        branch,
                    ],
                    hooks,
                )
                .await
                .is_ok();
        drop(_repo);
        drop(guard);
        set_upstream
    }
}

impl Git {
    async fn record_push_config(
        &self,
        args: &[&str],
        hooks: PushHooks<'_>,
    ) -> Result<GitOutput, RpcError> {
        let policy = if matches!(hooks, PushHooks::All) {
            PushHooks::All
        } else {
            PushHooks::Off
        };
        let (command, _directory) = self.guard_push(self.command(args), policy, &[]).await?;
        self.index_mutation(command, None, None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn commit_selection_expands_renames_without_validating_the_old_name_as_a_selection() {
        use crate::checkpoint::snapshot::tests::{git, repository};
        let dir = repository(true).await;
        let root = dir.path();
        let repo = Git::new(root, None);
        git(root, &["mv", "kept.txt", "new[1].txt"]).await;
        std::fs::write(root.join("new1.txt"), "untracked").unwrap();
        std::fs::write(root.join("other.txt"), "unselected").unwrap();
        let selected = ["new1.txt", "new[1].txt", "new1.txt"].map(str::to_owned);
        assert_eq!(
            repo.changed_paths(Some(&selected)).await.unwrap(),
            ["kept.txt", "new1.txt", "new[1].txt"]
        );
        let invalid = ["new[1].txt", "kept.txt", "missing.txt"].map(str::to_owned);
        let error = repo.changed_paths(Some(&invalid)).await.unwrap_err();
        assert_eq!(error.params["reason"], "invalid_file_selection");
        assert_eq!(error.params["path"], "kept.txt");
        assert!(repo.changed_paths(Some(&[])).await.unwrap().is_empty());
        assert_eq!(
            repo.changed_paths(None).await.unwrap(),
            ["kept.txt", "new1.txt", "new[1].txt", "other.txt"]
        );
    }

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
