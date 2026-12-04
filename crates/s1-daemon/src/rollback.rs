use std::path::Path;

use s1_protocol::checkpoint::{
    CheckpointRollbackParams, CheckpointRollbackResult, RollbackFailure,
};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::now_ms;
use s1_protocol::{ErrorCode, RpcError};

use crate::checkpoint::RestoreFailure;
use crate::runtime::Shared;

fn restore_failure(failed: RestoreFailure) -> RpcError {
    let error = failure(RollbackFailure::UnexpectedFailure);
    match failed {
        RestoreFailure::Stranded(backup) => error.with("backup", backup),
        RestoreFailure::Unavailable | RestoreFailure::PutBack => error,
    }
}

pub fn failure(reason: RollbackFailure) -> RpcError {
    RpcError::new(ErrorCode::RollbackFailed).with("reason", reason.as_str())
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

pub async fn roll_back(
    shared: &Shared,
    thread_id: &ThreadId,
    cwd: &Path,
    params: &CheckpointRollbackParams,
    reset_driver: impl FnOnce(),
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
    if params.restore_files {
        let isolated = thread.worktree_path.is_some()
            && !store
                .other_workspaces(thread_id)?
                .iter()
                .any(|other| overlaps(Path::new(other), cwd));
        if !isolated {
            return Err(failure(RollbackFailure::SharedWorkspace));
        }
    }
    let prompt = store.turn_prompt(thread_id, &params.turn_id)?;
    shared.checkpoints.settle(thread_id).await;
    let restored = if params.restore_files {
        Some(
            shared
                .checkpoints
                .restore(store, thread_id, cwd, keep)
                .await
                .map_err(restore_failure)?,
        )
    } else {
        None
    };
    reset_driver();
    match store.roll_back(thread_id, keep, cursor.as_deref(), now_ms()) {
        Ok((_, seq, event)) => {
            if let Some(restored) = restored {
                shared.checkpoints.finish(cwd, thread_id, restored).await;
            }
            shared.hub.publish_thread(thread_id, seq, &event);
        }
        Err(err) => {
            if let Some(restored) = restored {
                let undone = shared.checkpoints.undo(cwd, thread_id, restored).await;
                return Err(restore_failure(undone));
            }
            return Err(err.into());
        }
    }
    shared.checkpoints.forget_after(cwd, thread_id, keep).await;
    let (prompt, attachments) = prompt.map_or((None, Vec::new()), |(text, attachments)| {
        (Some(text), attachments)
    });
    Ok(CheckpointRollbackResult {
        prompt,
        attachments,
    })
}
