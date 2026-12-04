use std::path::Path;

use s1_protocol::checkpoint::{CheckpointRollbackParams, CheckpointRollbackResult, RollbackFailure};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::now_ms;
use s1_protocol::{ErrorCode, RpcError};

use crate::runtime::Shared;

pub fn failure(reason: RollbackFailure) -> RpcError {
    RpcError::new(ErrorCode::RollbackFailed).with("reason", reason.as_str())
}

pub async fn roll_back(
    shared: &Shared,
    thread_id: &ThreadId,
    cwd: &Path,
    params: &CheckpointRollbackParams,
) -> Result<CheckpointRollbackResult, RpcError> {
    let store = &shared.store;
    let thread = store.thread(thread_id)?;
    let turns = store.live_turns(thread_id)?;
    let index = turns
        .iter()
        .position(|turn| turn.turn_id == params.turn_id)
        .ok_or_else(|| failure(RollbackFailure::RollbackTargetInvalid))?;
    if turns[index..].iter().any(|turn| !turn.ended) {
        return Err(RpcError::new(ErrorCode::ThreadBusy));
    }
    if !shared
        .launcher
        .capabilities(&thread.agent_id)
        .is_some_and(|caps| caps.rollback)
    {
        return Err(failure(RollbackFailure::ProviderTurnUnavailable));
    }
    let keep = index as u32;
    let cursor = match index.checked_sub(1) {
        None => None,
        Some(kept) => {
            if store.agent_session(thread_id)?.is_none()
                || turns[kept..]
                    .iter()
                    .any(|turn| turn.agent_id.as_deref() != Some(thread.agent_id.as_str()))
            {
                return Err(failure(RollbackFailure::ActiveProviderChanged));
            }
            if turns[index..].iter().any(|turn| turn.fresh_context) {
                return Err(failure(RollbackFailure::ProviderTurnUnavailable));
            }
            Some(
                turns[kept]
                    .native_turn_id
                    .clone()
                    .ok_or_else(|| failure(RollbackFailure::ProviderTurnUnavailable))?,
            )
        }
    };
    shared.checkpoints.settle(thread_id).await;
    if params.restore_files {
        let isolated = match &thread.worktree_path {
            Some(path) => !store.worktree_shared(path, thread_id)?,
            None => false,
        };
        if !isolated {
            return Err(failure(RollbackFailure::SharedWorkspace));
        }
        shared
            .checkpoints
            .restore(store, thread_id, cwd, keep)
            .await
            .map_err(|err| {
                tracing::warn!(thread = %thread_id, "checkpoint restore failed: {err}");
                failure(RollbackFailure::UnexpectedFailure)
            })?;
    }
    let prompt = store.turn_prompt(thread_id, &params.turn_id)?;
    match &cursor {
        None => {
            store.set_agent_session(thread_id, None)?;
            store.set_resume_at(thread_id, None)?;
        }
        Some(cursor) => store.set_resume_at(thread_id, Some(cursor))?,
    }
    let (_, seq, event) = store.roll_back(thread_id, keep, now_ms())?;
    shared.hub.publish_thread(thread_id, seq, &event);
    shared.checkpoints.forget_after(cwd, thread_id, keep).await;
    let (prompt, attachments) = prompt.map_or((None, Vec::new()), |(text, attachments)| {
        (Some(text), attachments)
    });
    Ok(CheckpointRollbackResult {
        prompt,
        attachments,
    })
}
