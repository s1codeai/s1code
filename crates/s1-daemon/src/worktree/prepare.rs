use std::path::{Path, PathBuf};

use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{ProjectSummary, ThreadSummary, Timestamp, now_ms};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::platform::canonicalize;
use s1_protocol::pull_request::{
    GitResolvedPullRequest, GitStatusPullRequest, ThreadPullRequestLink,
    ThreadPullRequestLinkSource,
};
use s1_protocol::worktree::{ExactWorktreeBase, WorktreeBaseRef};
use s1_protocol::{ErrorCode, RpcError};

use crate::engine::Engine;
use crate::git::branch_name;
use crate::git::repo::{self, GitError};
use crate::store::{BranchName, NewThread, StoreError, ThreadInitialization};
use crate::worktree::directory::{self, DirectoryError};
use crate::worktree::registration::{self, Worktree};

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
    #[error("sparse checkout pattern file is unavailable at the starting ref: {0}")]
    SparsePatternsUnavailable(String),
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
            WorkspaceError::SparsePatternsUnavailable(path) => {
                Self::new(ErrorCode::WorktreeSparsePatternsUnavailable).with("path", path)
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

pub(crate) enum PlacementError {
    Prepare(WorkspaceError),
    Record(StoreError),
}

impl From<PlacementError> for RpcError {
    fn from(error: PlacementError) -> Self {
        match error {
            PlacementError::Prepare(error) => error.into(),
            PlacementError::Record(error) => error.into(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ThreadStart<'a> {
    pub launch: Option<crate::store::Launch<'a>>,
    pub workstream: Option<&'a s1_protocol::workstream::Workstream>,
    pub opening: Option<&'a str>,
}

pub(crate) enum PreparedWorkspace {
    Root(Option<String>),
    Existing {
        path: PathBuf,
        branch: Option<String>,
        _reservation: Option<tokio::sync::OwnedMutexGuard<()>>,
    },
    PullRequest {
        path: Option<PathBuf>,
        branch: String,
        link: Box<ThreadPullRequestLink>,
        _reservation: tokio::sync::OwnedMutexGuard<()>,
    },
    New {
        repository: PathBuf,
        tree: Worktree,
        naming: BranchName,
    },
}

impl PreparedWorkspace {
    pub(crate) fn record(
        &self,
        engine: &Engine,
        new: NewThread,
        at: Timestamp,
        start: ThreadStart<'_>,
    ) -> Result<ThreadSummary, StoreError> {
        let (path, branch) = match self {
            Self::Root(branch) => (None, branch.as_deref()),
            Self::Existing { path, branch, .. } => (Some(path.as_path()), branch.as_deref()),
            Self::PullRequest { path, branch, .. } => (path.as_deref(), Some(branch.as_str())),
            Self::New { tree, .. } => (Some(tree.path.as_path()), Some(tree.branch.as_str())),
        };
        engine.store().create_thread_at(
            new,
            at,
            path.map(|path| path.to_string_lossy().into_owned()),
            branch.map(str::to_owned),
            match self {
                Self::New { naming, .. } => *naming,
                Self::Root(_) | Self::Existing { .. } | Self::PullRequest { .. } => {
                    BranchName::Final
                }
            },
            ThreadInitialization {
                link: if let Self::PullRequest { link, .. } = self {
                    Some(link)
                } else {
                    None
                },
                launch: start.launch,
                workstream: start.workstream,
                opening: start.opening,
                ..Default::default()
            },
        )
    }

    pub(crate) async fn release(self, engine: &Engine) {
        if let Self::New {
            repository, tree, ..
        } = self
        {
            engine.release_worktree_claim(&repository, &tree).await;
        }
    }

    pub(crate) async fn rollback(self, engine: &Engine) {
        if let Self::New {
            repository, tree, ..
        } = self
        {
            let _repo = match repo::common_dir(&repository).await {
                Ok(common) => Some(engine.checkout_lock(&common).lock_owned().await),
                Err(_) => None,
            };
            engine.rollback_worktree_claim(&repository, &tree).await;
        }
    }
}

pub(super) fn nonempty<'a>(value: &'a str, field: &'static str) -> Result<&'a str, WorkspaceError> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(WorkspaceError::InvalidField(field));
    }
    Ok(value)
}

pub(super) struct WorktreeBase {
    pub(super) common: PathBuf,
    pub(super) oid: String,
    pub(super) tracking: Option<String>,
    pub(super) remote: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveOrigin {
    Client,
    Agent,
}

impl Engine {
    pub(crate) async fn create_thread_in(
        &self,
        project: &ProjectSummary,
        strategy: &WorkspaceStrategy,
        new: NewThread,
    ) -> Result<(ThreadSummary, PreparedWorkspace), PlacementError> {
        self.create_placed_thread(project, strategy, new, ThreadStart::default())
            .await
    }

    pub(crate) async fn create_placed_thread(
        &self,
        project: &ProjectSummary,
        strategy: &WorkspaceStrategy,
        new: NewThread,
        start: ThreadStart<'_>,
    ) -> Result<(ThreadSummary, PreparedWorkspace), PlacementError> {
        let prepared = self
            .prepare_workspace(project, strategy)
            .await
            .map_err(PlacementError::Prepare)?;
        match prepared.record(self, new, now_ms(), start) {
            Ok(thread) => Ok((thread, prepared)),
            Err(error) => {
                prepared.rollback(self).await;
                Err(PlacementError::Record(error))
            }
        }
    }

    pub(crate) async fn settle_thread_in(
        &self,
        project: &ProjectSummary,
        thread: ThreadSummary,
        prepared: Option<PreparedWorkspace>,
        seed: &str,
    ) -> Result<ThreadSummary, RpcError> {
        if let Some(prepared) = prepared {
            prepared.release(self).await;
        }
        let thread = if project.is_scratch() {
            self.place_in_scratch(project, &thread.thread_id, seed)
                .await?
        } else {
            thread
        };
        self.hub().thread_upserted(&thread);
        Ok(thread)
    }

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
            WorkspaceStrategy::PullRequest { branch, .. } => Some(branch.as_str()),
        };
        let branch = branch
            .map(|branch| nonempty(branch, "branch"))
            .transpose()?;
        match strategy {
            WorkspaceStrategy::Root { .. } => Ok(PreparedWorkspace::Root(match branch {
                Some(branch) => Some(branch.to_owned()),
                None => repo::current_branch(root).await,
            })),
            WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => {
                let (wanted, reservation) =
                    self.reserve_existing_worktree(root, worktree_path).await?;
                let branch = match branch {
                    Some(branch) => Some(branch.to_owned()),
                    None => repo::current_branch(&wanted).await,
                };
                Ok(PreparedWorkspace::Existing {
                    path: wanted,
                    branch,
                    _reservation: Some(reservation),
                })
            }
            WorkspaceStrategy::PullRequest {
                branch,
                worktree_path,
                pull_request,
            } => {
                self.prepare_pr_workspace(root, branch, worktree_path.as_deref(), pull_request)
                    .await
            }
            WorkspaceStrategy::Worktree {
                base_ref,
                start_from_origin,
                ..
            } => {
                let base = Self::resolve_worktree_base(
                    root,
                    base_ref,
                    start_from_origin.unwrap_or_else(|| self.worktree_start_from_origin()),
                )
                .await?;
                let (tree, naming) = self
                    .add_worktree(root, &base, &project.project_id, branch, None)
                    .await?;
                Ok(PreparedWorkspace::New {
                    repository: root.to_owned(),
                    tree,
                    naming,
                })
            }
        }
    }

    async fn reserve_existing_worktree(
        &self,
        root: &Path,
        path: &str,
    ) -> Result<(PathBuf, tokio::sync::OwnedMutexGuard<()>), WorkspaceError> {
        let path = nonempty(path, "worktreePath")?;
        let wanted = canonicalize(path).map_err(|_| WorkspaceError::ExistingWorktree)?;
        let reservation = self.checkout_lock(&wanted).lock_owned().await;
        if self
            .store()
            .worktree_claims()?
            .iter()
            .any(|claim| claim.tree.path == wanted)
        {
            return Err(WorkspaceError::ExistingWorktree);
        }
        if !registration::worktree_paths(root)
            .await
            .iter()
            .any(|path| canonicalize(path).is_ok_and(|path| path == wanted))
        {
            return Err(WorkspaceError::ExistingWorktree);
        }
        Ok((wanted, reservation))
    }

    async fn prepare_pr_workspace(
        &self,
        root: &Path,
        branch: &str,
        path: Option<&str>,
        pull: &GitResolvedPullRequest,
    ) -> Result<PreparedWorkspace, WorkspaceError> {
        let (path, reservation) = match path {
            Some(path) => {
                let (path, reservation) = self.reserve_existing_worktree(root, path).await?;
                (Some(path), reservation)
            }
            None => (None, self.checkout_lock(root).lock_owned().await),
        };
        let checkout = path.as_deref().unwrap_or(root);
        let actual = repo::current_branch(checkout).await;
        let git = self.git_at(checkout);
        let identity = crate::pull_requests::parse_link(&pull.url)?;
        if actual.as_deref() != Some(branch)
            || pull.number != identity.key.number
            || git.prepared_pull_request(branch).await.as_deref() != Some(identity.url.as_str())
        {
            return Err(WorkspaceError::Setup(RpcError::new(
                ErrorCode::CheckoutBusy,
            )));
        }
        let mut link = GitStatusPullRequest {
            number: pull.number,
            title: pull.title.clone(),
            url: identity.url,
            base_ref: pull.base_branch.clone(),
            head_ref: pull.head_branch.clone(),
            head_sha: None,
            state: pull.state,
            is_draft: None,
            merged_at: None,
            updated_at: None,
        }
        .branch_link()
        .ok_or(WorkspaceError::InvalidField("pull_request"))?;
        let at = crate::forge::pull_requests::timestamp(self.clock().now_ms());
        link.source = ThreadPullRequestLinkSource::Manual;
        link.linked_at.clone_from(&at);
        if let Some(snapshot) = &mut link.snapshot {
            snapshot.synced_at = at;
        }
        Ok(PreparedWorkspace::PullRequest {
            path,
            branch: branch.to_owned(),
            link: Box::new(link),
            _reservation: reservation,
        })
    }

    pub(super) async fn resolve_worktree_base(
        root: &Path,
        base_ref: &WorktreeBaseRef,
        start_from_origin: bool,
    ) -> Result<WorktreeBase, WorkspaceError> {
        let common = repo::common_dir(root)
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
                    || repo::git(root, &["check-ref-format", reference])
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
        let mut local_fallback = None;
        if start_from_origin {
            if let Some((remote, branch)) = repo::remote_base(root, lookup).await {
                match repo::fetch_remote_base(root, &remote, &branch).await {
                    Ok((oid, tracking)) => {
                        return Ok(WorktreeBase {
                            common,
                            oid,
                            tracking: Some(tracking),
                            remote: true,
                        });
                    }
                    Err(GitError::Failed(stderr))
                        if stderr.lines().any(|line| {
                            line.strip_prefix("fatal: couldn't find remote ref refs/heads/")
                                == Some(branch.as_str())
                        }) =>
                    {
                        if lookup.starts_with("refs/remotes/") {
                            return Err(WorkspaceError::Fetch(GitError::Failed(stderr)));
                        }
                        local_fallback = Some(if lookup.starts_with("refs/heads/") {
                            lookup.to_owned()
                        } else {
                            format!("refs/heads/{lookup}")
                        });
                    }
                    Err(error) => return Err(WorkspaceError::Fetch(error)),
                }
            } else if lookup.starts_with("refs/remotes/") && !repo::remotes(root).await.is_empty() {
                return Err(WorkspaceError::FetchRemote);
            }
        }
        let lookup = local_fallback.as_deref().unwrap_or(lookup);
        let oid = match repo::resolve_commit(root, lookup).await {
            Ok(oid) => oid,
            Err(_)
                if repo::local_branches(root).await.is_empty()
                    && !repo::has_commit(root, "HEAD").await =>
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

    pub(super) async fn add_worktree(
        &self,
        root: &Path,
        base: &WorktreeBase,
        project: &ProjectId,
        branch: Option<&str>,
        setup: Option<&ThreadId>,
    ) -> Result<(Worktree, BranchName), WorkspaceError> {
        let project = self.store().project(project)?;
        let patterns = super::sparse::read_patterns(
            root,
            &base.oid,
            project.worktree_sparse_patterns_path.as_deref(),
        )
        .await?;
        let _repo = self.checkout_lock(&base.common).lock_owned().await;
        let existing = repo::local_branches(root).await;
        let unnamed = branch.is_none();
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
                let settings = self.settings();
                let naming = settings.git.branch_naming(&project.project_id);
                branch_name::temporary_for(naming.mode, naming.prefix, &existing)
                    .ok_or(WorkspaceError::BranchExists)?
            }
        };
        let naming = if unnamed || branch_name::is_temporary(&branch) {
            BranchName::Temporary
        } else {
            BranchName::Final
        };
        let directory = directory::resolve(
            &self.settings().worktrees_directory,
            &self.default_worktrees_root(),
        )?;
        let candidate = registration::managed_path(&directory, root, &base.common, &branch);
        let path = directory::managed_location(&candidate, &directory)
            .ok_or(DirectoryError::Unavailable)?;
        let tree = Worktree::new(path, branch);
        self.store()
            .claim_setup_checkout(setup, root, &tree, &base.oid, &base.oid, naming)?;
        if let Some(id) = setup {
            self.publish_setup(id)?;
            registration::create_claimed_branch(root, &tree, &base.oid)
                .await
                .map_err(WorkspaceError::Create)?;
            registration::checkout_branch(
                root,
                &tree,
                base.tracking.as_deref(),
                patterns.as_deref(),
            )
            .await
            .map_err(WorkspaceError::Create)?;
        } else if let Err(error) = registration::add(
            root,
            &tree,
            &base.oid,
            base.tracking.as_deref(),
            patterns.as_deref(),
        )
        .await
        {
            self.rollback_worktree_claim(root, &tree).await;
            return Err(WorkspaceError::Create(error));
        }
        drop(_repo);
        self.prepare_submodules(&tree.path, &base.common, setup)
            .await?;
        Ok((tree, naming))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use s1_protocol::model::now_ms;
    use s1_provider::{AgentRegistry, Env};

    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::engine::DaemonPaths;
    use crate::store::Store;

    struct Fixture {
        _directory: tempfile::TempDir,
        repo: PathBuf,
        store: Arc<Store>,
        engine: Arc<Engine>,
        project: ProjectSummary,
    }

    async fn fixture() -> Fixture {
        let directory = tempfile::tempdir().unwrap();
        let repo = registration::tests::repository(directory.path()).await;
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
        Fixture {
            _directory: directory,
            repo,
            store,
            engine,
            project,
        }
    }

    fn worktree_strategy(branch: &str) -> WorkspaceStrategy {
        WorkspaceStrategy::Worktree {
            base_ref: "main".into(),
            branch: Some(branch.into()),
            start_from_origin: Some(false),
        }
    }

    fn new_thread(project_id: s1_protocol::ids::ProjectId, title: &str) -> NewThread {
        NewThread {
            project_id,
            parent_thread_id: None,
            title: title.into(),
            agent_id: "unused".into(),
            model_id: None,
            effort: None,
            service_tier: None,
            permission_mode: s1_protocol::PermissionMode::ApprovalRequired,
            interaction_mode: Default::default(),
            created_by: Default::default(),
            creation_source: Default::default(),
        }
    }

    #[tokio::test]
    async fn a_missing_remote_base_uses_the_local_branch() {
        let Fixture {
            _directory: directory,
            repo,
            ..
        } = fixture().await;
        let remote = directory.path().join("remote.git");
        repo::git(
            directory.path(),
            &["init", "-q", "--bare", remote.to_str().unwrap()],
        )
        .await
        .unwrap();
        repo::git(
            &repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        )
        .await
        .unwrap();
        let local = repo::head(&repo).await.unwrap();
        let base = Engine::resolve_worktree_base(&repo, &"main".into(), true)
            .await
            .unwrap();
        assert_eq!(base.oid, local);
        assert!(!base.remote);
        assert!(base.tracking.is_none());
    }

    #[tokio::test]
    async fn a_thread_that_cannot_be_recorded_rolls_back_its_new_worktree() {
        let Fixture {
            _directory,
            repo,
            store,
            engine,
            project,
        } = fixture().await;
        let unknown_project = new_thread(s1_protocol::ids::ProjectId::new(), "Never saved");
        let result = engine
            .create_thread_in(
                &project,
                &worktree_strategy("rollback/unsaved"),
                unknown_project,
            )
            .await;
        assert!(matches!(result, Err(PlacementError::Record(_))));
        assert!(store.worktree_claims().unwrap().is_empty());
        let registered = registration::registered(&repo).await.unwrap();
        assert_eq!(registered.len(), 1);
        assert!(registered[0].lock.is_none());
        assert!(store.threads().unwrap().is_empty());
    }

    #[tokio::test]
    async fn recovery_unlocks_only_the_recorded_checkout_when_its_thread_was_saved() {
        let Fixture {
            _directory,
            repo,
            store,
            engine,
            project,
        } = fixture().await;
        let prepared = engine
            .prepare_workspace(&project, &worktree_strategy("recovery/recorded"))
            .await
            .unwrap();
        let thread = prepared
            .record(
                &engine,
                new_thread(project.project_id, "Recorded before restart"),
                now_ms(),
                ThreadStart::default(),
            )
            .unwrap();
        assert_eq!(store.worktree_claims().unwrap().len(), 1);
        assert!(
            registration::registered(&repo)
                .await
                .unwrap()
                .iter()
                .any(|entry| entry
                    .lock
                    .as_deref()
                    .is_some_and(|reason| reason.starts_with("s1code-create-")))
        );

        engine.recover_worktree_claims().await.unwrap();
        assert!(store.worktree_claims().unwrap().is_empty());
        assert!(
            registration::registered(&repo)
                .await
                .unwrap()
                .iter()
                .all(|entry| entry.lock.is_none())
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
            repo::current_branch(path).await.as_deref(),
            Some("recovery/recorded")
        );
        let head = repo::head(path).await.unwrap();
        repo::git(&repo, &["worktree", "remove", "--", path.to_str().unwrap()])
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
            repo::resolve_commit(&repo, "refs/heads/recovery/recorded")
                .await
                .unwrap(),
            head
        );
    }
}
