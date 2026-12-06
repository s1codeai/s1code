use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::model::{Actor, CreationSource, ThreadSummary, now_ms};
use s1_protocol::task::{TransferKind, TransferStatus};
use serde::{Deserialize, Serialize};

use super::Context;
use super::tasks::first_line_title;
use super::threads::Status;
use crate::mcp::args::Name;
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
use crate::store::{ContextTransfer, NewThread, RunRow, Store, StoreResult};

const COMPACT_CHARS: usize = 240;
const SIDE_CHAT_DIGEST_CHARS: usize = 8_000;
const SIDE_CHAT_MIN_PARTIAL_CHARS: usize = 80;

const SIDE_CHAT_FRAMING: &str = "You are in a side chat beside the main thread. The main thread may still be running in the same worktree. Answer the user's questions; do not continue or redo the main thread's task.";

pub struct Transferred {
    pub text: String,
    pub side_chat: bool,
}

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

fn refused(message: impl Into<String>) -> ToolError {
    ToolError::new(crate::mcp::error::FailureCode::OrchestrationError, message)
}

pub fn transfer_id(kind: TransferKind, source: &ThreadId, target: &ThreadId) -> String {
    format!(
        "context-transfer:type:{kind}:source-thread:{source}:target-thread:{target}:{}",
        uuid::Uuid::new_v4()
    )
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
    let id = args
        .thread_id
        .clone()
        .unwrap_or_else(|| cx.scope.thread_id.clone());
    if args.action == TransferAction::Status {
        let thread = cx.thread(&id, "The thread was not found.")?;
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
        return Ok(TransferResult::Listed { transfers });
    }
    let _reservation = if args.action == TransferAction::Fork {
        let (_, reservation) = cx.engine.reserve_thread(&id).await?;
        cx.engine.thread_workspace(&id)?;
        Some(reservation)
    } else {
        None
    };
    let caller = cx.live_caller()?;
    let source = cx.thread(&id, "The thread was not found.")?;
    cx.within_limits(&caller, &source)?;
    let point = args.source_point.unwrap_or(SourcePoint::LatestStable);
    match args.action {
        TransferAction::Fork => fork(
            cx,
            &source,
            &point,
            args.title,
            args.target_thread_id.as_ref(),
            &caller,
        ),
        TransferAction::MergeBack => {
            merge_back(cx, &source, &point, args.target_thread_id, &caller)
        }
        TransferAction::Status => unreachable!("status returns before the write checks"),
    }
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
        refused(format!(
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
        return Err(refused(format!(
            "Fork source run {} is {}; in-progress and rolled-back runs cannot be forked.",
            run.turn_id,
            serde_json::to_value(status)?.as_str().unwrap_or_default()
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
            service_tier: source.service_tier.clone(),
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
    cx.store().insert_transfer(&ContextTransfer {
        transfer_id: transfer_id(TransferKind::Fork, &source.thread_id, &target.thread_id),
        kind: TransferKind::Fork,
        source_thread_id: source.thread_id.clone(),
        target_thread_id: target.thread_id.clone(),
        source_run_id: Some(run.turn_id.clone()),
        status: TransferStatus::Pending,
        error: None,
        created_by: Actor::Agent,
        created_at: at,
        updated_at: at,
    })?;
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
        return Err(refused(format!(
            "Thread {} is not a fork of {}.",
            source.thread_id, target.thread_id
        )));
    }
    if target.archived {
        return Err(refused(format!(
            "Thread {} is archived or deleted.",
            target.thread_id
        )));
    }
    let busy = cx
        .store()
        .runs(&target.thread_id)?
        .last()
        .is_some_and(|run| run.ended_at.is_none())
        || cx.store().queue_len(&target.thread_id)? > 0;
    if busy {
        return Err(refused(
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
        return Err(refused(format!(
            "Thread {} already has pending context from another side chat or fork. Send a message there first.",
            target.thread_id
        )));
    }
    let runs = cx.store().runs(&source.thread_id)?;
    let run = source_run(&runs, point).ok_or_else(|| {
        refused(format!(
            "No stable source run was found for merge-back source {}.",
            point.name()
        ))
    })?;
    let status = Status::of_run(run);
    if !matches!(status, Status::Completed | Status::Waiting) {
        return Err(refused(format!(
            "Merge-back source run {} is {}; only provider-finished runs are supported.",
            run.turn_id,
            serde_json::to_value(status)?.as_str().unwrap_or_default()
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

fn compact(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.encode_utf16().count() <= COMPACT_CHARS {
        return collapsed;
    }
    super::tasks::truncate_utf16(&collapsed, COMPACT_CHARS, COMPACT_CHARS - 3)
}

fn summarize(item: &Item) -> Option<String> {
    match &item.body {
        ItemBody::UserMsg { text, .. } => Some(format!("- User: {}", compact(text))),
        ItemBody::AgentMsg { text } => Some(format!("- Assistant: {}", compact(text))),
        ItemBody::ExecCommand { command, .. } => Some(format!("- Command: {}", compact(command))),
        ItemBody::EditDiff { path, .. } => Some(format!("- File change: {}", compact(path))),
        _ => None,
    }
}

fn covered_timeline(store: &Store, transfer: &ContextTransfer) -> StoreResult<(Vec<Item>, usize)> {
    let runs = store.runs(&transfer.source_thread_id)?;
    let through = transfer
        .source_run_id
        .as_ref()
        .and_then(|run| runs.iter().position(|candidate| candidate.turn_id == *run))
        .map_or(runs.len(), |index| index + 1);
    let covered: Vec<&TurnId> = runs.iter().take(through).map(|run| &run.turn_id).collect();
    let items = store
        .timeline(&transfer.source_thread_id)?
        .into_iter()
        .filter(|item| covered.contains(&&item.turn_id))
        .collect();
    Ok((items, through))
}

fn covered_items(store: &Store, transfer: &ContextTransfer) -> StoreResult<(Vec<String>, usize)> {
    let (items, through) = covered_timeline(store, transfer)?;
    Ok((items.iter().filter_map(summarize).collect(), through))
}

fn side_chat_digest(items: &[Item], budget: usize) -> String {
    let mut kept = Vec::new();
    let mut used = 0;
    for item in items.iter().rev() {
        let (who, text) = match &item.body {
            ItemBody::UserMsg { text, .. } => ("User", text.trim()),
            ItemBody::AgentMsg { text } => ("Assistant", text.trim()),
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        let line = format!("{who}: {text}");
        let cost = line.chars().count() + 2;
        if used + cost <= budget {
            used += cost;
            kept.push(line);
            continue;
        }
        let room = budget.saturating_sub(used + who.len() + 4);
        if room >= SIDE_CHAT_MIN_PARTIAL_CHARS {
            let skip = text.chars().count().saturating_sub(room);
            let tail: String = text.chars().skip(skip).collect();
            kept.push(format!("{who}: …{tail}"));
        }
        break;
    }
    kept.reverse();
    kept.join("\n\n")
}

fn side_chat_block(store: &Store, transfer: &ContextTransfer) -> StoreResult<String> {
    let (items, _) = covered_timeline(store, transfer)?;
    let header = "Main chat context (oldest first; older messages may be omitted):";
    let footer = format!(
        "Use s1_thread_read on thread {} to see the main thread's live state.",
        transfer.source_thread_id
    );
    let prefix = format!("{SIDE_CHAT_FRAMING}\n\n{header}\n");
    let suffix = format!("\n\n{footer}\n\nSide chat question:");
    let reserved = prefix.chars().count() + suffix.chars().count();
    let digest = side_chat_digest(&items, SIDE_CHAT_DIGEST_CHARS.saturating_sub(reserved));
    Ok(format!("{prefix}{digest}{suffix}"))
}

pub fn transferred_context(store: &Store, thread: &ThreadId) -> StoreResult<Option<Transferred>> {
    let mut blocks = Vec::new();
    let mut side_chat = None;
    for transfer in store.pending_transfers_into(thread)? {
        if transfer.kind == TransferKind::SideChat {
            side_chat = Some(side_chat_block(store, &transfer)?);
        } else {
            blocks.push(transfer_block(store, &transfer)?);
        }
        store.set_transfer_status(
            &transfer.transfer_id,
            TransferStatus::Consumed,
            None,
            now_ms(),
        )?;
    }
    let side = side_chat.is_some();
    blocks.extend(side_chat);
    Ok((!blocks.is_empty()).then(|| Transferred {
        text: blocks.join("\n\n"),
        side_chat: side,
    }))
}

fn transfer_block(store: &Store, transfer: &ContextTransfer) -> StoreResult<String> {
    let (lines, through) = covered_items(store, transfer)?;
    let items = if lines.is_empty() {
        vec!["- No user-visible delta items.".to_owned()]
    } else {
        lines
    };
    let header = match transfer.kind {
        TransferKind::MergeBack => vec![
            "Merge-back context from forked conversation.".to_owned(),
            format!("Source thread: {}", transfer.source_thread_id),
            format!("Target thread: {}", transfer.target_thread_id),
            format!("Covered fork runs: 1-{through}"),
            String::new(),
            "Fork delta:".to_owned(),
        ],
        _ => vec![
            "Context from the conversation this thread was forked from.".to_owned(),
            format!("Source thread: {}", transfer.source_thread_id),
            format!("Covered runs: 1-{through}"),
            String::new(),
            "History:".to_owned(),
        ],
    };
    Ok([header, items].concat().join("\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn source_points_decode_like_t3() {
        let point: SourcePoint =
            serde_json::from_value(json!({ "type": "run", "runId": "trn_1" })).unwrap();
        assert!(matches!(point, SourcePoint::Run { .. }));
        assert_eq!(compact("a\n\n  b"), "a b");
        assert_eq!(compact(&"x".repeat(300)).chars().count(), 240);
    }

    fn message(body: ItemBody) -> Item {
        Item::new(
            TurnId::new(),
            s1_protocol::item::ItemStatus::Completed,
            body,
            0,
        )
    }

    #[test]
    fn side_chat_digest_keeps_newest_text_within_budget() {
        let user = |text: &str| {
            message(ItemBody::UserMsg {
                text: text.into(),
                client_msg_id: None,
                delegated_from: None,
                attachments: Vec::new(),
                context: None,
            })
        };
        let agent = |text: &str| message(ItemBody::AgentMsg { text: text.into() });
        let items = vec![
            user(&"old ".repeat(400)),
            message(ItemBody::system(s1_protocol::item::SystemCode::Interrupted)),
            agent("first answer"),
            user("latest question"),
            agent("latest answer"),
        ];
        let digest = side_chat_digest(&items, 200);
        assert!(digest.chars().count() <= 200);
        assert!(digest.ends_with("Assistant: latest answer"));
        assert!(digest.contains("User: latest question"));
        assert!(digest.starts_with("User: …"));
        let small = side_chat_digest(&items, 60);
        assert!(!small.contains("old"));
        assert!(small.starts_with("User: latest question"));
    }
}
