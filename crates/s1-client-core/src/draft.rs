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

const HISTORY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
struct Launch {
    key: String,
    draft: Draft,
    queued: Vec<Draft>,
    next: Draft,
}

impl Launch {
    fn drafts(&self) -> impl Iterator<Item = &Draft> {
        std::iter::once(&self.draft)
            .chain(&self.queued)
            .chain(std::iter::once(&self.next))
    }

    fn recover(self) -> (String, Draft) {
        let mut draft = self.draft;
        for message in self.queued {
            draft.append(message);
        }
        draft.append(self.next);
        (self.key, draft)
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct DraftStore {
    entries: BTreeMap<String, StoredDraft>,
    #[serde(skip)]
    removed: Vec<(String, Attachment)>,
    #[serde(skip)]
    launches: BTreeMap<String, Launch>,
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
        if let Some(launch) = self.launches.get(key) {
            return Some(&launch.next);
        }
        match self.entries.get(key)? {
            StoredDraft::Known(draft) => Some(draft),
            StoredDraft::Unreadable(_) => None,
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|(key, entry)| {
            matches!(entry, StoredDraft::Known(_)).then_some(key.as_str())
        })
    }

    pub fn move_content(
        &mut self,
        from: &str,
        to: &str,
        mut renew: impl FnMut(&Attachment) -> Attachment,
    ) -> bool {
        if from.is_empty()
            || to.is_empty()
            || from == to
            || self.entries.contains_key(to)
            || self.launches.contains_key(to)
            || !matches!(self.entries.get(from), Some(StoredDraft::Known(_)))
        {
            return false;
        }
        let Some(StoredDraft::Known(mut draft)) = self.entries.remove(from) else {
            return false;
        };
        let mut offsets = std::mem::take(&mut draft.attachment_offsets);
        draft.uploaded.clear();
        for file in &mut draft.attachments {
            let offset = offsets.remove(&file.id);
            *file = renew(file);
            if let Some(offset) = offset {
                draft.attachment_offsets.insert(file.id.clone(), offset);
            }
        }
        self.removed.retain(|(owner, _)| owner != from);
        self.entries
            .insert(to.to_owned(), StoredDraft::Known(draft));
        true
    }

    pub fn launch(&mut self, key: String, id: String) {
        let draft = match self.entries.remove(&key) {
            Some(StoredDraft::Known(draft)) => draft,
            Some(unreadable @ StoredDraft::Unreadable(_)) => {
                self.entries.insert(key.clone(), unreadable);
                Draft::default()
            }
            None => Draft::default(),
        };
        self.launches.insert(
            id,
            Launch {
                key,
                draft,
                queued: Vec::new(),
                next: Draft::default(),
            },
        );
    }

    pub fn hand_over(&mut self, from: &str, to: String, text: &str) {
        let Some(StoredDraft::Known(draft)) = self.entries.get(from) else {
            return;
        };
        let draft = draft.clone().tail(text);
        self.entries.remove(from);
        self.edit(to, |held| held.append(draft));
    }

    pub fn launched(&self, id: &str) -> Option<&Draft> {
        self.launches.get(id).map(|launch| &launch.draft)
    }

    pub fn queue_launch(&mut self, id: &str) -> Result<(), s1_protocol::ErrorCode> {
        use s1_protocol::ErrorCode;
        let launch = self
            .launches
            .get_mut(id)
            .ok_or(ErrorCode::AlreadyResolved)?;
        if launch.queued.len() + 1 >= crate::outbox::MAX_PENDING {
            return Err(ErrorCode::ServerBusy);
        }
        if launch.next.is_empty() {
            return Err(ErrorCode::InvalidParams);
        }
        launch.queued.push(std::mem::take(&mut launch.next));
        Ok(())
    }

    pub fn complete_launch(&mut self, id: &str, destination: String) -> Vec<Draft> {
        let Some(launch) = self.launches.remove(id) else {
            return Vec::new();
        };
        self.removed.retain(|(owner, _)| owner != id);
        if !launch.next.is_empty() {
            self.edit(destination, |draft| draft.append(launch.next));
        }
        launch.queued
    }

    pub fn finish_launch(&mut self, id: &str) -> Option<Draft> {
        self.removed.retain(|(owner, _)| owner != id);
        self.launches.remove(id).map(|launch| launch.draft)
    }

    pub fn return_launch(&mut self, id: &str) -> bool {
        let Some(launch) = self.launches.get(id) else {
            return false;
        };
        if self.entries.contains_key(&launch.key) {
            return false;
        }
        self.removed.retain(|(owner, _)| owner != id);
        if let Some((key, draft)) = self.launches.remove(id).map(Launch::recover)
            && !draft.is_empty()
        {
            self.entries.insert(key, StoredDraft::Known(draft));
        }
        true
    }

    pub fn rejoin_launch(&mut self, id: &str) {
        if let Some((key, draft)) = self.launches.remove(id).map(Launch::recover) {
            self.edit(key, |current| current.append(draft));
        }
    }

    pub fn held(&self) -> impl Iterator<Item = &Attachment> {
        let entries = self.entries.values().flat_map(|entry| match entry {
            StoredDraft::Known(draft) => draft.attachments(),
            StoredDraft::Unreadable(_) => &[],
        });
        let launches = self.launches.values();
        entries.chain(
            launches
                .flat_map(Launch::drafts)
                .flat_map(Draft::attachments),
        )
    }

    pub fn removed(&self) -> impl Iterator<Item = &Attachment> {
        self.removed.iter().map(|(_, item)| item)
    }

    pub fn persisted(
        &self,
        unsent: Vec<(String, Draft)>,
        stored: impl Fn(&str) -> Option<String>,
    ) -> serde_json::Result<String> {
        let launches = self.launches.values().cloned().map(Launch::recover);
        let mut held: BTreeMap<String, Draft> = BTreeMap::new();
        for (key, draft) in unsent.into_iter().chain(launches) {
            held.entry(key).or_default().append(draft);
        }
        let mut entries = serde_json::Map::new();
        for (key, entry) in &self.entries {
            let value = match entry {
                StoredDraft::Known(draft) => {
                    let mut whole = held.remove(key).unwrap_or_default();
                    whole.append(draft.clone());
                    whole.stored(&stored)?
                }
                StoredDraft::Unreadable(value) => value.clone(),
            };
            entries.insert(key.clone(), value);
        }
        for (key, draft) in held {
            if !entries.contains_key(&key) && !draft.is_empty() {
                entries.insert(key, draft.stored(&stored)?);
            }
        }
        serde_json::to_string(&entries)
    }

    pub fn take_stored(&mut self) -> Vec<(String, Attachment, Option<String>)> {
        let mut files = Vec::new();
        for (key, entry) in &mut self.entries {
            let StoredDraft::Known(draft) = entry else {
                continue;
            };
            let mut uploaded = std::mem::take(&mut draft.uploaded);
            for item in &draft.attachments {
                files.push((key.clone(), item.clone(), uploaded.remove(&item.id)));
            }
        }
        files
    }

    pub fn forget_prefix(&mut self, prefix: &str) {
        self.launches
            .retain(|_, launch| !launch.key.starts_with(prefix));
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
                if !draft.attachments.iter().any(|file| file.id == item.id) {
                    draft.attachments.push(item.clone());
                }
                false
            });
            draft.position_attachments(positions);
        });
        history.drain(..history.len().saturating_sub(MAX_ATTACHMENTS));
        let mut bytes = 0;
        let kept = history
            .iter()
            .rev()
            .take_while(|(_, item)| {
                bytes += item.size_bytes;
                bytes <= HISTORY_BYTES
            })
            .count();
        history.drain(..history.len() - kept);
        self.removed = history;
    }

    pub fn edit<T>(&mut self, key: String, change: impl FnOnce(&mut Draft) -> T) -> T {
        if let Some(launch) = self.launches.get_mut(&key) {
            return change(&mut launch.next);
        }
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

#[derive(Clone, Debug, PartialEq, Default, Deserialize, Serialize)]
pub struct Draft {
    text: String,
    context: Option<MessageContext>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    attachment_offsets: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    uploaded: BTreeMap<String, String>,
}

const OPENING: &str = "([{\"'“‘（「『《【";
const CLOSING: &str = ",.;:!?)]}\"'”’…，。；：！？）」』》】、";

impl Draft {
    fn stored(
        mut self,
        remote: &impl Fn(&str) -> Option<String>,
    ) -> serde_json::Result<serde_json::Value> {
        self.uploaded = self
            .attachments
            .iter()
            .filter_map(|item| Some((item.id.clone(), remote(&item.id)?)))
            .collect();
        serde_json::to_value(self)
    }

    pub fn append(&mut self, next: Self) {
        if next.is_empty() {
            return;
        }
        if !self.text.is_empty() && !next.text.is_empty() {
            self.text.push_str("\n\n");
        }
        let base = self.text.encode_utf16().count() as u32;
        self.text.push_str(&next.text);
        self.attachment_offsets.extend(
            next.attachment_offsets
                .into_iter()
                .map(|(id, offset)| (id, base + offset)),
        );
        self.attachments.extend(next.attachments);
        if let Some(added) = next.context {
            let records = &mut self
                .context
                .get_or_insert_with(|| MessageContext::new(Vec::new()))
                .records;
            for record in added.records {
                if !records
                    .iter()
                    .any(|held| held.context_id() == record.context_id())
                {
                    records.push(record);
                }
            }
        }
    }

    pub fn from_message(text: String, context: Option<MessageContext>) -> Self {
        let mut draft = Self {
            context,
            ..Self::default()
        };
        draft.set_text(text);
        draft
    }

    pub fn from_sent(
        text: String,
        context: Option<MessageContext>,
        attachments: Vec<Attachment>,
    ) -> Self {
        if attachments.is_empty() {
            return Self::from_message(text, context);
        }
        let mut body = String::new();
        let mut cursor = 0;
        let mut offset = 0;
        let mut positions = Vec::new();
        if let Some(context) = &context {
            for reference in references(&text) {
                let Some(id) = context
                    .records
                    .iter()
                    .find(|record| record.context_id() == reference.context_id)
                    .and_then(ContextRecord::attachment_id)
                else {
                    continue;
                };
                if !attachments.iter().any(|file| file.id == id) {
                    continue;
                }
                let before = &text[cursor..reference.range.start];
                body.push_str(before);
                offset += before.encode_utf16().count() as u32;
                positions.push((id.to_owned(), offset));
                cursor = reference.range.end;
            }
        }
        body.push_str(&text[cursor..]);
        let mut draft = Self::from_message(body, context);
        draft.attachments = attachments;
        draft.position_attachments(&positions);
        draft
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn can_retarget(&self) -> bool {
        references(&self.text)
            .iter()
            .all(|reference| reference.kind == "environment")
    }

    pub fn tail(mut self, text: &str) -> Self {
        let lead = self.text.rfind(text).unwrap_or_default();
        let lead = self.text[..lead].encode_utf16().count() as u32;
        let end = text.encode_utf16().count() as u32;
        for offset in self.attachment_offsets.values_mut() {
            *offset = offset.saturating_sub(lead).min(end);
        }
        self.set_text(text.to_owned());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.attachments.is_empty()
    }

    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }

    pub fn admits(&self, incoming: &[Attachment]) -> Result<(), AttachmentRejection> {
        let combined: Vec<_> = self.attachments.iter().chain(incoming).cloned().collect();
        let records = self
            .context
            .as_ref()
            .map_or(0, |context| context.records.len());
        if records + combined.len() > CONTEXT_RECORD_LIMIT || limit_error(&combined).is_some() {
            return Err(AttachmentRejection::Limit);
        }
        Ok(())
    }

    pub fn add_attachment(&mut self, attachment: Attachment) -> Result<(), AttachmentRejection> {
        self.admits(std::slice::from_ref(&attachment))?;
        self.attachments.push(attachment);
        Ok(())
    }

    pub fn attachment_offset(&self, id: &str) -> Option<u32> {
        self.attachment_offsets.get(id).copied()
    }

    pub fn message(&self, text: String) -> (String, Option<MessageContext>) {
        let mut context = self.context_for(&text);
        if !self.attachments.is_empty() && text.trim().is_empty() {
            return (String::new(), None);
        }
        if self.attachment_offsets.is_empty() || text != self.text {
            return (text, context);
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
            if !message.is_empty()
                && !message.ends_with(|c: char| c.is_whitespace() || OPENING.contains(c))
            {
                message.push(' ');
            }
            let id = scoped_id(item.kind.as_str(), &item.id);
            let record = ContextRecord::for_attachment(id, item);
            message.push_str(&record.reference());
            context
                .get_or_insert_with(|| MessageContext::new(Vec::new()))
                .records
                .push(record);
            if !tail.is_empty()
                && !tail.starts_with(|c: char| c.is_whitespace() || CLOSING.contains(c))
            {
                message.push(' ');
            }
        }
        message.push_str(tail);
        (message, context)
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

    pub fn has_results(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(MessageContext::has_results)
    }

    pub fn remove_context(&mut self, id: &str) -> bool {
        if !self.context.as_ref().is_some_and(|context| {
            context
                .records
                .iter()
                .any(|record| record.context_id() == id)
        }) {
            return false;
        }
        let mut text = String::with_capacity(self.text.len());
        let mut cursor = 0;
        for reference in references(&self.text)
            .into_iter()
            .filter(|r| r.context_id == id)
        {
            let range = reference.range;
            text.push_str(&self.text[cursor..range.start]);
            cursor = range.end;
            if (text.is_empty() || text.ends_with(char::is_whitespace))
                && self.text[cursor..].starts_with(' ')
            {
                cursor += 1;
            }
            let at = text.encode_utf16().count() as u32;
            let removed = self.text[range.start..cursor].encode_utf16().count() as u32;
            for offset in self.attachment_offsets.values_mut() {
                *offset -= offset.saturating_sub(at).min(removed);
            }
        }
        if cursor == 0 {
            return false;
        }
        text.push_str(&self.text[cursor..]);
        self.set_text(text);
        true
    }

    pub fn add_context(&mut self, mut record: ContextRecord) -> Option<String> {
        let kind = record.kind();
        let producer = match &record {
            ContextRecord::Image(_) | ContextRecord::File(_) => return None,
            ContextRecord::Mention { path, .. } => path.clone(),
            ContextRecord::Result {
                item_id,
                format,
                text,
                ..
            } => {
                use sha2::{Digest, Sha256};
                let digest = Sha256::digest(serde_json::to_vec(&(item_id, format, text)).ok()?);
                format!("{digest:x}")
            }
            ContextRecord::ProjectItem { item, id, text, .. } => {
                use sha2::{Digest, Sha256};
                let digest = Sha256::digest(serde_json::to_vec(&(item, id, text)).ok()?);
                format!("{digest:x}")
            }
            ContextRecord::Browser { .. }
            | ContextRecord::Terminal { .. }
            | ContextRecord::ReviewComment { .. } => serde_json::to_string(&record).ok()?,
        };
        let id = scoped_id(kind, &producer);
        match &mut record {
            ContextRecord::Image(_) | ContextRecord::File(_) => return None,
            ContextRecord::Browser {
                context_id, label, ..
            }
            | ContextRecord::Result {
                context_id, label, ..
            }
            | ContextRecord::Terminal {
                context_id, label, ..
            }
            | ContextRecord::ReviewComment {
                context_id, label, ..
            }
            | ContextRecord::Mention {
                context_id, label, ..
            }
            | ContextRecord::ProjectItem {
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
            if matches!(record, ContextRecord::Result { .. }) {
                return Some(existing.reference());
            }
            let link = record.reference();
            *existing = record;
            return Some(link);
        }
        if records.len() + self.attachments.len() >= CONTEXT_RECORD_LIMIT {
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
    fn switching_machines_keeps_global_references_but_does_not_reinterpret_local_threads_or_files()
    {
        let draft = |text: &str| Draft::from_message(text.to_owned(), None);
        assert!(draft("fix this on [Build](s1-context://v1/environment/00000000-0000-4000-8000-000000000012)").can_retarget());
        assert!(!draft("see [Thread](s1-context://v1/thread/thr_A)").can_retarget());
        let mut file = Draft::default();
        let reference = file.add_context(selection()).unwrap();
        file.set_text(reference);
        assert!(!file.can_retarget());
        file.set_text("just prose".into());
        assert!(file.can_retarget());
    }

    #[test]
    fn a_move_preserves_the_destination_draft_and_replaces_host_scoped_uploads() {
        let mut store = DraftStore::default();
        store.edit("source".into(), |draft| {
            draft.set_text("finish this".into());
            draft.add_context(selection()).unwrap();
            draft.add_attachment(image("local-old", 8)).unwrap();
            draft.position_attachments(&[("local-old".into(), 5)]);
        });
        store.edit("dest".into(), |draft| draft.set_text("other".into()));
        assert!(!store.move_content("source", "dest", |_| panic!("no upload")));
        assert_eq!(store.get("dest").unwrap().text(), "other");
        let before = store.get("source").unwrap().clone();
        assert!(
            store.move_content("source", "available", |file| Attachment {
                id: "local-new".into(),
                ..file.clone()
            })
        );
        let after = store.get("available").unwrap();
        assert_eq!(after.text(), before.text());
        assert_eq!(
            after.context_for(after.text()),
            before.context_for(before.text())
        );
        assert_eq!(after.attachment_offset("local-new"), Some(5));
        assert_eq!(after.attachment_offset("local-old"), None);
        assert_eq!(after.attachments()[0].id, "local-new");
        assert!(store.get("source").is_none());
        assert!(!store.move_content("source", "available", |_| panic!("only once")));
        assert!(
            !store
                .persisted(Vec::new(), |id| (id == "local-old")
                    .then(|| "stale-host-id".into()))
                .unwrap()
                .contains("stale-host-id")
        );
    }

    #[test]
    fn a_question_moves_to_the_other_draft_without_its_command() {
        let mut store = DraftStore::default();
        store.edit("main".into(), |draft| draft.set_text("/side Why?".into()));
        store.edit("side".into(), |draft| draft.set_text("Earlier".into()));
        store.hand_over("main", "side".into(), "Why?");
        store.hand_over("absent", "side".into(), "");
        assert!(store.get("main").is_none());
        assert_eq!(store.get("side").unwrap().text(), "Earlier\n\nWhy?");
    }

    #[test]
    fn an_edit_before_creation_is_saved_and_returned_with_the_first_message() {
        let mut store = DraftStore::default();
        let key = "host/new-thread";
        let id = "host/launch-1";
        store.edit(key.into(), |draft| draft.set_text("Open".into()));
        store.launch(key.into(), id.into());
        store.edit(id.into(), |draft| {
            draft.set_text("Next".into());
            draft.add_attachment(image("next", 8)).unwrap();
            draft.position_attachments(&[("next".into(), 4)]);
        });
        let mut restored = DraftStore::default();
        restored
            .restore(&store.persisted(Vec::new(), |_| None).unwrap())
            .unwrap();
        assert!(store.return_launch(id));
        for drafts in [store, restored] {
            assert!(drafts.get(id).is_none());
            let draft = drafts.get(key).unwrap();
            assert_eq!(draft.text(), "Open\n\nNext");
            assert_eq!(draft.attachment_offset("next"), Some(10));
        }
    }

    #[test]
    fn queued_follow_ups_leave_in_order_and_only_unsubmitted_text_moves_to_the_chat_draft() {
        let mut store = DraftStore::default();
        let id = "host/launch-1";
        let key = "host/new-thread";
        store.edit(key.into(), |draft| draft.set_text("Open".into()));
        store.launch(key.into(), id.into());
        for text in ["more", "last"] {
            store.edit(id.into(), |draft| {
                draft.set_text(text.into());
                draft.add_attachment(image(text, 8)).unwrap();
            });
            store.queue_launch(id).unwrap();
            assert!(store.get(id).unwrap().is_empty());
        }
        store.edit(id.into(), |draft| draft.set_text("next".into()));
        store.edit(key.into(), |draft| draft.set_text("other".into()));
        assert_eq!(store.held().count(), 2);
        let mut restored = DraftStore::default();
        restored
            .restore(&store.persisted(Vec::new(), |_| None).unwrap())
            .unwrap();
        assert_eq!(
            restored.get(key).unwrap().text(),
            "Open\n\nmore\n\nlast\n\nnext\n\nother"
        );
        let queued = store.complete_launch(id, "host/thread".into());
        assert_eq!(
            queued.iter().map(Draft::text).collect::<Vec<_>>(),
            ["more", "last"]
        );
        assert_eq!(queued[1].attachments()[0].id, "last");
        assert_eq!(store.get("host/thread").unwrap().text(), "next");
        assert_eq!(store.get(key).unwrap().text(), "other");
        assert!(store.complete_launch(id, "host/thread".into()).is_empty());
        assert!(store.get(id).is_none());
    }

    #[test]
    fn a_launch_owns_its_draft_and_two_launches_never_share_one() {
        let mut store = DraftStore::default();
        let key = "host/new-thread";
        for (launch, text) in [("one", "first"), ("two", "second")] {
            store.edit(key.into(), |draft| {
                draft.set_text(text.into());
                draft.add_attachment(image(text, 8)).unwrap();
            });
            store.launch(key.into(), launch.into());
            assert!(store.get(key).is_none());
        }
        store.edit(key.into(), |draft| draft.set_text("third".into()));
        assert_eq!(store.launched("one").unwrap().text(), "first");
        assert_eq!(store.launched("two").unwrap().attachments()[0].id, "second");
        assert!(!store.return_launch("one"));
        assert_eq!(store.get(key).unwrap().text(), "third");
        assert_eq!(store.finish_launch("two").unwrap().text(), "second");
        assert!(store.launched("two").is_none());
        store.edit(key.into(), |draft| draft.set_text(String::new()));
        assert!(store.return_launch("one"));
        assert_eq!(store.get(key).unwrap().text(), "first");
        assert_eq!(store.get(key).unwrap().attachments()[0].id, "first");
        assert!(!store.return_launch("one"));
    }

    #[test]
    fn a_side_question_travels_with_its_files_and_comes_back_behind_newer_text() {
        let mut store = DraftStore::default();
        store.edit("t".into(), |draft| {
            draft.set_text("/side 📷 side".into());
            draft.add_attachment(image("shot", 8)).unwrap();
            draft.position_attachments(&[("shot".into(), 9)]);
        });
        store.launch("t".into(), "side-1".into());
        let question = store.launched("side-1").unwrap().clone().tail("📷 side");
        assert_eq!(question.text(), "📷 side");
        assert_eq!(question.attachment_offset("shot"), Some(3));
        assert_eq!(
            question.message("📷 side".into()).0,
            "📷 ![shot.png](s1-context://v1/image/image_shot) side"
        );
        let only_files = store.launched("side-1").unwrap().clone().tail("");
        assert_eq!(only_files.attachments(), question.attachments());
        assert_eq!(only_files.attachment_offset("shot"), Some(0));
        store.edit("t".into(), |draft| draft.set_text("newer".into()));
        store.rejoin_launch("side-1");
        let draft = store.get("t").unwrap();
        assert_eq!(draft.text(), "newer\n\n/side 📷 side");
        assert_eq!(draft.attachment_offset("shot"), Some(16));
        assert!(store.launched("side-1").is_none());
        store.rejoin_launch("side-1");
        assert_eq!(store.get("t").unwrap().attachments().len(), 1);
    }

    #[test]
    fn unsent_messages_are_saved_ahead_of_the_next_draft_with_their_files() {
        let mut store = DraftStore::default();
        let part = |text: &str, id: &str, at: u32| {
            let mut draft = Draft::from_message(text.into(), None);
            draft.add_attachment(image(id, 8)).unwrap();
            draft.position_attachments(&[(id.into(), at)]);
            draft
        };
        store.edit("t".into(), |draft| *draft = part("next", "local-2", 4));
        let unsent = vec![
            ("t".to_owned(), part("📷 sent", "local-1", 2)),
            ("other".to_owned(), part("alone", "local-3", 0)),
        ];
        store.edit("new-thread".into(), |draft| draft.set_text("launch".into()));
        store.launch("new-thread".into(), "l".into());
        let saved = store
            .persisted(unsent, |id| (id == "local-1").then(|| "pending-1".into()))
            .unwrap();
        assert_eq!(store.get("t").unwrap().text(), "next");
        let mut restored = DraftStore::default();
        assert!(restored.restore(&saved).unwrap());
        let draft = restored.get("t").unwrap();
        assert_eq!(draft.text(), "📷 sent\n\nnext");
        assert_eq!(draft.attachment_offset("local-1"), Some(2));
        assert_eq!(draft.attachment_offset("local-2"), Some(13));
        assert_eq!(restored.get("other").unwrap().text(), "alone");
        assert_eq!(restored.get("new-thread").unwrap().text(), "launch");
        let files = restored.take_stored();
        let remote = |id: &str| {
            let found = files.iter().find(|(_, item, _)| item.id == id).unwrap();
            (found.0.as_str(), found.2.as_deref())
        };
        assert_eq!(remote("local-1"), ("t", Some("pending-1")));
        assert_eq!(remote("local-2"), ("t", None));
        assert_eq!(remote("local-3"), ("other", None));
        assert!(
            !serde_json::to_string(&restored)
                .unwrap()
                .contains("pending-1")
        );
    }

    #[test]
    fn every_holder_of_a_file_is_listed_until_the_last_one_lets_go() {
        let mut store = DraftStore::default();
        let ids = |items: Vec<&Attachment>| -> Vec<String> {
            items.into_iter().map(|item| item.id.clone()).collect()
        };
        for id in ["kept", "undone", "launched"] {
            store.edit("a".into(), |draft| {
                draft.add_attachment(image(id, 8)).unwrap()
            });
        }
        store.edit_attachments("a".into(), &[], &["undone".into()]);
        assert_eq!(ids(store.held().collect()), ["kept", "launched"]);
        assert_eq!(ids(store.removed().collect()), ["undone"]);
        store.launch("a".into(), "l".into());
        assert_eq!(ids(store.held().collect()), ["kept", "launched"]);
        store.finish_launch("l");
        assert_eq!(store.held().count(), 0);
        for n in 0..9 {
            let id = format!("big-{n}");
            store.edit("a".into(), |draft| {
                draft.add_attachment(image(&id, 8 << 20)).unwrap()
            });
            store.edit_attachments("a".into(), &[], &[id]);
        }
        let removed = ids(store.removed().collect());
        assert_eq!(removed.len(), 8);
        assert_eq!(removed[0], "big-1");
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
        store.edit_attachments("a".into(), &[], &["shot".into()]);
        store.edit("a".into(), |draft| {
            draft.add_attachment(image("shot", 8)).unwrap();
        });
        store.edit_attachments("a".into(), &positions, &[]);
        assert_eq!(store.get("a").unwrap().attachments(), &[image("shot", 8)]);
    }

    #[test]
    fn inline_video_preserves_the_selection_and_binds_the_original_file_name() {
        let mut draft = Draft::default();
        let mention = draft.add_context(selection()).unwrap();
        draft.set_text(format!("Compare 🎥 with {mention}"));
        draft
            .add_attachment(Attachment {
                kind: s1_protocol::attachment::AttachmentKind::File,
                name: "cut [2].mov".into(),
                id: "video1".into(),
                mime_type: "video/quicktime".into(),
                size_bytes: 16,
                source: None,
            })
            .unwrap();
        draft.position_attachments(&[("video1".into(), 10)]);
        let (text, context) = draft.message(draft.text().into());
        assert_eq!(
            text,
            format!("Compare 🎥 [cut 2 .mov](s1-context://v1/file/file_video1) with {mention}")
        );
        let context = context.unwrap();
        let refs = context.reference_offsets(&text);
        let ContextRecord::File(file) = refs[0].0 else {
            panic!("expected a file")
        };
        assert_eq!(file.name, "cut [2].mov");
        assert_eq!(file.mime_type, "video/quicktime");
        assert_eq!(file.size_bytes, 16);
        assert_eq!(refs[1].0.reference(), mention);
        let mut edit = Draft::from_sent(text, Some(context), draft.attachments);
        edit.remove_attachments(&["video1".into()]);
        let (text, context) = edit.message(edit.text().into());
        assert_eq!(text, format!("Compare 🎥  with {mention}"));
        assert_eq!(context.unwrap().records[0].reference(), mention);
    }

    #[test]
    fn inline_positions_survive_restore_and_bind_records_in_editor_order() {
        let mut draft = Draft::default();
        draft.set_text("📷 here".into());
        draft.add_attachment(image("a", 3)).unwrap();
        draft.add_attachment(image("b", 3)).unwrap();
        draft.position_attachments(&[("b".into(), 2), ("a".into(), 2), ("foreign".into(), 3)]);
        let mut restored: Draft =
            serde_json::from_str(&serde_json::to_string(&draft).unwrap()).unwrap();
        assert_eq!(restored.text(), "📷 here");
        let (text, context) = restored.message(restored.text().into());
        assert_eq!(
            text,
            "📷 ![b.png](s1-context://v1/image/image_b) ![a.png](s1-context://v1/image/image_a) here"
        );
        let context = context.unwrap();
        assert_eq!(context.records[0].attachment_id(), Some("b"));
        assert_eq!(context.records[1].attachment_id(), Some("a"));
        assert_eq!(restored.message("other".into()), ("other".into(), None));
        let mut quoted = Draft::default();
        quoted.set_text("See (, then.".into());
        quoted.add_attachment(image("c", 3)).unwrap();
        quoted.add_attachment(image("d", 3)).unwrap();
        quoted.position_attachments(&[("c".into(), 5), ("d".into(), 6)]);
        assert_eq!(
            quoted.message(quoted.text().into()).0,
            "See (![c.png](s1-context://v1/image/image_c), ![d.png](s1-context://v1/image/image_d) then."
        );
        let only_files = restored.clone().tail("");
        assert_eq!(only_files.message("".into()), (String::new(), None));
        assert_eq!(only_files.attachments().len(), 2);
        let editing = Draft::from_sent(text, Some(context), restored.attachments().to_vec());
        assert_eq!(editing.attachment_offset("b"), Some(3));
        assert_eq!(editing.attachment_offset("a"), Some(4));
        assert_eq!(
            editing.message(editing.text().into()).0,
            restored.message(restored.text().into()).0
        );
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
    fn result_snapshots_stay_distinct_and_removal_moves_only_later_attachments() {
        let snapshot = |text: &str, label: &str| {
            serde_json::from_value(serde_json::json!({
                "kind":"result", "version":1, "contextId":"", "itemId":"itm_1",
                "format":"output", "label":label, "text":text
            }))
            .unwrap()
        };
        let mut draft = Draft::default();
        draft.set_text("🎨 Explain".into());
        let first = draft.add_context(snapshot("first", "Output")).unwrap();
        let same = draft.add_context(snapshot("first", "Other label")).unwrap();
        assert_eq!(same, first);
        let second = draft.add_context(snapshot("second", "Output")).unwrap();
        assert_ne!(first, second);
        let example = format!("`{first}`");
        draft.set_text(format!("{}{}", draft.text(), example));
        draft.add_attachment(image("before", 8)).unwrap();
        draft.add_attachment(image("after", 8)).unwrap();
        let end = draft.text().encode_utf16().count() as u32;
        draft.position_attachments(&[("before".into(), 2), ("after".into(), end)]);
        let mut draft: Draft =
            serde_json::from_str(&serde_json::to_string(&draft).unwrap()).unwrap();
        let original = draft.context_for(draft.text()).unwrap();
        assert_eq!(original.records.len(), 2);
        assert!(draft.remove_context(original.records[0].context_id()));
        assert!(!draft.remove_context(original.records[0].context_id()));
        assert_eq!(draft.text(), format!("🎨 Explain {second} {example}"));
        assert_eq!(draft.attachment_offset("before"), Some(2));
        assert_eq!(
            draft.attachment_offset("after"),
            Some(draft.text().encode_utf16().count() as u32)
        );
        assert_eq!(
            draft.context_for(draft.text()).unwrap().records,
            original.records[1..]
        );
        draft.set_text("Done".into());
        assert!(draft.context_for(&second).is_none());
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
