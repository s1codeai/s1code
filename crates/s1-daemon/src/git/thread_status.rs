use std::collections::HashMap;
use std::path::{Path, PathBuf};

use s1_protocol::RpcError;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::{GitStatus, ProjectSummary, ThreadSummary};
use tokio::sync::OwnedMutexGuard;

use super::{Git, branch_name, git_failed, repo};
use crate::forge::pull_requests::Repository;
use crate::runtime::{Shared, checkout_of};
use crate::worktree::{directory::real_location, registration};

#[derive(Clone)]
pub(super) enum CheckoutHead {
    NoRepository,
    Repository(Option<String>),
}

pub(super) fn watch_root(thread: &ThreadSummary, project: &ProjectSummary) -> Option<PathBuf> {
    real_location(&watch_path(thread, project)?)
}

fn watch_path(thread: &ThreadSummary, project: &ProjectSummary) -> Option<PathBuf> {
    if thread.worktree_removed || thread.worktree_setup.is_some() || project.is_scratch() {
        return None;
    }
    Some(checkout_of(thread, &project.workspace_root))
}

fn uses_fake_status(shared: &Shared, thread: &ThreadSummary) -> bool {
    thread.worktree_path.is_none()
        && shared
            .launcher
            .spec(&thread.agent_id)
            .is_some_and(|spec| spec.kind == s1_protocol::model::AgentKind::Fake)
}

async fn registered_checkout(
    shared: &Shared,
    root: &Path,
    project_root: &Path,
) -> Result<bool, RpcError> {
    if root == project_root {
        return Ok(true);
    }
    let common = repo::common_dir(project_root).await.ok();
    let admin = common
        .as_deref()
        .and_then(|common| registration::admin_directory(root, common));
    let provision = shared.store.worktree_provision(root)?;
    Ok(admin.is_some_and(|admin| {
        provision
            .as_ref()
            .is_none_or(|owner| registration::has_provision(&admin, &owner.identity))
    }))
}

async fn watched_members(shared: &Shared, root: &Path) -> Result<Vec<ThreadSummary>, RpcError> {
    let projects: HashMap<_, _> = shared
        .store
        .projects()?
        .into_iter()
        .map(|project| (project.project_id.clone(), project))
        .collect();
    let mut members = Vec::new();
    let mut matches = HashMap::new();
    for thread in shared.store.threads()? {
        let Some(project) = projects.get(&thread.project_id) else {
            continue;
        };
        let Some(path) = watch_path(&thread, project) else {
            continue;
        };
        let key = (&project.project_id, thread.worktree_path.clone());
        let valid = match matches.get(&key) {
            Some(valid) => *valid,
            None => {
                let valid = real_location(&path).as_deref() == Some(root)
                    && (thread.worktree_path.is_none()
                        || registered_checkout(shared, &path, Path::new(&project.workspace_root))
                            .await?);
                matches.insert(key, valid);
                valid
            }
        };
        if valid {
            members.push(thread);
        }
    }
    Ok(members)
}

impl Git {
    pub(super) async fn checked_out_branch(&self) -> Result<Option<String>, RpcError> {
        let args = ["symbolic-ref", "--quiet", "HEAD"];
        let output = self
            .run(&args, self.command(&args).allow_non_zero_exit())
            .await?;
        match output.code {
            0 => output
                .stdout_text()
                .trim_end_matches('\n')
                .strip_prefix("refs/heads/")
                .map(|branch| Some(branch.to_owned()))
                .ok_or_else(|| git_failed(&args)),
            1 => Ok(None),
            _ => Err(git_failed(&args)),
        }
    }
}

impl crate::engine::Engine {
    pub(crate) async fn checked_out_branch(
        &self,
        worktree: &Path,
        recorded: Option<&str>,
    ) -> Option<String> {
        let branch = repo::current_branch(worktree).await?;
        if recorded != Some(branch.as_str())
            && let Some(root) = repo::toplevel(worktree).await
        {
            let _checkout = self.checkout_lock(&root).lock_owned().await;
            let git = self.git_at(&root);
            if let Err(error) = publish_checkout_branch(self.runtime_shared(), &root, &git).await {
                tracing::warn!(path = %root.display(), %error, "could not publish the checked-out branch");
            }
        }
        Some(branch)
    }
}

pub(super) async fn publish_checkout_branch(
    shared: &Shared,
    root: &Path,
    git: &Git,
) -> Result<CheckoutHead, RpcError> {
    let members = watched_members(shared, root).await?;
    let branch = git.checked_out_branch().await?;
    for member in members {
        let mut status = member.git_status.clone().unwrap_or_default();
        if status.branch != branch {
            status = GitStatus {
                branch: branch.clone(),
                dirty_files: status.dirty_files,
                has_primary_remote: status.has_primary_remote,
                refs_revision: status.refs_revision,
                ..GitStatus::default()
            };
        }
        record(
            shared,
            &member,
            branch.as_deref().or(member.branch.as_deref()),
            Some(&status),
        )?;
    }
    Ok(CheckoutHead::Repository(branch))
}

pub(super) async fn refresh_checkout(
    shared: &Shared,
    root: &Path,
    git: &Git,
    observed: &CheckoutHead,
    revision: Option<u64>,
) -> Result<(), RpcError> {
    let members = watched_members(shared, root).await?;
    let mut status = git.live_status().await?;
    if let Some(status) = &mut status {
        status.refs_revision = revision;
    }
    if let Some(status) = status.as_mut()
        && let Some(repo) = pull_request_repository(git, status).await
    {
        attach_pull_request(shared, &repo, status, &members).await;
    }
    let _reservation = shared.checkout_lock(root).lock_owned().await;
    let current = match (observed, &status) {
        (CheckoutHead::Repository(branch), Some(status)) if *branch == status.branch => {
            git.checked_out_branch().await? == *branch
        }
        (CheckoutHead::NoRepository, None) => !git.is_repo().await?,
        (CheckoutHead::Repository(_), Some(_) | None) | (CheckoutHead::NoRepository, Some(_)) => {
            false
        }
    };
    if current {
        for member in members {
            if status.is_some() || !uses_fake_status(shared, &member) {
                record(shared, &member, member.branch.as_deref(), status.as_ref())?;
            }
        }
    }
    Ok(())
}

fn record(
    shared: &Shared,
    thread: &ThreadSummary,
    branch: Option<&str>,
    status: Option<&GitStatus>,
) -> Result<(), RpcError> {
    let mut status = status.cloned();
    if let Some(status) = &mut status {
        status.refs_revision = status.refs_revision.max(
            thread
                .git_status
                .as_ref()
                .and_then(|previous| previous.refs_revision),
        );
    }
    if let Some(updated) = shared
        .store
        .record_git_status(thread, branch, status.as_ref())?
    {
        shared.hub.thread_upserted(&updated);
    }
    Ok(())
}

pub(crate) async fn refresh_thread(
    shared: &Shared,
    id: &ThreadId,
) -> Result<Option<GitStatus>, RpcError> {
    refresh_thread_reserved(shared, id, None).await
}

pub(crate) async fn refresh_thread_reserved(
    shared: &Shared,
    id: &ThreadId,
    reservation: Option<OwnedMutexGuard<()>>,
) -> Result<Option<GitStatus>, RpcError> {
    let thread = shared.store.thread(id)?;
    if thread.worktree_removed {
        return Ok(None);
    }
    let project = shared.store.project(&thread.project_id)?;
    let path = thread
        .worktree_path
        .as_ref()
        .unwrap_or(&project.workspace_root);
    let root = PathBuf::from(path);
    let env_path = shared.launcher.env().get("PATH").map(String::as_str);
    let git = Git::new(&root, env_path);
    let fake_status = uses_fake_status(shared, &thread);
    let members = if thread.worktree_path.is_some() {
        if !registered_checkout(shared, &root, Path::new(&project.workspace_root)).await? {
            return Ok(None);
        }
        shared
            .store
            .threads()?
            .into_iter()
            .filter(|member| {
                !member.worktree_removed
                    && member
                        .worktree_path
                        .as_deref()
                        .is_some_and(|path| same_checkout(Path::new(path), &root))
            })
            .collect::<Vec<_>>()
    } else {
        vec![thread]
    };
    let mut status = git.live_status().await?;
    if status.is_none() && fake_status {
        return Ok(shared.store.thread(id)?.git_status);
    }
    let _reservation = if let Some(status) = status.as_mut()
        && let Some(repo) = pull_request_repository(&git, status).await
    {
        let lock = reservation
            .as_ref()
            .map(|guard| OwnedMutexGuard::mutex(guard).clone());
        drop(reservation);
        attach_pull_request(shared, &repo, status, &members).await;
        match lock {
            Some(lock) => Some(lock.lock_owned().await),
            None => None,
        }
    } else {
        reservation
    };
    let live_branch = status.as_ref().and_then(|status| status.branch.as_deref());
    let mut updates = Vec::with_capacity(members.len());
    let mut branches = HashMap::new();
    for member in &members {
        let recorded = member.branch.as_deref();
        let mut branch = resolved_branch(recorded, live_branch);
        if member.worktree_path.is_some()
            && recorded != branch
            && let Some(name) = recorded
        {
            let exists = match branches.get(name) {
                Some(exists) => *exists,
                None => {
                    let exists = repo::has_commit(&root, &format!("refs/heads/{name}")).await;
                    branches.insert(name, exists);
                    exists
                }
            };
            if exists {
                branch = recorded;
            }
        }
        updates.push((member, branch));
    }
    if let Some(status) = &status
        && git.checked_out_branch().await? != status.branch
    {
        return Ok(shared.store.thread(id)?.git_status);
    }
    for (member, branch) in updates {
        record(shared, member, branch, status.as_ref())?;
    }
    Ok(shared.store.thread(id)?.git_status)
}

async fn pull_request_repository(git: &Git, status: &GitStatus) -> Option<Repository> {
    status.branch.as_ref()?;
    git.github_repository().await
}

async fn attach_pull_request(
    shared: &Shared,
    repo: &Repository,
    status: &mut GitStatus,
    members: &[ThreadSummary],
) {
    let Some(branch) = status.branch.as_deref() else {
        return;
    };
    let Some(engine) = shared.engine.upgrade() else {
        return;
    };
    status.pr = match engine.branch_pull_request(repo, branch).await {
        Ok(pr) => pr.map(Box::new),
        Err(error) => {
            tracing::debug!(reason = %error.reason(), "could not read branch pull request");
            status.pr_lookup_failed = true;
            members
                .iter()
                .filter_map(|thread| thread.git_status.as_ref()?.pr.as_ref())
                .find(|pr| {
                    pr.head_ref == branch
                        && crate::forge::pull_requests::parse_identity(&pr.url).is_some_and(
                            |identity| identity.key.matches(&repo.identity(pr.number).key),
                        )
                })
                .cloned()
        }
    };
}

fn same_checkout(path: &Path, root: &Path) -> bool {
    path == root || real_location(path).is_some_and(|path| real_location(root) == Some(path))
}

fn resolved_branch<'a>(stored: Option<&'a str>, live: Option<&'a str>) -> Option<&'a str> {
    match (stored, live) {
        (Some(stored), Some(live))
            if !branch_name::is_temporary(stored) && branch_name::is_temporary(live) =>
        {
            Some(stored)
        }
        (_, Some(live)) => Some(live),
        (stored, None) => stored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shared_worktree_refresh_rechecks_recorded_branches_on_the_next_request() {
        use std::sync::Arc;

        use crate::agent::launcher::Launcher;
        use crate::checkpoint::snapshot::tests::{git, repository};
        use crate::engine::Engine;
        use crate::store::{Store, fixtures};
        use s1_provider::{AgentRegistry, Env};

        let project = repository(true).await;
        let home = tempfile::tempdir().unwrap();
        let path = real_location(home.path()).unwrap().join("checkout");
        let checkout = path.to_str().unwrap();
        git(project.path(), &["worktree", "add", "-b", "live", checkout]).await;
        git(project.path(), &["branch", "topic"]).await;
        let store = Arc::new(Store::open_in_memory().unwrap());
        let engine = Engine::new(
            store.clone(),
            Arc::new(Launcher::new(AgentRegistry::empty(), Env::new())),
            "shared-checkout",
        );
        let shared = engine.runtime_shared();
        let summary = store
            .create_project(project.path().to_str().unwrap(), "project", None, 0)
            .unwrap();
        let new = fixtures::new_thread(summary.project_id);
        let mut ids = Vec::new();
        for branch in ["topic", "missing", "topic"] {
            let id = store.create_thread(new.clone(), 1).unwrap().thread_id;
            store.set_worktree(&id, checkout, Some(branch)).unwrap();
            ids.push(id);
        }
        assert_eq!(
            watched_members(shared, &path).await.unwrap().len(),
            ids.len()
        );
        refresh_thread(shared, &ids[0]).await.unwrap();
        for (id, expected) in ids.iter().zip(["topic", "live", "topic"]) {
            let member = store.thread(id).unwrap();
            assert_eq!(member.branch.as_deref(), Some(expected));
            assert_eq!(member.git_status.unwrap().branch.as_deref(), Some("live"));
        }
        git(project.path(), &["branch", "-d", "topic"]).await;
        refresh_thread(shared, &ids[0]).await.unwrap();
        for id in ids {
            assert_eq!(store.thread(&id).unwrap().branch.as_deref(), Some("live"));
        }
        store.worktree_removed(&[checkout.to_owned()]).unwrap();
        assert!(watched_members(shared, &path).await.unwrap().is_empty());
    }

    #[test]
    fn matches_checkout_paths_with_different_spellings() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("checkout");
        std::fs::create_dir(&root).unwrap();
        let alias = root.join("..").join("checkout");
        assert!(same_checkout(&alias, &root));
        assert!(!same_checkout(parent.path(), &root));
    }

    #[test]
    fn preserves_semantic_names_when_live_status_is_detached_or_temporary() {
        assert_eq!(
            resolved_branch(Some("s1code/fix-parser"), None),
            Some("s1code/fix-parser")
        );
        assert_eq!(
            resolved_branch(Some("s1code/fix-parser"), Some("s1code/deadbeef")),
            Some("s1code/fix-parser")
        );
        assert_eq!(
            resolved_branch(Some("s1code/deadbeef"), Some("s1code/fix-parser")),
            Some("s1code/fix-parser")
        );
        assert_eq!(resolved_branch(None, Some("main")), Some("main"));
    }
}
