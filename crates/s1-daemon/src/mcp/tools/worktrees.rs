use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::model::ThreadSummary;
use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use serde::{Deserialize, Serialize};

use super::{Context, delegated_from};
use crate::git::process::{REPOSITORY_HOOKS, RepositoryHooks};
use crate::git::repo;
use crate::mcp::args::{Name, Prompt, StrictLimit, page};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::registry::Capability;
use crate::store::NewMessage;
use crate::worktree::registration;

const DEFAULT_LIST_LIMIT: usize = 100;

fn worktree_capability(cx: &Context<'_>) -> ToolResult<()> {
    if cx.scope.has(Capability::Worktree) {
        Ok(())
    } else {
        Err(ToolError::worktree(
            FailureCode::CapabilityDenied,
            "This MCP credential does not grant worktree capabilities.",
        ))
    }
}

fn own_thread(cx: &Context<'_>) -> ToolResult<ThreadSummary> {
    let id = &cx.scope.thread_id;
    cx.store().thread(id).map_err(|_| {
        ToolError::worktree(
            FailureCode::ThreadNotFound,
            format!("Thread '{id}' was not found."),
        )
    })
}

fn project_root(cx: &Context<'_>, thread: &ThreadSummary) -> ToolResult<PathBuf> {
    cx.store()
        .project(&thread.project_id)
        .map(|project| PathBuf::from(project.workspace_root))
        .map_err(|_| {
            ToolError::worktree(
                FailureCode::ProjectNotFound,
                format!(
                    "Project '{}' was not found for thread '{}'.",
                    thread.project_id, thread.thread_id
                ),
            )
        })
}

#[derive(Debug, Default, Deserialize)]
pub struct StatusArgs {}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeStatus {
    attached: bool,
    worktree_path: Option<String>,
    branch: Option<String>,
    project_workspace_root: String,
    default_start_from_origin: bool,
}

pub async fn status(cx: &Context<'_>, _args: StatusArgs) -> ToolResult<WorktreeStatus> {
    worktree_capability(cx)?;
    let thread = own_thread(cx)?;
    let root = project_root(cx, &thread)?;
    let checked_out = match thread.worktree_path.as_deref() {
        Some(path) => {
            cx.engine
                .checked_out_branch(std::path::Path::new(path), thread.branch.as_deref())
                .await
        }
        None => None,
    };
    Ok(WorktreeStatus {
        attached: thread.worktree_path.is_some(),
        worktree_path: thread.worktree_path.clone(),
        branch: checked_out.or_else(|| thread.branch.clone()),
        project_workspace_root: root.to_string_lossy().into_owned(),
        default_start_from_origin: cx.engine.worktree_start_from_origin(),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    #[default]
    All,
    Local,
    Remote,
}

pub type ListLimit = StrictLimit<200>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    query: Option<crate::mcp::args::Text<256>>,
    #[serde(default)]
    cursor: usize,
    limit: Option<ListLimit>,
    #[serde(default)]
    ref_kind: RefKind,
    #[serde(default)]
    include_matching_remote_refs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VcsRef {
    name: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_remote: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    upstream_ref: Option<String>,
    current: bool,
    is_default: bool,
    worktree_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefList {
    #[serde(skip_serializing_if = "Option::is_none")]
    is_at_repository_root: Option<bool>,
    refs: Vec<VcsRef>,
    is_repo: bool,
    has_primary_remote: bool,
    next_cursor: Option<usize>,
    total_count: usize,
}

async fn branch_worktrees(cwd: &Path, common: &Path) -> HashMap<String, String> {
    registration::registered(cwd)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| {
            let branch = entry.branch.as_deref()?.strip_prefix("refs/heads/")?;
            (!entry.prunable && entry.path != common && entry.path.exists())
                .then(|| (branch.to_owned(), entry.path.to_string_lossy().into_owned()))
        })
        .collect()
}

async fn default_branch(cwd: &Path, remotes: &[String]) -> (Option<String>, Option<String>) {
    let lookup = |remote: String| async move {
        let reference = format!("refs/remotes/{remote}/HEAD");
        repo::git(
            cwd,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--symbolic-full-name",
                &reference,
            ],
        )
        .await
        .ok()
        .and_then(|full| {
            full.strip_prefix(&format!("refs/remotes/{remote}/"))
                .map(str::to_owned)
        })
        .filter(|branch| !branch.is_empty() && branch != "HEAD")
        .map(|branch| (Some(branch), Some(remote)))
    };
    if let Some(found) = lookup("origin".to_owned()).await {
        return found;
    }
    if !remotes.is_empty()
        && !remotes.iter().any(|remote| remote == "origin")
        && let Some(found) = lookup(remotes[0].clone()).await
    {
        return found;
    }
    (None, None)
}

fn remote_name(name: &str, remotes: &[String]) -> Option<String> {
    let mut sorted: Vec<&String> = remotes.iter().collect();
    sorted.sort_by_key(|remote| std::cmp::Reverse(remote.len()));
    sorted
        .into_iter()
        .find(|remote| name.starts_with(&format!("{remote}/")))
        .cloned()
}

pub async fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<RefList> {
    ensure_local(args.environment_id.as_deref())?;
    if !cx.scope.has(Capability::Worktree) {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "This credential cannot inspect worktrees.",
        ));
    }
    let id = cx.own_or(args.thread_id.as_ref());
    let thread = cx.thread(&id, "The thread was not found.")?;
    let cwd = listing_cwd(cx, &thread)?;
    if !cwd.exists() || !repo::is_repository(&cwd).await {
        return Ok(RefList {
            is_at_repository_root: None,
            refs: Vec::new(),
            is_repo: false,
            has_primary_remote: false,
            next_cursor: None,
            total_count: 0,
        });
    }
    let repo = Repository::read(&cwd).await;
    let (local, remote) = branch_refs(&cwd, &repo).await;
    let local = mark_current(&cwd, &repo, local).await;
    let refs = visible_refs(&args, local, remote);
    let total = refs.len();
    let limit = ListLimit::or(args.limit, DEFAULT_LIST_LIMIT);
    let (page, next_cursor) = page(refs, args.cursor, limit);
    let at_root = match (&repo.toplevel, canonicalize(&cwd)) {
        (Some(root), Ok(real)) => Some(real.as_path() == Path::new(root)),
        _ => None,
    };
    Ok(RefList {
        is_at_repository_root: at_root,
        refs: page,
        is_repo: true,
        has_primary_remote: !repo.remotes.is_empty(),
        next_cursor,
        total_count: total,
    })
}

fn listing_cwd(cx: &Context<'_>, thread: &ThreadSummary) -> ToolResult<PathBuf> {
    let project = cx
        .store()
        .project(&thread.project_id)
        .map_err(|_| ToolError::invalid("The project was not found."))?;
    Ok(thread
        .worktree_path
        .as_ref()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from(&project.workspace_root)))
}

struct Repository {
    toplevel: Option<String>,
    remotes: Vec<String>,
    worktrees: HashMap<String, String>,
    default: Option<String>,
    default_remote: Option<String>,
}

impl Repository {
    async fn read(cwd: &Path) -> Self {
        let common = repo::common_dir(cwd)
            .await
            .unwrap_or_else(|_| cwd.join(".git"));
        let toplevel = repo::toplevel(cwd)
            .await
            .map(|path| path.to_string_lossy().into_owned());
        let remotes = repo::remotes(cwd).await;
        let worktrees = branch_worktrees(cwd, &common).await;
        let (default, default_remote) = default_branch(cwd, &remotes).await;
        Self {
            toplevel,
            remotes,
            worktrees,
            default,
            default_remote,
        }
    }

    fn local_ref(&self, name: &str, upstream: &str) -> VcsRef {
        VcsRef {
            name: name.to_owned(),
            is_remote: false,
            remote_name: None,
            upstream_ref: (!upstream.is_empty()).then(|| upstream.to_owned()),
            current: false,
            is_default: self.default.as_deref() == Some(name),
            worktree_path: self.worktrees.get(name).cloned(),
        }
    }

    fn remote_ref(&self, name: &str) -> VcsRef {
        let owner = remote_name(name, &self.remotes);
        let branch = owner
            .as_ref()
            .and_then(|owner| name.strip_prefix(&format!("{owner}/")));
        VcsRef {
            name: name.to_owned(),
            is_remote: true,
            is_default: self.default.is_some()
                && owner.is_some()
                && owner == self.default_remote
                && branch == self.default.as_deref(),
            remote_name: owner,
            upstream_ref: None,
            current: false,
            worktree_path: None,
        }
    }
}

async fn branch_refs(cwd: &Path, repo: &Repository) -> (Vec<VcsRef>, Vec<VcsRef>) {
    let listing = repo::git(
        cwd,
        &[
            "for-each-ref",
            "--format=%(refname)%09%(committerdate:unix)%09%(symref)%09%(upstream)",
            "refs/heads",
            "refs/remotes",
        ],
    )
    .await
    .unwrap_or_default();
    let mut local: Vec<(i64, VcsRef)> = Vec::new();
    let mut remote: Vec<(i64, VcsRef)> = Vec::new();
    for line in listing.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [refname, date, symref, upstream] = fields[..] else {
            continue;
        };
        if !symref.is_empty() {
            continue;
        }
        let date: i64 = date.parse().unwrap_or(0);
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            local.push((date, repo.local_ref(name, upstream)));
        } else if let Some(name) = refname.strip_prefix("refs/remotes/") {
            remote.push((date, repo.remote_ref(name)));
        }
    }
    (newest_first(local), newest_first(remote))
}

fn newest_first(mut refs: Vec<(i64, VcsRef)>) -> Vec<VcsRef> {
    refs.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.name.cmp(&right.1.name))
    });
    refs.into_iter().map(|(_, entry)| entry).collect()
}

async fn mark_current(cwd: &Path, repo: &Repository, mut local: Vec<VcsRef>) -> Vec<VcsRef> {
    let current = repo::current_branch(cwd).await;
    if let Some(current) = &current
        && !local.iter().any(|entry| entry.name == *current)
        && repo::git(
            cwd,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{current}"),
            ],
        )
        .await
        .is_ok()
    {
        local.insert(
            0,
            VcsRef {
                name: current.clone(),
                is_remote: false,
                remote_name: None,
                upstream_ref: None,
                current: true,
                is_default: repo.default.as_deref() == Some(current.as_str()),
                worktree_path: repo.toplevel.clone(),
            },
        );
    }
    for entry in &mut local {
        entry.current = current.as_deref() == Some(entry.name.as_str());
        if let Some(root) = &repo.toplevel {
            if entry.current {
                entry.worktree_path = Some(root.clone());
            } else if entry.worktree_path.as_ref() == Some(root) {
                entry.worktree_path = None;
            }
        }
    }
    local
}

fn visible_refs(args: &ListArgs, local: Vec<VcsRef>, remote: Vec<VcsRef>) -> Vec<VcsRef> {
    let local_names: HashSet<String> = local.iter().map(|entry| entry.name.clone()).collect();
    let remote: Vec<VcsRef> = remote
        .into_iter()
        .filter(|entry| {
            args.include_matching_remote_refs
                || args.ref_kind == RefKind::Remote
                || !local_names.contains(&entry.name)
        })
        .filter(|entry| {
            args.include_matching_remote_refs
                || entry.remote_name.as_deref() != Some("origin")
                || !entry
                    .name
                    .split_once('/')
                    .is_some_and(|(_, branch)| local_names.contains(branch))
        })
        .collect();
    let mut refs: Vec<VcsRef> = local.into_iter().chain(remote).collect();
    refs.sort_by_key(|entry| (!entry.current, !entry.is_default));
    let query = args.query.as_deref().map(str::to_lowercase);
    refs.into_iter()
        .filter(|entry| match args.ref_kind {
            RefKind::All => true,
            RefKind::Local => !entry.is_remote,
            RefKind::Remote => entry.is_remote,
        })
        .filter(|entry| {
            query
                .as_ref()
                .is_none_or(|query| entry.name.to_lowercase().contains(query))
        })
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffArgs {
    branch: Name,
    base_ref: Option<Name>,
    start_from_origin: Option<bool>,
    continuation_prompt: Option<Prompt>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffRetention {
    DeleteWithThread,
    KeepAfterThreadDeletion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Queued,
    Started,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Continuation {
    Scheduled { delivery: Delivery },
    Failed { code: s1_protocol::ErrorCode },
    Skipped,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffResult {
    worktree_path: String,
    branch: String,
    base_ref: String,
    started_from_origin: bool,
    retention: HandoffRetention,
    continuation: Continuation,
    note: String,
}

fn operation_failed(message: impl Into<String>) -> ToolError {
    ToolError::worktree(FailureCode::OperationFailed, message)
}

pub async fn handoff(cx: &Context<'_>, args: HandoffArgs) -> ToolResult<HandoffResult> {
    let caller = cx.live_caller()?;
    worktree_capability(cx)?;
    let id = caller.thread_id.clone();
    let root = handoff_root(cx, &id).await?;
    let branch = args.branch.into_string();
    refuse_existing_branch(&root, &branch).await?;
    let base_ref = match args.base_ref {
        Some(base) => base.into_string(),
        None => repo::current_branch(&root).await.ok_or_else(|| {
            ToolError::worktree(
                FailureCode::InvalidRequest,
                "Could not determine the current branch of the project workspace (detached HEAD?). Pass baseRef explicitly.",
            )
        })?,
    };
    let start_from_origin = args
        .start_from_origin
        .unwrap_or_else(|| cx.engine.worktree_start_from_origin());
    let hooks = if caller.permission_mode == PermissionMode::FullAccess {
        RepositoryHooks::All
    } else {
        RepositoryHooks::None
    };
    let moved = REPOSITORY_HOOKS
        .scope(
            hooks,
            cx.engine.move_to_worktree(
                s1_protocol::worktree::ThreadMoveToWorktreeParams {
                    thread_id: id.clone(),
                    branch: Some(branch),
                    base_ref: Some(base_ref),
                    start_from_origin: Some(start_from_origin),
                },
                crate::worktree::MoveOrigin::Agent,
            ),
        )
        .await
        .map_err(|error| operation_failed(format!("Unable to create the worktree: {error}")))?;
    let continuation = match args.continuation_prompt {
        Some(prompt) => continue_in_worktree(cx, &caller, &prompt),
        None => Continuation::Skipped,
    };
    let (retention, retention_note) = retention(cx);
    let note = format!(
        "Handoff saved. {} {retention_note}",
        continuation_note(&continuation)
    );
    Ok(HandoffResult {
        worktree_path: moved.worktree_path,
        branch: moved.branch,
        base_ref: moved.base_ref,
        started_from_origin: moved.started_from_origin,
        retention,
        continuation,
        note,
    })
}

async fn handoff_root(cx: &Context<'_>, id: &ThreadId) -> ToolResult<PathBuf> {
    let thread = own_thread(cx)?;
    if let Some(path) = &thread.worktree_path {
        return Err(ToolError::worktree(
            FailureCode::AlreadyInWorktree,
            format!("Thread '{id}' is already attached to worktree '{path}'."),
        ));
    }
    if thread.archived {
        return Err(ToolError::worktree(
            FailureCode::InvalidRequest,
            format!("Thread '{id}' is archived and cannot be handed off to a worktree."),
        ));
    }
    let root = project_root(cx, &thread)?;
    if !repo::is_repository(&root).await {
        return Err(ToolError::worktree(
            FailureCode::InvalidRequest,
            format!(
                "Project workspace '{}' is not a git repository.",
                root.display()
            ),
        ));
    }
    Ok(root)
}

async fn refuse_existing_branch(root: &Path, branch: &str) -> ToolResult<()> {
    if !repo::local_branches(root)
        .await
        .iter()
        .any(|name| name == branch)
    {
        return Ok(());
    }
    let mut checked_out = None;
    for path in registration::worktree_paths(root).await {
        if repo::current_branch(&path).await.as_deref() == Some(branch) {
            checked_out = Some(path);
            break;
        }
    }
    let message = match checked_out {
        Some(path) => format!(
            "Branch '{branch}' already exists and is checked out at '{}'. Choose a different branch name, or delete the existing branch and its worktree first.",
            path.display()
        ),
        None => format!(
            "Branch '{branch}' already exists. Choose a different branch name, or delete the existing branch first."
        ),
    };
    Err(ToolError::worktree(FailureCode::InvalidRequest, message))
}

fn continue_in_worktree(cx: &Context<'_>, caller: &ThreadSummary, prompt: &str) -> Continuation {
    let id = &caller.thread_id;
    let accepted = cx.engine.send_message(
        id,
        &ClientMsgId::from_raw(format!("s1-handoff:{id}")),
        NewMessage {
            own_turn: true,
            delegated_from: Some(delegated_from(caller)),
            ..NewMessage::text(prompt)
        },
    );
    match accepted {
        Ok(accepted) => Continuation::Scheduled {
            delivery: if accepted.queued {
                Delivery::Queued
            } else {
                Delivery::Started
            },
        },
        Err(error) => Continuation::Failed { code: error.code },
    }
}

fn retention(cx: &Context<'_>) -> (HandoffRetention, &'static str) {
    if cx.engine.settings().worktree_cleanup.worktree_on_delete {
        (
            HandoffRetention::DeleteWithThread,
            "Delete-with-thread is enabled. Cleanup may remove this worktree when the last thread is deleted and the safety checks pass.",
        )
    } else {
        (
            HandoffRetention::KeepAfterThreadDeletion,
            "Delete-with-thread is off. Deleting the thread keeps its worktree unless removal is confirmed separately. Other enabled cleanup rules still apply.",
        )
    }
}

fn continuation_note(continuation: &Continuation) -> &'static str {
    match continuation {
        Continuation::Scheduled {
            delivery: Delivery::Queued,
        } => {
            "The continuation is queued. It can start in the new worktree after the current turn settles."
        }
        Continuation::Scheduled {
            delivery: Delivery::Started,
        } => "The continuation was accepted in the new worktree.",
        Continuation::Failed { .. } => {
            "The handoff was saved, but the continuation could not be queued. Send the next message to continue in the new worktree."
        }
        Continuation::Skipped => "The next message continues the conversation in the new worktree.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_names_match_the_longest_prefix() {
        let remotes = vec!["origin".to_owned(), "origin/fork".to_owned()];
        assert_eq!(
            remote_name("origin/fork/main", &remotes).as_deref(),
            Some("origin/fork")
        );
        assert_eq!(
            remote_name("origin/main", &remotes).as_deref(),
            Some("origin")
        );
        assert_eq!(remote_name("upstream/main", &remotes), None);
    }

    #[test]
    fn handoff_results_serialize_like_t3() {
        let continuation = serde_json::to_value(Continuation::Scheduled {
            delivery: Delivery::Queued,
        })
        .unwrap();
        assert_eq!(
            continuation,
            serde_json::json!({ "status": "scheduled", "delivery": "queued" })
        );
        assert_eq!(
            serde_json::to_value(Delivery::Started).unwrap(),
            serde_json::json!("started")
        );
        assert_eq!(
            serde_json::to_value(HandoffRetention::DeleteWithThread).unwrap(),
            serde_json::json!("delete_with_thread")
        );
    }
}
