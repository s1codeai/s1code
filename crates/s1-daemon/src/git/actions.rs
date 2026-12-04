use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use s1_protocol::ids::ThreadId;
use s1_protocol::workbench::{
    DiffScope, GitActionInfo, GitCommitMessage, GitCommitMessageParams, GitCommitParams,
    GitCommitResult, GitDiffParams,
};
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::TextRequest;
use serde_json::{Value, json};

use crate::engine::Engine;
use crate::git::{Git, branch_name, checkpoint::TempIndex, process::GitOutput, status, worktree};

fn failure(reason: &'static str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason)
}

fn command_failure(output: GitOutput) -> RpcError {
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let reason = if stderr.lines().any(|line| {
        line.starts_with("fatal:") && line.contains("index.lock") && line.contains("File exists")
    }) {
        "index_locked"
    } else {
        "command_failed"
    };
    failure(reason)
        .with("exit_code", output.code)
        .with(
            "stdout",
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
        .with("stderr", stderr)
}

impl Git {
    async fn mutation(&self, args: &[&str]) -> Result<GitOutput, RpcError> {
        let output = self
            .command(args)
            .max_output_bytes(1_000_000)
            .allow_non_zero_exit()
            .run()
            .await
            .map_err(|error| {
                tracing::warn!("git action failed: {error}");
                failure("command_failed")
            })?;
        if output.success() {
            Ok(output)
        } else {
            Err(command_failure(output))
        }
    }

    async fn is_default_branch(&self, branch: &str) -> bool {
        let base = self.default_base().await;
        base.as_deref()
            .is_some_and(|base| base == branch || base.strip_prefix("origin/") == Some(branch))
            || (base.is_none() && matches!(branch, "main" | "master"))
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
                .ok_or_else(|| failure("invalid_file_selection").with("path", path.clone()))?;
            paths.insert(file.path.clone());
            paths.extend(file.old_path.iter().cloned());
        }
        Ok(paths.into_iter().collect())
    }

    async fn push_remote(&self, branch: &str) -> Option<String> {
        let remotes = worktree::remotes(&self.root).await;
        let remote_key = format!("branch.{branch}.remote");
        let tracked_remote = self.line(&["config", "--get", &remote_key]).await;
        tracked_remote
            .filter(|remote| remotes.contains(remote))
            .or_else(|| remotes.iter().find(|remote| *remote == "origin").cloned())
            .or_else(|| (remotes.len() == 1).then(|| remotes[0].clone()))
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
        let root = worktree::git(path, &["rev-parse", "--show-toplevel"])
            .await
            .ok()
            .map(PathBuf::from);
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
            let cwd = self.thread_workspace(&thread.thread_id)?;
            let checkout = worktree::git(&cwd, &["rev-parse", "--show-toplevel"])
                .await
                .ok()
                .map(PathBuf::from)
                .and_then(|root| root.canonicalize().ok());
            if checkout.as_ref() == Some(&root)
                || checkout.is_none()
                    && crate::worktrees_directory::real_location(&cwd)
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
        let is_default_branch = match &status.branch {
            Some(branch) => git.is_default_branch(branch).await,
            None => false,
        };
        let has_remote = match status.branch.as_deref() {
            Some(branch) => git.push_remote(branch).await.is_some(),
            None => false,
        };
        let ahead_of_default = match git.default_base().await {
            Some(base) => git
                .line(&["rev-list", "--count", &format!("{base}..HEAD")])
                .await
                .and_then(|count| count.parse().ok())
                .unwrap_or(0),
            None => 0,
        };
        let can_generate = self
            .launcher()
            .text_generator(&thread.agent_id)
            .is_some_and(|(provider, _)| provider.text_model().is_some());
        Ok(GitActionInfo {
            repo: true,
            branch: status.branch,
            dirty_files: status.dirty_files,
            ahead: status.ahead,
            behind: status.behind,
            has_upstream: status.has_upstream,
            has_remote,
            is_default_branch,
            ahead_of_default,
            can_generate,
            merging: git.merge_in_progress().await,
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
        let paths = git
            .changed_paths(&params.thread_id, &params.file_paths)
            .await?;
        if paths.is_empty() && !git.merge_in_progress().await {
            return Err(failure("nothing_to_commit"));
        }
        let Some((provider, effective)) = self.launcher().text_generator(&thread.agent_id) else {
            return Err(failure("generation_unavailable"));
        };
        let Some(model) = provider.text_model() else {
            return Err(failure("generation_unavailable"));
        };
        let common = worktree::common_dir(&root)
            .await
            .map_err(|_| failure("command_failed"))?;
        let index = TempIndex::new(&common);
        let read = if git.head().await.is_some() {
            ["read-tree", "HEAD"]
        } else {
            ["read-tree", "--empty"]
        };
        git.run(&read, git.command(&read).env("GIT_INDEX_FILE", &index.0))
            .await?;
        if !paths.is_empty() {
            let mut stage = vec!["--literal-pathspecs", "add", "-A", "--"];
            stage.extend(paths.iter().map(String::as_str));
            git.run(&stage, git.command(&stage).env("GIT_INDEX_FILE", &index.0))
                .await?;
        }
        let diff = ["diff", "--cached", "--no-ext-diff", "--no-textconv"];
        let output = git
            .run(
                &diff,
                git.command(&diff)
                    .env("GIT_INDEX_FILE", &index.0)
                    .max_output_bytes(50_000),
            )
            .await?;
        let patch = String::from_utf8_lossy(&output.stdout);
        let selected = paths.join("\n");
        let request = TextRequest {
            program: effective.program,
            env: effective.env,
            cwd: root,
            prompt: format!(
                "Write a concise Git commit message for the selected files. Use an imperative subject and add a body only if needed.\nSelected files:\n{}\nDiff:\n{}",
                crate::titles::limit_message(&selected, 8_000),
                crate::titles::limit_message(&patch, 50_000)
            ),
            schema: json!({
                "type": "object",
                "properties": { "message": { "type": "string" } },
                "required": ["message"],
                "additionalProperties": false
            }),
            model: model.to_owned(),
            effort: None,
        };
        let generated = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            provider.generate(request),
        )
        .await
        .map_err(|_| failure("generation_failed"))?
        .map_err(|_| failure("generation_failed"))?;
        let message = generated
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty() && message.len() <= 10_000)
            .ok_or_else(|| failure("generation_failed"))?;
        Ok(GitCommitMessage {
            message: message.to_owned(),
        })
    }

    pub(crate) async fn commit_checkout(
        &self,
        params: GitCommitParams,
    ) -> Result<GitCommitResult, RpcError> {
        let root = self.thread_workspace(&params.thread_id)?;
        let git = self.git_at(&root);
        let message = params.message.trim();
        if message.is_empty() || message.len() > 10_000 || message.contains('\0') {
            return Err(failure("invalid_commit_message"));
        }
        let _guard = self.workspace_creation().lock().await;
        self.assert_checkout_idle(&root, None).await?;
        let mut branch = worktree::current_branch(&root)
            .await
            .ok_or_else(|| failure("detached_head"))?;
        if params
            .expected_branch
            .as_ref()
            .is_some_and(|expected| expected != &branch)
        {
            return Err(failure("branch_changed"));
        }
        if git.is_default_branch(&branch).await && !params.confirm_default && !params.feature_branch
        {
            return Err(failure("default_branch_confirmation"));
        }
        let paths = git
            .changed_paths(&params.thread_id, &params.file_paths)
            .await?;
        let merging = git.merge_in_progress().await;
        if merging && (!paths.is_empty() || params.feature_branch) {
            return Err(failure("operation_in_progress"));
        }
        if paths.is_empty() && !merging {
            return Err(failure("nothing_to_commit"));
        }
        let result = async {
            if params.feature_branch {
                let subject = message.lines().next().unwrap_or_default();
                let desired = format!("feature/{}", branch_name::sanitize_fragment(subject));
                let names = worktree::local_branches(&root).await;
                branch = branch_name::resolve_available(&desired, &names)
                    .ok_or_else(|| failure("branch_exists"))?;
                git.mutation(&["switch", "-c", &branch]).await?;
            }
            let mut commit = vec!["--literal-pathspecs", "commit", "-m", message];
            if !paths.is_empty() {
                let mut stage = vec!["--literal-pathspecs", "add", "-A", "--"];
                stage.extend(paths.iter().map(String::as_str));
                git.mutation(&stage).await?;
                commit.extend(["--only", "--"]);
                commit.extend(paths.iter().map(String::as_str));
            }
            git.mutation(&commit).await
        }
        .await;
        let _ = status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
        let output = result?;
        let commit_sha = git.head().await.ok_or_else(|| failure("command_failed"))?;
        Ok(GitCommitResult {
            branch,
            commit_sha,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

impl Engine {
    pub(crate) async fn pull_checkout(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        let root = self.thread_workspace(thread_id)?;
        let git = self.git_at(&root);
        let _guard = self.workspace_creation().lock().await;
        self.assert_checkout_idle(&root, None).await?;
        let info = self.git_action_info(thread_id).await?;
        if info.branch.is_none() || !info.has_upstream || info.ahead > 0 || info.dirty_files > 0 {
            return Err(failure("pull_unavailable"));
        }
        let result = git.mutation(&["pull", "--ff-only"]).await;
        let _ = status::refresh_thread(self.runtime_shared(), thread_id).await;
        result.map(|_| ())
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
        "push_rejected_non_fast_forward"
    } else if rejected
        .clone()
        .any(|line| line.contains("[remote rejected]"))
    {
        "push_rejected_by_remote"
    } else if stderr.lines().any(|line| {
        line == "Host key verification failed."
            || line.starts_with("fatal: Host key verification failed")
    }) {
        "host_key_unverified"
    } else if stderr.lines().any(|line| {
        line.starts_with("fatal: Authentication failed")
            || line.starts_with("fatal: could not read Username")
            || line.ends_with("Permission denied (publickey).")
    }) {
        "authentication_failed"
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
        "remote_unreachable"
    } else {
        "command_failed"
    };
    failure(reason)
        .with("exit_code", output.code)
        .with("stdout", stdout.into_owned())
        .with("stderr", stderr.into_owned())
}

impl Engine {
    pub(crate) async fn push_checkout(
        &self,
        params: s1_protocol::workbench::GitPushParams,
    ) -> Result<s1_protocol::workbench::GitPushResult, RpcError> {
        use s1_protocol::workbench::{GitPushResult, GitPushStatus};

        let root = self.thread_workspace(&params.thread_id)?;
        let git = self.git_at(&root);
        let guard = self.workspace_creation().lock().await;
        self.assert_checkout_idle(&root, None).await?;
        let branch = worktree::current_branch(&root)
            .await
            .ok_or_else(|| failure("detached_head"))?;
        if params
            .expected_branch
            .as_ref()
            .is_some_and(|expected| expected != &branch)
        {
            return Err(failure("branch_changed"));
        }
        if !params.confirm_default && git.is_default_branch(&branch).await {
            return Err(failure("default_branch_confirmation"));
        }
        let remote = git
            .push_remote(&branch)
            .await
            .ok_or_else(|| failure("no_remote"))?;
        let reference = format!("refs/heads/{branch}");
        let refspec = format!("{reference}:{reference}");
        drop(guard);

        let args = ["push", "--porcelain", "--", &remote, &refspec];
        let output = git
            .command(&args)
            .env("GIT_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("SSH_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .unbounded()
            .allow_non_zero_exit()
            .run()
            .await
            .map_err(|error| {
                tracing::warn!("git push failed: {error}");
                failure("command_failed")
            })?;
        if !output.success() {
            let _ = status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
            return Err(classify_push_failure(output));
        }
        let matching_upstream = format!("refs/remotes/{remote}/{branch}");
        let upstream_branch = format!("{remote}/{branch}");
        let _guard = self.workspace_creation().lock().await;
        let branch_upstream = git
            .line(&["for-each-ref", "--format=%(upstream)", &reference])
            .await;
        let set_upstream = branch_upstream.as_deref() != Some(&matching_upstream)
            && git
                .mutation(&[
                    "branch",
                    "--set-upstream-to",
                    &upstream_branch,
                    "--",
                    &branch,
                ])
                .await
                .is_ok();
        let _ = status::refresh_thread(self.runtime_shared(), &params.thread_id).await;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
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
            upstream_branch: (branch_upstream.as_deref() == Some(&matching_upstream)
                || set_upstream)
                .then_some(upstream_branch),
            set_upstream,
            stdout,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            });
            assert_eq!(error.params["reason"], reason);
            assert_eq!(error.params["stdout"], stdout);
            assert_eq!(error.params["stderr"], stderr);
        }
    }
}
