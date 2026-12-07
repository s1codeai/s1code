use s1_protocol::git_action::{
    GitActionProgressLabel, GitActionProgressPhase, GitPrStep, GitPushStep,
    GitRunStackedActionParams, GitStackedAction,
};
use s1_protocol::pull_request::PullRequestIdentity;
use s1_protocol::pull_request::tools::CreatePullRequestInput;
use s1_protocol::{ErrorCode, RpcError, ThreadId};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

use super::stacked::ActionCheckout;
use super::{
    Git, PushHooks, RemoteLookup,
    action_progress::ActionProgress,
    actions::{GitActionFailure, PushSource, PushTarget, expected_branch, failure},
    commit_writing,
};
use crate::engine::Engine;
use crate::forge::{
    Error,
    pull_requests::{NewPullRequest, OpenPullRequest, Repository},
};
use crate::titles::limit_message;

pub(super) struct ChangeRequestTarget {
    repo: Repository,
    head_owner: String,
    head_branch: String,
    head_remote: String,
    head_repository: String,
    pub(super) head_oid: String,
    base: String,
    base_ref: String,
    pub(super) needs_push: bool,
}

pub(crate) struct OpenedChangeRequest {
    pub(crate) identity: PullRequestIdentity,
    pub(crate) created: bool,
    pub(crate) head: String,
    pub(crate) pushed: bool,
    base: String,
    title: String,
}

impl ChangeRequestTarget {
    pub(super) async fn validate_destination(
        &self,
        git: &Git,
        push: &PushTarget,
    ) -> Result<(), RpcError> {
        if self.head_remote != push.remote
            || self.head_branch != push.branch
            || !git
                .github_remote(&push.remote, true)
                .await
                .is_some_and(|repo| {
                    repo.host == self.repo.host
                        && repo
                            .name_with_owner()
                            .eq_ignore_ascii_case(&self.head_repository)
                })
        {
            return Err(failure(GitActionFailure::PullRequestPushDestinationChanged));
        }
        Ok(())
    }

    fn opened(&self, pull: OpenPullRequest, created: bool) -> OpenedChangeRequest {
        OpenedChangeRequest {
            identity: self.repo.identity(pull.number),
            created,
            head: pull.head_branch().to_owned(),
            pushed: false,
            base: pull.base_branch().to_owned(),
            title: pull.title,
        }
    }
}

impl From<OpenedChangeRequest> for GitPrStep {
    fn from(pull: OpenedChangeRequest) -> Self {
        let number = pull.identity.key.number;
        let url = pull.identity.url;
        if pull.created {
            Self::Created {
                url,
                number,
                base_branch: pull.base,
                head_branch: pull.head,
                title: pull.title,
            }
        } else {
            Self::OpenedExisting {
                url,
                number,
                base_branch: pull.base,
                head_branch: pull.head,
                title: pull.title,
            }
        }
    }
}

impl Git {
    pub(super) async fn target_pull_request(
        &self,
        branch: &str,
        requested_base: Option<&str>,
    ) -> Result<ChangeRequestTarget, RpcError> {
        let status = self.live_status().await?.ok_or(ErrorCode::NotARepository)?;
        if status.branch.as_deref() != Some(branch) {
            return Err(failure(GitActionFailure::BranchChanged));
        }
        let push = self.push_target(branch).await?;
        let head = self
            .github_remote(&push.remote, true)
            .await
            .ok_or_else(|| failure(GitActionFailure::PullRequestUnavailable))?;
        let recorded = self
            .config(&format!("branch.{branch}.s1codeBaseUpstream"))
            .await;
        let base = self
            .change_request_base(recorded.as_deref(), requested_base, &push.remote)
            .await?;
        if base.repo.host != head.host {
            return Err(failure(GitActionFailure::PullRequestUnavailable));
        }
        if base
            .repo
            .name_with_owner()
            .eq_ignore_ascii_case(&head.name_with_owner())
            && base.branch == push.branch
        {
            return Err(
                failure(GitActionFailure::PullRequestBaseBranch).with("branch", base.branch)
            );
        }
        let head_repository = head.name_with_owner();
        let head_oid = self.resolve(&format!("refs/heads/{branch}")).await?;
        Ok(ChangeRequestTarget {
            repo: base.repo,
            head_owner: head.owner,
            head_branch: push.branch,
            head_remote: push.remote,
            head_repository,
            head_oid,
            base: base.branch,
            base_ref: base.reference,
            needs_push: status.ahead > 0 || !status.has_upstream || !push.configured,
        })
    }

    async fn change_request_base(
        &self,
        recorded: Option<&str>,
        requested: Option<&str>,
        push_remote: &str,
    ) -> Result<ChangeRequestBase, RpcError> {
        let recorded = recorded
            .and_then(|reference| reference.strip_prefix("refs/remotes/"))
            .and_then(|branch| branch.split_once('/'));
        let remote = if let Some((remote, _)) = recorded {
            remote
        } else if self.github_remote("origin", false).await.is_some() {
            "origin"
        } else {
            push_remote
        };
        let repo = self
            .github_remote(remote, false)
            .await
            .ok_or_else(|| failure(GitActionFailure::PullRequestUnavailable))?;
        let branch = match requested.filter(|s| !s.trim().is_empty()) {
            Some(branch) => branch.trim().to_owned(),
            None => match recorded {
                Some((_, branch)) => branch.to_owned(),
                None => self
                    .remote_default(remote, RemoteLookup::AskRemote)
                    .await
                    .ok_or_else(|| failure(GitActionFailure::DefaultBranchUnknown))?,
            },
        };
        let reference = format!("refs/remotes/{remote}/{branch}");
        Ok(ChangeRequestBase {
            repo,
            branch,
            reference,
        })
    }

    async fn github_remote(&self, remote: &str, push: bool) -> Option<Repository> {
        if push && let Some(url) = self.config(&format!("remote.{remote}.pushurl")).await {
            return Repository::from_remote(&url);
        }
        let url = self.config(&format!("remote.{remote}.url")).await?;
        Repository::from_remote(&url)
    }
}

struct ChangeRequestBase {
    repo: Repository,
    branch: String,
    reference: String,
}

#[derive(Deserialize)]
pub(super) struct ChangeRequestContent {
    pub title: String,
    pub body: String,
}

impl Engine {
    pub(crate) async fn create_agent_pull_request(
        &self,
        thread: &ThreadId,
        input: &CreatePullRequestInput,
        hooks: PushHooks<'_>,
    ) -> Result<OpenedChangeRequest, RpcError> {
        let mut checkout = ActionCheckout::for_thread(self, thread)?;
        checkout.active_caller = Some(thread.clone());
        if let Some(head) = input.head.as_deref() {
            checkout.root = self.git_at(&checkout.root).head_worktree(head).await?;
            checkout.thread_id = None;
        }
        let head = expected_branch(&checkout.root, input.head.as_deref()).await?;
        let target = self
            .git_at(&checkout.root)
            .target_pull_request(&head, input.base.as_deref())
            .await?;
        let push = if target.needs_push {
            let params = GitRunStackedActionParams {
                action_id: String::new(),
                cwd: checkout.root.to_string_lossy().into_owned(),
                action: GitStackedAction::CreatePr,
                commit_message: None,
                feature_branch: None,
                expected_branch: Some(head.clone()),
                confirm_default: false,
                confirm_destination: None,
                file_paths: None,
                thread_id: None,
                project_id: None,
            };
            self.push_at(
                &checkout,
                &params,
                PushSource {
                    branch: &head,
                    oid: Some(&target.head_oid),
                    pr: Some(&target),
                },
                None,
                hooks,
            )
            .await?
        } else {
            GitPushStep::SkippedNotRequested
        };
        let mut pull = if let Some(pull) = self.existing_change_request(&target).await? {
            pull
        } else {
            let content = ChangeRequestContent {
                title: input.title.clone(),
                body: input.body.clone(),
            };
            self.open_change_request(&target, &content, input.draft.unwrap_or(false))
                .await?
        };
        pull.pushed = !matches!(push, GitPushStep::SkippedNotRequested);
        self.invalidate_branch_pull_request(&target.repo, &head);
        checkout.refresh(self).await;
        Ok(pull)
    }

    pub(super) async fn existing_change_request(
        &self,
        target: &ChangeRequestTarget,
    ) -> Result<Option<OpenedChangeRequest>, RpcError> {
        self.forge()
            .open_pull_request_for_head(&target.repo, &target.head_owner, &target.head_branch)
            .await
            .map(|pull| pull.map(|pull| target.opened(pull, false)))
            .map_err(forge_error)
    }

    pub(super) async fn open_change_request(
        &self,
        target: &ChangeRequestTarget,
        content: &ChangeRequestContent,
        draft: bool,
    ) -> Result<OpenedChangeRequest, RpcError> {
        let request = NewPullRequest {
            title: &content.title,
            body: &content.body,
            head_owner: &target.head_owner,
            head_branch: &target.head_branch,
            base_branch: &target.base,
            draft,
        };
        let result = match self
            .forge()
            .create_pull_request(&target.repo, request)
            .await
        {
            Ok(pull) => Ok(target.opened(pull, true)),
            Err(error @ Error::Invalid) => self
                .existing_change_request(target)
                .await?
                .ok_or_else(|| forge_error(error)),
            Err(error) => Err(forge_error(error)),
        }?;
        self.invalidate_branch_pull_request(&target.repo, &target.head_branch);
        Ok(result)
    }

    pub(super) async fn generate_pr_content(
        &self,
        checkout: &ActionCheckout,
        target: &ChangeRequestTarget,
        progress: Option<&ActionProgress<'_>>,
    ) -> Result<ChangeRequestContent, RpcError> {
        if let Some(progress) = progress {
            progress.phase(
                GitActionProgressPhase::Pr,
                GitActionProgressLabel::GeneratingPrContent,
            );
        }
        let settings = self.settings();
        let generator =
            commit_writing::generator(self.launcher(), &settings, checkout.agent_id.as_deref())
                .ok_or_else(|| failure(GitActionFailure::GenerationUnavailable))?;
        let git = self.git_at(&checkout.root);
        let base = git
            .resolve(&target.base_ref)
            .await
            .map_err(|_| failure(GitActionFailure::DefaultBranchUnknown))?;
        let range = format!("{base}...{}", target.head_oid);
        let log_range = format!("{base}..{}", target.head_oid);
        let log = ["log", "--no-show-signature", "--format=%s%n%b", &log_range];
        let stat = ["diff", "--stat", "--no-ext-diff", "--no-textconv", &range];
        let diff = ["diff", "--no-ext-diff", "--no-textconv", &range];
        let template = async {
            if settings
                .source_control_writing_style
                .follow_change_request_templates
            {
                git.pr_template(&base).await
            } else {
                None
            }
        };
        let (template, commits, summary, patch) = tokio::join!(
            template,
            git.pr_context(&log, 20_000),
            git.pr_context(&stat, 20_000),
            git.pr_context(&diff, 60_000),
        );
        let template = template.map_or_else(String::new, |template| format!(
            "\nPull request template:\n{template}\nFollow the template's section structure and fill it in using the changes.\n"
        ));
        let prompt = format!(
            "Write a short pull request title and a Markdown body. Summarize the user-visible changes and how they were tested. Base: {}. Head: {}.\n{template}\nCommits:\n{}\nDiff summary:\n{}\nDiff:\n{}",
            target.base, target.head_branch, commits?, summary?, patch?,
        );
        let schema = json!({
            "type": "object",
            "properties": {"title": {"type": "string"}, "body": {"type": "string"}},
            "required": ["title", "body"],
            "additionalProperties": false,
        });
        let content: ChangeRequestContent = tokio::time::timeout(
            Duration::from_secs(60),
            generator.generate(checkout.root.clone(), prompt, schema),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or_else(|| failure(GitActionFailure::PullRequestGenerationFailed))?;
        let title = content.title.lines().next().unwrap_or_default().trim();
        if title.is_empty() {
            return Err(failure(GitActionFailure::PullRequestGenerationFailed));
        }
        Ok(ChangeRequestContent {
            title: title.chars().take(256).collect(),
            body: limit_message(content.body.trim(), 65_536),
        })
    }
}

impl Git {
    async fn head_worktree(&self, branch: &str) -> Result<std::path::PathBuf, RpcError> {
        let invalid = || RpcError::new(ErrorCode::InvalidParams).with("field", "head");
        let reference = format!("refs/heads/{branch}");
        let output = self
            .line(&[
                "for-each-ref",
                "--format=%(refname)%00%(worktreepath)",
                &reference,
            ])
            .await
            .ok_or_else(invalid)?;
        let root = output
            .lines()
            .filter_map(|line| line.split_once('\0'))
            .find_map(|(name, path)| {
                (name == reference && !path.is_empty()).then(|| std::path::PathBuf::from(path))
            })
            .ok_or_else(invalid)?;
        let caller = super::repo::common_dir(&self.root)
            .await
            .map_err(|_| invalid())?;
        let target = super::repo::common_dir(&root)
            .await
            .map_err(|_| invalid())?;
        if crate::worktree::directory::real_location(&caller)
            != crate::worktree::directory::real_location(&target)
        {
            return Err(invalid());
        }
        Ok(root)
    }

    async fn pr_context(&self, args: &[&str], limit: usize) -> Result<String, RpcError> {
        let output = self
            .run(
                args,
                self.command(args)
                    .max_output_bytes(limit)
                    .append_truncation_marker(),
            )
            .await?;
        Ok(output.stdout_text())
    }
}

pub(super) fn forge_error(error: Error) -> RpcError {
    let code = match error {
        Error::Invalid => ErrorCode::InvalidParams,
        Error::NotFound => ErrorCode::NotFound,
        Error::CliMissing
        | Error::CliUnauthenticated
        | Error::Authentication
        | Error::Forbidden
        | Error::RateLimited { .. }
        | Error::Unreachable => ErrorCode::Internal,
    };
    RpcError::new(code)
        .with("reason", error.reason().as_str())
        .with("operation", "pull_request")
}
