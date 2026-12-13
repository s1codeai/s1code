use std::cell::RefCell;
use std::collections::BTreeMap;

use s1_client_core::draft::Draft;
use s1_protocol::attachment::{Attachment, AttachmentRejection};
use s1_protocol::context::MessageContext;

thread_local! {
    static DRAFTS: RefCell<BTreeMap<String, Draft>> = const { RefCell::new(BTreeMap::new()) };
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
    DRAFTS.with_borrow_mut(|drafts| drafts.retain(|id, _| !id.starts_with(&prefix)));
}

pub fn replace_from_message(thread_id: String, text: String, context: Option<MessageContext>) {
    let draft = Draft::from_message(text, context);
    DRAFTS.with_borrow_mut(|drafts| {
        if draft.is_empty() {
            drafts.remove(&thread_id);
        } else {
            drafts.insert(thread_id, draft);
        }
    });
}

pub fn restore(saved: &str) {
    DRAFTS.with_borrow_mut(|drafts| *drafts = serde_json::from_str(saved).unwrap_or_default());
}

pub fn snapshot() -> String {
    DRAFTS.with_borrow(|drafts| serde_json::to_string(drafts).unwrap_or_default())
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
    DRAFTS.with_borrow_mut(|drafts| {
        let draft = drafts.entry(key.clone()).or_default();
        let result = change(draft);
        if draft.is_empty() {
            drafts.remove(&key);
        }
        result
    })
}

pub fn attachments(key: &str) -> Vec<Attachment> {
    DRAFTS.with_borrow(|drafts| {
        drafts
            .get(key)
            .map(|draft| draft.attachments().to_vec())
            .unwrap_or_default()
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
    DRAFTS.with_borrow_mut(|drafts| drafts.entry(thread_id).or_default().add_context(record))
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
