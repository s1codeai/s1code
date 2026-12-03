use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::DelegatedFrom;
use s1_protocol::model::ThreadSummary;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use super::Context;
use crate::mcp::args::{Name, Prompt};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::registry::Capability;
use crate::mcp::worktree;
use crate::store::NewMessage;

const DEFAULT_LIST_LIMIT: usize = 100;

static HANDOFFS: LazyLock<Mutex<HashSet<ThreadId>>> = LazyLock::new(Mutex::default);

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

pub fn status(cx: &Context<'_>, _args: StatusArgs) -> ToolResult<WorktreeStatus> {
    worktree_capability(cx)?;
    let thread = own_thread(cx)?;
    let root = project_root(cx, &thread)?;
    Ok(WorktreeStatus {
        attached: thread.worktree_path.is_some(),
        worktree_path: thread.worktree_path.clone(),
        branch: thread.branch.clone(),
        project_workspace_root: root.to_string_lossy().into_owned(),
        default_start_from_origin: true,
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

#[derive(Debug, Clone, Copy)]
pub struct ListLimit(usize);

impl<'de> Deserialize<'de> for ListLimit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            value @ 1..=200 => Ok(Self(value as usize)),
            _ => Err(D::Error::custom("expected a limit between 1 and 200")),
        }
    }
}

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
    let porcelain = worktree::git(cwd, &["worktree", "list", "--porcelain"])
        .await
        .unwrap_or_default();
    porcelain
        .split("\n\n")
        .filter_map(|record| {
            let path = record
                .lines()
                .find_map(|line| line.strip_prefix("worktree "))?;
            let branch = record
                .lines()
                .find_map(|line| line.strip_prefix("branch refs/heads/"))?;
            let prunable = record.lines().any(|line| line.starts_with("prunable"));
            (!prunable && Path::new(path) != common && Path::new(path).exists())
                .then(|| (branch.to_owned(), path.to_owned()))
        })
        .collect()
}

async fn default_branch(cwd: &Path, remotes: &[String]) -> (Option<String>, Option<String>) {
    let lookup = |remote: String| async move {
        let reference = format!("refs/remotes/{remote}/HEAD");
        worktree::git(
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
    let id = args
        .thread_id
        .clone()
        .unwrap_or_else(|| cx.scope.thread_id.clone());
    let thread = cx.thread(&id, "The thread was not found.")?;
    let project = cx
        .store()
        .project(&thread.project_id)
        .map_err(|_| ToolError::invalid("The project was not found."))?;
    let cwd = thread
        .worktree_path
        .as_ref()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from(&project.workspace_root));
    let empty = RefList {
        is_at_repository_root: None,
        refs: Vec::new(),
        is_repo: false,
        has_primary_remote: false,
        next_cursor: None,
        total_count: 0,
    };
    if !cwd.exists() || !worktree::is_repository(&cwd).await {
        return Ok(empty);
    }
    let common = worktree::common_dir(&cwd)
        .await
        .unwrap_or_else(|_| cwd.join(".git"));
    let toplevel = worktree::git(&cwd, &["rev-parse", "--show-toplevel"])
        .await
        .ok();
    let remotes = worktree::remotes(&cwd).await;
    let worktrees = branch_worktrees(&cwd, &common).await;
    let (default, default_remote) = default_branch(&cwd, &remotes).await;
    let listing = worktree::git(
        &cwd,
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
            local.push((
                date,
                VcsRef {
                    name: name.to_owned(),
                    is_remote: false,
                    remote_name: None,
                    upstream_ref: (!upstream.is_empty()).then(|| upstream.to_owned()),
                    current: false,
                    is_default: default.as_deref() == Some(name),
                    worktree_path: worktrees.get(name).cloned(),
                },
            ));
        } else if let Some(name) = refname.strip_prefix("refs/remotes/") {
            let owner = remote_name(name, &remotes);
            let branch = owner
                .as_ref()
                .and_then(|owner| name.strip_prefix(&format!("{owner}/")));
            remote.push((
                date,
                VcsRef {
                    name: name.to_owned(),
                    is_remote: true,
                    is_default: default.is_some()
                        && owner.is_some()
                        && owner == default_remote
                        && branch == default.as_deref(),
                    remote_name: owner,
                    upstream_ref: None,
                    current: false,
                    worktree_path: None,
                },
            ));
        }
    }
    for list in [&mut local, &mut remote] {
        list.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.name.cmp(&right.1.name))
        });
    }
    let current = worktree::current_branch(&cwd).await;
    let mut local: Vec<VcsRef> = local.into_iter().map(|(_, entry)| entry).collect();
    let remote: Vec<VcsRef> = remote.into_iter().map(|(_, entry)| entry).collect();
    if let Some(current) = &current
        && !local.iter().any(|entry| entry.name == *current)
        && worktree::git(
            &cwd,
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
                is_default: default.as_deref() == Some(current.as_str()),
                worktree_path: toplevel.clone(),
            },
        );
    }
    for entry in &mut local {
        entry.current = current.as_deref() == Some(entry.name.as_str());
        if let Some(root) = &toplevel {
            if entry.current {
                entry.worktree_path = Some(root.clone());
            } else if entry.worktree_path.as_ref() == Some(root) {
                entry.worktree_path = None;
            }
        }
    }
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
    let refs: Vec<VcsRef> = refs
        .into_iter()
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
        .collect();
    let total = refs.len();
    let limit = args.limit.map_or(DEFAULT_LIST_LIMIT, |limit| limit.0);
    let page: Vec<VcsRef> = refs.into_iter().skip(args.cursor).take(limit).collect();
    let end = args.cursor + page.len();
    let at_root = match (&toplevel, std::fs::canonicalize(&cwd)) {
        (Some(root), Ok(real)) => Some(real.as_path() == Path::new(root)),
        _ => None,
    };
    Ok(RefList {
        is_at_repository_root: at_root,
        refs: page,
        is_repo: true,
        has_primary_remote: !remotes.is_empty(),
        next_cursor: (end < total).then_some(end),
        total_count: total,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffArgs {
    branch: Name,
    base_ref: Option<Name>,
    start_from_origin: Option<bool>,
    run_setup_script: Option<bool>,
    continuation_prompt: Option<Prompt>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status")]
pub enum SetupScript {
    #[serde(rename = "no-script")]
    NoScript,
    #[serde(rename = "skipped")]
    Skipped,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Continuation {
    Scheduled { delivery: &'static str },
    Skipped,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffResult {
    worktree_path: String,
    branch: String,
    base_ref: String,
    started_from_origin: bool,
    setup_script: SetupScript,
    continuation: Continuation,
    note: String,
}

struct HandoffGuard(ThreadId);

impl HandoffGuard {
    fn claim(thread: &ThreadId) -> Option<Self> {
        let mut active = HANDOFFS.lock().unwrap_or_else(|e| e.into_inner());
        active.insert(thread.clone()).then(|| Self(thread.clone()))
    }
}

impl Drop for HandoffGuard {
    fn drop(&mut self) {
        HANDOFFS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

fn operation_failed(message: impl Into<String>) -> ToolError {
    ToolError::worktree(FailureCode::OperationFailed, message)
}

pub async fn handoff(cx: &Context<'_>, args: HandoffArgs) -> ToolResult<HandoffResult> {
    let caller = cx.live_caller()?;
    worktree_capability(cx)?;
    let id = caller.thread_id.clone();
    let Some(_guard) = HandoffGuard::claim(&id) else {
        return Err(ToolError::worktree(
            FailureCode::HandoffInProgress,
            format!("A worktree handoff is already in progress for thread '{id}'."),
        ));
    };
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
    if !worktree::is_repository(&root).await {
        return Err(ToolError::worktree(
            FailureCode::InvalidRequest,
            format!(
                "Project workspace '{}' is not a git repository.",
                root.display()
            ),
        ));
    }
    let branch = args.branch.into_string();
    if worktree::local_branches(&root).await.contains(&branch) {
        let mut checked_out = None;
        for path in worktree::worktree_paths(&root).await {
            if worktree::current_branch(&path).await.as_deref() == Some(branch.as_str()) {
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
        return Err(ToolError::worktree(FailureCode::InvalidRequest, message));
    }
    let base_ref = match args.base_ref {
        Some(base) => base.into_string(),
        None => worktree::current_branch(&root).await.ok_or_else(|| {
            ToolError::worktree(
                FailureCode::InvalidRequest,
                "Could not determine the current branch of the project workspace (detached HEAD?). Pass baseRef explicitly.",
            )
        })?,
    };
    let start_from_origin = args.start_from_origin.unwrap_or(true);
    let fetched = if start_from_origin {
        worktree::fetch_remote_base(&root, &base_ref).await
    } else {
        None
    };
    let (start, started_from_origin) = match &fetched {
        Some((_, tracking)) => (tracking.clone(), true),
        None => (base_ref.clone(), false),
    };
    let common = worktree::common_dir(&root)
        .await
        .unwrap_or_else(|_| root.join(".git"));
    let home = cx.engine.home();
    let worktrees = if home.as_os_str().is_empty() {
        std::env::temp_dir().join("s1code-worktrees")
    } else {
        home.join("worktrees")
    };
    let tree = worktree::Worktree {
        path: worktree::managed_path(&worktrees, &root, &common, &branch),
        branch: branch.clone(),
    };
    worktree::add(&root, &tree, &start)
        .await
        .map_err(|err| operation_failed(format!("Unable to create the worktree: {err}")))?;
    let fresh = own_thread(cx)?;
    if fresh.worktree_path.is_some() || fresh.archived {
        worktree::remove(&root, &tree).await;
        return Err(match fresh.worktree_path {
            Some(path) => ToolError::worktree(
                FailureCode::AlreadyInWorktree,
                format!("Thread '{id}' is already attached to worktree '{path}'."),
            ),
            None => ToolError::worktree(
                FailureCode::InvalidRequest,
                format!(
                    "Thread '{id}' was archived while the worktree was being created; the handoff was rolled back."
                ),
            ),
        });
    }
    let path = tree.path.to_string_lossy().into_owned();
    let updated = match cx.store().set_worktree(&id, &path, Some(&branch)) {
        Ok(updated) => updated,
        Err(err) => {
            worktree::remove(&root, &tree).await;
            return Err(operation_failed(format!(
                "Unable to re-point the thread at the worktree: {err}"
            )));
        }
    };
    cx.engine
        .hub()
        .publish_env(&s1_protocol::event::EnvEvent::ThreadUpserted {
            thread: Box::new(updated),
        });
    cx.engine.reload(&id);
    let continuation = match args.continuation_prompt {
        Some(prompt) => {
            let accepted = cx.engine.send_message(
                &id,
                &ClientMsgId::from_raw(format!("s1-handoff:{}", uuid::Uuid::new_v4())),
                NewMessage {
                    own_turn: true,
                    delegated_from: Some(DelegatedFrom {
                        parent_thread_id: id.clone(),
                        agent_id: caller.agent_id.clone(),
                    }),
                    ..NewMessage::text(prompt.as_str())
                },
            )?;
            Continuation::Scheduled {
                delivery: if accepted.queued { "queued" } else { "started" },
            }
        }
        None => Continuation::Skipped,
    };
    let full_access = thread.permission_mode == PermissionMode::FullAccess
        && thread.interaction_mode == InteractionMode::Default;
    let setup_script = if args.run_setup_script.unwrap_or(true) && full_access {
        SetupScript::NoScript
    } else {
        SetupScript::Skipped
    };
    let mut note = match continuation {
        Continuation::Scheduled { .. } => "Handoff recorded. Changing the workspace detaches this provider session, so the current turn ends shortly after this call; the queued continuation prompt then starts the next turn inside the worktree with the conversation preserved. The worktree is not removed automatically when the thread is deleted.".to_owned(),
        Continuation::Skipped => "Handoff recorded. Changing the workspace detaches this provider session, so the current turn ends shortly after this call; the conversation continues inside the worktree when the thread receives its next message. Pass continuationPrompt to resume automatically. The worktree is not removed automatically when the thread is deleted.".to_owned(),
    };
    if args.run_setup_script.unwrap_or(true) && !full_access {
        note.push_str(
            " Project setup scripts do not run for a handoff from a thread below Full access.",
        );
    }
    Ok(HandoffResult {
        worktree_path: path,
        branch,
        base_ref,
        started_from_origin,
        setup_script,
        continuation,
        note,
    })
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
        let continuation =
            serde_json::to_value(Continuation::Scheduled { delivery: "queued" }).unwrap();
        assert_eq!(
            continuation,
            serde_json::json!({ "status": "scheduled", "delivery": "queued" })
        );
        assert_eq!(
            serde_json::to_value(SetupScript::NoScript).unwrap(),
            serde_json::json!({ "status": "no-script" })
        );
    }
}
