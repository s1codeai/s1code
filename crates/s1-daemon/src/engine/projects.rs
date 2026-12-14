use std::path::Path;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::ops::{ProjectCreateParams, ProjectRef, ProjectUpdateParams};
use s1_protocol::platform::canonicalize;
use s1_protocol::workbench::ProjectWorktreeRefs;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;

impl Engine {
    pub(super) async fn snapshot_projects(&self) -> Result<Vec<ProjectSummary>, RpcError> {
        let mut projects = self.store().projects()?;
        let mut queries = tokio::task::JoinSet::new();
        for batch in projects.chunks_mut(8) {
            for (index, project) in batch
                .iter()
                .enumerate()
                .filter(|(_, project)| !project.is_scratch())
            {
                let git = self.git_at(Path::new(&project.workspace_root));
                queries.spawn(async move { (index, git.repository_identity().await) });
            }
            while let Some(resolved) = queries.join_next().await {
                let (index, identity) = resolved.map_err(RpcError::internal)?;
                batch[index].repository_identity = identity;
            }
        }
        Ok(projects)
    }

    pub(crate) async fn refresh_project_repository_identity(&self, id: &ProjectId, root: &Path) {
        let identity = self.git_at(root).repository_identity().await;
        match self.store().project(id) {
            Ok(mut project) => {
                project.repository_identity = identity;
                self.hub()
                    .publish_env(&EnvEvent::ProjectUpserted { project });
            }
            Err(crate::store::StoreError::NotFound(_)) => {}
            Err(error) => {
                tracing::warn!(project = %id, %error, "could not refresh project repository identity")
            }
        }
    }

    pub async fn ensure_scratch_project(&self) -> Result<ProjectSummary, RpcError> {
        let ensured = crate::scratch::ensure_project(self.store(), &self.home(), now_ms()).await?;
        if ensured.changed {
            self.hub().publish_env(&EnvEvent::ProjectUpserted {
                project: ensured.project.clone(),
            });
        }
        Ok(ensured.project)
    }

    pub async fn place_in_scratch(
        &self,
        project: &ProjectSummary,
        thread: &ThreadId,
        seed: &str,
    ) -> Result<ThreadSummary, RpcError> {
        let placed = crate::scratch::thread_folder(
            Path::new(&project.workspace_root),
            seed,
            thread,
            now_ms(),
        )
        .await;
        match placed {
            Ok(folder) => Ok(self
                .store()
                .set_worktree(thread, &folder.to_string_lossy(), None)?),
            Err(err) => {
                if let Err(cleanup) = self.store().delete_thread(thread) {
                    tracing::warn!(%thread, "discarding the unplaced scratch thread failed: {cleanup}");
                }
                Err(err.into())
            }
        }
    }

    pub(crate) async fn create_project(
        &self,
        params: ProjectCreateParams,
    ) -> Result<ProjectSummary, RpcError> {
        let home = std::env::home_dir();
        let root = canonical_dir(&params.workspace_root, home.as_deref().map(Path::as_os_str))?;
        let name = params.name.unwrap_or_else(|| {
            Path::new(&root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.clone())
        });
        let identity = self.git_at(Path::new(&root)).repository_identity().await;
        let mut project = self.store().create_project(
            &root,
            &name,
            params.default_agent_id.as_deref(),
            now_ms(),
        )?;
        project.repository_identity = identity;
        self.hub().publish_env(&EnvEvent::ProjectUpserted {
            project: project.clone(),
        });
        Ok(project)
    }

    pub(crate) async fn update_project(
        &self,
        params: ProjectUpdateParams,
    ) -> Result<ProjectSummary, RpcError> {
        let sparse = match params.worktree_sparse_patterns_path.as_ref() {
            Some(Some(path)) => Some(crate::worktree::sparse::settings_path(path)?),
            Some(None) => Some(None),
            None => None,
        };
        let name = params.name.as_deref().map(str::trim);
        if name.is_some_and(str::is_empty) {
            return Err(RpcError::invalid_params("name is empty"));
        }
        let existing = self.store().project(&params.project_id)?;
        if (name.is_some() || sparse.is_some()) && existing.is_scratch() {
            return Err(scratch_refused());
        }
        if let Some(agent) = params.default_agent_id.as_deref().filter(|a| !a.is_empty())
            && !self.known_agent(agent)
        {
            return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent));
        }
        let identity = if existing.is_scratch() {
            None
        } else {
            self.git_at(Path::new(&existing.workspace_root))
                .repository_identity()
                .await
        };
        let mut project = self.store().update_project(
            &params.project_id,
            name,
            params.default_agent_id.as_deref(),
            sparse.as_ref().map(|value| value.as_deref()),
            now_ms(),
        )?;
        project.repository_identity = identity;
        self.hub().publish_env(&EnvEvent::ProjectUpserted {
            project: project.clone(),
        });
        Ok(project)
    }

    pub(crate) async fn remove_project(&self, params: ProjectRef) -> Result<(), RpcError> {
        self.delete_project(&params.project_id, true).await?;
        Ok(())
    }

    pub(crate) async fn delete_project(
        &self,
        project_id: &ProjectId,
        force: bool,
    ) -> Result<ProjectSummary, RpcError> {
        let _clone_action = self.project_clones.action.lock().await;
        let project = self.store().project(project_id)?;
        if project.is_scratch() {
            return Err(scratch_refused());
        }
        let threads = self.project_threads(project_id, force)?;
        if threads.iter().any(|thread| thread.worktree_setup.is_some()) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        for thread in &threads {
            self.stop_runtime(&thread.thread_id).await;
            self.terminals.close_thread(&thread.thread_id);
        }
        self.discard_project_clone(project_id).await;
        self.project_threads(project_id, force)?;
        self.store().remove_project(project_id)?;
        self.clean_up_checkpoints();
        self.hub().publish_env(&EnvEvent::ProjectRemoved {
            project_id: project_id.clone(),
        });
        Ok(project)
    }

    fn project_threads(
        &self,
        project_id: &ProjectId,
        force: bool,
    ) -> Result<Vec<ThreadSummary>, RpcError> {
        let threads: Vec<ThreadSummary> = self
            .store()
            .threads()?
            .into_iter()
            .filter(|thread| thread.project_id == *project_id)
            .collect();
        if !force && !threads.is_empty() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "project_not_empty"));
        }
        Ok(threads)
    }

    pub(crate) async fn project_worktree_refs(
        &self,
        params: ProjectRef,
    ) -> Result<ProjectWorktreeRefs, RpcError> {
        let project = self.store().project(&params.project_id)?;
        let mut refs = if project.is_scratch() {
            ProjectWorktreeRefs::default()
        } else {
            self.git_at(Path::new(&project.workspace_root))
                .project_worktree_refs()
                .await?
        };
        for thread in self
            .store()
            .threads()?
            .into_iter()
            .filter(|thread| thread.project_id == project.project_id)
        {
            if let Some(path) = thread.worktree_path
                && let Ok(real) = canonicalize(Path::new(&path))
                && let Some(real) = real.to_str()
                && path != real
                && refs
                    .worktree_paths
                    .iter()
                    .any(|registered| registered == real)
            {
                refs.worktree_aliases.insert(path, real.to_owned());
            }
        }
        Ok(refs)
    }
}

pub(super) fn scratch_refused() -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", "scratch_project")
}

fn canonical_dir(path: &str, home: Option<&std::ffi::OsStr>) -> Result<String, RpcError> {
    let expanded = s1_provider::expand_home_in(path, home);
    let canonical = canonicalize(expanded).map_err(|_| RpcError::not_found("directory", path))?;
    if !canonical.is_dir() {
        return Err(RpcError::invalid_params(
            "workspace_root is not a directory",
        ));
    }
    Ok(canonical.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::{canonical_dir, canonicalize};

    #[test]
    fn canonical_dir_expands_tilde_paths_only() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("app")).unwrap();
        let real = canonicalize(home.path()).unwrap();
        let home_dir = Some(home.path().as_os_str());
        assert_eq!(
            canonical_dir("~", home_dir).unwrap(),
            real.display().to_string()
        );
        assert_eq!(
            canonical_dir("~/app", home_dir).unwrap(),
            real.join("app").display().to_string()
        );
        assert!(canonical_dir("~other/app", home_dir).is_err());
        assert!(canonical_dir("~/app", None).is_err());
    }

    #[test]
    fn canonical_dir_keeps_surrounding_spaces_in_the_name() {
        let parent = tempfile::tempdir().unwrap();
        let real = canonicalize(parent.path()).unwrap();
        std::fs::create_dir(real.join("repo")).unwrap();
        std::fs::create_dir(real.join(" lead")).unwrap();
        let leading = real.join(" lead").display().to_string();
        assert_eq!(canonical_dir(&leading, None).unwrap(), leading);
        #[cfg(not(windows))]
        {
            std::fs::create_dir(real.join("repo ")).unwrap();
            let spaced = real.join("repo ").display().to_string();
            assert_eq!(canonical_dir(&spaced, None).unwrap(), spaced);
            let missing = real.join("app ").display().to_string();
            std::fs::create_dir(real.join("app")).unwrap();
            assert!(canonical_dir(&missing, None).is_err());
        }
    }
}
