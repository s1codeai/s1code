use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::worktree::{ThreadMoveToWorktreeParams, ThreadMovedToWorktree};

use s1_protocol::model::{ProjectSummary, ThreadSummary, Timestamp};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::{ErrorCode, RpcError};

use crate::engine::Engine;
use crate::git::branch_name;
use crate::git::worktree::{self, GitError, Worktree};
use crate::store::{NewThread, StoreError};
use crate::worktrees_directory::{self, DirectoryError};

#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkspaceError {
    #[error("not a Git repository")]
    NotRepository,
    #[error("base ref does not resolve to a commit")]
    BaseRef,
    #[error("branch already exists")]
    BranchExists,
    #[error("branch conflicts with {conflicting}")]
    BranchConflict { branch: String, conflicting: String },
    #[error("path is not a registered worktree")]
    ExistingWorktree,
    #[error("invalid workspace field: {0}")]
    InvalidField(&'static str),
    #[error(transparent)]
    Create(GitError),
    #[error(transparent)]
    Directory(#[from] DirectoryError),
}

impl From<WorkspaceError> for RpcError {
    fn from(error: WorkspaceError) -> Self {
        match error {
            WorkspaceError::NotRepository => ErrorCode::NotARepository.into(),
            WorkspaceError::BaseRef => Self::new(ErrorCode::InvalidParams).with("field", "baseRef"),
            WorkspaceError::BranchExists => {
                Self::new(ErrorCode::AlreadyExists).with("kind", "branch")
            }
            WorkspaceError::BranchConflict {
                branch,
                conflicting,
            } => Self::new(ErrorCode::AlreadyExists)
                .with("kind", "branch")
                .with("branch", branch)
                .with("conflicting", conflicting),
            WorkspaceError::ExistingWorktree => {
                Self::new(ErrorCode::InvalidParams).with("field", "worktreePath")
            }
            WorkspaceError::InvalidField(field) => {
                Self::new(ErrorCode::InvalidParams).with("field", field)
            }
            WorkspaceError::Directory(error) => error.into(),
            WorkspaceError::Create(error) => {
                tracing::warn!("worktree creation failed: {error}");
                Self::new(ErrorCode::Internal).with("operation", "worktree_create")
            }
        }
    }
}

pub(crate) enum PreparedWorkspace {
    Root(Option<String>),
    Existing {
        path: PathBuf,
        branch: Option<String>,
    },
    New {
        repository: PathBuf,
        tree: Worktree,
    },
}

impl PreparedWorkspace {
    pub(crate) fn record(
        &self,
        engine: &Engine,
        new: NewThread,
        at: Timestamp,
    ) -> Result<ThreadSummary, StoreError> {
        let (path, branch) = match self {
            Self::Root(branch) => (None, branch.as_deref()),
            Self::Existing { path, branch } => (Some(path.as_path()), branch.as_deref()),
            Self::New { tree, .. } => (Some(tree.path.as_path()), Some(tree.branch.as_str())),
        };
        engine.store().create_thread_at(
            new,
            at,
            path.map(|path| path.to_string_lossy().into_owned()),
            branch.map(str::to_owned),
            matches!(self, Self::New { tree, .. } if branch_name::is_temporary(&tree.branch)),
        )
    }

    pub(crate) async fn release(self) {
        if let Self::New { repository, tree } = self {
            worktree::unlock(&repository, &tree).await;
        }
    }

    pub(crate) async fn rollback(self) {
        if let Self::New { repository, tree } = self {
            worktree::remove(&repository, &tree).await;
        }
    }
}

fn nonempty<'a>(value: &'a str, field: &'static str) -> Result<&'a str, WorkspaceError> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(WorkspaceError::InvalidField(field));
    }
    Ok(value)
}

struct WorktreeBase {
    common: PathBuf,
    start: String,
    remote: bool,
}

static HANDOFFS: LazyLock<Mutex<HashSet<ThreadId>>> = LazyLock::new(Mutex::default);

struct HandoffGuard(ThreadId);

impl HandoffGuard {
    fn claim(thread: &ThreadId) -> Option<Self> {
        let mut active = HANDOFFS.lock().unwrap_or_else(|error| error.into_inner());
        active.insert(thread.clone()).then(|| Self(thread.clone()))
    }
}

impl Drop for HandoffGuard {
    fn drop(&mut self) {
        HANDOFFS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.0);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveOrigin {
    Client,
    Agent,
}

impl Engine {
    pub(crate) fn worktree_start_from_origin(&self) -> bool {
        self.settings()
            .worktree_launch
            .start_from_origin
            .unwrap_or(true)
    }

    pub(crate) fn default_worktrees_root(&self) -> PathBuf {
        let home = self.home();
        if home.as_os_str().is_empty() {
            std::env::temp_dir().join("s1code-worktrees")
        } else {
            home.join("worktrees")
        }
    }

    pub(crate) async fn prepare_workspace(
        &self,
        project: &ProjectSummary,
        strategy: &WorkspaceStrategy,
    ) -> Result<PreparedWorkspace, WorkspaceError> {
        if project.is_scratch() {
            return Ok(PreparedWorkspace::Root(None));
        }
        let root = Path::new(&project.workspace_root);
        let branch = match strategy {
            WorkspaceStrategy::Root { branch }
            | WorkspaceStrategy::ExistingWorktree { branch, .. }
            | WorkspaceStrategy::Worktree { branch, .. } => branch.as_deref(),
        };
        let branch = branch
            .map(|branch| nonempty(branch, "branch"))
            .transpose()?;
        match strategy {
            WorkspaceStrategy::Root { .. } => Ok(PreparedWorkspace::Root(match branch {
                Some(branch) => Some(branch.to_owned()),
                None => worktree::current_branch(root).await,
            })),
            WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => {
                let _checkout = self.workspace_creation().lock().await;
                let path = nonempty(worktree_path, "worktreePath")?;
                let wanted =
                    std::fs::canonicalize(path).map_err(|_| WorkspaceError::ExistingWorktree)?;
                let registered = worktree::worktree_paths(root)
                    .await
                    .into_iter()
                    .any(|path| std::fs::canonicalize(path).is_ok_and(|path| path == wanted));
                if !registered {
                    return Err(WorkspaceError::ExistingWorktree);
                }
                let branch = match branch {
                    Some(branch) => Some(branch.to_owned()),
                    None => worktree::current_branch(&wanted).await,
                };
                Ok(PreparedWorkspace::Existing {
                    path: wanted,
                    branch,
                })
            }
            WorkspaceStrategy::Worktree {
                base_ref,
                start_from_origin,
                ..
            } => {
                let base_ref = nonempty(base_ref, "baseRef")?;
                let (tree, _) = self
                    .prepare_worktree_from_base(
                        root,
                        base_ref,
                        branch,
                        start_from_origin.unwrap_or_else(|| self.worktree_start_from_origin()),
                    )
                    .await?;
                Ok(PreparedWorkspace::New {
                    repository: root.to_owned(),
                    tree,
                })
            }
        }
    }

    pub(crate) async fn prepare_worktree_from_base(
        &self,
        root: &Path,
        base_ref: &str,
        branch: Option<&str>,
        start_from_origin: bool,
    ) -> Result<(Worktree, bool), WorkspaceError> {
        let base = Self::resolve_worktree_base(root, base_ref, start_from_origin).await?;
        let _checkout = self.workspace_creation().lock().await;
        let tree = self.add_worktree(root, &base, branch).await?;
        Ok((tree, base.remote))
    }

    async fn resolve_worktree_base(
        root: &Path,
        base_ref: &str,
        start_from_origin: bool,
    ) -> Result<WorktreeBase, WorkspaceError> {
        let common = worktree::common_dir(root)
            .await
            .map_err(|_| WorkspaceError::NotRepository)?;
        let lookup = if base_ref == "-" { "@{-1}" } else { base_ref };
        let fetched = if start_from_origin {
            worktree::fetch_remote_base(root, base_ref)
                .await
                .map(|(_, tracking)| tracking)
        } else {
            None
        };
        let started_from_origin = fetched.is_some();
        let start = match fetched {
            Some(tracking) => tracking,
            None if worktree::has_commit(root, lookup).await => lookup.to_owned(),
            None if lookup.starts_with(':') => lookup.to_owned(),
            None => return Err(WorkspaceError::BaseRef),
        };
        Ok(WorktreeBase {
            common,
            start,
            remote: started_from_origin,
        })
    }

    async fn add_worktree(
        &self,
        root: &Path,
        base: &WorktreeBase,
        branch: Option<&str>,
    ) -> Result<Worktree, WorkspaceError> {
        let existing = worktree::local_branches(root).await;
        let branch = match branch {
            Some(branch) => {
                if existing.iter().any(|name| name == branch) {
                    return Err(WorkspaceError::BranchExists);
                }
                if let Some(flattened) = branch_name::flatten_if_blocked(branch, &existing) {
                    flattened
                } else if let Some(conflicting) = existing.iter().find(|name| {
                    name.starts_with(&format!("{branch}/"))
                        || branch.starts_with(&format!("{name}/"))
                }) {
                    return Err(WorkspaceError::BranchConflict {
                        branch: branch.to_owned(),
                        conflicting: conflicting.clone(),
                    });
                } else {
                    branch.to_owned()
                }
            }
            None => {
                let branch = branch_name::temporary();
                branch_name::flatten_if_blocked(&branch, &existing).unwrap_or(branch)
            }
        };
        let directory = worktrees_directory::resolve(
            &self.settings().worktrees_directory,
            &self.default_worktrees_root(),
        )?;
        let candidate = worktree::managed_path(&directory, root, &base.common, &branch);
        let path = worktrees_directory::managed_location(&candidate, &directory)
            .ok_or(DirectoryError::Unavailable)?;
        let tree = Worktree::new(path, branch);
        worktree::add(root, &tree, &base.start)
            .await
            .map_err(WorkspaceError::Create)?;
        Ok(tree)
    }

    fn local_handoff_thread(&self, id: &ThreadId) -> Result<ThreadSummary, RpcError> {
        let thread = self.store().thread(id)?;
        if let Some(path) = &thread.worktree_path {
            return Err(RpcError::new(ErrorCode::AlreadyExists)
                .with("reason", "already_in_worktree")
                .with("path", path.clone()));
        }
        if thread.archived {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "archived"));
        }
        Ok(thread)
    }

    pub(crate) async fn move_to_worktree(
        &self,
        params: ThreadMoveToWorktreeParams,
        origin: MoveOrigin,
    ) -> Result<ThreadMovedToWorktree, RpcError> {
        let id = &params.thread_id;
        let _operation = HandoffGuard::claim(id).ok_or_else(|| {
            RpcError::new(ErrorCode::ThreadBusy).with("reason", "handoff_in_progress")
        })?;
        let thread = self.local_handoff_thread(id)?;
        let project = self.store().project(&thread.project_id)?;
        let root = Path::new(&project.workspace_root);
        let exempt = (origin == MoveOrigin::Agent).then_some(id);
        self.assert_checkout_idle(root, exempt).await?;
        let base_ref = match params.base_ref {
            Some(base) => nonempty(&base, "baseRef")?.to_owned(),
            None => worktree::current_branch(root).await.ok_or_else(|| {
                RpcError::new(ErrorCode::InvalidParams).with("reason", "detached_head")
            })?,
        };
        let branch = params
            .branch
            .as_deref()
            .map(|branch| nonempty(branch, "branch"))
            .transpose()?;
        let start_from_origin = params
            .start_from_origin
            .unwrap_or_else(|| self.worktree_start_from_origin());
        let base = Self::resolve_worktree_base(root, &base_ref, start_from_origin).await?;
        let _checkout = self.workspace_creation().lock().await;
        self.local_handoff_thread(id)?;
        self.assert_checkout_idle(root, exempt).await?;
        let tree = self.add_worktree(root, &base, branch).await?;
        let path = tree.path.to_string_lossy().into_owned();
        let applied = async {
            self.assert_checkout_idle(root, exempt).await?;
            self.store()
                .attach_local_worktree(id, &path, &tree.branch)?
                .ok_or_else(|| {
                    RpcError::new(ErrorCode::InvalidParams).with("reason", "workspace_changed")
                })
        }
        .await;
        let updated = match applied {
            Ok(updated) => updated,
            Err(error) => {
                worktree::remove(root, &tree).await;
                return Err(error);
            }
        };
        worktree::unlock(root, &tree).await;
        self.reload(id);
        self.hub().publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(updated),
        });
        let _ = crate::git::status::refresh_thread(self.runtime_shared(), id).await;
        Ok(ThreadMovedToWorktree {
            worktree_path: path,
            branch: tree.branch,
            base_ref,
            started_from_origin: base.remote,
        })
    }
}
