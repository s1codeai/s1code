use std::path::{Path, PathBuf};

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
        let _checkout = self.workspace_creation().lock().await;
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
        let candidate = worktree::managed_path(&directory, root, &common, &branch);
        let path = worktrees_directory::managed_location(&candidate, &directory)
            .ok_or(DirectoryError::Unavailable)?;
        let tree = Worktree::new(path, branch);
        worktree::add(root, &tree, &start)
            .await
            .map_err(WorkspaceError::Create)?;
        Ok((tree, started_from_origin))
    }
}
