mod arrival;
mod cards;
mod departure;
mod scratch;
mod targets;
mod wire;

use super::*;
use crate::store::StoreError;
use s1_protocol::{
    handoff::{
        Action, Choice, Decision, Destination, Options, OptionsRequest, Phase, Problem, Proposal,
        State,
    },
    ids::{ItemId, ProjectId, ThreadId},
    item::{Item, ItemBody, ItemStatus},
    model::{ProjectSummary, ThreadSummary},
    permission::PermissionMode,
    task::InteractionMode,
};

pub(crate) use cards::propose;
pub(super) use departure::Workers;
pub(crate) use departure::{resume, turn_ended};
pub(super) use wire::{ENDPOINT, serve};
pub(crate) const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_HISTORY: usize = 4 * 1024 * 1024;
const MAX_MESSAGES: usize = 2_000;
const MAX_TEXT: usize = 200_000;
const MAX_PROMPT: usize = 120_000;

fn storage(error: StoreError) -> Problem {
    match error {
        StoreError::ThreadBusy => Problem::Busy,
        StoreError::AlreadyResolved
        | StoreError::ThreadChanged
        | StoreError::NotFound(_)
        | StoreError::AlreadyExists => Problem::Changed,
        StoreError::Json(_) | StoreError::Sql(_) => {
            tracing::warn!(%error,"failed to store a thread move");
            Problem::Storage
        }
    }
}

fn change(
    engine: &Engine,
    id: &ThreadId,
    before: Option<&State>,
    next: Option<&State>,
) -> Result<(), Problem> {
    let result = engine
        .store()
        .change_handoff(id, before, next, engine.clock().now_ms())
        .map_err(storage)?;
    for (seq, event) in result.events {
        engine.hub().publish_thread(id, seq, &event);
    }
    engine.hub().thread_upserted(&result.thread);
    engine.notices().status_changed();
    if result.notified {
        engine.wake(id);
    }
    Ok(())
}

pub(super) async fn options(engine: &Engine, input: OptionsRequest) -> Result<Options, Problem> {
    targets::options(engine, input).await
}

pub(super) async fn decide(
    engine: &Arc<Engine>,
    input: Decision,
) -> Result<Option<String>, Problem> {
    let id = &input.thread_id;
    let _guard = engine.reserve_request(&format!("move-decision:{id}")).await;
    match input.action {
        Action::Start {
            environment_id,
            project_id,
            item_id,
        } => {
            return departure::start(engine, id, environment_id, project_id, item_id).await;
        }
        Action::Decline { item_id } => cards::decline(engine, id, &item_id)?,
        action @ (Action::Cancel { .. } | Action::Check { .. } | Action::Adopt { .. }) => {
            let thread = engine.store().thread(id).map_err(storage)?;
            let state = thread.handoff.as_deref().ok_or(Problem::Changed)?;
            match action {
                Action::Cancel { id: target }
                    if state.id == target
                        && matches!(state.phase, Phase::Failed | Phase::Waiting) =>
                {
                    change(engine, id, Some(state), None)?;
                }
                Action::Adopt { id: target }
                    if state.id == target && state.phase == Phase::Received && state.fenced =>
                {
                    let adopted = State {
                        fenced: false,
                        ..state.clone()
                    };
                    change(engine, id, Some(state), Some(&adopted))?;
                }
                Action::Check { id: target }
                    if state.id == target && state.phase == Phase::Checking =>
                {
                    departure::spawn(engine, id);
                }
                _stale => return Err(Problem::Changed),
            }
        }
    }
    Ok(None)
}
