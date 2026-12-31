use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::model::{ProjectSummary, ProjectTrackedFolder};
use s1_protocol::project_clone::{
    ProjectCloneActionParams, ProjectCloneActionResult, ProjectClonePhase, ProjectCloneSnapshot,
    ProjectCloneStage, ProjectCloneStartParams, ProjectCloneStartResult,
};
use s1_protocol::source_control::{SourceControlProviderKind, SourceControlRepositoryLookupInput};
use s1_protocol::{ErrorCode, ProjectId, RpcError};
use tokio::sync::{OwnedMutexGuard, watch};

use super::{Engine, projects::validate_tracked_folders};
use crate::git::clone::{CloneDestination, CloneFailure, CloneRemote, parse_progress};
use crate::git::process::{GitProcessError, SETUP_CANCEL};
use crate::rpc::hub::Hub;
use crate::sync::LockExt;

mod mcp;

const STALL_AFTER: Duration = Duration::from_secs(20);
const DONE_RETENTION: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct ProjectClones {
    pub(super) action: tokio::sync::Mutex<()>,
    state: Mutex<CloneState>,
}

#[derive(Default)]
struct CloneState {
    sequence: u64,
    entries: BTreeMap<ProjectId, Tracked>,
    unregistered: BTreeMap<ProjectId, Active>,
}

struct Tracked {
    snapshot: ProjectCloneSnapshot,
    remote: CloneRemote,
    active: Option<Active>,
}

#[derive(Clone)]
struct Active {
    cancel: watch::Sender<bool>,
    closed: watch::Receiver<bool>,
}

struct Attempt {
    destination: CloneDestination,
    _checkout: OwnedMutexGuard<()>,
    cancel: watch::Receiver<bool>,
    closed: watch::Sender<bool>,
}

impl CloneState {
    fn snapshots(&self) -> Vec<ProjectCloneSnapshot> {
        self.entries
            .values()
            .map(|entry| entry.snapshot.clone())
            .collect()
    }

    fn publish(&self, hub: &Hub) {
        hub.publish_env(&EnvEvent::ProjectClonesChanged {
            clones: self.snapshots(),
        });
    }
}

impl ProjectClones {
    pub(crate) fn snapshots(&self) -> Vec<ProjectCloneSnapshot> {
        self.state.locked().snapshots()
    }

    pub(super) fn running(&self, project: &ProjectId) -> bool {
        self.state
            .locked()
            .entries
            .get(project)
            .is_some_and(|entry| entry.active.is_some())
    }

    pub(crate) fn busy(&self) -> bool {
        let state = self.state.locked();
        !state.unregistered.is_empty() || state.entries.values().any(|e| e.active.is_some())
    }

    fn revise(
        &self,
        hub: &Hub,
        id: &ProjectId,
        change: impl FnOnce(&mut Tracked) -> bool,
    ) -> Option<u64> {
        let mut state = self.state.locked();
        let sequence = state.sequence + 1;
        let entry = state.entries.get_mut(id)?;
        if !change(entry) {
            return None;
        }
        entry.snapshot.sequence = sequence;
        state.sequence = sequence;
        state.publish(hub);
        Some(sequence)
    }

    async fn cancel(&self, id: &ProjectId) -> bool {
        let active = self
            .state
            .locked()
            .entries
            .get(id)
            .and_then(|entry| entry.active.clone());
        if let Some(mut active) = active {
            active.cancel.send_replace(true);
            let _ = active.closed.wait_for(|closed| *closed).await;
            true
        } else {
            false
        }
    }

    pub(super) async fn shutdown(&self) {
        let _action = self.action.lock().await;
        let active: Vec<_> = {
            let state = self.state.locked();
            state
                .entries
                .values()
                .filter_map(|entry| entry.active.as_ref())
                .chain(state.unregistered.values())
                .cloned()
                .collect()
        };
        for attempt in &active {
            attempt.cancel.send_replace(true);
        }
        for mut attempt in active {
            let _ = attempt.closed.wait_for(|closed| *closed).await;
        }
    }

    fn expire(&self, hub: &Hub, id: &ProjectId, sequence: u64) {
        let mut state = self.state.locked();
        if state
            .entries
            .get(id)
            .is_some_and(|entry| entry.snapshot.sequence == sequence)
        {
            state.entries.remove(id);
            state.publish(hub);
        }
    }
}

impl Engine {
    pub(crate) async fn start_project_clone(
        self: &Arc<Self>,
        params: ProjectCloneStartParams,
    ) -> Result<ProjectCloneStartResult, RpcError> {
        let remote = self.resolve_clone_remote(&params).await?;
        let _action = self.project_clones.action.lock().await;
        let root = destination_path(&params.destination_path)?;
        let cwd = root.to_string_lossy().into_owned();
        let tracked_folders = validate_tracked_folders(&cwd, params.tracked_folders)?;
        let requested_id = params.project_id;
        if self
            .project_clones
            .state
            .locked()
            .entries
            .values()
            .any(|entry| {
                entry.active.is_some()
                    && (entry.snapshot.project_id == requested_id
                        || entry.snapshot.destination_path == cwd)
            })
        {
            return Err(clone_busy());
        }
        let (active, attempt) = self.clone_attempt(root)?;
        let mut state = self.project_clones.state.locked();
        let project = self.register_clone_project(
            requested_id,
            &cwd,
            &params.title,
            &tracked_folders,
            params.created_at,
        )?;
        let id = project.project_id.clone();
        let started_at = self.clock().now_ms();
        state.sequence += 1;
        let snapshot = ProjectCloneSnapshot {
            project_id: id.clone(),
            remote_url: remote.public_url().to_owned(),
            destination_path: cwd.clone(),
            phase: ProjectClonePhase::Running,
            stage: ProjectCloneStage::Connecting,
            percent: None,
            detail: None,
            stalled: Some(false),
            error: None,
            started_at,
            ended_at: None,
            sequence: state.sequence,
        };
        state
            .entries
            .retain(|_, entry| entry.snapshot.destination_path != cwd);
        state.entries.insert(
            id.clone(),
            Tracked {
                snapshot,
                remote: remote.clone(),
                active: Some(active),
            },
        );
        state.publish(self.hub());
        self.hub()
            .publish_env(&EnvEvent::ProjectUpserted { project });
        self.launch_clone(id.clone(), remote.clone(), attempt, true);
        Ok(ProjectCloneStartResult {
            project_id: id,
            cwd,
            remote_url: remote.public_url().to_owned(),
        })
    }

    async fn resolve_clone_remote(
        &self,
        params: &ProjectCloneStartParams,
    ) -> Result<CloneRemote, RpcError> {
        let text = params.remote_url.trim();
        if crate::forge::pull_requests::Repository::new("github.com", text).is_none() {
            return CloneRemote::parse(text, params.protocol);
        }
        let repository = self
            .lookup_source_repository(SourceControlRepositoryLookupInput {
                provider: SourceControlProviderKind::GitHub,
                repository: text.to_owned(),
                cwd: None,
            })
            .await?;
        CloneRemote::from_repository(&repository, params.protocol)
    }

    fn register_clone_project(
        &self,
        id: ProjectId,
        cwd: &str,
        title: &str,
        tracked_folders: &[ProjectTrackedFolder],
        at: s1_protocol::Timestamp,
    ) -> Result<ProjectSummary, RpcError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "title"));
        }
        match self
            .store()
            .insert_project(id, cwd, title, None, tracked_folders.to_vec(), at)
        {
            Ok(project) => Ok(project),
            Err(crate::store::StoreError::AlreadyExists) => {
                let project = self
                    .store()
                    .project_at(cwd)?
                    .filter(|project| !project.is_scratch())
                    .ok_or_else(|| RpcError::new(ErrorCode::AlreadyExists))?;
                if tracked_folders.is_empty() {
                    return Ok(project);
                }
                Ok(self.store().update_project(
                    &project.project_id,
                    None,
                    None,
                    None,
                    Some(tracked_folders),
                    self.clock().now_ms(),
                )?)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn clone_attempt(&self, root: PathBuf) -> Result<(Active, Attempt), RpcError> {
        let checkout = self
            .checkout_lock(&root)
            .try_lock_owned()
            .map_err(|_| clone_busy())?;
        if let Some(project) = self.store().project_at(&root.to_string_lossy())? {
            for thread in self
                .store()
                .threads()?
                .into_iter()
                .filter(|thread| thread.project_id == project.project_id)
            {
                if thread.status.is_busy() || self.store().queue_len(&thread.thread_id)? > 0 {
                    return Err(RpcError::new(ErrorCode::ThreadBusy)
                        .with("thread_id", thread.thread_id.to_string()));
                }
            }
        }
        let destination = CloneDestination::new(root).map_err(CloneFailure::rpc)?;
        let (cancel, cancellation) = watch::channel(false);
        let (closed, completion) = watch::channel(false);
        Ok((
            Active {
                cancel,
                closed: completion,
            },
            Attempt {
                destination,
                _checkout: checkout,
                cancel: cancellation,
                closed,
            },
        ))
    }

    pub(crate) async fn cancel_project_clone(
        &self,
        params: ProjectCloneActionParams,
    ) -> Result<ProjectCloneActionResult, RpcError> {
        let _action = self.project_clones.action.lock().await;
        Ok(ProjectCloneActionResult {
            applied: self.project_clones.cancel(&params.project_id).await,
        })
    }

    pub(crate) async fn retry_project_clone(
        self: &Arc<Self>,
        params: ProjectCloneActionParams,
    ) -> Result<ProjectCloneActionResult, RpcError> {
        let _action = self.project_clones.action.lock().await;
        let previous = self
            .project_clones
            .state
            .locked()
            .entries
            .get(&params.project_id)
            .filter(|entry| {
                matches!(
                    entry.snapshot.phase,
                    ProjectClonePhase::Failed | ProjectClonePhase::Cancelled
                )
            })
            .map(|entry| {
                (
                    entry.snapshot.destination_path.clone(),
                    entry.remote.clone(),
                )
            });
        let Some((root, remote)) = previous else {
            return Ok(ProjectCloneActionResult { applied: false });
        };
        let (active, attempt) = self.clone_attempt(PathBuf::from(root))?;
        let started_at = self.clock().now_ms();
        let applied = self
            .project_clones
            .revise(self.hub(), &params.project_id, |entry| {
                entry.active = Some(active);
                reset(&mut entry.snapshot, started_at);
                true
            })
            .is_some();
        if applied {
            self.launch_clone(params.project_id, remote, attempt, false);
        }
        Ok(ProjectCloneActionResult { applied })
    }

    pub(super) async fn discard_project_clone(&self, id: &ProjectId) {
        self.project_clones.cancel(id).await;
        let mut state = self.project_clones.state.locked();
        if state.entries.remove(id).is_some() {
            state.publish(self.hub());
        }
    }

    fn launch_clone(
        self: &Arc<Self>,
        id: ProjectId,
        remote: CloneRemote,
        attempt: Attempt,
        first_attempt: bool,
    ) {
        let engine = self.clone();
        tokio::spawn(async move {
            let result = engine
                .run_project_clone(&id, &remote, &attempt, first_attempt)
                .await;
            let (phase, error) = finish_clone(&remote, &attempt.destination, result).await;
            if phase == ProjectClonePhase::Done {
                engine
                    .refresh_project_repository_identity(&id, &attempt.destination.path)
                    .await;
            }
            let Attempt {
                closed, _checkout, ..
            } = attempt;
            drop(_checkout);
            let sequence = engine.project_clones.revise(engine.hub(), &id, |entry| {
                entry.active = None;
                let snapshot = &mut entry.snapshot;
                snapshot.phase = phase;
                snapshot.ended_at = Some(engine.clock().now_ms());
                snapshot.stalled = Some(false);
                snapshot.error = error;
                if phase == ProjectClonePhase::Done {
                    snapshot.percent = Some(100);
                }
                true
            });
            closed.send_replace(true);
            if phase == ProjectClonePhase::Done
                && let Some(sequence) = sequence
            {
                let engine = Arc::downgrade(&engine);
                tokio::time::sleep(DONE_RETENTION).await;
                if let Some(engine) = engine.upgrade() {
                    engine.project_clones.expire(engine.hub(), &id, sequence);
                }
            }
        });
    }

    async fn run_project_clone(
        &self,
        id: &ProjectId,
        remote: &CloneRemote,
        attempt: &Attempt,
        first_attempt: bool,
    ) -> Result<(), CloneFailure> {
        let (pulse, updates) = watch::channel(());
        let on_output = |line: &str| {
            pulse.send_replace(());
            self.project_clones.revise(self.hub(), id, |entry| {
                let snapshot = &mut entry.snapshot;
                let parsed = parse_progress(line);
                let changed = snapshot.stalled == Some(true) || parsed.is_some();
                snapshot.stalled = Some(false);
                if let Some((stage, percent, detail)) = parsed {
                    snapshot.stage = stage;
                    snapshot.percent = percent;
                    snapshot.detail = detail;
                }
                changed
            });
        };
        let run = SETUP_CANCEL.scope(attempt.cancel.clone(), async {
            if clone_stall_fixture(self, remote, first_attempt).await {
                let mut cancel = attempt.cancel.clone();
                let _ = cancel.wait_for(|cancelled| *cancelled).await;
                return Err(CloneFailure::Process(GitProcessError::Cancelled));
            }
            remote
                .run(&attempt.destination, self.path_env(), &on_output)
                .await
                .map(|_| ())
        });
        let monitor = watch_for_stall(updates, || {
            self.project_clones.revise(self.hub(), id, |entry| {
                entry.snapshot.stalled = Some(true);
                true
            });
        });
        tokio::pin!(run, monitor);
        tokio::select! {
            result = &mut run => result,
            () = &mut monitor => run.await,
        }
    }
}

async fn finish_clone(
    remote: &CloneRemote,
    destination: &CloneDestination,
    result: Result<(), CloneFailure>,
) -> (ProjectClonePhase, Option<RpcError>) {
    let Err(error) = result else {
        return (ProjectClonePhase::Done, None);
    };
    let cleanup = remote
        .discard(destination)
        .await
        .err()
        .map(CloneFailure::rpc);
    if matches!(error, CloneFailure::Process(GitProcessError::Cancelled)) {
        (ProjectClonePhase::Cancelled, cleanup)
    } else {
        (
            ProjectClonePhase::Failed,
            Some(cleanup.unwrap_or_else(|| error.rpc())),
        )
    }
}

fn reset(snapshot: &mut ProjectCloneSnapshot, now: s1_protocol::Timestamp) {
    snapshot.phase = ProjectClonePhase::Running;
    snapshot.stage = ProjectCloneStage::Connecting;
    snapshot.percent = None;
    snapshot.detail = None;
    snapshot.stalled = Some(false);
    snapshot.error = None;
    snapshot.started_at = now;
    snapshot.ended_at = None;
}

fn destination_path(input: &str) -> Result<PathBuf, RpcError> {
    let error = || {
        RpcError::new(ErrorCode::InvalidParams)
            .with("field", "destinationPath")
            .with("reason", "clone_destination_unavailable")
    };
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_control) {
        return Err(error());
    }
    let home = std::env::home_dir();
    let expanded =
        s1_provider::expand_home_in(input, home.as_deref().map(std::path::Path::as_os_str));
    let path = std::path::absolute(&expanded).map_err(|_| error())?;
    let path = crate::worktree::directory::real_location(&path).ok_or_else(error)?;
    if path.parent().is_none() {
        return Err(error());
    }
    Ok(path)
}

fn clone_busy() -> RpcError {
    RpcError::new(ErrorCode::CheckoutBusy).with("reason", "project_cloning")
}

async fn watch_for_stall(mut updates: watch::Receiver<()>, stalled: impl Fn()) {
    loop {
        match tokio::time::timeout(STALL_AFTER, updates.changed()).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return,
            Err(_) => {
                stalled();
                if updates.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(feature = "fake-agent")]
async fn clone_stall_fixture(engine: &Engine, remote: &CloneRemote, first_attempt: bool) -> bool {
    let enabled = engine
        .launcher()
        .env()
        .get("S1_FAKE_CLONE_STALL")
        .is_some_and(|value| value == "1");
    if first_attempt
        && enabled
        && let Some(path) = remote.local_path()
    {
        return s1_provider::fake::is_sandbox(path).await;
    }
    false
}

#[cfg(not(feature = "fake-agent"))]
async fn clone_stall_fixture(_: &Engine, _: &CloneRemote, _: bool) -> bool {
    false
}
