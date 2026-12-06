use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::{Actor, CreationSource, ThreadSummary, now_ms};
use s1_protocol::task::{TransferKind, TransferStatus};
use serde::{Deserialize, Serialize};

use super::status::Status;
use super::text::first_line_title;
use super::{Context, active_run};
use crate::mcp::args::Name;
use crate::mcp::context_transfer::transfer_id;
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
use crate::store::{ContextTransfer, NewThread, RunRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferAction {
    Fork,
    MergeBack,
    Status,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SourcePoint {
    LatestStable,
    Run { run_id: TurnId },
    Checkpoint { checkpoint_id: String },
}

impl SourcePoint {
    fn name(&self) -> &'static str {
        match self {
            Self::LatestStable => "latest_stable",
            Self::Run { .. } => "run",
            Self::Checkpoint { .. } => "checkpoint",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferArgs {
    action: TransferAction,
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    source_point: Option<SourcePoint>,
    target_thread_id: Option<ThreadId>,
    title: Option<Name>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    id: String,
    source_thread_id: ThreadId,
    target_thread_id: ThreadId,
    status: TransferStatus,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum TransferResult {
    #[serde(rename_all = "camelCase")]
    Created {
        sequence: u64,
        target_thread_id: ThreadId,
    },
    Listed {
        transfers: Vec<TransferView>,
    },
}

fn source_run<'a>(runs: &'a [RunRow], point: &SourcePoint) -> Option<&'a RunRow> {
    match point {
        SourcePoint::LatestStable => runs
            .iter()
            .rev()
            .find(|run| Status::of_run(run) == Status::Completed),
        SourcePoint::Run { run_id } => runs.iter().find(|run| run.turn_id == *run_id),
        SourcePoint::Checkpoint { .. } => None,
    }
}

pub async fn transfer(cx: &Context<'_>, args: TransferArgs) -> ToolResult<TransferResult> {
    ensure_local(args.environment_id.as_deref())?;
    let id = cx.own_or(args.thread_id.as_ref());
    let point = args.source_point.unwrap_or(SourcePoint::LatestStable);
    match args.action {
        TransferAction::Status => list_transfers(cx, &id),
        TransferAction::Fork => {
            let (_, _reservation) = cx.engine.reserve_thread(&id).await?;
            cx.engine.thread_workspace(&id)?;
            let (caller, source) = cx.authorize(&id, "The thread was not found.")?;
            fork(
                cx,
                &source,
                &point,
                args.title,
                args.target_thread_id.as_ref(),
                &caller,
            )
        }
        TransferAction::MergeBack => {
            let (caller, source) = cx.authorize(&id, "The thread was not found.")?;
            merge_back(cx, &source, &point, args.target_thread_id, &caller)
        }
    }
}

fn list_transfers(cx: &Context<'_>, id: &ThreadId) -> ToolResult<TransferResult> {
    let thread = cx.thread(id, "The thread was not found.")?;
    let transfers = cx
        .store()
        .transfers_touching(&thread.thread_id)?
        .into_iter()
        .map(|transfer| TransferView {
            id: transfer.transfer_id,
            source_thread_id: transfer.source_thread_id,
            target_thread_id: transfer.target_thread_id,
            status: transfer.status,
        })
        .collect();
    Ok(TransferResult::Listed { transfers })
}

fn fork(
    cx: &Context<'_>,
    source: &ThreadSummary,
    point: &SourcePoint,
    title: Option<Name>,
    named_target: Option<&ThreadId>,
    caller: &ThreadSummary,
) -> ToolResult<TransferResult> {
    if let Some(named) = named_target {
        let target = cx.thread(named, "The thread was not found.")?;
        cx.within_limits(caller, &target)?;
    }
    let runs = cx.store().runs(&source.thread_id)?;
    let run = source_run(&runs, point).ok_or_else(|| {
        ToolError::refused(format!(
            "No stable source run was found for fork source {}.",
            point.name()
        ))
    })?;
    let status = Status::of_run(run);
    if !matches!(
        status,
        Status::Completed
            | Status::Waiting
            | Status::Failed
            | Status::Interrupted
            | Status::Cancelled
    ) {
        return Err(ToolError::refused(format!(
            "Fork source run {} is {}; in-progress and rolled-back runs cannot be forked.",
            run.turn_id,
            status.as_str()
        )));
    }
    let at = now_ms();
    let title = title
        .as_deref()
        .and_then(first_line_title)
        .unwrap_or_else(|| format!("{} fork", source.title));
    let target = cx.store().create_thread(
        NewThread {
            project_id: source.project_id.clone(),
            parent_thread_id: None,
            title,
            agent_id: source.agent_id.clone(),
            model_id: source.model_id.clone(),
            effort: source.effort.clone(),
            permission_mode: source.permission_mode,
            interaction_mode: source.interaction_mode,
            created_by: Actor::Agent,
            creation_source: CreationSource::Mcp,
        },
        at,
    )?;
    let target = match &source.worktree_path {
        Some(path) => cx
            .store()
            .set_worktree(&target.thread_id, path, source.branch.as_deref())?,
        None => {
            cx.store()
                .set_branch(&target.thread_id, source.branch.as_deref())?;
            cx.store().thread(&target.thread_id)?
        }
    };
    cx.store().insert_transfer(&ContextTransfer::pending(
        TransferKind::Fork,
        &source.thread_id,
        &target.thread_id,
        Some(run.turn_id.clone()),
        Actor::Agent,
        at,
    ))?;
    cx.engine.hub().publish_env(&EnvEvent::ThreadUpserted {
        thread: Box::new(target.clone()),
    });
    Ok(TransferResult::Created {
        sequence: target.last_seq,
        target_thread_id: target.thread_id,
    })
}

fn merge_back(
    cx: &Context<'_>,
    source: &ThreadSummary,
    point: &SourcePoint,
    target: Option<ThreadId>,
    caller: &ThreadSummary,
) -> ToolResult<TransferResult> {
    let target = target.ok_or_else(|| ToolError::invalid("This action needs `targetThreadId`."))?;
    let target = cx.thread(&target, "The thread was not found.")?;
    cx.within_limits(caller, &target)?;
    let transfers = cx.store().transfers_touching(&source.thread_id)?;
    let forked = transfers.iter().any(|transfer| {
        transfer.kind == TransferKind::Fork
            && transfer.source_thread_id == target.thread_id
            && transfer.target_thread_id == source.thread_id
    });
    if !forked {
        return Err(ToolError::refused(format!(
            "Thread {} is not a fork of {}.",
            source.thread_id, target.thread_id
        )));
    }
    if target.archived {
        return Err(ToolError::refused(format!(
            "Thread {} is archived or deleted.",
            target.thread_id
        )));
    }
    let busy = active_run(cx.store(), &target.thread_id)?.is_some()
        || cx.store().queue_len(&target.thread_id)? > 0;
    if busy {
        return Err(ToolError::refused(
            "Finish or stop the target thread's active work and clear its queue before merging back.",
        ));
    }
    let pending_elsewhere = cx
        .store()
        .pending_transfers_into(&target.thread_id)?
        .iter()
        .any(|transfer| {
            transfer.kind == TransferKind::MergeBack
                && transfer.source_thread_id != source.thread_id
        });
    if pending_elsewhere {
        return Err(ToolError::refused(format!(
            "Thread {} already has pending context from another side chat or fork. Send a message there first.",
            target.thread_id
        )));
    }
    let runs = cx.store().runs(&source.thread_id)?;
    let run = source_run(&runs, point).ok_or_else(|| {
        ToolError::refused(format!(
            "No stable source run was found for merge-back source {}.",
            point.name()
        ))
    })?;
    let status = Status::of_run(run);
    if !matches!(status, Status::Completed | Status::Waiting) {
        return Err(ToolError::refused(format!(
            "Merge-back source run {} is {}; only provider-finished runs are supported.",
            run.turn_id,
            status.as_str()
        )));
    }
    let at = now_ms();
    let id = transfer_id(
        TransferKind::MergeBack,
        &source.thread_id,
        &target.thread_id,
    );
    for earlier in cx.store().pending_transfers_into(&target.thread_id)? {
        if earlier.kind == TransferKind::MergeBack && earlier.source_thread_id == source.thread_id {
            cx.store().set_transfer_status(
                &earlier.transfer_id,
                TransferStatus::Superseded,
                Some(&format!("Superseded by merge-back transfer {id}.")),
                at,
            )?;
        }
    }
    cx.store().insert_transfer(&ContextTransfer {
        transfer_id: id,
        kind: TransferKind::MergeBack,
        source_thread_id: source.thread_id.clone(),
        target_thread_id: target.thread_id.clone(),
        source_run_id: Some(run.turn_id.clone()),
        status: TransferStatus::Pending,
        error: None,
        created_by: Actor::Agent,
        created_at: at,
        updated_at: at,
    })?;
    Ok(TransferResult::Created {
        sequence: target.last_seq,
        target_thread_id: target.thread_id,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::mcp::context_transfer::compact;

    #[test]
    fn source_points_decode_like_t3() {
        let point: SourcePoint =
            serde_json::from_value(json!({ "type": "run", "runId": "trn_1" })).unwrap();
        assert!(matches!(point, SourcePoint::Run { .. }));
        assert_eq!(compact("a\n\n  b"), "a b");
        assert_eq!(compact(&"x".repeat(300)).chars().count(), 240);
    }
}
