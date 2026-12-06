mod provision;
use std::path::{Path, PathBuf};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::worktree::{
    ExactWorktreeBase, ThreadMoveToWorktreeParams, ThreadMovedToWorktree, WorktreeBaseRef,
};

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
    #[error("{0:?}")]
    Setup(#[from] RpcError),
    #[error("not a Git repository")]
    NotRepository,
    #[error("base ref does not resolve to a commit")]
    BaseRef,
    #[error("repository does not have an initial commit")]
    NoCommits,
    #[error(transparent)]
    Fetch(GitError),
    #[error("cannot determine which remote to fetch")]
    FetchRemote,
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
    Store(#[from] StoreError),
    #[error(transparent)]
    Directory(#[from] DirectoryError),
}

impl From<WorkspaceError> for RpcError {
    fn from(error: WorkspaceError) -> Self {
        match error {
            WorkspaceError::Setup(error) => error,
            WorkspaceError::NotRepository => ErrorCode::NotARepository.into(),
            WorkspaceError::BaseRef => Self::new(ErrorCode::InvalidParams).with("field", "baseRef"),
            WorkspaceError::NoCommits => ErrorCode::WorktreeNoCommits.into(),
            WorkspaceError::FetchRemote => {
                Self::new(ErrorCode::WorktreeFetchFailed).with("reason", "remote_unknown")
            }
            WorkspaceError::Fetch(error) => {
                Self::new(ErrorCode::WorktreeFetchFailed).with("detail", error.to_string())
            }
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
            WorkspaceError::Store(error) => error.into(),
            WorkspaceError::Create(error) => {
                tracing::warn!("worktree creation failed: {error}");
                Self::new(ErrorCode::WorktreeCreateFailed).with("detail", error.to_string())
            }
        }
    }
}

pub(crate) enum PreparedWorkspace {
    Root(Option<String>),
    Existing {
        path: PathBuf,
        branch: Option<String>,
        _reservation: Option<tokio::sync::OwnedMutexGuard<()>>,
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
            Self::Existing { path, branch, .. } => (Some(path.as_path()), branch.as_deref()),
            Self::New { tree, .. } => (Some(tree.path.as_path()), Some(tree.branch.as_str())),
        };
        engine.store().create_thread_at(
            new,
            at,
            path.map(|path| path.to_string_lossy().into_owned()),
            branch.map(str::to_owned),
            matches!(self, Self::New { tree, .. } if branch_name::is_temporary(&tree.branch)),
            None,
        )
    }

    pub(crate) async fn release(self, engine: &Engine) {
        if let Self::New { repository, tree } = self {
            engine.release_worktree_claim(&repository, &tree).await;
        }
    }

    pub(crate) async fn rollback(self, engine: &Engine) {
        if let Self::New { repository, tree } = self {
            let _repo = match worktree::common_dir(&repository).await {
                Ok(common) => Some(engine.checkout_lock(&common).lock_owned().await),
                Err(_) => None,
            };
            engine.rollback_worktree_claim(&repository, &tree).await;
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
    oid: String,
    tracking: Option<String>,
    remote: bool,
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
                let path = nonempty(worktree_path, "worktreePath")?;
                let wanted =
                    std::fs::canonicalize(path).map_err(|_| WorkspaceError::ExistingWorktree)?;
                let reservation = self.checkout_lock(&wanted).lock_owned().await;
                if self
                    .store()
                    .worktree_claims()?
                    .iter()
                    .any(|claim| claim.tree.path == wanted)
                {
                    return Err(WorkspaceError::ExistingWorktree);
                }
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
                    _reservation: Some(reservation),
                })
            }
            WorkspaceStrategy::Worktree {
                base_ref,
                start_from_origin,
                ..
            } => {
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
        base_ref: &WorktreeBaseRef,
        branch: Option<&str>,
        start_from_origin: bool,
    ) -> Result<(Worktree, bool), WorkspaceError> {
        let base = Self::resolve_worktree_base(root, base_ref, start_from_origin).await?;
        let tree = self.add_worktree(root, &base, branch, None).await?;
        Ok((tree, base.remote))
    }

    async fn resolve_worktree_base(
        root: &Path,
        base_ref: &WorktreeBaseRef,
        start_from_origin: bool,
    ) -> Result<WorktreeBase, WorkspaceError> {
        let common = worktree::common_dir(root)
            .await
            .map_err(|_| WorkspaceError::NotRepository)?;
        let lookup = match base_ref {
            WorktreeBaseRef::Exact(exact) => {
                let reference = exact.ref_name();
                let prefix = match exact {
                    ExactWorktreeBase::Local { .. } => "refs/heads/",
                    ExactWorktreeBase::Remote { .. } => "refs/remotes/",
                };
                if !reference.starts_with(prefix)
                    || worktree::git(root, &["check-ref-format", reference])
                        .await
                        .is_err()
                {
                    return Err(WorkspaceError::InvalidField("baseRef"));
                }
                reference
            }
            WorktreeBaseRef::Legacy(name) => match nonempty(name, "baseRef")? {
                "-" => "@{-1}",
                name => name,
            },
        };
        if start_from_origin {
            if let Some((remote, branch)) = worktree::remote_base(root, lookup).await {
                let (oid, tracking) = worktree::fetch_remote_base(root, &remote, &branch)
                    .await
                    .map_err(WorkspaceError::Fetch)?;
                return Ok(WorktreeBase {
                    common,
                    oid,
                    tracking: Some(tracking),
                    remote: true,
                });
            }
            if !worktree::remotes(root).await.is_empty() {
                return Err(WorkspaceError::FetchRemote);
            }
        }
        let oid = match worktree::resolve_commit(root, lookup).await {
            Ok(oid) => oid,
            Err(_)
                if worktree::local_branches(root).await.is_empty()
                    && !worktree::has_commit(root, "HEAD").await =>
            {
                return Err(WorkspaceError::NoCommits);
            }
            Err(_) => return Err(WorkspaceError::BaseRef),
        };
        Ok(WorktreeBase {
            common,
            oid,
            tracking: None,
            remote: false,
        })
    }

    async fn add_worktree(
        &self,
        root: &Path,
        base: &WorktreeBase,
        branch: Option<&str>,
        setup: Option<&ThreadId>,
    ) -> Result<Worktree, WorkspaceError> {
        let _repo = self.checkout_lock(&base.common).lock_owned().await;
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
        self.store()
            .claim_setup_checkout(setup, root, &tree, &base.oid, &base.oid)?;
        if let Some(id) = setup {
            self.publish_setup(id)?;
            worktree::create_claimed_branch(root, &tree, &base.oid)
                .await
                .map_err(WorkspaceError::Create)?;
            worktree::checkout_branch(root, &tree, base.tracking.as_deref())
                .await
                .map_err(WorkspaceError::Create)?;
            return Ok(tree);
        }
        if let Err(error) = worktree::add(root, &tree, &base.oid, base.tracking.as_deref()).await {
            self.rollback_worktree_claim(root, &tree).await;
            return Err(WorkspaceError::Create(error));
        }
        Ok(tree)
    }

    fn local_handoff_thread(&self, id: &ThreadId) -> Result<ThreadSummary, RpcError> {
        let thread = self.store().thread(id)?;
        if thread.worktree_setup.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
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
        let base = Self::resolve_worktree_base(
            root,
            &WorktreeBaseRef::from(base_ref.as_str()),
            start_from_origin,
        )
        .await?;
        let (_, reservation) = self.reserve_thread(id).await?;
        self.local_handoff_thread(id)?;
        self.assert_checkout_idle(root, exempt).await?;
        let tree = self.add_worktree(root, &base, branch, None).await?;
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
                let _repo = self.checkout_lock(&base.common).lock_owned().await;
                self.rollback_worktree_claim(root, &tree).await;
                return Err(error);
            }
        };
        self.release_worktree_claim(root, &tree).await;
        drop(reservation);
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

impl Engine {
    fn finish_worktree_claim(&self, tree: &Worktree) {
        if let Err(error) = self.store().finish_worktree_claim(tree) {
            tracing::warn!(%error, path = %tree.path.display(), "failed to clear the worktree creation record");
        }
    }

    pub(crate) async fn release_worktree_claim(&self, repository: &Path, tree: &Worktree) -> bool {
        if worktree::mark_provision(repository, tree).await {
            if let Err(error) = self.store().record_worktree_provision(tree) {
                tracing::warn!(%error, path = %tree.path.display(), "failed to persist worktree ownership");
                return false;
            }
            if !worktree::unlock(repository, tree).await {
                return false;
            }
        } else {
            let completed = self
                .store()
                .worktree_provision(&tree.path)
                .ok()
                .flatten()
                .is_some_and(|record| record.identity == tree.lock_reason);
            let admin = if let Ok(common) = worktree::common_dir(repository).await {
                worktree::admin_directory(&tree.path, &common)
            } else {
                None
            };
            if !completed || !admin.is_some_and(|admin| {
                worktree::has_provision(&admin, &tree.lock_reason)
                    && matches!(std::fs::symlink_metadata(admin.join("locked")), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
            }) {
                return false;
            }
        }
        self.finish_worktree_claim(tree);
        true
    }

    async fn rollback_worktree_claim(&self, repository: &Path, tree: &Worktree) {
        let oid = self.store().worktree_claims().ok().and_then(|claims| {
            claims
                .into_iter()
                .find(|claim| claim.tree == *tree)?
                .branch_oid
        });
        let cleaned = if let Some(oid) = oid {
            crate::worktree_cleanup::inspect_repositories(&tree.path)
                .await
                .is_none()
                && worktree::rollback(repository, tree, &oid).await
        } else {
            false
        };
        if cleaned {
            self.finish_worktree_claim(tree);
        } else if let Err(error) = self.store().mark_worktree_claim_interrupted(tree, true) {
            tracing::warn!(%error, path = %tree.path.display(), "failed to mark the interrupted worktree");
        }
    }

    pub async fn recover_worktree_claims(&self) -> Result<(), RpcError> {
        self.recover_setups().await?;
        let threads = self.store().threads()?;
        let roots = self.managed_worktree_roots();
        for claim in self.store().worktree_claims()? {
            let tree = &claim.tree;
            let associated = threads.iter().any(|thread| {
                (!thread.worktree_removed
                    || thread.worktree_recovery
                        == Some(s1_protocol::worktree::WorktreeRecovery::Restoring))
                    && thread
                        .worktree_path
                        .as_deref()
                        .is_some_and(|path| Path::new(path) == tree.path)
            });
            if threads.iter().any(|t| {
                t.worktree_setup.is_some() && t.worktree_path.as_deref() == tree.path.to_str()
            }) {
                continue;
            }
            if associated
                && tree.path.join(".git").is_file()
                && worktree::current_branch(&tree.path).await.is_some()
            {
                if roots.iter().any(|root| {
                    worktrees_directory::managed_location(&tree.path, root).as_ref()
                        == Some(&tree.path)
                }) && !self.release_worktree_claim(&claim.repository, tree).await
                {
                    self.store()
                        .mark_worktree_claim_interrupted(tree, claim.rollback_failed)?;
                }
            } else {
                self.store()
                    .mark_worktree_claim_interrupted(tree, claim.rollback_failed)?;
                if associated {
                    let path = tree.path.to_string_lossy().into_owned();
                    for thread in self.store().set_worktree_recovery(
                        &path,
                        Some(s1_protocol::worktree::WorktreeRecovery::Failed),
                    )? {
                        self.hub().publish_env(&EnvEvent::ThreadUpserted {
                            thread: Box::new(thread),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use s1_protocol::model::now_ms;
    use s1_provider::{AgentRegistry, Env};

    use super::*;
    use crate::engine::DaemonPaths;
    use crate::launcher::Launcher;
    use crate::store::Store;

    #[tokio::test]
    async fn recovery_unlocks_only_the_recorded_checkout_when_its_thread_was_saved() {
        let directory = tempfile::tempdir().unwrap();
        let repo = worktree::tests::repository(directory.path()).await;
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
        let engine = Engine::new(store.clone(), launcher, "test");
        engine.set_paths(DaemonPaths {
            home: directory.path().join("daemon"),
            ..Default::default()
        });
        let project = store
            .create_project(repo.to_str().unwrap(), "test", None, now_ms())
            .unwrap();
        let prepared = engine
            .prepare_workspace(
                &project,
                &WorkspaceStrategy::Worktree {
                    base_ref: "main".into(),
                    branch: Some("recovery/recorded".into()),
                    start_from_origin: Some(false),
                },
            )
            .await
            .unwrap();
        let thread = prepared
            .record(
                &engine,
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "Recorded before restart".into(),
                    agent_id: "unused".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: s1_protocol::PermissionMode::ApprovalRequired,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap();
        assert_eq!(store.worktree_claims().unwrap().len(), 1);
        assert!(
            worktree::git(&repo, &["worktree", "list", "--porcelain"])
                .await
                .unwrap()
                .contains("locked s1code-create-")
        );

        engine.recover_worktree_claims().await.unwrap();
        assert!(store.worktree_claims().unwrap().is_empty());
        assert!(
            !worktree::git(&repo, &["worktree", "list", "--porcelain"])
                .await
                .unwrap()
                .contains("locked")
        );
        let restored = store.thread(&thread.thread_id).unwrap();
        let local = store
            .create_thread(
                NewThread {
                    project_id: thread.project_id.clone(),
                    parent_thread_id: None,
                    title: "Local checkout".into(),
                    agent_id: thread.agent_id.clone(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: thread.permission_mode,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap();
        let reservation = engine
            .checkout_lock(Path::new(restored.worktree_path.as_deref().unwrap()))
            .lock_owned()
            .await;
        let message = s1_protocol::ids::ClientMsgId::new();
        engine
            .send_message(
                &local.thread_id,
                &s1_protocol::ids::ClientMsgId::new(),
                crate::store::NewMessage::text("local"),
            )
            .unwrap();
        let sent = engine
            .send_message(
                &thread.thread_id,
                &message,
                crate::store::NewMessage::text("reserved"),
            )
            .unwrap();
        assert!(sent.queued);
        assert_eq!(store.queue_len(&thread.thread_id).unwrap(), 1);
        let path = Path::new(restored.worktree_path.as_deref().unwrap());
        assert_eq!(
            worktree::current_branch(path).await.as_deref(),
            Some("recovery/recorded")
        );
        let head = worktree::head(path).await.unwrap();
        worktree::git(&repo, &["worktree", "remove", "--", path.to_str().unwrap()])
            .await
            .unwrap();
        store
            .worktree_removed(&[path.to_string_lossy().into_owned()])
            .unwrap();
        drop(reservation);
        assert_eq!(store.queue_len(&thread.thread_id).unwrap(), 1);
        assert_eq!(
            store.thread(&thread.thread_id).unwrap().worktree_recovery,
            Some(s1_protocol::worktree::WorktreeRecovery::Restorable)
        );
        assert_eq!(
            worktree::resolve_commit(&repo, "refs/heads/recovery/recorded")
                .await
                .unwrap(),
            head
        );
    }
}
