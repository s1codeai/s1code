use std::path::{Path, PathBuf};

use s1_protocol::ids::ThreadId;
use s1_protocol::model::GitStatus;
use s1_protocol::ops::{
    ThreadRef, ToolOutputImageParams, ViewedImageParams, WorkspaceFileContent, WorkspaceFileParams,
    WorkspaceImageContent,
};
use s1_protocol::terminal::{TerminalOpenParams, TerminalSummary, TerminalWriteParams};
use s1_protocol::workbench::{
    EditorInfo, EditorOpenParams, GitDiff, GitDiffParams, WorkspaceEntries, WorkspaceEntriesParams,
    WorkspaceSearch, WorkspaceSearchParams, WorkspaceSearchRoot,
};
use s1_protocol::{ErrorCode, RpcError};

use super::{Engine, blocking};
use crate::cloud_files;
use crate::worktree::recovery::RestoreRequest;

impl Engine {
    pub(crate) fn path_env(&self) -> Option<&str> {
        self.shared.launcher.env().get("PATH").map(String::as_str)
    }

    pub(crate) fn git_at(&self, root: &Path) -> crate::git::Git {
        crate::git::Git::new(root, self.path_env())
    }

    pub(crate) fn thread_git(&self, thread_id: &ThreadId) -> Result<crate::git::Git, RpcError> {
        Ok(self.git_at(&self.thread_workspace(thread_id)?))
    }

    fn checkpoint_range(
        &self,
        params: &s1_protocol::workbench::GitDiffParams,
    ) -> Result<Option<(String, String)>, RpcError> {
        use s1_protocol::checkpoint::CheckpointStatus;
        use s1_protocol::workbench::DiffScope;
        if !matches!(params.scope, DiffScope::Turn | DiffScope::Thread) {
            return Ok(None);
        }
        let saved = self.store().checkpoints(&params.thread_id)?;
        let ready = |ordinal: u32| {
            saved
                .iter()
                .any(|c| c.ordinal == ordinal && c.status == CheckpointStatus::Ready)
        };
        let target = match &params.turn_id {
            Some(turn) => saved.iter().find(|c| c.turn_id.as_ref() == Some(turn)),
            None => saved.iter().rfind(|c| c.turn_id.is_some()),
        }
        .filter(|c| c.status == CheckpointStatus::Ready)
        .ok_or_else(crate::git::missing_checkpoint)?;
        let from = match params.scope {
            DiffScope::Turn => target.ordinal.saturating_sub(1),
            DiffScope::Base | DiffScope::Uncommitted | DiffScope::Commit | DiffScope::Thread => 0,
        };
        if target.ordinal == 0 || !ready(from) {
            return Err(crate::git::missing_checkpoint());
        }
        Ok(Some((
            crate::checkpoint::checkpoint_ref(&params.thread_id, from),
            crate::checkpoint::checkpoint_ref(&params.thread_id, target.ordinal),
        )))
    }

    pub(crate) fn search_root(&self, root: WorkspaceSearchRoot) -> Result<PathBuf, RpcError> {
        match root {
            WorkspaceSearchRoot::ThreadId(id) => self.thread_workspace(&id),
            WorkspaceSearchRoot::ProjectId(id) => {
                Ok(PathBuf::from(self.store().project(&id)?.workspace_root))
            }
        }
    }

    pub(crate) async fn git_diff(&self, params: &GitDiffParams) -> Result<GitDiff, RpcError> {
        let checkpoints = self.checkpoint_range(params)?;
        self.thread_git(&params.thread_id)?
            .diff(params, checkpoints)
            .await
    }

    pub(crate) async fn git_history(
        &self,
        params: &s1_protocol::git_history::GitHistoryParams,
    ) -> Result<s1_protocol::git_history::GitHistory, RpcError> {
        let git = self.thread_git(&params.thread_id)?;
        let thread = self.store().thread(&params.thread_id)?;
        let members = self.store().project_threads(&thread.project_id)?;
        crate::git::process::asking_once(git.history(params, &thread, &members)).await
    }

    pub(crate) async fn refresh_git_status(
        &self,
        thread_id: ThreadId,
    ) -> Result<Option<GitStatus>, RpcError> {
        let path = self.shared.checkout_path(&thread_id)?;
        let thread = self.store().thread(&thread_id)?;
        if (thread.worktree_removed || crate::runtime::checkout_missing(&thread, &path))
            && let Ok(_guard) = self.checkout_lock(&path).try_lock_owned()
            && let Err(error) = self.reconcile_worktree(&thread_id).await
        {
            if error.code == ErrorCode::WorktreeUnavailable {
                return Ok(None);
            }
            return Err(error);
        }
        if let Some(status) = thread.git_status
            && status.pr_lookup_failed
            && let Some(branch) = status.branch
            && let Some(repo) = self.git_at(&path).github_repository().await
        {
            self.invalidate_branch_pull_request(&repo, &branch);
        }
        crate::git::thread_status::refresh_thread(&self.shared, &thread_id).await
    }

    pub(crate) async fn workspace_entries(
        &self,
        params: WorkspaceEntriesParams,
    ) -> Result<WorkspaceEntries, RpcError> {
        let root = self.thread_workspace(&params.thread_id)?;
        let private = self.home();
        let access = self.host_access(&private);
        crate::workbench::files::entries(&root, &params.dir, &self.git_at(&root), &access).await
    }

    pub(crate) async fn search_workspace(
        &self,
        params: WorkspaceSearchParams,
    ) -> Result<WorkspaceSearch, RpcError> {
        let root = self.search_root(params.root)?;
        let git = self.git_at(&root);
        crate::workbench::files::search(&root, &params.query, params.limit, &git, params.kind).await
    }

    pub(crate) fn read_workspace_file(
        &self,
        params: &WorkspaceFileParams,
    ) -> Result<WorkspaceFileContent, RpcError> {
        let path = self.thread_file(&params.thread_id, &params.path)?;
        crate::workbench::files::read_at(&path, &params.path)
    }

    pub(crate) fn thread_file(&self, id: &ThreadId, path: &str) -> Result<PathBuf, RpcError> {
        if let Some(copy) = self.cloud_copy(id, path)? {
            return Ok(copy);
        }
        let root = self.thread_workspace(id)?;
        let private = self.home();
        crate::workbench::files::resolve_readable(&root, path, &self.host_access(&private))
    }

    fn cloud_copy(&self, id: &ThreadId, path: &str) -> Result<Option<PathBuf>, RpcError> {
        let home = self.home();
        let absolute = cloud_files::is_absolute(path);
        if let Some(host) = self.store().cloud_host(id)? {
            let copy = cloud_files::find(&home, &host, path);
            if copy.is_none() && (absolute || path.starts_with("~/")) {
                return Err(RpcError::not_found("file", path));
            }
            return Ok(copy);
        }
        if !absolute || Path::new(path).exists() {
            return Ok(None);
        }
        let children = self.store().cloud_children(id)?;
        Ok(children
            .iter()
            .find_map(|child| cloud_files::find(&home, child, path)))
    }

    pub(crate) fn host_access<'a>(
        &'a self,
        private: &'a Path,
    ) -> crate::workbench::files::HostAccess<'a> {
        crate::workbench::files::HostAccess {
            home: s1_provider::shell_env::home_from_env(self.shared.launcher.env()).map(Path::new),
            private: crate::engine::configured_home(private),
            shared: [
                crate::attachments::dir(private),
                crate::scratch::root(private),
                self.default_worktrees_root(),
            ]
            .into_iter()
            .chain(cloud_files::root(private))
            .chain(crate::workstream::folder::all(private))
            .collect(),
        }
    }

    pub(crate) fn read_workspace_image(
        &self,
        params: &WorkspaceFileParams,
    ) -> Result<WorkspaceImageContent, RpcError> {
        if let Some(copy) = self.cloud_copy(&params.thread_id, &params.path)? {
            return crate::workbench::files::read_image_at(&copy, &params.path).map(Into::into);
        }
        let root = self.thread_workspace(&params.thread_id)?;
        crate::workbench::files::read_image(&root, &params.path)
    }

    pub(crate) fn read_viewed_image(
        &self,
        params: &ViewedImageParams,
    ) -> Result<WorkspaceImageContent, RpcError> {
        if let Some(image) = self
            .store()
            .viewed_image(&params.thread_id, &params.item_id)?
        {
            return Ok(image.into());
        }
        let item = self.store().item(&params.thread_id, &params.item_id)?;
        let path = item
            .as_ref()
            .and_then(s1_protocol::item::Item::viewed_image)
            .ok_or_else(|| RpcError::not_found("viewed image", &params.item_id))?;
        self.read_workspace_image(&WorkspaceFileParams {
            thread_id: params.thread_id.clone(),
            path: path.to_owned(),
        })
    }

    pub(crate) fn read_tool_output_image(
        &self,
        params: &ToolOutputImageParams,
    ) -> Result<WorkspaceImageContent, RpcError> {
        crate::workbench::tool_images::read(&self.shared.store, params)
    }

    pub(crate) fn editors(&self) -> Vec<EditorInfo> {
        crate::workbench::editors::Locator::system(self.path_env()).list()
    }

    pub(crate) fn open_editor(&self, params: &EditorOpenParams) -> Result<(), RpcError> {
        let root = self.thread_workspace(&params.thread_id)?;
        let file = params
            .path
            .as_deref()
            .filter(|path| !path.is_empty())
            .map(|path| self.thread_file(&params.thread_id, path))
            .transpose()?;
        let locator = crate::workbench::editors::Locator::system(self.path_env());
        let launch = crate::workbench::editors::launch_for(
            &locator,
            params.editor,
            &root,
            file.as_deref(),
            params.line,
        )?;
        crate::workbench::editors::spawn(launch, self.path_env(), params.editor)
    }

    pub(crate) async fn open_terminal(
        &self,
        params: TerminalOpenParams,
    ) -> Result<TerminalSummary, RpcError> {
        let (_, _reservation) = self.reserve_thread(&params.thread_id).await?;
        if self
            .store()
            .thread(&params.thread_id)?
            .worktree_path
            .is_some()
        {
            self.restore_reserved_worktree(&params.thread_id, RestoreRequest::Automatic)
                .await?;
        }
        let cwd = self.thread_workspace(&params.thread_id)?;
        self.terminals.open(
            params.thread_id,
            &cwd,
            self.shared.launcher.env(),
            params.cols,
            params.rows,
        )
    }

    pub(crate) async fn list_terminals(
        &self,
        params: ThreadRef,
    ) -> Result<Vec<TerminalSummary>, RpcError> {
        self.store().thread(&params.thread_id)?;
        let terminals = self.terminals.clone();
        blocking(move || terminals.list(&params.thread_id)).await
    }

    pub(crate) async fn write_terminal(&self, params: TerminalWriteParams) -> Result<(), RpcError> {
        let terminals = self.terminals.clone();
        blocking(move || terminals.write(&params.terminal_id, &params.data)).await?
    }
}
