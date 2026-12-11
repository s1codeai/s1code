use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::model::now_ms;
use s1_protocol::task::{TransferKind, TransferStatus};

use crate::mcp::tools::text::truncate_utf16;
use crate::store::{ContextTransfer, Store, StoreResult};

const COMPACT_CHARS: usize = 240;
const SIDE_CHAT_DIGEST_CHARS: usize = 8_000;
const SIDE_CHAT_MIN_PARTIAL_CHARS: usize = 80;

const SIDE_CHAT_FRAMING: &str = "You are in a side chat beside the main thread. The main thread may still be running in the same worktree. Answer the user's questions; do not continue or redo the main thread's task.";

pub struct Transferred {
    pub text: String,
    pub side_chat: bool,
}

pub fn transfer_id(kind: TransferKind, source: &ThreadId, target: &ThreadId) -> String {
    format!(
        "context-transfer:type:{kind}:source-thread:{source}:target-thread:{target}:{}",
        uuid::Uuid::new_v4()
    )
}

pub(crate) fn compact(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.encode_utf16().count() <= COMPACT_CHARS {
        return collapsed;
    }
    truncate_utf16(&collapsed, COMPACT_CHARS, COMPACT_CHARS - 3)
}

fn summarize(item: &Item) -> Option<String> {
    match &item.body {
        ItemBody::UserMsg { text, .. } => Some(format!("- User: {}", compact(text))),
        ItemBody::AgentMsg { text } => Some(format!("- Assistant: {}", compact(text))),
        ItemBody::ExecCommand { command, .. } => Some(format!("- Command: {}", compact(command))),
        ItemBody::EditDiff { path, .. } => Some(format!("- File change: {}", compact(path))),
        ItemBody::StewardBriefing {
            digest,
            entries,
            narrative,
            ..
        } => Some(format!(
            "- Steward briefing: {}",
            compact(&crate::steward::patrol::format_briefing_text(
                digest,
                entries,
                narrative.as_deref(),
            ))
        )),
        ItemBody::Thought { .. }
        | ItemBody::Plan { .. }
        | ItemBody::ProposedPlan { .. }
        | ItemBody::Question { .. }
        | ItemBody::ReadSearch { .. }
        | ItemBody::Delegation { .. }
        | ItemBody::Generic { .. }
        | ItemBody::ContextReset { .. }
        | ItemBody::System { .. } => None,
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
            ItemBody::Thought { .. }
            | ItemBody::Plan { .. }
            | ItemBody::ProposedPlan { .. }
            | ItemBody::Question { .. }
            | ItemBody::ReadSearch { .. }
            | ItemBody::EditDiff { .. }
            | ItemBody::ExecCommand { .. }
            | ItemBody::Delegation { .. }
            | ItemBody::Generic { .. }
            | ItemBody::ContextReset { .. }
            | ItemBody::System { .. }
            | ItemBody::StewardBriefing { .. } => continue,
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
        TransferKind::Fork
        | TransferKind::ProviderHandoff
        | TransferKind::SubagentSpawn
        | TransferKind::SubagentResult
        | TransferKind::SideChat => vec![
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
    use super::*;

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
