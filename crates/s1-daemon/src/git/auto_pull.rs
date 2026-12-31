use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ProjectId;
use s1_protocol::settings::GitSettings;
use s1_protocol::workbench::{GitPullResult, GitPullStatus};
use s1_protocol::{ErrorCode, EventFrame, RpcError};
use tokio::sync::broadcast;
use tokio::task::JoinSet;

use super::porcelain::{parse_branch, parse_status};
use super::{Git, RemoteLookup, background_fetch};
use crate::engine::Engine;
use crate::runtime::Shared;
use crate::store::StoreResult;
use crate::worktree::directory::real_location;

const PROJECT_CONCURRENCY: usize = 4;

impl Engine {
    pub fn start_project_auto_pull(self: &Arc<Self>) {
        let shared = self.runtime_shared().clone();
        let mut closing = self.closing();
        tokio::spawn(async move {
            tokio::select! {
                _ = closing.wait_for(|closing| *closing) => {}
                () = run_projects(&shared) => {}
            }
        });
    }
}

fn enabled_checkouts(
    shared: &Shared,
    settings: &GitSettings,
) -> StoreResult<Vec<(PathBuf, ProjectId)>> {
    if settings.automatic_git_fetch_interval.0 == 0
        || (!settings.default_auto_pull && settings.project_settings_overrides.is_empty())
    {
        return Ok(Vec::new());
    }
    Ok(shared
        .store
        .projects()?
        .into_iter()
        .filter(|project| !project.is_scratch() && settings.auto_pull(&project.project_id))
        .filter_map(|project| {
            let root = real_location(Path::new(&project.workspace_root))?;
            Some((root, project.project_id))
        })
        .collect())
}

async fn run_projects(shared: &Shared) {
    let mut events = shared.hub.subscribe_env();
    loop {
        let interval = Duration::from_millis(
            shared
                .launcher
                .settings()
                .get()
                .git
                .automatic_git_fetch_interval
                .0,
        );
        if !interval.is_zero()
            && let Err(error) = poll_projects(shared, interval).await
        {
            tracing::warn!(%error, "could not load automatic pull projects");
        }
        tokio::select! {
            () = tokio::time::sleep(interval), if !interval.is_zero() => {}
            changed = project_policy_changed(&mut events) => {
                if !changed {
                    return;
                }
            }
        }
    }
}

async fn project_policy_changed(events: &mut broadcast::Receiver<EventFrame>) -> bool {
    loop {
        match events.recv().await {
            Ok(frame) => {
                if matches!(
                    frame.env_event(),
                    Some(
                        EnvEvent::SettingsChanged { .. }
                            | EnvEvent::ProjectUpserted { .. }
                            | EnvEvent::ProjectRemoved { .. }
                    )
                ) {
                    return true;
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => return true,
            Err(broadcast::error::RecvError::Closed) => return false,
        }
    }
}

async fn poll_projects(shared: &Shared, interval: Duration) -> StoreResult<()> {
    let settings = shared.launcher.settings().get();
    let roots: BTreeSet<_> = enabled_checkouts(shared, &settings.git)?
        .into_iter()
        .map(|(root, _)| root)
        .collect();
    let mut roots = roots.into_iter();
    let mut tasks = JoinSet::new();
    loop {
        while tasks.len() < PROJECT_CONCURRENCY
            && let Some(root) = roots.next()
        {
            let shared = shared.clone();
            tasks.spawn(async move {
                let path_env = shared.launcher.env().get("PATH").map(String::as_str);
                let git = Git::new(&root, path_env);
                background_fetch::poll_checkout(&shared, &root, &git, interval).await;
            });
        }
        match tasks.join_next().await {
            Some(Ok(())) => {}
            Some(Err(error)) => tracing::warn!(%error, "automatic project pull task stopped"),
            None => return Ok(()),
        }
    }
}

pub(super) async fn maybe_pull(
    shared: &Shared,
    git: &Git,
    branch: &str,
    fetched_remote: &str,
) -> Result<Option<(ProjectId, GitPullResult)>, RpcError> {
    let settings = shared.launcher.settings().get();
    let project = enabled_checkouts(shared, &settings.git)?
        .into_iter()
        .find_map(|(root, project)| (root == git.root).then_some(project));
    let (Some(project), Some(engine)) = (project, shared.engine.upgrade()) else {
        return Ok(None);
    };
    let _checkout = shared.checkout_lock(&git.root).lock_owned().await;
    if let Err(error) = engine.assert_checkout_idle(&git.root, None).await {
        return if error.code == ErrorCode::ThreadBusy {
            Ok(None)
        } else {
            Err(error)
        };
    }
    if !git
        .default_branch(RemoteLookup::LocalRefs)
        .await
        .is_ok_and(|default| default.name == branch)
        || git.upstream_remote(branch).await?.as_deref() != Some(fetched_remote)
    {
        return Ok(None);
    }
    let status = git.checkout_status().await?;
    let refs = parse_branch(&status);
    let Some(upstream) = refs.upstream else {
        return Ok(None);
    };
    if refs.head.as_deref() != Some(branch)
        || refs.ahead != 0
        || refs.behind == 0
        || !parse_status(&status, "").files.is_empty()
    {
        return Ok(None);
    }
    let Some(before) = git.head().await else {
        return Ok(None);
    };
    let oid = git.resolve("@{upstream}").await?;
    if git.checked_out_branch().await?.as_deref() != Some(branch) {
        return Ok(None);
    }
    let settings = shared.launcher.settings().get();
    if !enabled_checkouts(shared, &settings.git)?
        .iter()
        .any(|(root, id)| root == &git.root && id == &project)
    {
        return Ok(None);
    }
    let result = git
        .integrate_pull(&before, &oid, branch.to_owned(), upstream)
        .await?;
    Ok((result.status == GitPullStatus::Pulled).then_some((project, result)))
}
