use std::num::NonZeroU32;
use std::path::Path;

use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::panel::{
    PullRequestPanelActionResult, PullRequestPanelStack, PullRequestPanelStackKind,
    PullRequestPanelStackLayer, PullRequestPanelTarget, PullRequestStackRebaseRequest,
};
use s1_protocol::pull_request::{
    PullRequestMergeMethod, PullRequestRef, PullRequestStack, PullRequestStackHead,
    PullRequestState, ThreadPullRequestLink, ThreadPullRequestLinkSource, ThreadPullRequestStack,
    ThreadPullRequestStackKind, visible_pull_requests,
};
use s1_protocol::{ErrorCode, RpcError, ThreadId};

use super::pull_request_error;
use crate::engine::Engine;
use crate::forge::pull_requests::{PinnedStack, Repository, StackError, StackScope};

pub(crate) mod derived;

pub(crate) enum StackMergeSource<'a> {
    Agent(&'a ThreadId),
    Panel {
        target: &'a PullRequestPanelTarget,
        version: &'a str,
        base: &'a str,
    },
}

impl Engine {
    async fn reserve_stack_write(&self, repo: &Repository) -> tokio::sync::OwnedMutexGuard<()> {
        self.reserve_request(&format!(
            "pull_request_stack/{}/{}",
            repo.host.as_str(),
            repo.name_with_owner().to_ascii_lowercase()
        ))
        .await
    }

    pub(crate) async fn native_pull_request_stack(
        &self,
        target: PullRequestRef,
    ) -> Result<Option<PullRequestStack>, RpcError> {
        let project = self.store().project(&target.project_id)?;
        if project.is_scratch() {
            return Err(ErrorCode::NotFound.into());
        }
        let git = self.git_at(Path::new(&project.workspace_root));
        let local = git.github_repository().await;
        let host = target
            .host
            .as_deref()
            .or_else(|| local.as_ref().map(|repo| repo.host.as_str()))
            .ok_or_else(|| RpcError::new(ErrorCode::NotFound))?;
        let repo = Repository::new(host, &target.repository)
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
        self.forge()
            .native_stack(&repo, target.number)
            .await
            .map_err(pull_request_error)
    }

    pub(crate) async fn panel_stack(
        &self,
        input: s1_protocol::pull_request::panel::PanelStackTarget,
    ) -> Result<Option<PullRequestPanelStack>, RpcError> {
        use s1_protocol::pull_request::panel::PanelStackTarget;
        match input {
            PanelStackTarget::Thread(target) => self.pull_request_panel_stack(target).await,
            PanelStackTarget::Project {
                target,
                base_branch,
                head_branch,
            } => {
                let repo = self.forge_list_repository(&target).await?;
                if let Some(stack) = self
                    .forge()
                    .native_stack(&repo, target.number)
                    .await
                    .map_err(pull_request_error)?
                {
                    return Ok(Some(native_view(stack, true)));
                }
                let links = self
                    .forge()
                    .stack_neighbors(&repo, target.number, &base_branch, &head_branch)
                    .await
                    .map_err(pull_request_error)?;
                Ok(derived::derived_stack(
                    &links,
                    &repo.identity(target.number).key,
                ))
            }
        }
    }

    pub(crate) async fn pull_request_panel_stack(
        &self,
        target: PullRequestPanelTarget,
    ) -> Result<Option<PullRequestPanelStack>, RpcError> {
        let repo = self.panel_repository(&target, false).await?;
        let summary = self.store().thread(&target.thread_id)?;
        match self.forge().native_stack(&repo, target.key.number).await {
            Ok(Some(stack)) => {
                self.store_stack_answer(&target, Some(&stack));
                Ok(Some(native_view(stack, true)))
            }
            Ok(None) => {
                self.store_stack_answer(&target, None);
                let summary = self.store().thread(&target.thread_id)?;
                Ok(derived::derived_stack(
                    &self.environment_pull_requests(&summary)?,
                    &target.key,
                ))
            }
            Err(error) => {
                let visible = self.environment_pull_requests(&summary)?;
                let stored = visible
                    .iter()
                    .filter(|link| same_repository(&link.identity.key, &target.key))
                    .filter_map(|link| link.stack.as_ref())
                    .find(|saved| {
                        saved
                            .stack
                            .layers
                            .iter()
                            .any(|layer| layer.number == target.key.number)
                    });
                if let Some(stored) = stored {
                    Ok(Some(native_view(stored.stack.clone(), false)))
                } else if let Some(mut derived) = derived::derived_stack(&visible, &target.key) {
                    derived.fresh = false;
                    Ok(Some(derived))
                } else {
                    Err(pull_request_error(error))
                }
            }
        }
    }

    fn environment_pull_requests(
        &self,
        summary: &ThreadSummary,
    ) -> Result<Vec<ThreadPullRequestLink>, RpcError> {
        let dismissed: Vec<_> = summary
            .pull_requests
            .iter()
            .filter(|link| link.source == ThreadPullRequestLinkSource::StackDismissed)
            .map(|link| link.identity.key.clone())
            .collect();
        let others = self.store().threads()?;
        Ok(derived::environment_links(
            visible_pull_requests(summary),
            &dismissed,
            others
                .iter()
                .filter(|thread| thread.thread_id != summary.thread_id)
                .flat_map(visible_pull_requests),
        ))
    }

    fn store_stack_answer(
        &self,
        target: &PullRequestPanelTarget,
        stack: Option<&PullRequestStack>,
    ) {
        let changed = self
            .store()
            .update_pull_requests(&target.thread_id, |thread| {
                for link in &mut thread.pull_requests {
                    if link.identity.key.matches(&target.key)
                        || (same_repository(&link.identity.key, &target.key)
                            && stack.is_some_and(|stack| {
                                stack
                                    .layers
                                    .iter()
                                    .any(|layer| layer.number == link.identity.key.number)
                            }))
                    {
                        link.stack = stack.map(|stack| ThreadPullRequestStack {
                            kind: ThreadPullRequestStackKind::Native,
                            stack: stack.clone(),
                        });
                    }
                }
            });
        match changed {
            Ok(((), Some(thread))) => self.hub().thread_upserted(&thread),
            Ok(((), None)) => {}
            Err(error) => {
                tracing::warn!(thread_id = %target.thread_id, %error, "could not save pull request stack membership")
            }
        }
    }

    pub(crate) async fn rebase_pull_request_stack(
        &self,
        request: PullRequestStackRebaseRequest,
    ) -> Result<u32, RpcError> {
        let repo = self.panel_repository(&request.target, true).await?;
        let thread = self.store().thread(&request.target.thread_id)?;
        let project = self.store().project(&thread.project_id)?;
        let root = Path::new(&project.workspace_root);
        let _stack = self.reserve_stack_write(&repo).await;
        let _remote = self.runtime_shared().reserve_remote_checkout(root).await;
        let number = request.target.key.number;
        let stack = self
            .forge()
            .native_stack(&repo, number)
            .await
            .map_err(pull_request_error)?
            .ok_or_else(|| stack_error(StackError::Changed))?;
        if request.expected_stack_base.as_deref() != Some(stack.base.as_str()) {
            return Err(stack_error(StackError::Changed));
        }
        let layers = stack
            .checked_layers(
                number,
                request.stack_number,
                &request.expected_stack_heads,
                StackScope::Rebase,
            )
            .map_err(stack_error)?;
        self.forge()
            .check_stack_branch_access(&repo, &layers)
            .await
            .map_err(stack_error)?;
        let merged_parent = stack
            .layers
            .iter()
            .take_while(|layer| layer.number != layers[0].number)
            .last()
            .filter(|layer| layer.state == PullRequestState::Merged)
            .and_then(|layer| layer.head_sha.as_deref());
        let completed = self
            .git_at(root)
            .cascade_stack(&repo, &stack.base, merged_parent, &layers)
            .await;
        self.pr_watches.refresh();
        completed.map_err(stack_error)
    }

    pub(crate) async fn merge_watched_stack(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        stack_number: NonZeroU32,
        heads: &[PullRequestStackHead],
        method: PullRequestMergeMethod,
        source: StackMergeSource<'_>,
    ) -> Result<PullRequestPanelActionResult, StackError> {
        let _stack = self.reserve_stack_write(repo).await;
        let _changes = self.pr_watches.changes.lock().await;
        let (actor, confirmation) = match source {
            StackMergeSource::Agent(id) => (Some(id), None),
            StackMergeSource::Panel {
                target,
                version,
                base,
            } => {
                self.panel_repository(target, true)
                    .await
                    .map_err(|_| StackError::Permission)?;
                (None, Some((version, base)))
            }
        };
        let state = self
            .forge()
            .merge_native_stack(repo, number, stack_number, heads, method, confirmation)
            .await?;
        let result = PullRequestPanelActionResult {
            state,
            is_draft: false,
        };
        if state == PullRequestState::Merged {
            for head in heads {
                self.publish_pull_request_action(&repo.identity(head.number).key, result, actor);
            }
        }
        Ok(result)
    }
}

pub(super) fn same_repository(
    left: &s1_protocol::pull_request::ThreadPullRequestKey,
    right: &s1_protocol::pull_request::ThreadPullRequestKey,
) -> bool {
    left.host.eq_ignore_ascii_case(&right.host)
        && left.repository.eq_ignore_ascii_case(&right.repository)
}

fn native_view(stack: PullRequestStack, fresh: bool) -> PullRequestPanelStack {
    PullRequestPanelStack {
        kind: PullRequestPanelStackKind::Native,
        number: Some(stack.number),
        base: stack.base,
        layers: stack
            .layers
            .into_iter()
            .enumerate()
            .map(|(depth, layer)| PullRequestPanelStackLayer {
                depth: depth as u32,
                layer,
            })
            .collect(),
        fresh,
    }
}

pub(crate) fn stack_error(error: StackError) -> RpcError {
    let issue = |reason| RpcError::new(ErrorCode::InvalidParams).with("reason", reason);
    match error {
        StackError::Forge(error) => pull_request_error(error),
        StackError::Changed => issue("stack_changed"),
        StackError::Unsupported => issue("stack_unsupported"),
        StackError::Permission => issue("stack_permission"),
        StackError::Rejected => issue("stack_merge_rejected"),
        StackError::Pending => issue("stack_merge_pending"),
        StackError::Conflict { number, completed } => issue("stack_conflict")
            .with("number", number.get())
            .with("completed", completed),
        StackError::Git { number, completed } => issue("stack_git")
            .with("number", number.get())
            .with("completed", completed),
    }
}
