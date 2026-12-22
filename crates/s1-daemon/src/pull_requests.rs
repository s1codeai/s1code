use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::item::{CommandOutput, ItemBody};
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::panel::{
    PullRequestPanel, PullRequestPanelAction, PullRequestPanelActionRequest,
    PullRequestPanelActionResult, PullRequestPanelRequest, PullRequestPanelTarget,
};
use s1_protocol::pull_request::tools::{
    PullRequestNumbersByRepository, ReadPullRequestInput, UnlinkedPullRequests,
};
use s1_protocol::pull_request::{
    GitStatusPullRequest, PullRequestIdentity, PullRequestMergeWait, PullRequestState,
    ThreadPullRequestKey, ThreadPullRequestLink, ThreadPullRequestLinkSource,
    ThreadPullRequestSnapshot, visible_pull_requests,
};
use s1_protocol::{ErrorCode, ProjectId, RpcError, ThreadId};
use tokio::time::Instant;

use crate::engine::Engine;
use crate::forge::{
    Error,
    created::created_pull_requests,
    pull_requests::{MergeOptions, Repository, parse_identity, timestamp},
};
use crate::git::Git;
use crate::sync::LockExt;

mod settlement;
pub(crate) use settlement::settlement_branch;
mod stack;
mod sweep;
pub(crate) use stack::StackMergeSource;
pub(crate) use stack::derived::derived_stack;
pub(crate) mod merge_wait;
pub(crate) mod watch;
mod watch_state;

const LOOKUP_TTL: Duration = Duration::from_secs(30);
type CacheKey = (String, String, String);
type CacheValue = (Instant, Result<Option<GitStatusPullRequest>, Error>);
type CacheEntry = Arc<tokio::sync::Mutex<Option<CacheValue>>>;

#[derive(Default)]
pub(crate) struct BranchCache(Mutex<HashMap<CacheKey, CacheEntry>>);

impl Engine {
    async fn panel_repository(
        &self,
        target: &PullRequestPanelTarget,
        write: bool,
    ) -> Result<Repository, RpcError> {
        let thread = self.store().thread(&target.thread_id)?;
        let links = visible_pull_requests(&thread);
        if (write && thread.archived)
            || !links
                .iter()
                .any(|link| stack::same_repository(&link.identity.key, &target.key))
        {
            return Err(RpcError::not_found("pull_request", target.key.number));
        }
        let repo = Repository::new(&target.key.host, &target.key.repository)
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
        if links
            .iter()
            .any(|link| link.identity.key.matches(&target.key))
        {
            return Ok(repo);
        }
        let related = self
            .forge()
            .native_stack(&repo, target.key.number)
            .await
            .map_err(pull_request_error)?
            .is_some_and(|stack| {
                links.iter().any(|link| {
                    stack::same_repository(&link.identity.key, &target.key)
                        && stack
                            .layers
                            .iter()
                            .any(|layer| layer.number == link.identity.key.number)
                })
            });
        if related {
            Ok(repo)
        } else {
            Err(RpcError::not_found("pull_request", target.key.number))
        }
    }

    pub(crate) async fn pull_request_panel(
        &self,
        request: PullRequestPanelRequest,
    ) -> Result<Box<PullRequestPanel>, RpcError> {
        let repo = self.panel_repository(&request.target, false).await?;
        self.forge()
            .pull_request_panel(
                &repo,
                request.target.key.number,
                request.tab,
                request.cursor.as_deref(),
            )
            .await
            .map(Box::new)
            .map_err(pull_request_error)
    }

    pub(crate) async fn reserve_pull_request(
        &self,
        host: &str,
        repository: &str,
        number: NonZeroU32,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.reserve_request(&format!(
            "pull_request/{}/{}/{number}",
            host.to_ascii_lowercase(),
            repository.to_ascii_lowercase()
        ))
        .await
    }

    pub(crate) async fn act_on_pull_request(
        &self,
        request: PullRequestPanelActionRequest,
    ) -> Result<PullRequestPanelActionResult, RpcError> {
        let PullRequestPanelActionRequest {
            target,
            action,
            expected_version,
        } = request;
        let version = expected_version.filter(|value| !value.is_empty());
        let reviewed = || version.clone().ok_or(ErrorCode::InvalidParams);
        let key = &target.key;
        let _write = self
            .reserve_pull_request(&key.host, &key.repository, key.number)
            .await;
        let repo = self.panel_repository(&target, true).await?;
        let number = key.number;
        let wait = |method, head_sha, delete_branch| PullRequestMergeWait {
            method,
            head_sha,
            delete_branch,
            requested_at: timestamp(self.clock().now_ms()),
            stopped: None,
        };
        let result = match action {
            PullRequestPanelAction::Merge {
                method,
                expected_head_sha,
                delete_branch,
            } => {
                let project = self.store().thread(&target.thread_id)?.project_id;
                let merge = wait(method, expected_head_sha, delete_branch);
                self.merge_reviewed(&project, &repo, number, &merge, Some(reviewed()?))
                    .await
            }
            PullRequestPanelAction::MergeWhenReady {
                method,
                expected_head_sha,
                delete_branch,
            } => {
                let merge = wait(method, expected_head_sha, delete_branch);
                return self.set_merge_wait(&target, Some(merge));
            }
            PullRequestPanelAction::CancelMergeWait => return self.set_merge_wait(&target, None),
            PullRequestPanelAction::UpdateBranch {
                method,
                expected_head_sha,
            } => {
                self.forge()
                    .update_pull_request_branch(&repo, number, &expected_head_sha, method)
                    .await
            }
            PullRequestPanelAction::RerunFailedChecks => {
                self.rerun_failed_checks(&target, &repo).await
            }
            PullRequestPanelAction::Ready => {
                self.forge()
                    .mark_pull_request_ready(&repo, number, Some(&reviewed()?))
                    .await
            }
            PullRequestPanelAction::MergeStack {
                method,
                expected_head_sha,
                stack_number,
                expected_stack_heads,
                expected_stack_base,
            } => {
                let base = expected_stack_base.filter(|base| !base.is_empty());
                let source = StackMergeSource::Panel {
                    target: &target,
                    version: &reviewed()?,
                    base: base.as_deref().ok_or(ErrorCode::InvalidParams)?,
                };
                if !expected_stack_heads
                    .iter()
                    .any(|head| head.number == number && head.head_sha == expected_head_sha)
                {
                    return Err(stack::stack_error(
                        crate::forge::pull_requests::StackError::Changed,
                    ));
                }
                return self
                    .merge_watched_stack(
                        &repo,
                        number,
                        stack_number,
                        &expected_stack_heads,
                        method,
                        source,
                    )
                    .await
                    .map_err(stack::stack_error);
            }
        }
        .map_err(pull_request_error)?;
        self.publish_pull_request_action(key, result, None);
        Ok(result)
    }

    async fn merge_reviewed(
        &self,
        project: &ProjectId,
        repo: &Repository,
        number: NonZeroU32,
        merge: &PullRequestMergeWait,
        version: Option<String>,
    ) -> Result<PullRequestPanelActionResult, Error> {
        let options = MergeOptions {
            method: Some(merge.method),
            expected_version: version,
            remove_agent_credits: self.settings().git.project_removes_agent_credits(project),
            ..MergeOptions::default()
        };
        let result = self
            .forge()
            .merge_pull_request(repo, number, &merge.head_sha, options)
            .await?;
        if merge.delete_branch
            && result.state == PullRequestState::Merged
            && let Err(error) = self.forge().delete_merged_branch(repo, number).await
        {
            tracing::warn!(%number, reason = %error.reason(), "could not delete the merged branch");
        }
        Ok(result)
    }

    async fn rerun_failed_checks(
        &self,
        target: &PullRequestPanelTarget,
        repo: &Repository,
    ) -> Result<PullRequestPanelActionResult, Error> {
        let forge = self.forge();
        let checks = forge.selected_checks(repo, target.key.number, None).await?;
        let checks = forge.rerun_checks(repo, checks).await?;
        if !checks.iter().any(|check| check.rerun) {
            return Err(Error::Forbidden);
        }
        self.reopen_watched_checks(&target.thread_id, &target.key);
        Ok(PullRequestPanelActionResult {
            state: PullRequestState::Open,
            is_draft: false,
        })
    }

    pub(crate) fn reopen_watched_checks(&self, thread: &ThreadId, key: &ThreadPullRequestKey) {
        let updated = self.store().update_pull_requests(thread, |thread| {
            for link in &mut thread.pull_requests {
                if link.identity.key.matches(key)
                    && let Some(watch) = &mut link.watch
                {
                    watch.checks_pending = Some(true);
                    watch.passed = false;
                }
            }
        });
        match updated {
            Ok(((), Some(thread))) => self.hub().thread_upserted(&thread),
            Ok(((), None)) => {}
            Err(error) => {
                tracing::warn!(%error, "could not reopen checks for the watched pull request");
            }
        }
        self.pr_watches.refresh();
    }

    pub(crate) fn publish_pull_request_action(
        &self,
        key: &ThreadPullRequestKey,
        result: PullRequestPanelActionResult,
        actor: Option<&ThreadId>,
    ) {
        self.pull_requests
            .0
            .locked()
            .retain(|(host, repository, _), _| {
                !host.eq_ignore_ascii_case(&key.host)
                    || !repository.eq_ignore_ascii_case(&key.repository)
            });
        let threads = match self.store().threads() {
            Ok(threads) => threads,
            Err(error) => {
                tracing::warn!(%error, "could not refresh threads after pull request action");
                return;
            }
        };
        for thread in threads.into_iter().filter(|thread| {
            visible_pull_requests(thread)
                .iter()
                .any(|link| link.identity.key.matches(key))
        }) {
            let updated = self
                .store()
                .update_pull_requests(&thread.thread_id, |thread| {
                    for link in &mut thread.pull_requests {
                        if !link.identity.key.matches(key) {
                            continue;
                        }
                        if result.state != PullRequestState::Open {
                            link.merge_wait = None;
                        }
                        if let Some(snapshot) = &mut link.snapshot {
                            snapshot.state = result.state;
                            snapshot.is_draft = result.is_draft;
                        }
                        if actor == Some(&thread.thread_id)
                            && result.state != PullRequestState::Open
                            && let Some(watch) = link.watch.take()
                        {
                            link.ended_watch = Some(watch);
                        }
                    }
                    if let Some(pr) = thread
                        .git_status
                        .as_mut()
                        .and_then(|status| status.pr.as_deref_mut())
                        && pr
                            .branch_link()
                            .is_some_and(|link| link.identity.key.matches(key))
                    {
                        pr.state = result.state;
                        pr.is_draft = Some(result.is_draft);
                    }
                });
            match updated {
                Ok(((), Some(thread))) => self.hub().thread_upserted(&thread),
                Ok(((), None)) => {}
                Err(error) => {
                    tracing::warn!(thread_id = %thread.thread_id, %error, "could not refresh pull request status")
                }
            }
        }
        if result.state != PullRequestState::Open {
            self.pr_watches.refresh();
        }
    }

    pub(crate) async fn github_repository(&self, thread: &ThreadId) -> Option<Repository> {
        let root = self.runtime_shared().checkout_path(thread).ok()?;
        let path = self.launcher().env().get("PATH").map(String::as_str);
        Git::new(&root, path).github_repository().await
    }

    pub(crate) async fn branch_pull_request(
        &self,
        repo: &Repository,
        branch: &str,
    ) -> Result<Option<GitStatusPullRequest>, Error> {
        let key = (
            repo.host.as_str().to_owned(),
            repo.name_with_owner(),
            branch.to_owned(),
        );
        let entry = {
            let mut cache = self.pull_requests.0.locked();
            cache.retain(|_, slot| {
                Arc::strong_count(slot) > 1
                    || slot.try_lock().map_or(true, |value| {
                        value
                            .as_ref()
                            .is_some_and(|(sampled, _)| sampled.elapsed() < LOOKUP_TTL)
                    })
            });
            cache.entry(key).or_default().clone()
        };
        let mut value = entry.lock().await;
        if let Some((sampled, status)) = value.as_ref()
            && sampled.elapsed() < LOOKUP_TTL
        {
            return status.clone();
        }
        let result = self.forge().branch_pull_request(repo, branch).await;
        *value = Some((Instant::now(), result.clone()));
        result
    }

    pub(crate) fn invalidate_branch_pull_request(&self, repo: &Repository, branch: &str) {
        self.pull_requests.0.locked().remove(&(
            repo.host.as_str().to_owned(),
            repo.name_with_owner(),
            branch.to_owned(),
        ));
    }

    pub(crate) fn link_pull_requests(
        self: &Arc<Self>,
        thread: &ThreadId,
        identities: &[PullRequestIdentity],
        source: ThreadPullRequestLinkSource,
    ) -> Result<Vec<bool>, RpcError> {
        let linked_at = timestamp(self.clock().now_ms());
        let (results, updated) = self
            .store()
            .update_pull_requests(thread, |summary| {
                identities
                    .iter()
                    .map(|identity| {
                        if summary.pull_requests.iter().any(|link| {
                            link.identity.key.matches(&identity.key)
                                && link.source != ThreadPullRequestLinkSource::StackDismissed
                        }) {
                            return true;
                        }
                        let snapshot = summary
                            .git_status
                            .as_ref()
                            .and_then(|status| status.pr.as_deref())
                            .and_then(GitStatusPullRequest::branch_link)
                            .filter(|link| link.identity.key.matches(&identity.key))
                            .and_then(|link| link.snapshot);
                        summary
                            .pull_requests
                            .retain(|link| !link.identity.key.matches(&identity.key));
                        summary.pull_requests.push(ThreadPullRequestLink {
                            identity: identity.clone(),
                            linked_at: linked_at.clone(),
                            source,
                            snapshot,
                            repository_web_url: None,
                            stack: None,
                            watch: None,
                            ended_watch: None,
                            merge_wait: None,
                        });
                        false
                    })
                    .collect::<Vec<_>>()
            })
            .map_err(RpcError::internal)?;
        if let Some(updated) = updated {
            self.hub().thread_upserted(&updated);
            self.refresh_linked_pull_requests(
                thread.clone(),
                linked_at,
                identities
                    .iter()
                    .zip(&results)
                    .filter_map(|(identity, already_linked)| {
                        (!already_linked).then_some(identity.key.clone())
                    })
                    .collect(),
            );
        }
        Ok(results)
    }

    pub(crate) fn link_created_pull_requests(self: &Arc<Self>, thread: &ThreadId, body: &ItemBody) {
        let ItemBody::ExecCommand {
            command, output, ..
        } = body
        else {
            return;
        };
        let created = created_pull_requests(command, &complete_lines(output));
        if created.is_empty() {
            return;
        }
        if let Err(error) =
            self.link_pull_requests(thread, &created, ThreadPullRequestLinkSource::Created)
        {
            tracing::warn!(thread_id = %thread, %error, "could not link a pull request a command created");
        }
    }

    async fn linked_pull(
        &self,
        key: &ThreadPullRequestKey,
        priority: crate::forge::Priority,
    ) -> Result<crate::forge::pull_requests::PullRequest, Error> {
        let repo = Repository::new(&key.host, &key.repository).ok_or(Error::Invalid)?;
        let input = ReadPullRequestInput {
            target: Default::default(),
            include: None,
            include_resolved: None,
            cursor: None,
        };
        self.forge()
            .pull_request_at(&repo, key.number, &input, priority)
            .await
    }

    fn refresh_linked_pull_requests(
        self: &Arc<Self>,
        thread: ThreadId,
        linked_at: String,
        keys: Vec<ThreadPullRequestKey>,
    ) {
        let engine = self.clone();
        tokio::spawn(async move {
            for key in keys {
                match engine
                    .linked_pull(&key, crate::forge::Priority::Interactive)
                    .await
                {
                    Ok(pull) => {
                        let updated = engine.store().update_pull_requests(&thread, |summary| {
                            if let Some(link) = summary.pull_requests.iter_mut().find(|link| {
                                link.identity.key.matches(&key)
                                    && link.linked_at == linked_at
                                    && link.source != ThreadPullRequestLinkSource::StackDismissed
                            }) {
                                link.snapshot = Some(pull.linked_snapshot());
                            }
                        });
                        match updated {
                            Ok(((), Some(thread))) => engine.hub().thread_upserted(&thread),
                            Ok(((), None)) => {}
                            Err(error) => {
                                tracing::warn!(thread_id = %thread, %error, "could not record pull request status")
                            }
                        };
                    }
                    Err(error) => {
                        tracing::debug!(thread_id = %thread, reason = %error.reason(), "could not refresh pull request status")
                    }
                }
            }
        });
    }

    pub(crate) fn unlink_pull_request(
        &self,
        thread: &ThreadId,
        key: &ThreadPullRequestKey,
    ) -> Result<bool, RpcError> {
        let (removed, updated) = self
            .store()
            .update_pull_requests(thread, |summary| {
                let Some(link) = visible_pull_requests(summary)
                    .into_iter()
                    .find(|link| link.identity.key.matches(key))
                else {
                    return false;
                };
                dismiss(summary, link);
                true
            })
            .map_err(RpcError::internal)?;
        if let Some(updated) = updated {
            self.hub().thread_upserted(&updated);
        }
        Ok(removed)
    }

    pub(crate) fn unlink_pull_requests(
        &self,
        thread: &ThreadId,
        states: &[PullRequestState],
    ) -> Result<(Vec<UnlinkedPullRequests>, u32, u32), RpcError> {
        let (result, updated) = self
            .store()
            .update_pull_requests(thread, |summary| {
                let links = visible_pull_requests(summary);
                let total = links.len() as u32;
                let mut count = 0;
                let mut groups: Vec<UnlinkedPullRequests> = Vec::new();
                for link in links {
                    let Some(snapshot) = link.snapshot.as_ref() else {
                        continue;
                    };
                    let state = snapshot.state;
                    if !states.contains(&state) {
                        continue;
                    }
                    let key = &link.identity.key;
                    if let Some(group) = groups.iter_mut().find(|group| {
                        group.state == state
                            && group.repository.host.eq_ignore_ascii_case(&key.host)
                            && group
                                .repository
                                .repository
                                .eq_ignore_ascii_case(&key.repository)
                    }) {
                        group.repository.numbers.push(key.number);
                    } else {
                        groups.push(UnlinkedPullRequests {
                            repository: PullRequestNumbersByRepository {
                                host: key.host.clone(),
                                repository: key.repository.clone(),
                                numbers: vec![key.number],
                            },
                            state,
                        });
                    }
                    count += 1;
                    dismiss(summary, link);
                }
                (groups, count, total - count)
            })
            .map_err(RpcError::internal)?;
        if let Some(updated) = updated {
            self.hub().thread_upserted(&updated);
        }
        Ok(result)
    }
}

fn complete_lines(output: &CommandOutput) -> String {
    if !output.is_truncated() {
        return format!("{}{}", output.head, output.tail);
    }
    let head = output
        .head
        .rfind('\n')
        .map_or("", |end| &output.head[..end]);
    let tail = output.tail.split_once('\n').map_or("", |(_, rest)| rest);
    format!("{head}\n{tail}")
}

fn pull_request_error(error: Error) -> RpcError {
    error.rpc("pull_request")
}

fn persist_link(
    thread: &mut ThreadSummary,
    link: ThreadPullRequestLink,
) -> &mut ThreadPullRequestLink {
    let key = link.identity.key.clone();
    let saved = thread.pull_requests.iter().position(|saved| {
        saved.source != ThreadPullRequestLinkSource::StackDismissed
            && saved.identity.key.matches(&key)
    });
    let index = saved.unwrap_or_else(|| {
        thread
            .pull_requests
            .retain(|saved| !saved.identity.key.matches(&key));
        thread.pull_requests.push(link);
        thread.pull_requests.len() - 1
    });
    &mut thread.pull_requests[index]
}

fn store_snapshot(
    thread: &mut ThreadSummary,
    key: &ThreadPullRequestKey,
    mut snapshot: ThreadPullRequestSnapshot,
) {
    let branch = thread
        .git_status
        .as_mut()
        .and_then(|status| status.pr.as_deref_mut())
        .filter(|pr| {
            pr.branch_link()
                .is_some_and(|branch| branch.identity.key.matches(key))
        });
    if let Some(pr) = branch {
        pr.state = snapshot.state;
        pr.is_draft = Some(snapshot.is_draft);
        pr.updated_at.clone_from(&snapshot.updated_at);
    }
    let link = thread
        .pull_requests
        .iter_mut()
        .find(|link| link.identity.key.matches(key));
    if let Some(link) = link {
        if let Some(old) = &link.snapshot {
            snapshot.synced_at.clone_from(&old.synced_at);
        }
        link.snapshot = Some(snapshot);
    }
}

fn dismiss(summary: &mut ThreadSummary, mut link: ThreadPullRequestLink) {
    summary
        .pull_requests
        .retain(|existing| !existing.identity.key.matches(&link.identity.key));
    link.source = ThreadPullRequestLinkSource::StackDismissed;
    link.watch = None;
    link.merge_wait = None;
    summary.pull_requests.push(link);
}

pub(crate) fn parse_link(value: &str) -> Result<PullRequestIdentity, RpcError> {
    parse_identity(value)
        .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", "url"))
}
