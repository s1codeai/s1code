use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{
    PROJECT_TRACKED_FOLDER_NAME_MAX, PROJECT_TRACKED_FOLDERS_MAX, ProjectSummary,
    ProjectTrackedFolder, RepositoryIdentity, ThreadSummary, now_ms,
};
use s1_protocol::ops::{ProjectCreateParams, ProjectRef, ProjectUpdateParams};
use s1_protocol::platform::canonicalize;
use s1_protocol::workbench::ProjectWorktreeRefs;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::sync::LockExt;

const REPOSITORY_QUERIES: usize = 8;

#[derive(Default)]
struct KnownRepository {
    identity: Option<RepositoryIdentity>,
    checking: Weak<()>,
}

pub(super) struct Repositories {
    known: Mutex<HashMap<ProjectId, KnownRepository>>,
    queries: Arc<tokio::sync::Semaphore>,
}

impl Default for Repositories {
    fn default() -> Self {
        Self {
            known: Mutex::default(),
            queries: Arc::new(tokio::sync::Semaphore::new(REPOSITORY_QUERIES)),
        }
    }
}

impl Engine {
    pub(crate) async fn snapshot_projects(&self) -> Result<Vec<ProjectSummary>, RpcError> {
        let mut projects = self.store().projects()?;
        self.resolve_repositories(&mut projects).await?;
        Ok(projects)
    }

    pub(crate) async fn resolve_repositories(
        &self,
        projects: &mut [ProjectSummary],
    ) -> Result<(), RpcError> {
        let mut queries = tokio::task::JoinSet::new();
        for batch in projects.chunks_mut(REPOSITORY_QUERIES) {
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
        Ok(())
    }

    pub(super) fn live_projects(self: &Arc<Self>) -> Result<Vec<ProjectSummary>, RpcError> {
        let mut projects = self.store().projects()?;
        let mut known = self.repositories.known.locked();
        for project in &mut projects {
            self.check_repository(&mut known, project);
        }
        Ok(projects)
    }

    fn check_repository(
        self: &Arc<Self>,
        known: &mut HashMap<ProjectId, KnownRepository>,
        project: &mut ProjectSummary,
    ) {
        if project.is_scratch() {
            return;
        }
        let id = project.project_id.clone();
        let entry = known.entry(id.clone()).or_default();
        project.repository_identity = entry.identity.clone();
        if entry.checking.upgrade().is_some() {
            return;
        }
        let ticket = Arc::new(());
        entry.checking = Arc::downgrade(&ticket);
        let engine = Arc::downgrade(self);
        let queries = self.repositories.queries.clone();
        let git = self.git_at(Path::new(&project.workspace_root));
        tokio::spawn(async move {
            let Ok(_slot) = queries.acquire().await else {
                return;
            };
            let identity = git.repository_identity().await;
            if let Some(engine) = engine.upgrade() {
                engine.apply_repository(&id, identity, Some(&ticket));
            }
        });
    }

    pub(crate) async fn refresh_project_repository_identity(&self, id: &ProjectId, root: &Path) {
        let identity = self.git_at(root).repository_identity().await;
        self.apply_repository(id, identity, None);
    }

    fn apply_repository(
        &self,
        id: &ProjectId,
        identity: Option<RepositoryIdentity>,
        ticket: Option<&Arc<()>>,
    ) {
        let mut known = self.repositories.known.locked();
        if let Some(ticket) = ticket {
            let Some(entry) = known.get_mut(id) else {
                return;
            };
            if !entry.checking.ptr_eq(&Arc::downgrade(ticket)) {
                return;
            }
            entry.checking = Weak::new();
            if entry.identity == identity {
                return;
            }
        }
        match self.store().project(id) {
            Ok(mut project) => {
                known.insert(
                    id.clone(),
                    KnownRepository {
                        identity: identity.clone(),
                        ..Default::default()
                    },
                );
                project.repository_identity = identity;
                self.hub()
                    .publish_env(&EnvEvent::ProjectUpserted { project });
            }
            Err(crate::store::StoreError::NotFound(_)) => {
                known.remove(id);
            }
            Err(error) => {
                tracing::warn!(project = %id, %error, "could not refresh project repository identity")
            }
        }
    }

    pub(super) fn publish_project(&self, project: &ProjectSummary) {
        let mut known = self.repositories.known.locked();
        known.insert(
            project.project_id.clone(),
            KnownRepository {
                identity: project.repository_identity.clone(),
                ..Default::default()
            },
        );
        self.hub().publish_env(&EnvEvent::ProjectUpserted {
            project: project.clone(),
        });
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
        repository_key: Option<String>,
    ) -> Result<ProjectSummary, RpcError> {
        let home = std::env::home_dir();
        let root = canonical_dir(&params.workspace_root, home.as_deref().map(Path::as_os_str))?
            .to_string_lossy()
            .into_owned();
        let name = params.name.unwrap_or_else(|| {
            Path::new(&root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.clone())
        });
        let tracked_folders = validate_tracked_folders(&root, params.tracked_folders)?;
        self.create_workspace_project(
            root,
            &name,
            params.default_agent_id.as_deref(),
            tracked_folders,
            repository_key.as_deref(),
        )
        .await
    }

    pub(super) async fn create_workspace_project(
        &self,
        root: String,
        name: &str,
        default_agent_id: Option<&str>,
        tracked_folders: Vec<ProjectTrackedFolder>,
        repository_key: Option<&str>,
    ) -> Result<ProjectSummary, RpcError> {
        let identity = self.git_at(Path::new(&root)).repository_identity().await;
        if let Some(key) = repository_key
            && identity.as_ref().map(RepositoryIdentity::checkout_key) != Some(key)
        {
            return Err(
                RpcError::new(ErrorCode::InvalidParams).with("reason", "repository_mismatch")
            );
        }
        let mut project = self.store().insert_project(
            ProjectId::new(),
            &root,
            name,
            default_agent_id,
            tracked_folders,
            now_ms(),
        )?;
        project.repository_identity = identity;
        self.publish_project(&project);
        Ok(project)
    }

    pub(crate) fn update_project(
        self: &Arc<Self>,
        params: ProjectUpdateParams,
    ) -> Result<(ProjectSummary, u64), RpcError> {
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
        if (name.is_some() || sparse.is_some() || params.tracked_folders.is_some())
            && existing.is_scratch()
        {
            return Err(scratch_refused());
        }
        if let Some(agent) = params.default_agent_id.as_deref().filter(|a| !a.is_empty())
            && !self.known_agent(agent)
        {
            return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent));
        }
        let tracked_folders = params
            .tracked_folders
            .map(|folders| {
                revalidate_tracked_folders(
                    &existing.workspace_root,
                    folders,
                    &existing.tracked_folders,
                )
            })
            .transpose()?;
        let mut known = self.repositories.known.locked();
        let mut project = self.store().update_project(
            &params.project_id,
            name,
            params.default_agent_id.as_deref(),
            sparse.as_ref().map(|value| value.as_deref()),
            tracked_folders.as_deref(),
            now_ms(),
        )?;
        self.check_repository(&mut known, &mut project);
        let seq = self.hub().publish_env(&EnvEvent::ProjectUpserted {
            project: project.clone(),
        });
        Ok((project, seq))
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
        let threads = self.threads_to_delete(project_id, force)?;
        if threads.iter().any(|thread| thread.worktree_setup.is_some()) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        for thread in &threads {
            self.stop_runtime(&thread.thread_id).await;
            self.terminals.close_thread(&thread.thread_id);
        }
        self.discard_project_clone(project_id).await;
        self.threads_to_delete(project_id, force)?;
        self.store().remove_project(project_id)?;
        self.repositories.known.locked().remove(project_id);
        self.clean_up_deleted_threads();
        self.hub().publish_env(&EnvEvent::ProjectRemoved {
            project_id: project_id.clone(),
        });
        Ok(project)
    }

    fn threads_to_delete(
        &self,
        project_id: &ProjectId,
        force: bool,
    ) -> Result<Vec<ThreadSummary>, RpcError> {
        let threads = self.store().project_threads(project_id)?;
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
        for thread in self.store().project_threads(&project.project_id)? {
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

pub(super) fn validate_tracked_folders(
    workspace_root: &str,
    folders: Vec<ProjectTrackedFolder>,
) -> Result<Vec<ProjectTrackedFolder>, RpcError> {
    revalidate_tracked_folders(workspace_root, folders, &[])
}

fn revalidate_tracked_folders(
    workspace_root: &str,
    mut folders: Vec<ProjectTrackedFolder>,
    stored: &[ProjectTrackedFolder],
) -> Result<Vec<ProjectTrackedFolder>, RpcError> {
    let invalid = |reason| {
        RpcError::new(ErrorCode::InvalidParams)
            .with("field", "trackedFolders")
            .with("reason", reason)
    };
    if folders.is_empty() {
        return Ok(folders);
    }
    if folders.len() > PROJECT_TRACKED_FOLDERS_MAX {
        return Err(invalid("too_many_folders").with("max", PROJECT_TRACKED_FOLDERS_MAX));
    }
    let home = std::env::home_dir();
    let home = home.as_deref().map(Path::as_os_str);
    let root =
        canonical_dir(workspace_root, home).unwrap_or_else(|_| PathBuf::from(workspace_root));
    let mut seen = HashSet::new();
    for (index, folder) in folders.iter_mut().enumerate() {
        let name = folder.name.trim();
        if name.is_empty() || name.chars().count() > PROJECT_TRACKED_FOLDER_NAME_MAX {
            return Err(invalid("invalid_folder_name")
                .with("index", index)
                .with("max", PROJECT_TRACKED_FOLDER_NAME_MAX));
        }
        let path_error = |reason| {
            invalid(reason)
                .with("index", index)
                .with("path", folder.path.as_str())
        };
        if folder.path.trim().is_empty() {
            return Err(path_error("invalid_folder_path"));
        }
        let real = match canonical_dir(&folder.path, home) {
            Ok(real) => real,
            Err(_) if stored.iter().any(|kept| kept.path == folder.path) => {
                if !seen.insert(PathBuf::from(&folder.path)) {
                    return Err(path_error("duplicate_folder"));
                }
                folder.name = name.to_owned();
                continue;
            }
            Err(_) => return Err(path_error("invalid_folder_path")),
        };
        if real.to_str().is_none() {
            return Err(path_error("invalid_folder_path"));
        }
        if real == root {
            return Err(path_error("workspace_root"));
        }
        if !seen.insert(real.clone()) {
            return Err(path_error("duplicate_folder"));
        }
        let path = std::path::absolute(s1_provider::expand_home_in(&folder.path, home))
            .map_err(|_| path_error("invalid_folder_path"))?;
        folder.path = if path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
        {
            real
        } else {
            path
        }
        .into_os_string()
        .into_string()
        .map_err(|_| path_error("invalid_folder_path"))?;
        folder.name = name.to_owned();
    }
    Ok(folders)
}

fn canonical_dir(path: &str, home: Option<&std::ffi::OsStr>) -> Result<PathBuf, RpcError> {
    let expanded = s1_provider::expand_home_in(path, home);
    let canonical = canonicalize(expanded).map_err(|_| RpcError::not_found("directory", path))?;
    if !canonical.is_dir() {
        return Err(RpcError::invalid_params(
            "workspace_root is not a directory",
        ));
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::git::repo::git;
    use crate::store::Store;
    use s1_provider::{AgentRegistry, Env};

    #[test]
    fn tracked_folders_validate_names_paths_and_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let base = canonicalize(tmp.path()).unwrap();
        let root = base.join("workspace");
        let inside = root.join("docs");
        let outside = base.join("shared");
        let file = base.join("file");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(&file, "").unwrap();
        let root_text = root.to_str().unwrap();
        let folder = |path: &Path, name: &str| ProjectTrackedFolder {
            path: path.to_str().unwrap().into(),
            name: name.into(),
        };
        let max_name = "界".repeat(PROJECT_TRACKED_FOLDER_NAME_MAX);
        let valid = vec![folder(&inside, "  Docs "), folder(&outside, &max_name)];
        let validated = validate_tracked_folders(root_text, valid).unwrap();
        assert_eq!(
            validated,
            [folder(&inside, "Docs"), folder(&outside, &max_name)]
        );
        let long = format!("{max_name}界");
        for (input, reason, index) in [
            (
                vec![folder(&outside, "Extra"); PROJECT_TRACKED_FOLDERS_MAX + 1],
                "too_many_folders",
                None,
            ),
            (vec![folder(&outside, " ")], "invalid_folder_name", Some(0)),
            (
                vec![folder(&outside, &long)],
                "invalid_folder_name",
                Some(0),
            ),
            (
                vec![folder(Path::new(""), "Blank path")],
                "invalid_folder_path",
                Some(0),
            ),
            (vec![folder(&file, "File")], "invalid_folder_path", Some(0)),
            (
                vec![folder(&base.join("missing"), "Missing")],
                "invalid_folder_path",
                Some(0),
            ),
            (vec![folder(&root, "Workspace")], "workspace_root", Some(0)),
            (
                vec![folder(&outside, "First"), folder(&outside, "Second")],
                "duplicate_folder",
                Some(1),
            ),
        ] {
            let error = validate_tracked_folders(root_text, input).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidParams);
            assert_eq!(error.params["field"], "trackedFolders");
            assert_eq!(error.params["reason"], reason);
            assert_eq!(
                error
                    .params
                    .get("index")
                    .and_then(serde_json::Value::as_u64),
                index
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn tracked_folder_aliases_are_kept_but_duplicate_targets_are_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let base = canonicalize(tmp.path()).unwrap();
        let root = base.join("workspace");
        let shared = base.join("shared");
        let alias = base.join("alias");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&shared).unwrap();
        std::os::unix::fs::symlink(&shared, &alias).unwrap();
        let folder = ProjectTrackedFolder {
            path: alias.to_str().unwrap().into(),
            name: "Shared".into(),
        };
        let root = root.to_str().unwrap();
        assert_eq!(
            validate_tracked_folders(root, vec![folder.clone()])
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&folder)
        );
        let real = ProjectTrackedFolder {
            path: shared.to_str().unwrap().into(),
            ..folder.clone()
        };
        assert_eq!(
            validate_tracked_folders(root, vec![folder, real])
                .unwrap_err()
                .params["reason"],
            "duplicate_folder"
        );
    }

    #[test]
    fn an_update_keeps_saved_folders_that_went_missing_but_rejects_new_missing_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let base = canonicalize(tmp.path()).unwrap();
        let root = base.join("workspace");
        let gone = base.join("gone");
        let added = base.join("added");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&added).unwrap();
        let folder = |path: &Path, name: &str| ProjectTrackedFolder {
            path: path.to_str().unwrap().into(),
            name: name.into(),
        };
        let stored = [folder(&gone, "Gone")];
        let root = root.to_str().unwrap();
        let wanted = vec![folder(&gone, "Gone"), folder(&added, "Added")];
        assert_eq!(
            revalidate_tracked_folders(root, wanted.clone(), &stored).unwrap(),
            wanted
        );
        assert_eq!(
            revalidate_tracked_folders(root, vec![folder(&gone, "Gone")], &[])
                .unwrap_err()
                .params["reason"],
            "invalid_folder_path"
        );
        assert_eq!(
            revalidate_tracked_folders(
                root,
                vec![folder(&gone, "Gone"), folder(&gone, "Again")],
                &stored
            )
            .unwrap_err()
            .params["reason"],
            "duplicate_folder"
        );
    }

    #[tokio::test]
    async fn a_checkout_must_match_its_own_remote_before_it_can_be_registered() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Launcher::new(AgentRegistry::empty(), Env::new());
        let engine = Engine::new(store.clone(), Arc::new(launcher), "test");
        let params = ProjectCreateParams {
            workspace_root: root.to_string_lossy().into_owned(),
            name: None,
            default_agent_id: None,
            tracked_folders: vec![],
        };
        let add = |repo: &str| {
            engine.create_project(params.clone(), Some(format!("github.com/{repo}/atlas")))
        };
        assert_eq!(
            add("owner").await.unwrap_err().params["reason"],
            "repository_mismatch"
        );
        git(root, &["init", "--quiet"]).await.unwrap();
        for (name, repo) in [("origin", "fork"), ("upstream", "owner")] {
            git(
                root,
                &[
                    "remote",
                    "add",
                    name,
                    &format!("https://github.com/{repo}/atlas.git"),
                ],
            )
            .await
            .unwrap();
        }
        assert_eq!(
            add("owner").await.unwrap_err().params["reason"],
            "repository_mismatch"
        );
        assert!(store.projects().unwrap().is_empty());
        let added = add("fork").await.unwrap();
        assert_eq!(
            added.repository_identity.unwrap().checkout_key(),
            "github.com/fork/atlas"
        );
    }

    #[tokio::test]
    async fn subscriptions_share_probes_and_refresh_changed_grouping_without_reverting_a_rename() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "--quiet"]).await.unwrap();
        git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/group.git",
            ],
        )
        .await
        .unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let project = store
            .create_project(root.to_str().unwrap(), "old", None, 1)
            .unwrap();
        let id = &project.project_id;
        let launcher = Launcher::new(AgentRegistry::empty(), Env::new());
        let engine = Engine::new(store.clone(), Arc::new(launcher), "test");
        let mut events = engine.hub().subscribe_env();
        let held = engine
            .repositories
            .queries
            .acquire_many(REPOSITORY_QUERIES as u32)
            .await
            .unwrap();
        assert_eq!(
            engine.live_projects().unwrap(),
            std::slice::from_ref(&project)
        );
        let lookup = engine.repositories.known.locked()[id].checking.clone();
        assert_eq!(
            engine.live_projects().unwrap(),
            std::slice::from_ref(&project)
        );
        assert!(lookup.ptr_eq(&engine.repositories.known.locked()[id].checking));
        store
            .update_project(id, Some("new"), None, None, None, 2)
            .unwrap();
        drop(held);
        let event =
            async |events: &mut tokio::sync::broadcast::Receiver<s1_protocol::rpc::EventFrame>| {
                let frame = tokio::time::timeout(std::time::Duration::from_secs(10), events.recv())
                    .await
                    .unwrap()
                    .unwrap();
                let Some(EnvEvent::ProjectUpserted { project }) = frame.env_event() else {
                    panic!("missing project update")
                };
                project
            };
        let updated = event(&mut events).await;
        assert_eq!(updated.name, "new");
        let identity = updated.repository_identity.clone().unwrap();
        assert_eq!(identity.canonical_key, "github.com/example/group");
        git(root, &["remote", "remove", "origin"]).await.unwrap();
        assert_eq!(engine.live_projects().unwrap(), [updated]);
        assert!(event(&mut events).await.repository_identity.is_none());
        let held = engine
            .repositories
            .queries
            .acquire_many(REPOSITORY_QUERIES as u32)
            .await
            .unwrap();
        engine.live_projects().unwrap();
        let older = engine.repositories.known.locked()[id]
            .checking
            .upgrade()
            .unwrap();
        engine.publish_project(&project);
        let seq = engine.hub().env_seq();
        engine.apply_repository(id, Some(identity), Some(&older));
        assert_eq!(engine.hub().env_seq(), seq);
        drop(held);
    }

    #[test]
    fn canonical_dir_expands_tilde_paths_only() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("app")).unwrap();
        let real = canonicalize(home.path()).unwrap();
        let home_dir = Some(home.path().as_os_str());
        assert_eq!(canonical_dir("~", home_dir).unwrap(), real);
        assert_eq!(canonical_dir("~/app", home_dir).unwrap(), real.join("app"));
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
        assert_eq!(canonical_dir(&leading, None).unwrap(), Path::new(&leading));
        #[cfg(not(windows))]
        {
            std::fs::create_dir(real.join("repo ")).unwrap();
            let spaced = real.join("repo ").display().to_string();
            assert_eq!(canonical_dir(&spaced, None).unwrap(), Path::new(&spaced));
            let missing = real.join("app ").display().to_string();
            std::fs::create_dir(real.join("app")).unwrap();
            assert!(canonical_dir(&missing, None).is_err());
        }
    }
}
