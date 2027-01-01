use std::path::Path;
use std::sync::Arc;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::ops::WorkspaceStrategy;
use s1_protocol::worktree::WorktreeSetup;
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::branch_naming::{BranchNamer, SuggestedBranch};
use super::prepare::{WorkspaceError, nonempty};
use crate::engine::Engine;
use crate::git::repo;
use crate::store::worktree::SetupCheckout;
use crate::store::{BranchName, NewThread, StoreError};
use crate::sync::LockExt;
use crate::worktree::registration::{self, Worktree};

type SetupTask = JoinHandle<Result<ThreadSummary, WorkspaceError>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetupResume {
    Retry,
    Local,
}

impl Engine {
    pub(crate) fn publish_setup(&self, id: &ThreadId) -> Result<ThreadSummary, StoreError> {
        let thread = self.store().thread(id)?;
        self.hub().thread_upserted(&thread);
        Ok(thread)
    }

    pub(crate) fn begin_provision(
        self: &Arc<Self>,
        new: NewThread,
        strategy: WorkspaceStrategy,
        initial: Option<&str>,
    ) -> Result<(ThreadSummary, SetupTask), RpcError> {
        self.provision_with_receipt(new, strategy, initial, None)
    }

    pub(crate) fn provision_with_receipt(
        self: &Arc<Self>,
        new: NewThread,
        strategy: WorkspaceStrategy,
        initial: Option<&str>,
        launch: Option<crate::store::Launch<'_>>,
    ) -> Result<(ThreadSummary, SetupTask), RpcError> {
        let thread = self.store().create_thread_at(
            new,
            now_ms(),
            None,
            None,
            BranchName::Final,
            crate::store::ThreadInitialization {
                strategy: Some(&strategy),
                initial,
                launch,
                ..Default::default()
            },
        )?;
        let task = self.start_setup(&thread.thread_id, strategy)?;
        Ok((thread, task))
    }

    pub(crate) fn start_setup(
        self: &Arc<Self>,
        id: &ThreadId,
        strategy: WorkspaceStrategy,
    ) -> Result<SetupTask, RpcError> {
        let mut active = self.worktree_setups.locked();
        if active.contains_key(id) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        let (cancel, token) = watch::channel(false);
        active.insert(id.clone(), cancel);
        self.store()
            .set_setup(id, Some(WorktreeSetup::FetchingBase), SetupCheckout::Kept)?;
        self.publish_setup(id)?;
        let id = id.clone();
        let engine = self.clone();
        Ok(tokio::spawn(async move {
            engine.run_setup(id, strategy, token).await
        }))
    }

    async fn run_setup(
        self: Arc<Self>,
        id: ThreadId,
        strategy: WorkspaceStrategy,
        token: watch::Receiver<bool>,
    ) -> Result<ThreadSummary, WorkspaceError> {
        let project = self
            .store()
            .project(&self.store().thread(&id)?.project_id)?;
        let root = Path::new(&project.workspace_root);
        let result = self
            .prepare_setup_checkout(root, &id, strategy, token.clone())
            .await;
        let cancelled = {
            let mut active = self.worktree_setups.locked();
            let cancelled = *token.borrow();
            active.remove(&id);
            cancelled
        };
        let failure = match result {
            Ok(tree) if !cancelled && self.release_worktree_claim(root, &tree).await => {
                if let Err(error) = repo::git(
                    root,
                    &[
                        "update-ref",
                        "-d",
                        &registration::setup_ref(&tree.lock_reason),
                    ],
                )
                .await
                {
                    tracing::warn!(%error, thread = %id, "could not clear setup ownership ref");
                }
                self.store().set_setup(&id, None, SetupCheckout::Kept)?;
                let thread = self.publish_setup(&id)?;
                self.wake(&id);
                return Ok(thread);
            }
            Err(error) if !cancelled => error,
            _ => RpcError::new(ErrorCode::InvalidParams)
                .with("reason", "worktree_setup_interrupted")
                .into(),
        };
        let checkout = match self.undo_setup(&id).await {
            Ok(checkout) => checkout,
            Err(error) => {
                tracing::warn!(?error, thread = %id, "could not roll back worktree setup");
                SetupCheckout::Kept
            }
        };
        let stage = if cancelled && checkout == SetupCheckout::Detached {
            WorktreeSetup::Cancelled
        } else if matches!(&failure, WorkspaceError::SparsePatternsUnavailable(_)) {
            WorktreeSetup::SparsePatternsUnavailable
        } else {
            WorktreeSetup::Failed
        };
        self.store().set_setup(&id, Some(stage), checkout)?;
        self.publish_setup(&id)?;
        Err(failure)
    }

    async fn prepare_setup_checkout(
        &self,
        root: &Path,
        id: &ThreadId,
        strategy: WorkspaceStrategy,
        token: watch::Receiver<bool>,
    ) -> Result<Worktree, WorkspaceError> {
        let WorkspaceStrategy::Worktree {
            base_ref,
            branch,
            start_from_origin,
        } = strategy
        else {
            return Err(WorkspaceError::InvalidField("workspaceStrategy"));
        };
        let branch = branch
            .as_deref()
            .map(|name| nonempty(name, "branch"))
            .transpose()?;
        let thread = self.store().thread(id)?;
        let initial = if branch.is_none_or(crate::git::branch_name::is_temporary) {
            self.store().next_queued(id)?
        } else {
            None
        };
        let preparation = crate::git::process::SETUP_CANCEL.scope(token.clone(), async {
            let base = Self::resolve_worktree_base(
                root,
                &base_ref,
                start_from_origin.unwrap_or_else(|| self.worktree_start_from_origin()),
            )
            .await?;
            self.add_worktree(root, &base, &thread.project_id, branch, Some(id))
                .await
        });
        let suggestion = async {
            let message = initial.as_ref()?;
            let namer = BranchNamer::for_thread(self.runtime_shared(), &thread)?;
            let names = message.attachments.iter().map(|a| a.name.as_str());
            Some(namer.suggest(root, &message.text, names).await)
        };
        tokio::pin!(preparation, suggestion);
        let (prepared, early) = tokio::select! {
            result=&mut preparation=>(result,None),
            name=&mut suggestion=>(preparation.await,Some(name)),
        };
        let (mut tree, naming) = prepared?;
        if naming == BranchName::Temporary
            && let Some(current) = self.store().next_queued(id)?
        {
            let planned = async {
                if initial.as_ref() == Some(&current) {
                    match early {
                        Some(outcome) => outcome,
                        None => suggestion.await,
                    }
                } else {
                    let namer = BranchNamer::for_thread(self.runtime_shared(), &thread)?;
                    let names = current.attachments.iter().map(|a| a.name.as_str());
                    Some(namer.suggest(root, &current.text, names).await)
                }
            };
            self.name_setup_branch(root, id, &mut tree, planned, token)
                .await?;
        }
        Ok(tree)
    }

    async fn name_setup_branch(
        &self,
        root: &Path,
        id: &ThreadId,
        tree: &mut Worktree,
        suggestion: impl Future<Output = Option<Option<SuggestedBranch>>>,
        mut token: watch::Receiver<bool>,
    ) -> Result<(), WorkspaceError> {
        {
            let _active = self.worktree_setups.locked();
            if *token.borrow() {
                return Ok(());
            }
            self.store()
                .set_setup(id, Some(WorktreeSetup::Naming), SetupCheckout::Kept)?;
            self.publish_setup(id)?;
        }
        let Some(suggested) = (tokio::select! {
            name = suggestion => name,
            _ = token.wait_for(|cancel| *cancel) => None,
        }) else {
            return Ok(());
        };
        let Some(suggested) = suggested else {
            self.store().note_setup_naming_failure(id)?;
            return Ok(());
        };
        let common = repo::common_dir(root)
            .await
            .map_err(WorkspaceError::Create)?;
        let _repo = self.checkout_lock(&common).lock_owned().await;
        if let Some(name) = suggested.available(root).await
            && !*token.borrow()
        {
            self.store().plan_setup_rename(tree, &name)?;
            if repo::git(&tree.path, &["branch", "-m", "--", &tree.branch, &name])
                .await
                .is_ok()
            {
                self.store().rename_workspace_branch(
                    id,
                    &tree.path.to_string_lossy(),
                    &tree.branch,
                    &name,
                )?;
                tree.branch = name;
                return Ok(());
            }
        }
        self.store().note_setup_naming_failure(id)?;
        Ok(())
    }

    async fn undo_setup(&self, id: &ThreadId) -> Result<SetupCheckout, RpcError> {
        let thread = self.store().thread(id)?;
        let Some(path) = thread.worktree_path else {
            return Ok(SetupCheckout::Detached);
        };
        let path = Path::new(&path);
        let Some(mut claim) = self
            .store()
            .worktree_claims()?
            .into_iter()
            .find(|claim| claim.tree.path == path)
        else {
            return Ok(SetupCheckout::Kept);
        };
        if !self.is_managed_checkout(path) {
            return Ok(SetupCheckout::Kept);
        }
        let Some(oid) = claim.branch_oid.as_deref() else {
            return Ok(SetupCheckout::Kept);
        };
        let Ok(common) = repo::common_dir(&claim.repository).await else {
            return Ok(SetupCheckout::Kept);
        };
        let _guard = self.checkout_lock(&common).lock_owned().await;
        if self
            .store()
            .threads()?
            .iter()
            .any(|other| other.thread_id != *id && other.worktree_path.as_deref() == path.to_str())
        {
            return Ok(SetupCheckout::Kept);
        }
        if let Some(name) = claim.rename_to.as_ref()
            && repo::current_branch(path).await.as_ref() == Some(name)
        {
            claim.tree.branch = name.clone();
        }
        if std::fs::symlink_metadata(path).is_ok()
            && (crate::worktree::cleanup::inspect_repositories(path)
                .await
                .is_some()
                || !registration::rollback(&claim.repository, &claim.tree, oid).await)
        {
            return Ok(SetupCheckout::Kept);
        }
        let marker = registration::setup_ref(&claim.tree.lock_reason);
        if repo::resolve_commit(&claim.repository, &marker)
            .await
            .as_deref()
            .ok()
            == Some(oid)
        {
            let reference = format!("refs/heads/{}", claim.tree.branch);
            let entries = registration::registered(&claim.repository)
                .await
                .map_err(RpcError::internal)?;
            if entries
                .iter()
                .any(|entry| entry.branch.as_deref() == Some(reference.as_str()))
            {
                return Ok(SetupCheckout::Kept);
            }
            if repo::has_commit(&claim.repository, &reference).await
                && repo::git(&claim.repository, &["update-ref", "-d", &reference, oid])
                    .await
                    .is_err()
            {
                return Ok(SetupCheckout::Kept);
            }
        }
        repo::git(&claim.repository, &["update-ref", "-d", &marker])
            .await
            .map_err(RpcError::internal)?;
        self.store().detach_setup_checkout(id, &claim.tree)?;
        Ok(SetupCheckout::Detached)
    }

    pub(crate) fn cancel_setup(&self, id: &ThreadId) -> Result<(), RpcError> {
        let active = self.worktree_setups.locked();
        let sender = active
            .get(id)
            .ok_or_else(|| RpcError::new(ErrorCode::AlreadyResolved))?;
        self.store()
            .set_setup(id, Some(WorktreeSetup::Cancelling), SetupCheckout::Kept)?;
        self.publish_setup(id)?;
        sender.send_replace(true);
        Ok(())
    }

    pub(crate) async fn resume_setup(
        self: &Arc<Self>,
        id: &ThreadId,
        resume: SetupResume,
    ) -> Result<(), RpcError> {
        let _guard = self.reserve_request(&format!("worktree-setup:{id}")).await;
        if !self
            .store()
            .thread(id)?
            .worktree_setup
            .is_some_and(WorktreeSetup::is_stopped)
        {
            return Err(ErrorCode::AlreadyResolved.into());
        }
        if self.undo_setup(id).await? == SetupCheckout::Kept {
            return Err(ErrorCode::WorktreeUnavailable.into());
        }
        match resume {
            SetupResume::Local => {
                self.report_resumed_child(id)?;
                self.store().set_setup(id, None, SetupCheckout::Detached)?;
                self.publish_setup(id)?;
                self.wake(id);
            }
            SetupResume::Retry => {
                self.report_resumed_child(id)?;
                self.store()
                    .set_setup(id, Some(WorktreeSetup::Failed), SetupCheckout::Detached)?;
                self.start_setup(id, self.store().setup_strategy(id)?)?;
            }
        }
        Ok(())
    }

    fn report_resumed_child(&self, id: &ThreadId) -> Result<(), RpcError> {
        if let Some(entry) = self.store().next_queued(id)? {
            crate::mcp::delegation::follow_up(self, &self.store().thread(id)?, &entry, None)?;
        }
        Ok(())
    }

    pub(super) async fn recover_setups(&self) -> Result<(), RpcError> {
        for thread in self.store().threads()? {
            let Some(stage) = thread.worktree_setup else {
                continue;
            };
            if stage.is_stopped() || thread.awaiting_slot {
                continue;
            }
            let id = &thread.thread_id;
            let mut finished = false;
            if let Some(raw) = thread.worktree_path.as_deref() {
                let path = Path::new(raw);
                let project = self.store().project(&thread.project_id)?;
                let root = Path::new(&project.workspace_root);
                if let Some(owner) = self.store().worktree_provision(path)?
                    && let Ok(common) = repo::common_dir(root).await
                    && registration::admin_directory(path, &common)
                        .is_some_and(|admin| registration::has_provision(&admin, &owner.identity))
                {
                    let claim = self.store().worktree_claims()?.into_iter().find(|claim| {
                        claim.tree.lock_reason == owner.identity && claim.tree.path == path
                    });
                    finished = match claim {
                        Some(claim) => self.release_worktree_claim(root, &claim.tree).await,
                        None => true,
                    };
                    if finished {
                        let marker = registration::setup_ref(&owner.identity);
                        repo::git(root, &["update-ref", "-d", &marker])
                            .await
                            .map_err(RpcError::internal)?;
                    }
                }
            }
            let checkout = if finished {
                SetupCheckout::Kept
            } else {
                self.undo_setup(id).await?
            };
            self.store().set_setup(
                id,
                if finished {
                    None
                } else if stage == WorktreeSetup::Cancelling && checkout == SetupCheckout::Detached
                {
                    Some(WorktreeSetup::Cancelled)
                } else {
                    Some(WorktreeSetup::Failed)
                },
                checkout,
            )?;
            self.publish_setup(id)?;
        }
        Ok(())
    }
}
