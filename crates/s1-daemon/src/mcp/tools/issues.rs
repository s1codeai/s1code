use s1_protocol::issue::ThreadIssueLinkSource;
use s1_protocol::issue::tools::*;
use s1_protocol::model::ThreadSummary;
use s1_protocol::task::InteractionMode;
use s1_protocol::{ProjectId, ThreadId};

use super::{Context, FailureCode, ToolError, ToolResult};
use crate::forge::Error;
use crate::forge::issues::{IssueLocation, SetStateError};
use crate::issues::{IssueError, ResolvedIssue};
use crate::mcp::error::FailureTag;

const CAPABILITIES: IssueCapabilities = IssueCapabilities {
    create: true,
    edit: true,
    comment: true,
    labels: true,
    assignees: true,
    reactions: true,
    templates: true,
    linked_pull_requests: true,
    events: true,
    search: true,
};

fn forge_failure(error: Error) -> ToolError {
    ToolError {
        tag: FailureTag::IssueOperation,
        code: FailureCode::IssueForge(error.reason()),
        message: error.to_string(),
    }
}

fn failure(error: IssueError) -> ToolError {
    match error {
        IssueError::Forge(error) | IssueError::State(SetStateError::Forge(error)) => {
            forge_failure(error)
        }
        IssueError::Store(error) => error.into(),
        IssueError::MissingTracker => {
            ToolError::new(FailureCode::ProjectNotFound, error.to_string())
        }
        IssueError::InvalidUrl
        | IssueError::MissingTarget
        | IssueError::InvalidKey
        | IssueError::State(SetStateError::UnknownState(_) | SetStateError::ClosedReason)
        | IssueError::ReadOnly
        | IssueError::NotLinked
        | IssueError::Archived => ToolError {
            tag: FailureTag::IssueOperation,
            code: FailureCode::InvalidRequest,
            message: error.to_string(),
        },
    }
}

fn writer(cx: &Context<'_>) -> ToolResult<ThreadSummary> {
    let caller = cx.live_caller()?;
    if caller.interaction_mode == InteractionMode::Plan {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "Plan mode cannot change an issue.",
        ));
    }
    Ok(caller)
}

fn link_thread(cx: &Context<'_>, requested: Option<&ThreadId>) -> ToolResult<ThreadSummary> {
    let id = cx.own_or(requested);
    let (_, target) = cx.authorize(&id, "The target thread was not found.")?;
    if target.archived {
        return Err(failure(IssueError::Archived));
    }
    Ok(target)
}

async fn resolve(
    cx: &Context<'_>,
    target: IssueTargetInput,
    fallback: &ProjectId,
) -> ToolResult<ResolvedIssue> {
    cx.engine
        .resolve_issue(target, fallback)
        .await
        .map_err(failure)
}

pub async fn list(cx: &Context<'_>, input: ListIssuesInput) -> ToolResult<ListIssuesResult> {
    let project_id = input
        .project_id
        .map_or_else(|| cx.caller().map(|caller| caller.project_id), Ok)?;
    let limit = input.limit.unwrap_or(50);
    let query = input.query.as_deref().map(str::trim);
    if !(1..=100).contains(&limit)
        || query.is_some_and(|value| value.is_empty() || value.encode_utf16().count() > 200)
    {
        return Err(ToolError::invalid(
            "Use a limit from 1 to 100 and a search query of up to 200 characters.",
        ));
    }
    let repos = cx.engine.issue_scopes(&project_id).await.map_err(failure)?;
    let mut result = ListIssuesResult::default();
    for repo in repos {
        let scope = format!(
            "{} {}",
            repo.host.as_str(),
            repo.name_with_owner().to_ascii_lowercase()
        );
        let cursor = input
            .cursors
            .as_ref()
            .and_then(|cursors| cursors.get(&scope))
            .map(String::as_str);
        if input
            .cursors
            .as_ref()
            .is_some_and(|cursors| !cursors.is_empty())
            && cursor.is_none()
        {
            continue;
        }
        let page = cx
            .engine
            .forge()
            .search_issues(
                &repo,
                input.state.unwrap_or(IssueListState::Open),
                query,
                limit,
                cursor,
            )
            .await;
        match page {
            Ok((rows, next)) => {
                for (meta, summary) in rows {
                    let found = ResolvedIssue {
                        project_id: project_id.clone(),
                        location: IssueLocation {
                            repo: repo.clone(),
                            number: meta.number,
                        },
                        url: Some(meta.url.clone()),
                        writable: true,
                    };
                    found.checked_url(&meta.url).map_err(failure)?;
                    result
                        .issues
                        .push(IssueEntry::new(found.identity(), summary));
                }
                if let Some(next) = next {
                    result.next_cursors.insert(scope, next);
                }
            }
            Err(
                error @ (Error::CliMissing | Error::CliUnauthenticated | Error::Authentication),
            ) => return Err(forge_failure(error)),
            Err(error) => {
                if let Some(cursor) = cursor {
                    result.next_cursors.insert(scope, cursor.to_owned());
                }
                result.errors.push(IssueListError {
                    project_id: project_id.clone(),
                    message: error.to_string(),
                });
            }
        }
    }
    result
        .issues
        .sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    Ok(result)
}

pub async fn read(cx: &Context<'_>, input: IssueTargetInput) -> ToolResult<ReadIssueResult> {
    let target = resolve(cx, input, &cx.caller()?.project_id).await?;
    let (url, detail) = cx
        .engine
        .forge()
        .issue_detail(&target.location)
        .await
        .map_err(forge_failure)?;
    let mut identity = target.identity();
    let url = target.checked_url(&url).map_err(failure)?;
    if identity.url.is_none() {
        identity.url = Some(url);
    }
    Ok(ReadIssueResult::new(
        identity,
        detail,
        target.writable,
        CAPABILITIES,
    ))
}

pub async fn create(
    cx: &Context<'_>,
    mut input: CreateIssueInput,
) -> ToolResult<CreateIssueResult> {
    let caller = writer(cx)?;
    let project_id = input.project_id.as_ref().unwrap_or(&caller.project_id);
    input.title = input.title.trim().to_owned();
    if input.title.is_empty()
        || input.title.encode_utf16().count() > 1024
        || input
            .body
            .as_ref()
            .is_some_and(|body| body.encode_utf16().count() > 65_536)
    {
        return Err(ToolError::invalid(
            "Pass a nonempty title of up to 1024 characters and a body of up to 65,536 characters.",
        ));
    }
    trim_names(&mut input.labels, 50, "labels")?;
    trim_names(&mut input.assignees, 25, "assignees")?;
    let repos = cx.engine.issue_scopes(project_id).await.map_err(failure)?;
    let repo = repos
        .into_iter()
        .find(|repo| {
            input
                .scope
                .as_deref()
                .is_none_or(|scope| repo.name_with_owner().eq_ignore_ascii_case(scope.trim()))
        })
        .ok_or_else(|| failure(IssueError::MissingTracker))?;
    let issue = cx
        .engine
        .forge()
        .create_issue(&repo, &input)
        .await
        .map_err(forge_failure)?;
    let target = ResolvedIssue {
        project_id: project_id.clone(),
        location: IssueLocation {
            repo,
            number: issue.number,
        },
        url: Some(issue.url.clone()),
        writable: true,
    };
    target.checked_url(&issue.url).map_err(failure)?;
    Ok(CreateIssueResult {
        identity: target.identity(),
        display_key: format!("#{}", issue.number),
    })
}

fn trim_names(values: &mut Option<Vec<String>>, limit: usize, field: &str) -> ToolResult<()> {
    if let Some(values) = values {
        if values.len() > limit || values.iter().any(|value| value.trim().is_empty()) {
            return Err(ToolError::invalid(format!(
                "Pass up to {limit} nonempty {field}."
            )));
        }
        for value in values {
            *value = value.trim().to_owned();
        }
    }
    Ok(())
}

pub async fn comment(
    cx: &Context<'_>,
    input: CommentOnIssueInput,
) -> ToolResult<IssueToolIdentity> {
    let caller = writer(cx)?;
    if input.body.is_empty() || input.body.encode_utf16().count() > 65_536 {
        return Err(ToolError::invalid(
            "Pass a nonempty comment of up to 65,536 characters.",
        ));
    }
    let target = resolve(cx, input.target, &caller.project_id).await?;
    target.require_writable().map_err(failure)?;
    cx.engine
        .forge()
        .comment_on_issue(&target.location, &input.body)
        .await
        .map_err(forge_failure)?;
    Ok(target.identity())
}

pub async fn set_state(
    cx: &Context<'_>,
    input: SetIssueStateInput,
) -> ToolResult<IssueToolIdentity> {
    let caller = writer(cx)?;
    let target = resolve(cx, input.target, &caller.project_id).await?;
    target.require_writable().map_err(failure)?;
    cx.engine
        .forge()
        .set_issue_state(&target.location, input.state.trim())
        .await
        .map_err(|error| failure(error.into()))?;
    Ok(target.identity())
}

pub async fn link(cx: &Context<'_>, input: IssueLinkInput) -> ToolResult<LinkIssueResult> {
    let thread = link_thread(cx, input.thread_id.as_ref())?;
    let project = input.target.project_id.clone().unwrap_or(thread.project_id);
    let mut target = resolve(cx, input.target, &project).await?;
    if !target.writable && target.project_id != project {
        return Err(failure(IssueError::MissingTracker));
    }
    let already_linked = cx
        .engine
        .link_issue(&thread.thread_id, &mut target, ThreadIssueLinkSource::Agent)
        .await
        .map_err(failure)?;
    Ok(LinkIssueResult {
        identity: target.identity(),
        already_linked,
    })
}

pub async fn unlink(cx: &Context<'_>, input: IssueLinkInput) -> ToolResult<UnlinkIssueResult> {
    let thread = link_thread(cx, input.thread_id.as_ref())?;
    let target = resolve(cx, input.target, &thread.project_id).await?;
    let url = cx
        .engine
        .unlink_issue(&thread.thread_id, &target.location.key())
        .map_err(failure)?;
    let was_linked = url.is_some();
    let mut identity = target.identity();
    if let Some(url) = url {
        identity.url = Some(url);
    }
    Ok(UnlinkIssueResult {
        identity,
        was_linked,
    })
}

pub fn list_thread(
    cx: &Context<'_>,
    input: IssueThreadInput,
) -> ToolResult<ListThreadIssuesResult> {
    let id = cx.own_or(input.thread_id.as_ref());
    let thread = cx.thread(&id, "The target thread was not found.")?;
    Ok(ListThreadIssuesResult {
        issues: thread.issues.into_iter().map(Into::into).collect(),
    })
}
