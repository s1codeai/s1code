use std::cell::RefCell;
use std::collections::BTreeMap;

use s1_client_core::draft::Draft;
use s1_protocol::context::MessageContext;

thread_local! {
    static DRAFTS: RefCell<BTreeMap<String, Draft>> = const { RefCell::new(BTreeMap::new()) };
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
        if draft.text().is_empty() {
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
    DRAFTS.with_borrow_mut(|drafts| {
        if text.is_empty() {
            drafts.remove(&thread_id);
        } else {
            drafts.entry(thread_id).or_default().set_text(text);
        }
    });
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
