use super::*;
use futures::stream::{self, StreamExt};
use wire::{Answer, Operation, Project};

pub(super) fn eligible(engine: &Engine, thread: &ThreadSummary) -> Result<(), Problem> {
    if engine
        .store()
        .cloud_host(&thread.thread_id)
        .map_err(storage)?
        .is_some()
    {
        return Err(Problem::CloudWorkspace);
    }
    if thread.archived
        || thread.worktree_setup.is_some()
        || thread.worktree_removed
        || thread
            .handoff
            .as_ref()
            .is_some_and(|s| s.phase.active() || s.phase == Phase::Moved)
    {
        return Err(Problem::Busy);
    }
    if engine
        .store()
        .peer_session_for_thread(&thread.thread_id)
        .map_err(storage)?
        .is_some()
    {
        return Err(Problem::Fenced);
    }
    Ok(())
}

pub(super) async fn projects(engine: &Engine) -> Result<Answer, Problem> {
    let projects = engine.store().projects().map_err(storage)?;
    let result = stream::iter(projects.into_iter().filter(|p| !p.is_scratch()))
        .map(|project| async move {
            let repository = engine
                .git_at(Path::new(&project.workspace_root))
                .repository_identity()
                .await
                .map(|r| r.canonical_key);
            Project {
                choice: Choice {
                    id: project.project_id,
                    name: project.name,
                    root: project.workspace_root,
                },
                repository,
            }
        })
        .buffered(6)
        .collect()
        .await;
    Ok(Answer::Projects(result))
}

pub(super) struct Source {
    pub project: ProjectSummary,
    pub scratch: bool,
    identity: Option<String>,
}

pub(super) async fn source(engine: &Engine, thread: &ThreadSummary) -> Result<Source, Problem> {
    let project = engine
        .store()
        .project(&thread.project_id)
        .map_err(storage)?;
    let path = crate::runtime::checkout_of(thread, &project.workspace_root);
    if project.is_scratch()
        && (path.parent() != Some(Path::new(&project.workspace_root))
            || !path.symlink_metadata().is_ok_and(|m| m.is_dir()))
    {
        return Err(Problem::UnsafeFolder);
    }
    if !crate::git::repo::has_commit(&path, "HEAD").await {
        if !project.is_scratch() {
            return Err(Problem::NotRepository);
        }
        return Ok(Source {
            project,
            scratch: true,
            identity: None,
        });
    }
    let identity = engine
        .git_at(&path)
        .repository_identity()
        .await
        .map(|repo| repo.canonical_key);
    Ok(Source {
        project,
        scratch: false,
        identity,
    })
}

async fn inspect(
    engine: &Engine,
    dest: &mut Destination,
    source: &Source,
    requested: Option<&ProjectId>,
) -> Result<(), Problem> {
    let route = wire::route(engine, &dest.environment_id).await?;
    let reply = route.send(engine, Operation::Projects, &[]).await?;
    let projects = match reply {
        Answer::Projects(projects) => projects,
        Answer::Refused(reason) => return Err(reason),
        Answer::Committed(_) => return Err(Problem::Incompatible),
    };
    if source.scratch {
        return Ok(());
    }
    for project in projects {
        if source.identity.is_none()
            || project.repository == source.identity
            || requested == Some(&project.choice.id)
        {
            dest.projects.push(project.choice);
        }
    }
    dest.selected = requested
        .filter(|id| dest.projects.iter().any(|item| &item.id == *id))
        .cloned()
        .or_else(|| {
            (source.identity.is_some() && dest.projects.len() == 1)
                .then(|| dest.projects[0].id.clone())
        });
    if dest.projects.is_empty() {
        return Err(Problem::Project);
    }
    Ok(())
}

pub(super) async fn target(
    engine: &Engine,
    link: Summary,
    source: &Source,
    requested: Option<&ProjectId>,
) -> Destination {
    let mut result = Destination {
        environment_id: link.environment_id,
        label: link.label,
        access: link.access,
        reason: None,
        projects: Vec::new(),
        selected: None,
    };
    result.reason = inspect(engine, &mut result, source, requested).await.err();
    result
}

pub(super) async fn options(engine: &Engine, input: OptionsRequest) -> Result<Options, Problem> {
    let id = &input.thread_id;
    let thread = engine.store().thread(id).map_err(storage)?;
    eligible(engine, &thread)?;
    let request = input
        .item_id
        .as_ref()
        .map(|item| cards::proposal(engine, id, item, ItemStatus::Pending))
        .transpose()?;
    if request.is_none()
        && (thread.status.is_busy() || engine.store().open_turn(id).map_err(storage)?.is_some())
    {
        return Err(Problem::Busy);
    }
    let source = source(engine, &thread).await?;
    let peers = &engine.remote.get().ok_or(Problem::Unavailable)?.peers;
    let links = peers.stored().map_err(wire::failed)?;
    let targets = stream::iter(links)
        .map(|link| {
            let requested = request
                .as_ref()
                .filter(|item| item.environment_id.as_ref() == Some(&link.summary.environment_id))
                .and_then(|item| item.project_id.as_ref());
            target(engine, link.summary, &source, requested)
        })
        .buffered(6)
        .collect()
        .await;
    Ok(Options {
        scratch: source.scratch,
        targets,
    })
}
