use std::cell::RefCell;

use crate::view::item::{AttachmentView, attachment};
use nsh_core::prelude::*;
use s1_client_core::draft::{Draft, DraftStore};
use s1_protocol::attachment::{Attachment, AttachmentRejection};
use s1_protocol::context::MessageContext;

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
    if env_id == crate::state::LOCAL {
        thread_id.to_owned()
    } else {
        format!("{env_id}/{thread_id}")
    }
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
    match DRAFTS.with_borrow_mut(|drafts| drafts.restore(saved)) {
        Ok(true) => DraftRestore::Complete,
        Ok(false) => DraftRestore::Partial,
        Err(_) => DraftRestore::Failed,
    }
}

pub fn snapshot() -> Option<String> {
    DRAFTS.with_borrow(|drafts| serde_json::to_string(drafts).ok())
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

pub fn outgoing(key: &str, text: String) -> (String, Vec<Attachment>) {
    DRAFTS.with_borrow(|drafts| match drafts.get(key) {
        Some(draft) => (draft.message_text(text), draft.attachments().to_vec()),
        None => (text, Vec::new()),
    })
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

pub fn remove_attachments(key: String, ids: &[String]) {
    edit(key, |draft| draft.remove_attachments(ids));
}

pub fn add_context(thread_id: String, json: &str) -> Option<String> {
    let record = serde_json::from_str(json).ok()?;
    edit(thread_id, |draft| draft.add_context(record))
}

pub fn reference_offsets(thread_id: &str, text: &str) -> Vec<u32> {
    DRAFTS.with_borrow(|drafts| {
        drafts
            .get(thread_id)
            .map_or_else(Vec::new, |draft| draft.reference_offsets(text))
    })
}

pub fn context(thread_id: &str, text: &str) -> Option<String> {
    let context = DRAFTS.with_borrow(|drafts| drafts.get(thread_id)?.context_for(text))?;
    serde_json::to_string(&context).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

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
