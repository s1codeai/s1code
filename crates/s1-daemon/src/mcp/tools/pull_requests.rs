use s1_protocol::pull_request::tools::*;
use std::num::NonZeroU32;

use s1_protocol::pull_request::{
    GitStatusPullRequest, PullRequestIdentity, PullRequestMergeMethod, PullRequestStackHead,
    PullRequestState, ThreadPullRequestLinkSource, visible_pull_requests,
};
use s1_protocol::{ThreadId, model::ThreadSummary};

use super::{CallError, Context, FailureCode, ToolError, ToolResult};
use crate::forge::pull_requests::{
    MergeOptions, Repository, StackError, custom_identity, parse_identity,
};
use crate::forge::{Error, Priority};
use crate::mcp::error::{FailureTag, ensure_local};

const CHILD_REPORT: &str =
    "End your reply with: PR <full URL>, head <SHA>, checks and reviews <state>.";
const PAGE_SIZE: usize = 50;

fn failure(error: Error) -> ToolError {
    ToolError {
        tag: FailureTag::PullRequestForge,
        code: FailureCode::PullRequestForge(Some(error.reason()).into()),
        message: error.to_string(),
    }
}

fn next(thread: &ThreadSummary) -> Option<String> {
    thread
        .parent_thread_id
        .as_ref()
        .map(|_| CHILD_REPORT.to_owned())
}

fn write_thread(cx: &Context<'_>, target: &ThreadTarget) -> ToolResult<ThreadSummary> {
    ensure_local(target.environment_id.as_deref())?;
    let id = cx.own_or(target.thread_id.as_ref());
    Ok(cx.authorize(&id, "The target thread was not found.")?.1)
}

async fn target(
    cx: &Context<'_>,
    thread: &ThreadId,
    input: &PullRequestTargetInput,
) -> ToolResult<PullRequestIdentity> {
    if let Some(url) = input.url.as_deref()
        && let Some(identity) = parse_identity(url)
    {
        return Ok(identity);
    }
    let default = cx.engine.github_repository(thread).await;
    let host = input
        .host
        .as_deref()
        .or_else(|| default.as_ref().map(|repo| repo.host.as_str()))
        .unwrap_or("github.com");
    let repo = input
        .repository
        .as_deref()
        .map(|repo| Repository::new(host, repo))
        .unwrap_or(default)
        .ok_or_else(|| {
            ToolError::invalid("Pass a pull request URL or its repository and number.")
        })?;
    let number = input.number.ok_or_else(|| {
        ToolError::invalid("Pass a pull request URL or its repository and number.")
    })?;
    match input.url.as_deref() {
        Some(url) if input.repository.is_some() => {
            custom_identity(url, &repo, number).ok_or_else(|| {
                ToolError::invalid("Custom HTTP(S) URLs also need repository and number.")
            })
        }
        Some(_) => Err(ToolError::invalid(
            "Custom HTTP(S) URLs also need repository and number.",
        )),
        None => Ok(repo.identity(number)),
    }
}

pub async fn link(
    cx: &Context<'_>,
    input: PullRequestTargetInput,
) -> ToolResult<LinkPullRequestResult> {
    let thread = write_thread(cx, &input.thread)?;
    let identity = target(cx, &thread.thread_id, &input).await?;
    let results = cx.engine.link_pull_requests(
        &thread.thread_id,
        std::slice::from_ref(&identity),
        ThreadPullRequestLinkSource::Agent,
    )?;
    Ok(LinkPullRequestResult {
        identity,
        already_linked: results.first().copied().unwrap_or_default(),
        next: next(&thread),
    })
}

fn grouped(
    targets: impl Iterator<Item = PullRequestIdentity>,
) -> Vec<PullRequestNumbersByRepository> {
    let mut groups = Vec::<PullRequestNumbersByRepository>::new();
    for target in targets {
        let key = target.key;
        if let Some(group) = groups.iter_mut().find(|g| {
            g.host.eq_ignore_ascii_case(&key.host)
                && g.repository.eq_ignore_ascii_case(&key.repository)
        }) {
            group.numbers.push(key.number);
        } else {
            groups.push(PullRequestNumbersByRepository {
                host: key.host,
                repository: key.repository,
                numbers: vec![key.number],
            });
        }
    }
    groups
}

pub fn link_many(
    cx: &Context<'_>,
    input: LinkPullRequestsInput,
) -> ToolResult<LinkPullRequestsResult> {
    let thread = write_thread(cx, &input.thread)?;
    if input.urls.is_empty() {
        return Err(ToolError::invalid("Pass at least one pull request URL."));
    }
    let mut valid = Vec::<PullRequestIdentity>::new();
    let mut invalid = Vec::new();
    for url in input.urls {
        match parse_identity(&url) {
            Some(identity) if !valid.iter().any(|other| other.key.matches(&identity.key)) => {
                valid.push(identity)
            }
            Some(_) => {}
            None => invalid.push(url),
        }
    }
    let results = cx.engine.link_pull_requests(
        &thread.thread_id,
        &valid,
        ThreadPullRequestLinkSource::Agent,
    )?;
    let linked_count = valid.len() as u32;
    let (already, fresh): (Vec<_>, Vec<_>) = valid
        .into_iter()
        .zip(results)
        .partition(|(_, prior)| *prior);
    Ok(LinkPullRequestsResult {
        linked: grouped(fresh.into_iter().map(|(identity, _)| identity)),
        already_linked: grouped(already.into_iter().map(|(identity, _)| identity)),
        linked_count,
        invalid_urls: (!invalid.is_empty()).then_some(invalid),
        next: next(&thread),
    })
}

pub async fn unlink(
    cx: &Context<'_>,
    input: PullRequestTargetInput,
) -> ToolResult<UnlinkPullRequestResult> {
    let thread = write_thread(cx, &input.thread)?;
    let key = target(cx, &thread.thread_id, &input).await?.key;
    let was_linked = cx.engine.unlink_pull_request(&thread.thread_id, &key)?;
    Ok(UnlinkPullRequestResult { key, was_linked })
}

pub fn unlink_many(
    cx: &Context<'_>,
    input: UnlinkPullRequestsInput,
) -> ToolResult<UnlinkPullRequestsResult> {
    let thread = write_thread(cx, &input.thread)?;
    if input.states.is_empty() {
        return Err(ToolError::invalid("Pass at least one pull request state."));
    }
    let (unlinked, unlinked_count, remaining) = cx
        .engine
        .unlink_pull_requests(&thread.thread_id, &input.states)?;
    Ok(UnlinkPullRequestsResult {
        unlinked,
        unlinked_count,
        remaining,
    })
}

pub fn list(
    cx: &Context<'_>,
    input: ListThreadPullRequestsInput,
) -> ToolResult<ListThreadPullRequestsResult> {
    ensure_local(input.thread.environment_id.as_deref())?;
    let thread = cx.thread(
        &cx.own_or(input.thread.thread_id.as_ref()),
        "The target thread was not found.",
    )?;
    let mut entries: Vec<_> = visible_pull_requests(&thread)
        .into_iter()
        .filter(|link| {
            input.states.as_ref().is_none_or(|states| {
                states.is_empty()
                    || states.contains(&link.snapshot.as_ref().map_or(
                        s1_protocol::pull_request::PullRequestState::Open,
                        |snapshot| snapshot.state,
                    ))
            })
        })
        .map(|link| {
            let key = &link.identity.key;
            let position = format!(
                "{} {} {} {:010}",
                link.linked_at, key.host, key.repository, key.number
            );
            (position, link)
        })
        .filter(|(position, _)| input.cursor.as_ref().is_none_or(|cursor| position > cursor))
        .collect();
    entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    let next_cursor = entries
        .get(PAGE_SIZE)
        .and_then(|_| entries.get(PAGE_SIZE - 1))
        .map(|(position, _)| position.clone());
    let pull_requests = entries
        .into_iter()
        .take(PAGE_SIZE)
        .map(|(_, link)| {
            let snapshot = link.snapshot;
            ThreadPullRequestEntry {
                identity: link.identity,
                source: link.source,
                watching: link.watch.is_some(),
                state: snapshot.as_ref().map(|snapshot| snapshot.state),
                title: snapshot.as_ref().map(|snapshot| snapshot.title.clone()),
                head_branch: snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.head_branch.clone()),
                base_branch: snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.base_branch.clone()),
                is_draft: snapshot.map(|snapshot| snapshot.is_draft),
                stack: None,
            }
        })
        .collect();
    Ok(ListThreadPullRequestsResult {
        pull_requests,
        chains: Vec::new(),
        next_cursor,
    })
}

pub async fn read(
    cx: &Context<'_>,
    input: ReadPullRequestInput,
) -> ToolResult<ReadPullRequestResult> {
    ensure_local(input.target.environment_id.as_deref())?;
    let thread = cx.caller()?;
    let (repo, number) = locate(cx, &thread, &input.target).await?;
    cx.engine
        .forge()
        .read_pull_request(&repo, number, &input)
        .await
        .map_err(failure)
}

async fn locate(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    target: &ThreadPullRequestInput,
) -> ToolResult<(Repository, NonZeroU32)> {
    let default = cx
        .engine
        .github_repository(&thread.thread_id)
        .await
        .ok_or_else(|| ToolError::invalid("This thread's project has no GitHub repository."))?;
    let repo = match target
        .repository
        .as_deref()
        .filter(|_| target.number.is_some())
    {
        Some(repository) => Repository::new(default.host.as_str(), repository)
            .ok_or_else(|| ToolError::invalid("Pass a repository as owner/name."))?,
        None => default,
    };
    let branch = thread
        .git_status
        .as_ref()
        .and_then(|status| status.pr.as_deref())
        .and_then(GitStatusPullRequest::branch_link)
        .filter(|link| {
            repo.name_with_owner()
                .eq_ignore_ascii_case(&link.identity.key.repository)
                && repo.host.as_str() == link.identity.key.host
        })
        .map(|link| link.identity.key.number);
    let number = match target.number.or(branch) {
        Some(number) => Some(number),
        None => match thread.branch.as_deref() {
            Some(branch) => cx.engine.branch_pull_request(&repo, branch).await.map_err(failure)?.map(|pr| pr.number),
            None => None,
        },
    }.ok_or_else(|| ToolError::invalid("This thread's branch has no known PR. Pass number, or open one with pull_request_create."))?;
    Ok((repo, number))
}

fn mutation_caller(cx: &Context<'_>, environment: Option<&str>) -> ToolResult<ThreadSummary> {
    ensure_local(environment)?;
    let thread = cx.live_caller()?;
    if thread.interaction_mode == s1_protocol::task::InteractionMode::Plan {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "Plan mode cannot change a pull request.",
        ));
    }
    Ok(thread)
}

async fn mutation_target(
    cx: &Context<'_>,
    target: &ThreadPullRequestInput,
) -> ToolResult<(Repository, NonZeroU32)> {
    let thread = mutation_caller(cx, target.environment_id.as_deref())?;
    locate(cx, &thread, target).await
}

pub async fn create(
    cx: &Context<'_>,
    input: CreatePullRequestInput,
) -> Result<CreatePullRequestResult, CallError> {
    let thread = mutation_caller(cx, input.environment_id.as_deref())?;
    if input.private == Some(true) {
        return Err(
            ToolError::invalid("This environment has no private change-request remote.").into(),
        );
    }
    if input.title.trim().is_empty() {
        return Err(ToolError::invalid("Pass a pull request title.").into());
    }
    let pull = crate::mcp::push_approval::create(cx, &thread, &input).await?;
    let mut notes = Vec::new();
    if let Some(labels) = input
        .labels
        .as_deref()
        .filter(|labels| !labels.is_empty() && pull.created)
        && let Some(repo) = Repository::new(&pull.identity.key.host, &pull.identity.key.repository)
        && cx
            .engine
            .forge()
            .add_pull_request_labels(&repo, pull.identity.key.number, labels)
            .await
            .is_err()
    {
        notes.push("Its labels could not be added. Add them with pull_request_update, which says why if it fails.");
    }
    cx.engine
        .link_pull_requests(
            &thread.thread_id,
            std::slice::from_ref(&pull.identity),
            ThreadPullRequestLinkSource::Created,
        )
        .map_err(ToolError::from)?;
    Ok(CreatePullRequestResult {
        identity: pull.identity,
        head_branch: pull.head,
        created: pull.created,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
        next: next(&thread),
    })
}

pub async fn update(
    cx: &Context<'_>,
    input: UpdatePullRequestInput,
) -> ToolResult<PullRequestIdentity> {
    let title = input.title.as_deref();
    if title.is_some_and(|title| title.trim().is_empty()) {
        return Err(ToolError::invalid("Pass a non-empty title."));
    }
    let body = input.body.as_deref();
    let add = input.add_labels.as_deref().unwrap_or_default();
    let remove = input.remove_labels.as_deref().unwrap_or_default();
    let reviewers = input.request_reviewers.as_deref().unwrap_or_default();
    if [add, remove, reviewers]
        .into_iter()
        .any(|items| items.len() > 25 || items.iter().any(|item| item.trim().is_empty()))
    {
        return Err(ToolError::invalid(
            "Pass at most 25 non-empty entries per list.",
        ));
    }
    if title.is_none()
        && body.is_none()
        && input.state.is_none()
        && input.ready.is_none()
        && add.is_empty()
        && remove.is_empty()
        && reviewers.is_empty()
    {
        return Err(ToolError::invalid("Pass at least one pull request change."));
    }
    let (repo, number) = mutation_target(cx, &input.target).await?;
    let forge = cx.engine.forge();
    if title.is_some() || body.is_some() {
        forge
            .edit_pull_request(&repo, number, title, body, None)
            .await
            .map_err(failure)?;
    }
    if !add.is_empty() {
        forge
            .add_pull_request_labels(&repo, number, add)
            .await
            .map_err(failure)?;
    }
    for label in remove {
        forge
            .remove_pull_request_label(&repo, number, label)
            .await
            .map_err(failure)?;
    }
    if !reviewers.is_empty() {
        forge
            .request_pull_request_reviewers(&repo, number, reviewers)
            .await
            .map_err(failure)?;
    }
    let identity = repo.identity(number);
    if let Some(ready) = input.ready {
        if ready {
            let result = forge
                .mark_pull_request_ready(&repo, number)
                .await
                .map_err(failure)?;
            cx.engine
                .publish_pull_request_action(&identity.key, result, Some(&cx.scope.thread_id));
        } else {
            forge
                .draft_pull_request(&repo, number)
                .await
                .map_err(failure)?;
        }
    }
    if let Some(state) = input.state {
        forge
            .edit_pull_request(&repo, number, None, None, Some(state))
            .await
            .map_err(failure)?;
    }
    Ok(identity)
}

pub async fn merge(
    cx: &Context<'_>,
    input: MergePullRequestInput,
) -> ToolResult<MergePullRequestResult> {
    if input.auto == Some(true) {
        return Err(ToolError::invalid("Use an explicit pull request merge."));
    }
    let thread = mutation_caller(cx, input.target.environment_id.as_deref())?;
    let (repo, number) = locate(cx, &thread, &input.target).await?;
    let identity = repo.identity(number);
    let git = cx.engine.settings().git;
    let default_method = git
        .project_default_merge_method(&thread.project_id)
        .method();
    if input.stack == Some(true) {
        let method = input
            .method
            .or(default_method)
            .unwrap_or(PullRequestMergeMethod::Merge);
        let state = merge_stack(cx, &repo, number, &input, method).await?;
        return Ok(MergePullRequestResult {
            identity,
            state: Some(state),
            note: (state == PullRequestState::Open)
                .then(|| "GitHub queued the stack merge.".into()),
        });
    }
    let options = MergeOptions {
        method: input.method,
        default_method,
        remove_agent_credits: git.project_removes_agent_credits(&thread.project_id),
    };
    let _changes = cx.engine.pr_watches.changes.lock().await;
    let result = cx
        .engine
        .forge()
        .merge_pull_request(&repo, number, &input.expected_head_sha, options)
        .await
        .map_err(failure)?;
    cx.engine
        .publish_pull_request_action(&identity.key, result, Some(&cx.scope.thread_id));
    Ok(MergePullRequestResult {
        identity,
        state: Some(result.state),
        note: None,
    })
}

async fn merge_stack(
    cx: &Context<'_>,
    repo: &Repository,
    number: NonZeroU32,
    input: &MergePullRequestInput,
    method: PullRequestMergeMethod,
) -> ToolResult<PullRequestState> {
    let stack = cx
        .engine
        .forge()
        .native_stack(repo, number)
        .await
        .map_err(failure)?;
    let index = stack
        .as_ref()
        .and_then(|stack| stack.layers.iter().position(|layer| layer.number == number));
    let (Some(stack), Some(index)) = (stack, index) else {
        return Err(ToolError::invalid(
            "This pull request is outside a native stack. Merge it without stack.",
        ));
    };
    let heads = stack.layers[..=index]
        .iter()
        .filter(|layer| layer.state != PullRequestState::Merged)
        .map(|layer| {
            let head_sha = if layer.number == number {
                input.expected_head_sha.clone()
            } else {
                layer.head_sha.clone().ok_or_else(|| {
                    ToolError::invalid(format!("GitHub did not report a head for PR #{}. Refresh the stack before merging.", layer.number))
                })?
            };
            Ok(PullRequestStackHead { number: layer.number, head_sha })
        })
        .collect::<ToolResult<Vec<_>>>()?;
    cx.engine
        .merge_watched_stack(
            repo,
            number,
            stack.number,
            &heads,
            method,
            Some(&cx.scope.thread_id),
        )
        .await
        .map(|result| result.state)
        .map_err(|error| match error {
            StackError::Forge(error) => failure(error),
            other => ToolError::invalid(other.to_string()),
        })
}

pub async fn respond(
    cx: &Context<'_>,
    input: RespondToPullRequestInput,
) -> ToolResult<RespondToPullRequestResult> {
    if input.review_thread_id.is_none() && input.resolved.is_some() {
        return Err(ToolError::invalid("resolved needs reviewThreadId."));
    }
    if input.body.is_none() && input.resolved.is_none() {
        return Err(ToolError::invalid(
            "Pass body, or reviewThreadId with resolved.",
        ));
    }
    let (repo, number) = mutation_target(cx, &input.target).await?;
    let forge = cx.engine.forge();
    let thread = input.review_thread_id.as_deref();
    let subject = forge
        .pull_request_response_subject(&repo, number, thread)
        .await
        .map_err(failure)?;
    if let Some(body) = input.body.as_deref() {
        forge
            .comment_on_pull_request(&repo, &subject, thread.is_some(), body)
            .await
            .map_err(failure)?;
    }
    if let Some(resolved) = input.resolved {
        forge
            .set_pull_request_review_resolution(&repo, &subject, resolved)
            .await
            .map_err(|error| {
                let mut error = failure(error);
                if input.body.is_some() {
                    error.message = format!(
                        "The reply was posted, but setting resolved failed: {} Retry without body.",
                        error.message,
                    );
                }
                error
            })?;
    }
    Ok(RespondToPullRequestResult {
        identity: repo.identity(number),
        replied: input.body.is_some(),
        resolved: input.resolved,
    })
}

pub async fn review(
    cx: &Context<'_>,
    input: ReviewPullRequestInput,
) -> ToolResult<PullRequestIdentity> {
    if input.verdict == PullRequestReviewVerdict::Approve && input.expected_head_sha.is_none() {
        let mut error = failure(Error::Invalid);
        error.message = "Approving needs expectedHeadSha: the headSha pull_request_read reported for the commits you reviewed.".into();
        return Err(error);
    }
    let (repo, number) = mutation_target(cx, &input.target).await?;
    cx.engine
        .forge()
        .submit_pull_request_review(&repo, number, input)
        .await
        .map_err(failure)?;
    Ok(repo.identity(number))
}

pub async fn watch(
    cx: &Context<'_>,
    input: WatchPullRequestInput,
) -> ToolResult<WatchPullRequestResult> {
    let thread = write_thread(cx, &input.target.thread)?;
    if cx.store().task_for_child(&thread.thread_id)?.is_some() {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "A delegated child cannot watch a pull request. Have the parent watch it.",
        ));
    }
    let identity = target(cx, &thread.thread_id, &input.target).await?;
    let _changes = cx.engine.pr_watches.changes.lock().await;
    let current = cx.thread(&thread.thread_id, "The target thread was not found.")?;
    let active = current
        .pull_requests
        .iter()
        .any(|link| link.identity.key.matches(&identity.key) && link.watch.is_some());
    let read = if active {
        None
    } else {
        let repo =
            Repository::new(&identity.key.host, &identity.key.repository).ok_or_else(|| {
                ToolError::invalid("This pull request identifies an invalid GitHub repository.")
            })?;
        match cx
            .engine
            .forge()
            .watch_observation(&repo, identity.key.number, Priority::Interactive)
            .await
        {
            Ok(read) => Some(read),
            Err(Error::RateLimited { .. } | Error::Unreachable) => None,
            Err(error) => return Err(failure(error)),
        }
    };
    Ok(cx.engine.set_pull_request_watch(
        &thread.thread_id,
        identity,
        true,
        input.until,
        read.as_ref(),
    )?)
}

pub async fn unwatch(
    cx: &Context<'_>,
    input: PullRequestTargetInput,
) -> ToolResult<WatchPullRequestResult> {
    let thread = write_thread(cx, &input.thread)?;
    let identity = target(cx, &thread.thread_id, &input).await?;
    let _changes = cx.engine.pr_watches.changes.lock().await;
    Ok(cx
        .engine
        .set_pull_request_watch(&thread.thread_id, identity, false, None, None)?)
}

pub async fn ci_logs(cx: &Context<'_>, input: CheckLogsInput) -> ToolResult<CheckLogsResult> {
    ensure_local(input.target.target.environment_id.as_deref())?;
    let thread = cx.caller()?;
    let (repo, number) = locate(cx, &thread, &input.target.target).await?;
    let forge = cx.engine.forge();
    let checks = forge
        .selected_checks(&repo, number, input.target.check.as_deref())
        .await
        .map_err(failure)?;
    let lines = input.tail_lines.map_or(200, |lines| lines.get() as usize);
    let checks = forge
        .check_logs(&repo, checks, lines)
        .await
        .map_err(failure)?;
    Ok(CheckLogsResult {
        identity: repo.identity(number),
        checks,
    })
}

pub async fn ci_rerun(cx: &Context<'_>, input: RerunChecksInput) -> ToolResult<RerunChecksResult> {
    let (repo, number) = mutation_target(cx, &input.target).await?;
    let forge = cx.engine.forge();
    let checks = forge
        .selected_checks(&repo, number, input.check.as_deref())
        .await
        .map_err(failure)?;
    let checks = forge.rerun_checks(&repo, checks).await.map_err(failure)?;
    let identity = repo.identity(number);
    if checks.iter().any(|check| check.rerun) {
        let updated = cx
            .store()
            .update_pull_requests(&cx.scope.thread_id, |thread| {
                for link in &mut thread.pull_requests {
                    if link.identity.key.matches(&identity.key)
                        && let Some(watch) = &mut link.watch
                    {
                        watch.checks_pending = Some(true);
                        watch.passed = false;
                    }
                }
            });
        match updated {
            Ok(((), Some(thread))) => cx.engine.hub().thread_upserted(&thread),
            Ok(((), None)) => {}
            Err(error) => {
                tracing::warn!(%error, "could not reopen checks for the watched pull request")
            }
        }
        cx.engine.pr_watches.refresh();
    }
    Ok(RerunChecksResult { identity, checks })
}
