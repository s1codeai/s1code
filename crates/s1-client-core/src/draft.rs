use std::collections::{BTreeMap, HashSet};

use s1_protocol::attachment::{Attachment, AttachmentRejection, MAX_ATTACHMENTS, limit_error};
use s1_protocol::context::{
    CONTEXT_RECORD_LIMIT, ContextRecord, MessageContext, references, sanitize_label, truncate_utf16,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum StoredDraft {
    Known(Draft),
    Unreadable(serde_json::Value),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct DraftStore {
    entries: BTreeMap<String, StoredDraft>,
    #[serde(skip)]
    removed: Vec<(String, Attachment)>,
}

impl DraftStore {
    pub fn restore(&mut self, saved: &str) -> serde_json::Result<bool> {
        let parsed: Self = serde_json::from_str(saved)?;
        let complete = parsed
            .entries
            .values()
            .all(|entry| matches!(entry, StoredDraft::Known(_)));
        *self = parsed;
        Ok(complete)
    }

    pub fn get(&self, key: &str) -> Option<&Draft> {
        match self.entries.get(key)? {
            StoredDraft::Known(draft) => Some(draft),
            StoredDraft::Unreadable(_) => None,
        }
    }

    pub fn forget_prefix(&mut self, prefix: &str) {
        self.entries.retain(|key, _| !key.starts_with(prefix));
        self.removed.retain(|(key, _)| !key.starts_with(prefix));
    }

    pub fn edit_attachments(
        &mut self,
        key: String,
        positions: &[(String, u32)],
        removed: &[String],
    ) {
        let mut history = std::mem::take(&mut self.removed);
        self.edit(key.clone(), |draft| {
            for item in draft
                .attachments()
                .iter()
                .filter(|item| removed.contains(&item.id))
            {
                history.push((key.clone(), item.clone()));
            }
            draft.remove_attachments(removed);
            history.retain(|(owner, item)| {
                if owner != &key || !positions.iter().any(|(id, _)| id == &item.id) {
                    return true;
                }
                draft.attachments.push(item.clone());
                false
            });
            draft.position_attachments(positions);
        });
        history.drain(..history.len().saturating_sub(MAX_ATTACHMENTS));
        self.removed = history;
    }

    pub fn edit<T>(&mut self, key: String, change: impl FnOnce(&mut Draft) -> T) -> T {
        if let Some(StoredDraft::Known(draft)) = self.entries.get_mut(&key) {
            let result = change(draft);
            if draft.is_empty() {
                self.entries.remove(&key);
            }
            return result;
        }
        let mut draft = Draft::default();
        let result = change(&mut draft);
        if !draft.is_empty() {
            self.entries.insert(key, StoredDraft::Known(draft));
        }
        result
    }
}

#[derive(Default, Deserialize, Serialize)]
pub struct Draft {
    text: String,
    context: Option<MessageContext>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    attachment_offsets: BTreeMap<String, u32>,
}

impl Draft {
    pub fn from_message(text: String, context: Option<MessageContext>) -> Self {
        let mut draft = Self {
            context,
            ..Self::default()
        };
        draft.set_text(text);
        draft
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.attachments.is_empty()
    }

    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }

    pub fn admits(&self, incoming: &[Attachment]) -> Result<(), AttachmentRejection> {
        let combined: Vec<_> = self.attachments.iter().chain(incoming).cloned().collect();
        match limit_error(&combined) {
            Some(_) => Err(AttachmentRejection::Limit),
            None => Ok(()),
        }
    }

    pub fn add_attachment(&mut self, attachment: Attachment) -> Result<(), AttachmentRejection> {
        self.admits(std::slice::from_ref(&attachment))?;
        self.attachments.push(attachment);
        Ok(())
    }

    pub fn attachment_offset(&self, id: &str) -> Option<u32> {
        self.attachment_offsets.get(id).copied()
    }

    pub fn message_text(&self, text: String) -> String {
        if self.attachment_offsets.is_empty() || text != self.text || text.trim().is_empty() {
            return text;
        }
        let mut message = String::new();
        let mut tail = text.as_str();
        let mut previous = 0;
        for item in &self.attachments {
            let Some(offset) = self.attachment_offset(&item.id) else {
                continue;
            };
            let before = truncate_utf16(tail, offset.saturating_sub(previous) as usize);
            message.push_str(before);
            tail = &tail[before.len()..];
            previous = offset;
            if !message.is_empty() && !message.ends_with(char::is_whitespace) {
                message.push(' ');
            }
            message.push('`');
            message.push_str(&item.name.replace(['`', '\r', '\n'], " "));
            message.push('`');
            if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
                message.push(' ');
            }
        }
        message.push_str(tail);
        message
    }

    fn position_attachments(&mut self, positions: &[(String, u32)]) {
        self.attachments.sort_by_key(|item| {
            positions
                .iter()
                .position(|(id, _)| id == &item.id)
                .unwrap_or(usize::MAX)
        });
        self.attachment_offsets = positions
            .iter()
            .filter(|(id, _)| self.attachments.iter().any(|item| &item.id == id))
            .cloned()
            .collect();
    }

    pub fn remove_attachments(&mut self, ids: &[String]) {
        self.attachment_offsets.retain(|id, _| !ids.contains(id));
        self.attachments
            .retain(|attachment| !ids.contains(&attachment.id));
    }

    pub fn set_text(&mut self, text: String) {
        self.context = self.context_for(&text);
        self.text = text;
    }

    pub fn context_for(&self, text: &str) -> Option<MessageContext> {
        let context = self.context.as_ref()?;
        let ids: HashSet<_> = references(text)
            .into_iter()
            .map(|reference| reference.context_id)
            .collect();
        let records: Vec<_> = context
            .records
            .iter()
            .filter(|record| ids.contains(record.context_id()))
            .cloned()
            .collect();
        (!records.is_empty()).then(|| MessageContext::new(records))
    }

    pub fn reference_offsets(&self, text: &str) -> Vec<u32> {
        self.context.as_ref().map_or_else(Vec::new, |context| {
            context
                .reference_offsets(text)
                .into_iter()
                .map(|(_, offset)| offset)
                .collect()
        })
    }

    pub fn add_context(&mut self, mut record: ContextRecord) -> Option<String> {
        let kind = record.kind();
        let producer = match &record {
            ContextRecord::Mention { path, .. } => path.clone(),
            _ => serde_json::to_string(&record).ok()?,
        };
        let id = scoped_id(kind, &producer);
        match &mut record {
            ContextRecord::Terminal {
                context_id, label, ..
            }
            | ContextRecord::ReviewComment {
                context_id, label, ..
            }
            | ContextRecord::Mention {
                context_id, label, ..
            } => {
                *context_id = id;
                *label = sanitize_label(label, kind);
            }
        }
        if !record.valid() {
            return None;
        }
        let records = &mut self
            .context
            .get_or_insert_with(|| MessageContext::new(Vec::new()))
            .records;
        if let Some(existing) = records
            .iter_mut()
            .find(|existing| existing.context_id() == record.context_id())
        {
            let link = record.reference();
            *existing = record;
            return Some(link);
        }
        if records.len() == CONTEXT_RECORD_LIMIT {
            return None;
        }
        let link = record.reference();
        records.push(record);
        if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
            self.text.push(' ');
        }
        self.text.push_str(&link);
        self.text.push(' ');
        Some(link)
    }
}

fn scoped_id(kind: &str, producer: &str) -> String {
    let producer = format!("{kind}_{producer}");
    if producer.len() <= 128
        && producer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return producer;
    }
    let slug = producer
        .split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = slug.trim_matches('-');
    let slug = &slug[..slug.len().min(48)];
    let units: Vec<_> = producer.encode_utf16().collect();
    let hash = |digest: u32, unit: &u16| (digest ^ u32::from(*unit)).wrapping_mul(0x01000193);
    let forward = units.iter().fold(0x811c9dc5, hash);
    let backward = units.iter().rev().fold(0x9dc5811c, hash);
    format!("{slug}-{forward:08x}{backward:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> ContextRecord {
        ContextRecord::Mention {
            version: 1,
            context_id: String::new(),
            label: "parser.rs".into(),
            path: "src/parser.rs".into(),
        }
    }

    #[test]
    fn recovering_drafts_keeps_the_original_keys_and_opaque_records_until_edited() {
        let mut store = DraftStore::default();
        let saved = r#"{"new-thread":{"text":"keep"},"remote/a":{"text":"note","attachments":[{"kind":"future"}]}}"#;
        assert!(!store.restore(saved).unwrap());
        assert_eq!(store.get("new-thread").unwrap().text(), "keep");
        assert!(store.get("remote/a").is_none());
        store.edit("remote/a".into(), |draft| draft.remove_attachments(&[]));
        let next = serde_json::to_value(&store).unwrap();
        assert_eq!(next["remote/a"]["attachments"][0]["kind"], "future");
        store.edit("remote/a".into(), |draft| draft.set_text("edited".into()));
        store.edit("new-thread".into(), |draft| draft.set_text(String::new()));
        let snapshot = serde_json::to_string(&store).unwrap();
        assert!(store.restore(&snapshot).unwrap());
        assert_eq!(store.get("remote/a").unwrap().text(), "edited");
        assert!(store.get("new-thread").is_none());
    }

    fn image(id: &str, size_bytes: u64) -> Attachment {
        Attachment {
            kind: s1_protocol::attachment::AttachmentKind::Image,
            id: id.into(),
            name: format!("{id}.png"),
            mime_type: "image/png".into(),
            size_bytes,
            source: None,
        }
    }

    #[test]
    fn undo_only_restores_an_attachment_in_the_draft_that_removed_it() {
        let mut store = DraftStore::default();
        store.edit("a".into(), |draft| {
            draft.add_attachment(image("shot", 8)).unwrap()
        });
        store.edit_attachments("a".into(), &[], &["shot".into()]);
        assert_eq!(serde_json::to_string(&store).unwrap(), "{}");
        let positions = [("shot".to_owned(), 0)];
        store.edit_attachments("b".into(), &positions, &[]);
        assert!(store.get("b").is_none());
        store.edit_attachments("a".into(), &positions, &[]);
        assert_eq!(store.get("a").unwrap().attachments()[0].id, "shot");
    }

    #[test]
    fn inline_positions_survive_restore_in_editor_order_without_changing_the_prompt() {
        let mut draft = Draft::default();
        draft.set_text("📷 here".into());
        draft.add_attachment(image("a", 3)).unwrap();
        draft.add_attachment(image("b", 3)).unwrap();
        draft.position_attachments(&[("b".into(), 2), ("a".into(), 2), ("foreign".into(), 3)]);
        let mut restored: Draft =
            serde_json::from_str(&serde_json::to_string(&draft).unwrap()).unwrap();
        assert_eq!(restored.text(), "📷 here");
        assert_eq!(
            restored.message_text(restored.text().into()),
            "📷 `b.png` `a.png` here"
        );
        assert_eq!(restored.message_text("other".into()), "other");
        assert_eq!(restored.attachments()[0].id, "b");
        assert_eq!(restored.attachment_offset("b"), Some(2));
        assert_eq!(restored.attachment_offset("foreign"), None);
        restored.remove_attachments(&["b".into()]);
        assert_eq!(restored.attachment_offset("b"), None);
        assert_eq!(restored.attachment_offset("a"), Some(2));
    }

    #[test]
    fn attachments_survive_a_save_keep_the_draft_and_respect_the_image_budget() {
        let mut draft = Draft::default();
        draft.add_attachment(image("a", 3)).unwrap();
        assert!(!draft.is_empty());
        let restored: Draft =
            serde_json::from_str(&serde_json::to_string(&draft).unwrap()).unwrap();
        assert_eq!(restored.attachments(), draft.attachments());
        let budget = s1_protocol::attachment::MAX_TOTAL_IMAGE_BYTES;
        assert_eq!(
            draft.add_attachment(image("b", budget)),
            Err(AttachmentRejection::Limit)
        );
        draft.remove_attachments(&["a".into()]);
        assert!(draft.is_empty());
    }

    #[test]
    fn saved_draft_restores_selection_for_side_command_and_removes_it_on_edit() {
        let mut draft = Draft::default();
        draft.set_text("/side Explain".into());
        let link = draft.add_context(selection()).unwrap();
        assert_eq!(
            draft.add_context(selection()).as_deref(),
            Some(link.as_str())
        );
        let text = draft.text().to_owned();
        assert_eq!(text.matches(&link).count(), 1);
        let json = serde_json::to_string(&draft).unwrap();
        let mut restored: Draft = serde_json::from_str(&json).unwrap();
        let question = text.strip_prefix("/side ").unwrap();
        assert_eq!(restored.context_for(question).unwrap().records.len(), 1);
        restored.set_text("Explain".into());
        assert!(restored.context_for(question).is_none());
    }
}
