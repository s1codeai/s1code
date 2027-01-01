use std::cell::RefCell;
use std::collections::HashSet;

use crate::state::{LOCAL, STATE};
use crate::uploads;
use crate::view::item::{AttachmentView, SelectionContextView, attachment, selection_contexts};
use nsh_core::prelude::*;
use s1_client_core::draft::{Draft, DraftStore};
use s1_protocol::attachment::{Attachment, AttachmentRejection};
use s1_protocol::context::MessageContext;
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::item::{Item, ItemBody};

thread_local! {
    static DRAFTS: RefCell<DraftStore> = RefCell::default();
}

const NEW_THREAD: &str = "new-thread";

pub fn new_thread_key(env_id: &str, checkout: Option<&str>) -> String {
    let key = key(env_id, NEW_THREAD);
    match checkout {
        Some(url) => format!("{key}/{}", url.to_ascii_lowercase()),
        None => key,
    }
}

pub fn key(env_id: &str, thread_id: &str) -> String {
    if env_id == LOCAL {
        thread_id.to_owned()
    } else {
        format!("{env_id}/{thread_id}")
    }
}

fn env_of(key: &str) -> &str {
    key.split_once('/')
        .map(|(env_id, _)| env_id)
        .filter(|env_id| *env_id != NEW_THREAD)
        .unwrap_or(LOCAL)
}

pub fn follow_moves() -> bool {
    let moved = DRAFTS.with_borrow_mut(|drafts| {
        let routes = STATE.with_borrow(|state| {
            let local = state
                .primary
                .as_ref()
                .and_then(|p| p.environment_id.as_deref());
            drafts
                .keys()
                .filter_map(|from| {
                    let (env, id) = from.split_once('/').unwrap_or((LOCAL, from));
                    if !id.starts_with(ThreadId::PREFIX) {
                        return None;
                    }
                    let thread = state
                        .slots
                        .get(env)?
                        .store
                        .env()
                        .thread(&ThreadId::from_raw(id))?;
                    let handoff = thread.handoff.as_deref()?;
                    if handoff.phase != s1_protocol::handoff::Phase::Moved {
                        return None;
                    }
                    let destination = if local == Some(&handoff.environment_id) {
                        LOCAL
                    } else {
                        &handoff.environment_id
                    };
                    if state
                        .slots
                        .get(destination)
                        .is_some_and(|slot| !slot.enabled())
                    {
                        return None;
                    }
                    let to = key(destination, handoff.other_thread.as_ref()?.as_str());
                    Some((from.to_owned(), destination.to_owned(), to))
                })
                .collect::<Vec<_>>()
        });
        let mut moved = false;
        for (from, env, to) in routes {
            moved |= drafts.move_content(&from, &to, |file| uploads::reupload(&env, file));
        }
        moved
    });
    if moved {
        uploads::sweep();
    }
    moved
}

pub fn move_new_thread(from: &str, env: &str, session: Option<&str>) -> bool {
    let to = new_thread_key(env, session);
    let moved = DRAFTS.with_borrow_mut(|drafts| {
        let Some(draft) = drafts.get(from) else {
            return drafts.get(&to).is_none();
        };
        if !draft.can_retarget()
            || !draft
                .attachments()
                .iter()
                .all(|file| uploads::view(&file.id).is_some_and(|upload| upload.local))
        {
            return false;
        }
        drafts.move_content(from, &to, |file| uploads::reupload(env, file))
    });
    if moved {
        uploads::sweep();
    }
    moved
}

pub fn forget(env_id: &str) {
    let prefix = format!("{env_id}/");
    DRAFTS.with_borrow_mut(|drafts| drafts.forget_prefix(&prefix));
}

pub fn replace_from_message(thread_id: String, text: String, context: Option<MessageContext>) {
    edit(thread_id, |draft| {
        *draft = Draft::from_message(text, context)
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum DraftRestore {
    Complete,
    Partial,
    Failed,
}

pub fn restore(saved: &str) -> DraftRestore {
    let (result, files) = DRAFTS.with_borrow_mut(|drafts| {
        let result = match drafts.restore(saved) {
            Ok(true) => DraftRestore::Complete,
            Ok(false) => DraftRestore::Partial,
            Err(_) => return (DraftRestore::Failed, Vec::new()),
        };
        (result, drafts.take_stored())
    });
    for (key, file, remote) in files {
        uploads::restore(env_of(&key), file, remote);
    }
    result
}

pub fn snapshot() -> Option<String> {
    let unsent = STATE.with_borrow(|state| {
        let mut unsent = Vec::new();
        for (env_id, live) in &state.slots {
            for (thread, outbox) in live.store.outboxes() {
                let key = key(env_id, thread.as_str());
                unsent.extend(outbox.unsent().map(|draft| (key.clone(), draft.clone())));
            }
        }
        unsent
    });
    DRAFTS.with_borrow(|drafts| drafts.persisted(unsent, uploads::remote_id).ok())
}

pub fn holders() -> (HashSet<String>, HashSet<String>) {
    let id = |file: &Attachment| file.id.clone();
    DRAFTS.with_borrow(|drafts| {
        (
            drafts.held().map(id).collect(),
            drafts.removed().map(id).collect(),
        )
    })
}

pub fn text(thread_id: &str) -> String {
    DRAFTS.with_borrow(|drafts| {
        drafts
            .get(thread_id)
            .map(Draft::text)
            .unwrap_or_default()
            .to_owned()
    })
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DraftMessageView {
    pub message: String,
    pub selection_context: Vec<SelectionContextView>,
}

pub fn message(key: &str) -> DraftMessageView {
    let draft = draft(key);
    let (message, context) = draft.message(draft.text().to_owned());
    DraftMessageView {
        selection_context: selection_contexts(context.as_ref(), &message),
        message,
    }
}

fn from_item(item: &Item) -> Option<Draft> {
    let ItemBody::UserMsg {
        text,
        context,
        attachments,
        ..
    } = &item.body
    else {
        return None;
    };
    Some(Draft::from_sent(
        text.clone(),
        context.clone(),
        attachments.clone(),
    ))
}

pub fn queued(env_id: &str, thread_id: &ThreadId, item_id: &ItemId) -> Option<Draft> {
    crate::state::with_store(env_id, |store| {
        let queued = store.thread(thread_id)?.queued_messages();
        from_item(queued.iter().find(|item| item.item_id == *item_id)?)
    })
    .flatten()
}

pub fn append(key: String, next: Draft) {
    edit(key, |draft| draft.append(next));
    uploads::sweep();
}

pub fn edit_message(key: String, env_id: &str, thread_id: ThreadId, item_id: ItemId) -> bool {
    let draft = crate::state::with_store(env_id, |store| {
        from_item(store.thread(&thread_id)?.item(&item_id)?)
    });
    let Some(Some(draft)) = draft else {
        return false;
    };
    replace(key, draft);
    uploads::sweep();
    true
}

pub fn set_text(thread_id: String, text: String) {
    edit(thread_id, |draft| draft.set_text(text));
}

fn edit<T>(key: String, change: impl FnOnce(&mut Draft) -> T) -> T {
    DRAFTS.with_borrow_mut(|drafts| drafts.edit(key, change))
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AttachmentPosition {
    pub id: String,
    pub offset: u32,
}

pub fn edit_attachments(key: String, positions: Vec<AttachmentPosition>, removed: Vec<String>) {
    let positions: Vec<_> = positions.into_iter().map(|p| (p.id, p.offset)).collect();
    DRAFTS.with_borrow_mut(|drafts| drafts.edit_attachments(key, &positions, &removed));
    uploads::sweep();
}

pub fn attachment_views(key: &str) -> Vec<AttachmentView> {
    DRAFTS.with_borrow(|drafts| {
        let Some(draft) = drafts.get(key) else {
            return Vec::new();
        };
        draft
            .attachments()
            .iter()
            .map(|item| AttachmentView {
                offset: draft.attachment_offset(&item.id),
                ..attachment(item)
            })
            .collect()
    })
}

pub fn draft(key: &str) -> Draft {
    DRAFTS.with_borrow(|drafts| drafts.get(key).cloned().unwrap_or_default())
}

pub fn replace(key: String, draft: Draft) {
    edit(key, |current| *current = draft)
}

pub fn launch(key: String, id: String) {
    DRAFTS.with_borrow_mut(|drafts| drafts.launch(key, id));
}

pub fn hand_over(from: &str, to: String, text: &str) {
    DRAFTS.with_borrow_mut(|drafts| drafts.hand_over(from, to, text));
}

pub fn launched(id: &str) -> Option<Draft> {
    DRAFTS.with_borrow(|drafts| drafts.launched(id).cloned())
}

pub fn queue_launch(id: &str) -> Result<(), s1_protocol::ErrorCode> {
    DRAFTS.with_borrow_mut(|drafts| drafts.queue_launch(id))
}

pub fn complete_launch(id: &str, target: String) -> Vec<Draft> {
    DRAFTS.with_borrow_mut(|drafts| drafts.complete_launch(id, target))
}

pub fn finish_launch(id: &str) {
    DRAFTS.with_borrow_mut(|drafts| drafts.finish_launch(id));
}

pub fn return_launch(id: &str) -> bool {
    DRAFTS.with_borrow_mut(|drafts| drafts.return_launch(id))
}

pub fn rejoin_launch(id: &str) {
    DRAFTS.with_borrow_mut(|drafts| drafts.rejoin_launch(id));
}

pub fn admits(key: &str, incoming: &[Attachment]) -> Result<(), AttachmentRejection> {
    DRAFTS.with_borrow(|drafts| {
        drafts.get(key).map_or_else(
            || Draft::default().admits(incoming),
            |draft| draft.admits(incoming),
        )
    })
}

pub fn add_attachment(key: String, attachment: Attachment) -> Result<(), AttachmentRejection> {
    edit(key, |draft| draft.add_attachment(attachment))
}

pub fn add_context(thread_id: String, json: &str) -> Option<String> {
    let record = serde_json::from_str(json).ok()?;
    edit(thread_id, |draft| draft.add_context(record))
}

pub fn contexts(key: &str) -> Vec<SelectionContextView> {
    DRAFTS.with_borrow(|drafts| {
        let Some(draft) = drafts.get(key) else {
            return Vec::new();
        };
        let context = draft.context_for(draft.text());
        selection_contexts(context.as_ref(), draft.text())
    })
}

pub fn remove_context(key: String, id: &str) -> bool {
    edit(key, |draft| draft.remove_context(id))
}

pub fn reference_offsets(thread_id: &str, text: &str) -> Vec<u32> {
    DRAFTS.with_borrow(|drafts| {
        drafts
            .get(thread_id)
            .map_or_else(Vec::new, |draft| draft.reference_offsets(text))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_previews_are_scoped_and_survive_draft_restore() {
        let local = key(LOCAL, "thr_a");
        let remote = key("remote", "thr_a");
        let record = |text| {
            serde_json::json!({
                "kind":"result","version":1,"contextId":"","label":"Table",
                "itemId":"itm_1","format":"table","text":text
            })
            .to_string()
        };
        add_context(local.clone(), &record("local table")).unwrap();
        add_context(remote.clone(), &record("remote table")).unwrap();
        let saved = snapshot().unwrap();
        assert_eq!(restore(&saved), DraftRestore::Complete);
        let preview = contexts(&remote).remove(0);
        assert_eq!(preview.excerpt, "remote table");
        assert_eq!(preview.title, "Table");
        assert_eq!(preview.source_item_id.as_deref(), Some("itm_1"));
        assert_eq!(
            preview.result_format,
            Some(crate::codes::ResultFormat::Table)
        );
        assert!(preview.range.is_empty());
        assert_eq!(preview.offsets, [0]);
        assert!(remove_context(remote.clone(), &preview.context_id));
        assert!(contexts(&remote).is_empty());
        assert_eq!(contexts(&local)[0].excerpt, "local table");
        set_text(local, String::new());
    }

    #[test]
    fn unreadable_entries_do_not_erase_other_drafts_on_the_next_edit() {
        let saved = r#"{"same":{"text":"local"},"remote/same":{"text":42}}"#;
        assert_eq!(restore(saved), DraftRestore::Partial);
        assert_eq!(text("same"), "local");
        assert_eq!(text("remote/same"), "");
        set_text("same".into(), "edited".into());
        let next: serde_json::Value = serde_json::from_str(&snapshot().unwrap()).unwrap();
        assert_eq!(next["same"]["text"], "edited");
        assert_eq!(next["remote/same"]["text"], 42);
        forget("remote");
        assert!(!snapshot().unwrap().contains("remote/same"));
    }

    #[test]
    fn a_truncated_snapshot_cannot_clear_an_in_memory_draft() {
        set_text("same".into(), "keep this".into());
        assert_eq!(restore("{"), DraftRestore::Failed);
        assert_eq!(text("same"), "keep this");
    }
}
