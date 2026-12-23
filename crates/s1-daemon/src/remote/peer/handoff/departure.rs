use super::*;
use crate::{git::handoff as checkout, store::DelegatedTask};
use s1_protocol::ids::TurnId;
use wire::{Answer, Contents, Message, Operation};

const CONTINUE: &str = "This conversation and its files have moved from another machine. Continue the work from where it stopped.";

fn check_children(engine: &Engine, thread: &ThreadSummary) -> Result<Vec<DelegatedTask>, Problem> {
    let tasks = engine
        .store()
        .tasks_for_parent(&thread.thread_id)
        .map_err(storage)?;
    if thread
        .background
        .iter()
        .any(|work| work.kind.always_holds())
        || tasks
            .iter()
            .any(|task| !task.status.is_terminal() || task.awaits_wake())
    {
        return Err(Problem::Children);
    }
    Ok(tasks)
}

pub(super) async fn start(
    engine: &Arc<Engine>,
    id: &ThreadId,
    environment_id: String,
    project_id: Option<ProjectId>,
    item_id: Option<ItemId>,
) -> Result<Option<String>, Problem> {
    let current = engine.store().thread(id).map_err(storage)?;
    targets::eligible(engine, &current)?;
    let source = targets::source(engine, &current).await?;
    let link = engine
        .remote
        .get()
        .ok_or(Problem::Unavailable)?
        .peers
        .existing(&environment_id, engine.clock().now_ms())
        .map_err(wire::failed)?;
    let request = item_id
        .as_ref()
        .map(|item| cards::proposal(engine, id, item, ItemStatus::Pending))
        .transpose()?;
    let suggested = request
        .as_ref()
        .filter(|r| r.environment_id.as_ref() == Some(&environment_id))
        .and_then(|r| r.project_id.as_ref());
    let target = targets::target(engine, link, &source, suggested).await;
    if let Some(reason) = target.reason {
        return Err(reason);
    }
    let project = match project_id.or(target.selected) {
        None if source.scratch => None,
        Some(chosen) if !source.scratch && target.projects.iter().any(|p| p.id == chosen) => {
            Some(chosen)
        }
        _unmatched => return Err(Problem::Project),
    };
    let (_, _reservation) = engine.reserve_thread(id).await.map_err(storage)?;
    let thread = engine.store().thread(id).map_err(storage)?;
    targets::eligible(engine, &thread)?;
    if thread.worktree_path != current.worktree_path
        || thread.project_id != current.project_id
        || thread.organization.configuration != current.organization.configuration
    {
        return Err(Problem::Changed);
    }
    let running = engine.store().open_turn(id).map_err(storage)?;
    let busy = thread.status.is_busy() || running.is_some();
    if busy {
        let item = item_id.as_ref().ok_or(Problem::Busy)?;
        let card = engine
            .store()
            .item(id, item)
            .map_err(storage)?
            .ok_or(Problem::Changed)?;
        if running.is_none_or(|r| r.id != card.turn_id || r.stop_requested) {
            return Err(Problem::Busy);
        }
    } else {
        check_children(engine, &thread)?;
    }
    let state = State {
        id: uuid::Uuid::new_v4().to_string(),
        environment_id,
        label: target.label,
        phase: if busy {
            Phase::Waiting
        } else {
            Phase::Preparing
        },
        project_id: project,
        item_id,
        other_thread: None,
        error: None,
        fenced: false,
        after_seq: current.last_seq,
    };
    change(engine, id, thread.handoff.as_deref(), Some(&state))?;
    spawn(engine, id);
    Ok((!busy).then_some(state.id))
}

fn history(
    engine: &Engine,
    id: &ThreadId,
    tasks: &[DelegatedTask],
) -> Result<Vec<Message>, Problem> {
    let mut messages = Vec::new();
    let mut bytes = 2;
    let mut add = |user: bool, text: &str, at: i64| {
        let message = Message {
            user,
            text: text.chars().take(MAX_TEXT).collect(),
            at,
        };
        bytes += serde_json::to_vec(&message).map_or(MAX_HISTORY, |v| v.len() + 1);
        if bytes > MAX_HISTORY || messages.len() >= MAX_MESSAGES {
            return false;
        }
        messages.push(message);
        true
    };
    for task in tasks.iter().take(100) {
        let report = format!(
            "Delegated task ({}) {}\n{}\n{}",
            task.status,
            task.title,
            task.task,
            task.summary.as_deref().unwrap_or("")
        );
        if !add(
            false,
            &report.chars().take(6000).collect::<String>(),
            task.updated_at,
        ) {
            break;
        }
    }
    engine
        .store()
        .visit_handoff_items(id, &TurnId::from_raw(""), |item| {
            if item.status != ItemStatus::Completed {
                return true;
            }
            match &item.body {
                ItemBody::UserMsg { text, .. }
                    if !text.trim().is_empty() && item.body.is_user_authored() =>
                {
                    add(true, text, item.created_at)
                }
                ItemBody::AgentMsg { text } if !text.trim().is_empty() => {
                    add(false, text, item.created_at)
                }
                _other => true,
            }
        })
        .map_err(storage)?;
    messages.reverse();
    Ok(messages)
}

async fn extra_folders(project: &ProjectSummary, path: &Path) -> Result<(), Problem> {
    let root = crate::git::repo::toplevel(path)
        .await
        .ok_or(Problem::NotRepository)?;
    for folder in &project.tracked_folders {
        let dir = Path::new(&folder.path);
        if !dir.try_exists().map_err(|_| Problem::TrackedFolders)? {
            continue;
        }
        let Some(other) = crate::git::repo::toplevel(dir).await else {
            continue;
        };
        if other == root {
            continue;
        }
        if crate::checkpoint::snapshot::clean_head(dir)
            .await
            .ok()
            .flatten()
            .is_none()
        {
            return Err(Problem::TrackedFolders);
        }
    }
    Ok(())
}

async fn package(
    engine: &Engine,
    thread: &ThreadSummary,
    state: &State,
    path: &Path,
    tasks: &[DelegatedTask],
) -> Result<(Vec<u8>, Option<checkout::Manifest>), Problem> {
    let source = targets::source(engine, thread).await?;
    if source.scratch != state.project_id.is_none() {
        return Err(Problem::Changed);
    }
    if source.scratch {
        let dir = path.to_owned();
        let root = source.project.workspace_root;
        let data = tokio::task::spawn_blocking(move || scratch::pack(Path::new(&root), &dir))
            .await
            .map_err(|_| Problem::Storage)?
            .map_err(|error| {
                if error.kind() == io::ErrorKind::FileTooLarge {
                    Problem::TooLarge
                } else {
                    Problem::UnsafeFolder
                }
            })?;
        return Ok((data, None));
    }
    engine
        .assert_checkout_idle(path, Some(&thread.thread_id))
        .await
        .map_err(|_| Problem::Busy)?;
    if thread.worktree_path.is_none() {
        extra_folders(&source.project, path).await?;
    }
    let mut extras = engine
        .store()
        .moved_branches(&thread.thread_id)
        .map_err(storage)?
        .into_iter()
        .map(|branch| checkout::Carry {
            branch,
            checkout: None,
        })
        .collect::<Vec<_>>();
    let mut folders = std::collections::BTreeSet::new();
    for id in tasks
        .iter()
        .filter_map(|task| task.child_thread_id.as_ref())
    {
        let child = engine.store().thread(id).map_err(storage)?;
        if child.status.is_busy() || engine.store().queue_len(id).map_err(storage)? > 0 {
            return Err(Problem::Children);
        }
        if !child.worktree_removed
            && let Some(folder) = child.worktree_path
            && Path::new(&folder) != path
            && folders.insert(folder.clone())
        {
            let label = crate::git::branch_name::sanitize_fragment(
                child.branch.as_deref().unwrap_or("subagent"),
            )
            .replace('/', "-");
            let prefix = state.id.get(..8).ok_or(Problem::Invalid)?;
            let branch = format!(
                "{}{prefix}/{}-{label}",
                checkout::MOVED_BRANCH_PREFIX,
                folders.len()
            );
            extras.push(checkout::Carry {
                branch,
                checkout: Some(folder.into()),
            });
        }
    }
    let bundle = checkout::pack(path, &extras).await?;
    Ok((bundle.bytes, Some(bundle.manifest)))
}

async fn prepare(
    engine: &Engine,
    thread: &ThreadSummary,
    state: &State,
    path: &Path,
) -> Result<(wire::Route, Contents, Vec<u8>), Problem> {
    let tasks = check_children(engine, thread)?;
    let (data, git) = package(engine, thread, state, path, &tasks).await?;
    let route = wire::route(engine, &state.environment_id).await?;
    let mode = route
        .access()
        .limit()
        .ok_or(Problem::ReadOnly)?
        .narrow(thread.permission_mode);
    let mut continuation = state
        .item_id
        .as_ref()
        .map(|item| cards::proposal(engine, &thread.thread_id, item, ItemStatus::Running))
        .transpose()?
        .and_then(|request| request.continuation_prompt)
        .unwrap_or_else(|| CONTINUE.to_owned());
    if git.as_ref().is_some_and(|bundle| bundle.lfs) {
        let notice = checkout::LFS_NOTICE;
        continuation = continuation
            .chars()
            .take(MAX_PROMPT - notice.chars().count())
            .collect();
        continuation.push_str(notice);
    }
    let contents = Contents {
        id: uuid::Uuid::parse_str(&state.id).map_err(|_| Problem::Invalid)?,
        source: engine
            .remote
            .get()
            .ok_or(Problem::Unavailable)?
            .identity
            .id
            .to_string(),
        thread: thread.thread_id.clone(),
        label: engine.name(),
        project: state.project_id.clone(),
        title: thread.title.clone(),
        agent: thread.agent_id.clone(),
        model: thread.model_id.clone(),
        effort: thread.effort.clone(),
        tier: thread.service_tier.clone(),
        mode,
        interaction: thread.interaction_mode,
        messages: history(engine, &thread.thread_id, &tasks)?,
        continuation,
        git,
    };
    Ok((route, contents, data))
}

fn finish(
    engine: &Engine,
    id: &ThreadId,
    state: &State,
    result: Result<ThreadId, Problem>,
) -> Result<(), Problem> {
    let mut next = state.clone();
    match result {
        Ok(target) => {
            next.phase = Phase::Moved;
            next.other_thread = Some(target);
            next.error = None;
        }
        Err(problem) => {
            next.phase = Phase::Failed;
            next.error = Some(problem);
        }
    }
    change(engine, id, Some(state), Some(&next))?;
    if next.phase == Phase::Moved {
        engine.reload(id);
    }
    Ok(())
}

async fn settle(engine: &Engine, id: &ThreadId) -> Result<bool, Problem> {
    let _flight = engine.reserve_request(&format!("depart:{id}")).await;
    let (path, guard) = engine.reserve_thread(id).await.map_err(storage)?;
    let thread = engine.store().thread(id).map_err(storage)?;
    let Some(mut state) = thread
        .handoff
        .as_deref()
        .filter(|s| s.phase.active())
        .cloned()
    else {
        return Ok(false);
    };
    let key = uuid::Uuid::parse_str(&engine.store().handoff_key(id, &state).map_err(storage)?)
        .map_err(|_| Problem::Storage)?;
    if state.phase == Phase::Waiting {
        if thread.status.is_busy() || engine.store().open_turn(id).map_err(storage)?.is_some() {
            return Ok(false);
        }
        let next = State {
            phase: Phase::Preparing,
            ..state.clone()
        };
        if let Err(reason) = change(engine, id, Some(&state), Some(&next)) {
            finish(engine, id, &state, Err(reason))?;
            return Ok(false);
        }
        state = next;
    }
    if state.phase == Phase::Preparing {
        let _slot = engine
            .remote
            .get()
            .ok_or(Problem::Unavailable)?
            .peers
            .sending
            .acquire()
            .await
            .map_err(|_| Problem::Interrupted)?;
        let (route, contents, bytes) = match prepare(engine, &thread, &state, &path).await {
            Ok(ready) => ready,
            Err(reason) => {
                finish(engine, id, &state, Err(reason))?;
                return Ok(false);
            }
        };
        let next = State {
            phase: Phase::Sending,
            ..state.clone()
        };
        change(engine, id, Some(&state), Some(&next))?;
        state = next;
        drop(guard);
        let sent = route
            .send(
                engine,
                Operation::Import {
                    key,
                    contents: Box::new(contents),
                },
                &bytes,
            )
            .await;
        match sent {
            Ok(Answer::Committed(target)) => {
                finish(engine, id, &state, Ok(target))?;
                return Ok(false);
            }
            Ok(Answer::Refused(reason)) => {
                finish(engine, id, &state, Err(reason))?;
                return Ok(false);
            }
            Ok(Answer::Projects(_)) | Err(_) => (),
        }
    } else {
        drop(guard)
    }
    if state.phase == Phase::Sending {
        let next = State {
            phase: Phase::Checking,
            ..state.clone()
        };
        change(engine, id, Some(&state), Some(&next))?;
        state = next;
    }
    let answer = match wire::route(engine, &state.environment_id).await {
        Ok(route) => route.send(engine, Operation::Confirm { key }, &[]).await,
        Err(reason) => Err(reason),
    };
    match answer {
        Ok(Answer::Committed(target)) => finish(engine, id, &state, Ok(target))?,
        Ok(Answer::Refused(Problem::Interrupted)) => {
            finish(engine, id, &state, Err(Problem::Interrupted))?
        }
        _unknown => return Ok(true),
    }
    Ok(false)
}

use crate::sync::LockExt;
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::mpsc;

#[derive(Default)]
pub(in crate::remote::peer) struct Workers(Mutex<HashMap<ThreadId, mpsc::Sender<()>>>);

impl Workers {
    fn start(&self, id: &ThreadId) -> Option<mpsc::Receiver<()>> {
        let mut jobs = self.0.locked();
        if let Some(sender) = jobs.get(id)
            && !matches!(
                sender.try_send(()),
                Err(mpsc::error::TrySendError::Closed(()))
            )
        {
            return None;
        }
        let (tx, rx) = mpsc::channel(1);
        jobs.insert(id.clone(), tx);
        Some(rx)
    }
    fn finish(&self, id: &ThreadId, refresh: &mut mpsc::Receiver<()>) -> bool {
        let mut jobs = self.0.locked();
        if refresh.try_recv().is_ok() {
            return false;
        }
        jobs.remove(id);
        true
    }
}

pub(super) fn spawn(engine: &Arc<Engine>, id: &ThreadId) {
    let Some(mut refresh) = engine
        .remote
        .get()
        .and_then(|origin| origin.peers.workers.start(id))
    else {
        return;
    };
    let host = engine.clone();
    let id = id.clone();
    tokio::spawn(async move {
        let Some(origin) = host.remote.get() else {
            return;
        };
        let mut closing = host.closing();
        let mut changes = origin.peers.changes.subscribe();
        let mut seconds = 3;
        while !*closing.borrow() {
            let attempt =
                tokio::select! {_=closing.changed()=>return,result=settle(&host,&id)=>result};
            match attempt {
                Ok(false) | Err(Problem::Changed) => {
                    if origin.peers.workers.finish(&id, &mut refresh) {
                        return;
                    }
                    continue;
                }
                Err(problem) => {
                    tracing::warn!(thread=%id,%problem,"could not settle a thread move")
                }
                Ok(true) => (),
            }
            tokio::select! {
                _=closing.changed()=>return,
                _=changes.changed()=>seconds=3,
                _=refresh.recv()=>seconds=3,
                ()=tokio::time::sleep(Duration::from_secs(seconds))=>seconds=(seconds*2).min(120)
            }
        }
    });
}

pub(crate) fn resume(engine: &Arc<Engine>) {
    match engine.store().unsettled_handoffs() {
        Ok(ids) => {
            for id in ids {
                spawn(engine, &id)
            }
        }
        Err(error) => tracing::warn!(%error,"could not read interrupted moves"),
    }
}

pub(crate) fn turn_ended(engine: &Arc<Engine>, id: &ThreadId) {
    match engine.store().waiting_handoff(id) {
        Ok(true) => spawn(engine, id),
        Err(error) => tracing::debug!(thread=%id,%error,"could not check a pending move"),
        Ok(_) => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_confirmations_share_a_worker_and_a_final_wakeup_is_not_lost() {
        let workers = Workers::default();
        let id = ThreadId::new();
        let mut first = workers.start(&id).unwrap();
        assert!(workers.start(&id).is_none());
        assert!(workers.start(&id).is_none());
        assert!(!workers.finish(&id, &mut first));
        assert!(workers.finish(&id, &mut first));
        let second = workers.start(&id).unwrap();
        drop(second);
        assert!(workers.start(&id).is_some());
    }
}
