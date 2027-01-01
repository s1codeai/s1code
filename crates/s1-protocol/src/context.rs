use serde::{Deserialize, Serialize};

use crate::attachment::{Attachment, AttachmentKind};
use crate::model::Timestamp;
use crate::string_enum;

string_enum! {
    pub enum ContextKind {
        Messages => "messages",
        SystemPrompt => "system_prompt",
        SystemTools => "system_tools",
        McpTools => "mcp_tools",
        McpInstructions => "mcp_instructions",
        CustomAgents => "custom_agents",
        MemoryFiles => "memory_files",
        Skills => "skills",
        CachedInput => "cached_input",
        NewInput => "new_input",
        Output => "output",
        Reasoning => "reasoning",
        Other => "other",
        AutocompactBuffer => "autocompact_buffer",
        FreeSpace => "free_space",
        McpToolsDeferred => "mcp_tools_deferred",
        SystemToolsDeferred => "system_tools_deferred",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSlice {
    pub kind: ContextKind,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub tokens: u64,
    #[serde(default)]
    pub loaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextFile {
    pub path: String,
    pub tokens: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextReport {
    pub used: u64,
    pub window: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<ContextSlice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_tools: Vec<ContextTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_files: Vec<ContextFile>,
    #[serde(default)]
    pub updated_at: Timestamp,
}

impl ContextReport {
    pub fn from_turn_tokens(
        used: u64,
        window: u64,
        cached: u64,
        input: u64,
        output: u64,
        reasoning: u64,
    ) -> Option<Self> {
        if used == 0 {
            return None;
        }
        let mut slices = Vec::new();
        let mut push = |kind, tokens: u64| {
            if tokens > 0 {
                slices.push(ContextSlice { kind, tokens });
            }
        };
        let cached = cached.min(input);
        let reasoning = reasoning.min(output);
        push(ContextKind::CachedInput, cached);
        push(ContextKind::NewInput, input - cached);
        push(ContextKind::Output, output - reasoning);
        push(ContextKind::Reasoning, reasoning);
        let counted: u64 = slices.iter().map(|slice| slice.tokens).sum();
        if counted > 0 && counted < used {
            slices.push(ContextSlice {
                kind: ContextKind::Other,
                tokens: used - counted,
            });
        }
        if counted > used {
            slices.clear();
        }
        if window > 0 && !slices.is_empty() {
            slices.push(ContextSlice {
                kind: ContextKind::FreeSpace,
                tokens: window.saturating_sub(used),
            });
        }
        Some(Self {
            used,
            window,
            slices,
            ..Self::default()
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<ContextReport>,
}

pub fn plain_context_text(text: &str) -> std::borrow::Cow<'_, str> {
    named_references(text, |_| true)
}

pub fn named_references(
    text: &str,
    named: impl Fn(&ContextReference<'_>) -> bool,
) -> std::borrow::Cow<'_, str> {
    let references = references(text);
    if references.is_empty() {
        return text.into();
    }
    let mut plain = String::with_capacity(text.len());
    let mut cursor = 0;
    for reference in references {
        plain.push_str(&text[cursor..reference.range.start]);
        if named(&reference) {
            plain.push_str(&reference.label);
        }
        cursor = reference.range.end;
    }
    plain.push_str(&text[cursor..]);
    plain.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_context_text_uses_labels_and_keeps_literal_code() {
        let text = "Check [parser.rs +13 to +14](s1-context://v1/review-comment/ctx_1) and [Terminal 2 lines 3-4](s1-context://v1/terminal/term) in [Deploy](s1-context://v1/thread/thr).";
        assert_eq!(
            plain_context_text(text),
            "Check parser.rs +13 to +14 and Terminal 2 lines 3-4 in Deploy."
        );
        let code = "`[example](s1-context://v1/mention/demo)`";
        assert_eq!(plain_context_text(code), code);
    }

    #[test]
    fn turn_tokens_split_into_slices_that_add_up() {
        let report = ContextReport::from_turn_tokens(1000, 10_000, 600, 900, 100, 40).unwrap();
        let kinds: Vec<_> = report.slices.iter().map(|s| (s.kind, s.tokens)).collect();
        assert_eq!(
            kinds,
            vec![
                (ContextKind::CachedInput, 600),
                (ContextKind::NewInput, 300),
                (ContextKind::Output, 60),
                (ContextKind::Reasoning, 40),
                (ContextKind::FreeSpace, 9000),
            ]
        );
    }

    #[test]
    fn a_missing_window_keeps_the_amount_and_missing_usage_reports_nothing() {
        assert_eq!(ContextReport::from_turn_tokens(0, 10, 0, 0, 0, 0), None);
        let windowless = ContextReport::from_turn_tokens(10, 0, 0, 10, 0, 0).unwrap();
        assert_eq!((windowless.used, windowless.window), (10, 0));
        assert_eq!(
            windowless.slices,
            [ContextSlice {
                kind: ContextKind::NewInput,
                tokens: 10
            }]
        );
    }

    #[test]
    fn breakdowns_larger_than_the_gauge_are_dropped() {
        let report = ContextReport::from_turn_tokens(100, 1000, 0, 200, 0, 0).unwrap();
        assert!(report.slices.is_empty());
        assert_eq!(report.used, 100);
    }
}
#[cfg(test)]
mod message_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn attachment_records_round_trip_and_images_include_the_bang() {
        for (kind, prefix, name, mime) in [
            ("image", "!", "shot.png", "image/png"),
            ("file", "", "walkthrough.mov", "video/quicktime"),
        ] {
            let wire = json!({"version":1,"records":[{
                "kind":kind,"version":1,"contextId":"ref_1","label":name,
                "attachmentId":"thr_1-copy","name":name,"mimeType":mime,"sizeBytes":7
            }]});
            let decoded: MessageContext = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&decoded).unwrap(), wire);
            let link = decoded.records[0].reference();
            assert_eq!(
                link,
                format!("{prefix}[{name}](s1-context://v1/{kind}/ref_1)")
            );
            let text = format!("🎨 {link}");
            assert_eq!(decoded.reference_offsets(&text)[0].1, 3);
            assert_eq!(&text[references(&text)[0].range.clone()], link);
            assert_eq!(plain_context_text(&text), format!("🎨 {name}"));
        }
    }

    #[test]
    fn result_snapshots_round_trip_only_supported_bounded_visible_content() {
        let record = json!({
            "kind":"result","version":1,"contextId":"result_1","label":"Code",
            "itemId":"itm_1","format":"code","text":"✨ source"
        });
        let wire = json!({"version":1,"records":[record]});
        let decoded: MessageContext = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), wire);
        let link = decoded.records[0].reference();
        assert_eq!(link, "[Code](s1-context://v1/result/result_1)");
        assert_eq!(decoded.reference_offsets(&format!("🎨 {link}"))[0].1, 3);
        let mut from_side_chat = wire.clone();
        from_side_chat["records"][0]["threadId"] = json!("thr_side");
        let decoded: MessageContext = serde_json::from_value(from_side_chat.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), from_side_chat);
        for (field, invalid) in [
            ("threadId", json!("not an id")),
            ("itemId", json!("")),
            ("format", json!("script")),
            ("text", json!("   ")),
            ("text", json!("🎨".repeat(8_001))),
        ] {
            let mut invalid_wire = wire.clone();
            invalid_wire["records"][0][field] = invalid;
            let skipped: MessageContext = serde_json::from_value(invalid_wire).unwrap();
            assert!(skipped.records.is_empty());
        }
    }

    #[test]
    fn unknown_and_invalid_records_are_dropped() {
        let decoded: MessageContext = serde_json::from_value(json!({
            "version": 1,
            "records": [
                {"kind":"mention","version":1,"contextId":"path","label":"Path","path":"src/lib.rs"},
                {"kind":"future","version":1,"contextId":"future","label":"Future"},
                {"kind":"mention","version":1,"contextId":"invalid","label":"Invalid","path":""}
            ]
        })).unwrap();
        assert_eq!(decoded.records.len(), 1);
        assert_eq!(decoded.records[0].context_id(), "path");
    }

    #[test]
    fn duplicate_record_ids_are_invalid_on_the_wire() {
        let record = json!({"kind":"mention", "version":1, "contextId":"path", "label":"Path", "path":"src/lib.rs"});
        assert!(
            serde_json::from_value::<MessageContext>(
                json!({"version":1,"records":[record,record]})
            )
            .is_err()
        );
    }

    #[test]
    fn examples_in_inline_and_closed_fenced_code_are_literal() {
        let chip = "[File](s1-context://v1/mention/file)";
        let input = format!("`{chip}`\n\n> ```md\n> {chip}\n> ```\n\n{chip}");
        let references = references(&input);
        assert_eq!(references.len(), 1);
        assert_eq!(references[0].range.end, input.len());
    }
}

pub const TERMINAL_TEXT_LIMIT: usize = 64_000;
pub const REVIEW_DIFF_LIMIT: usize = 32_000;
pub const RESULT_TEXT_LIMIT: usize = 16_000;
pub const CONTEXT_RECORD_LIMIT: usize = 200;
const LABEL_LIMIT: usize = 200;
const HREF_PREFIX: &str = "s1-context://v1/";

string_enum! {
    pub enum ResultFormat {
        Code => "code",
        Table => "table",
        Mermaid => "mermaid",
        Command => "command",
        Output => "output",
        Diff => "diff",
        Text => "text",
        Html => "html",
    }
}

string_enum! {
    pub enum ProjectItemKind {
        Post => "post",
        Memory => "memory",
        Watch => "watch",
        Routine => "routine",
        File => "file",
        Task => "task",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentContext {
    pub version: u8,
    pub context_id: String,
    pub label: String,
    pub attachment_id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ContextRecord {
    Image(AttachmentContext),
    File(AttachmentContext),
    Browser {
        version: u8,
        context_id: String,
        tab_id: String,
        label: String,
        text: String,
    },
    Result {
        version: u8,
        context_id: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        item_id: String,
        format: ResultFormat,
        text: String,
    },
    Terminal {
        version: u8,
        context_id: String,
        label: String,
        terminal_id: String,
        terminal_label: String,
        line_start: u32,
        line_end: u32,
        text: String,
    },
    ReviewComment {
        version: u8,
        context_id: String,
        label: String,
        section_id: String,
        section_title: String,
        file_path: String,
        start_index: u32,
        end_index: u32,
        range_label: String,
        text: String,
        diff: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fence_language: Option<String>,
    },
    Mention {
        version: u8,
        context_id: String,
        label: String,
        path: String,
    },
    ProjectItem {
        version: u8,
        context_id: String,
        label: String,
        item: ProjectItemKind,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        text: String,
    },
}

fn fits(value: &str, len: usize) -> bool {
    value.encode_utf16().take(len + 1).count() <= len
}

fn valid_project_item(label: &str, id: &str, thread: Option<&str>, text: &str) -> bool {
    nonempty(label.trim(), LABEL_LIMIT)
        && thread.is_none_or(valid_id)
        && fits(id, 2_048)
        && fits(text, RESULT_TEXT_LIMIT)
        && !(id.is_empty() && text.trim().is_empty())
}

fn nonempty(value: &str, len: usize) -> bool {
    !value.is_empty() && fits(value, len)
}

impl ContextRecord {
    pub fn for_attachment(context_id: String, attachment: &Attachment) -> Self {
        let data = AttachmentContext {
            version: 1,
            context_id,
            label: sanitize_label(&attachment.name, attachment.kind.as_str()),
            attachment_id: attachment.id.clone(),
            name: attachment.name.clone(),
            mime_type: attachment.mime_type.clone(),
            size_bytes: attachment.size_bytes,
        };
        match attachment.kind {
            AttachmentKind::Image => Self::Image(data),
            AttachmentKind::File => Self::File(data),
        }
    }

    pub fn attachment_id(&self) -> Option<&str> {
        match self {
            Self::Image(data) | Self::File(data) => Some(&data.attachment_id),
            Self::Browser { .. }
            | Self::Result { .. }
            | Self::Terminal { .. }
            | Self::ReviewComment { .. }
            | Self::Mention { .. }
            | Self::ProjectItem { .. } => None,
        }
    }

    pub fn post(&self) -> Option<&str> {
        if let Self::ProjectItem {
            item: ProjectItemKind::Post,
            id,
            ..
        } = self
        {
            Some(id)
        } else {
            None
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Image(_) => "image",
            Self::File(_) => "file",
            Self::Browser { .. } => "browser",
            Self::Result { .. } => "result",
            Self::Terminal { .. } => "terminal",
            Self::ReviewComment { .. } => "review-comment",
            Self::Mention { .. } => "mention",
            Self::ProjectItem { .. } => "project-item",
        }
    }

    pub fn context_id(&self) -> &str {
        match self {
            Self::Image(data) | Self::File(data) => &data.context_id,
            Self::Browser { context_id, .. }
            | Self::Result { context_id, .. }
            | Self::Terminal { context_id, .. }
            | Self::ReviewComment { context_id, .. }
            | Self::Mention { context_id, .. }
            | Self::ProjectItem { context_id, .. } => context_id,
        }
    }

    pub fn reference(&self) -> String {
        let label = match self {
            Self::Image(data) | Self::File(data) => &data.label,
            Self::Browser { label, .. }
            | Self::Result { label, .. }
            | Self::Terminal { label, .. }
            | Self::ReviewComment { label, .. }
            | Self::Mention { label, .. }
            | Self::ProjectItem { label, .. } => label,
        };
        let kind = self.kind();
        let label = sanitize_label(label, kind);
        let prefix = if matches!(self, Self::Image(_)) {
            "!"
        } else {
            ""
        };
        format!(
            "{prefix}[{label}]({HREF_PREFIX}{kind}/{})",
            self.context_id()
        )
    }

    pub fn valid(&self) -> bool {
        if !valid_id(self.context_id()) {
            return false;
        }
        match self {
            Self::Image(data) | Self::File(data) => {
                data.version == 1
                    && valid_id(&data.attachment_id)
                    && fits(&data.label, LABEL_LIMIT)
                    && nonempty(data.name.trim(), 255)
                    && nonempty(data.mime_type.trim(), 100)
            }
            Self::Browser {
                version,
                tab_id,
                label,
                text,
                ..
            } => {
                *version == 1
                    && valid_id(tab_id)
                    && nonempty(label, LABEL_LIMIT)
                    && nonempty(text, RESULT_TEXT_LIMIT)
            }
            Self::Result {
                version,
                label,
                thread_id,
                item_id,
                text,
                ..
            } => {
                *version == 1
                    && thread_id.as_deref().is_none_or(valid_id)
                    && !label.trim().is_empty()
                    && fits(label, LABEL_LIMIT)
                    && valid_id(item_id)
                    && !text.trim().is_empty()
                    && fits(text, RESULT_TEXT_LIMIT)
            }
            Self::Terminal {
                version,
                label,
                terminal_id,
                terminal_label,
                line_start,
                line_end,
                text,
                ..
            } => {
                *version == 1
                    && fits(label, LABEL_LIMIT)
                    && nonempty(terminal_id.trim(), 255)
                    && nonempty(terminal_label.trim(), 255)
                    && line_start <= line_end
                    && fits(text, TERMINAL_TEXT_LIMIT)
            }
            Self::ReviewComment {
                version,
                label,
                section_id,
                section_title,
                file_path,
                start_index,
                end_index,
                range_label,
                text,
                diff,
                fence_language,
                ..
            } => {
                *version == 1
                    && fits(label, LABEL_LIMIT)
                    && nonempty(section_id, 255)
                    && fits(section_title, 2_048)
                    && nonempty(file_path, 2_048)
                    && start_index <= end_index
                    && fits(range_label, 2_048)
                    && fits(text, 16_000)
                    && fits(diff, REVIEW_DIFF_LIMIT)
                    && fence_language
                        .as_ref()
                        .is_none_or(|language| fits(language, 64))
            }
            Self::Mention {
                version,
                label,
                path,
                ..
            } => *version == 1 && fits(label, LABEL_LIMIT) && nonempty(path, 2_048),
            Self::ProjectItem {
                version,
                label,
                id,
                thread_id,
                text,
                ..
            } => *version == 1 && valid_project_item(label, id, thread_id.as_deref(), text),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageContext {
    pub version: u8,
    pub records: Vec<ContextRecord>,
}

impl MessageContext {
    pub(crate) fn remap_attachments(&mut self, before: &[Attachment], after: &[Attachment]) {
        for record in &mut self.records {
            let Some(id) = record.attachment_id() else {
                continue;
            };
            if let Some((_, stored)) = before.iter().zip(after).find(|(file, _)| file.id == id) {
                *record = ContextRecord::for_attachment(record.context_id().to_owned(), stored);
            }
        }
    }

    pub fn has_results(&self) -> bool {
        self.records
            .iter()
            .any(|record| matches!(record, ContextRecord::Result { .. }))
    }

    pub fn new(records: Vec<ContextRecord>) -> Self {
        Self {
            version: 1,
            records,
        }
    }

    pub fn reference_offsets(&self, text: &str) -> Vec<(&ContextRecord, u32)> {
        let mut at = 0;
        let mut offset = 0;
        references(text)
            .into_iter()
            .filter_map(|reference| {
                offset += text[at..reference.range.start].encode_utf16().count() as u32;
                at = reference.range.start;
                let record = self
                    .records
                    .iter()
                    .find(|record| record.context_id() == reference.context_id)?;
                let literal_bang = text.as_bytes()[at] == b'!' && reference.kind != "image";
                Some((record, offset + u32::from(literal_bang)))
            })
            .collect()
    }
}

impl<'de> Deserialize<'de> for MessageContext {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        #[derive(Deserialize)]
        struct Wire {
            version: u8,
            records: Vec<serde_json::Value>,
        }
        let Wire { version, records } = Wire::deserialize(deserializer)?;
        if version != 1 || records.len() > CONTEXT_RECORD_LIMIT {
            return Err(D::Error::custom(
                "invalid message context version or record count",
            ));
        }
        let serialized = serde_json::to_string(&records).map_err(D::Error::custom)?;
        if serialized.encode_utf16().take(16_000_001).count() > 16_000_000 {
            return Err(D::Error::custom("message context exceeds size limit"));
        }
        let records: Vec<ContextRecord> = records
            .into_iter()
            .filter_map(|value| serde_json::from_value::<ContextRecord>(value).ok())
            .filter(ContextRecord::valid)
            .collect();
        let mut ids = std::collections::HashSet::new();
        if !records.iter().all(|record| ids.insert(record.context_id())) {
            return Err(D::Error::custom("duplicate message context id"));
        }
        Ok(Self::new(records))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ContextReference<'a> {
    pub kind: &'a str,
    pub context_id: &'a str,
    pub label: String,
    pub range: std::ops::Range<usize>,
}

pub fn sanitize_label(label: &str, kind: &str) -> String {
    let normalized = label.replace(['[', ']', '\\'], " ");
    let cleaned = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        kind.to_owned()
    } else {
        truncate_utf16(&cleaned, LABEL_LIMIT).to_owned()
    }
}

pub fn truncate_utf16(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (at, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > max {
            return &text[..at];
        }
    }
    text
}

fn valid_kind(kind: &str) -> bool {
    let mut bytes = kind.bytes();
    kind.len() <= 40
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn reference_at(text: &str, marker: usize) -> Option<ContextReference<'_>> {
    let open = text[..marker].rfind(['[', ']', '\n'])?;
    if text.as_bytes()[open] != b'[' {
        return None;
    }
    let label = &text[open + 1..marker];
    if label.encode_utf16().take(513).count() > 512 {
        return None;
    }
    let start = if open > 0 && text.as_bytes()[open - 1] == b'!' {
        open - 1
    } else {
        open
    };
    let href_start = marker + 2 + HREF_PREFIX.len();
    let href_len = text[href_start..].find(|c: char| c == ')' || c.is_whitespace())?;
    let end = href_start + href_len;
    if text.as_bytes()[end] != b')' {
        return None;
    }
    let (kind, context_id) = text[href_start..end].split_once('/')?;
    (valid_kind(kind) && valid_id(context_id)).then(|| ContextReference {
        kind,
        context_id,
        label: sanitize_label(label, kind),
        range: start..end + 1,
    })
}

fn code_ranges(text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
    if !text.contains(['`', '~']) {
        return Vec::new();
    }
    let markdown = text.strip_prefix('\u{feff}').unwrap_or(text);
    let offset = text.len() - markdown.len();
    Parser::new(markdown)
        .into_offset_iter()
        .map(|(event, range)| (event, range.start + offset..range.end + offset))
        .filter_map(|(event, range)| match event {
            Event::Code(_) => Some((range, true)),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                let source = &text[range.clone()];
                let fence = source.trim_start().as_bytes().first().copied()?;
                let opener = source
                    .trim_start()
                    .bytes()
                    .take_while(|ch| *ch == fence)
                    .count();
                let (_, last) = source
                    .trim_end_matches(['\r', '\n'])
                    .rsplit_once(['\n', '\r'])?;
                let last = last.trim_start_matches([' ', '\t', '>']).trim_end();
                (last.len() >= opener && last.bytes().all(|ch| ch == fence))
                    .then_some((range, false))
            }
            _ => None,
        })
        .collect()
}

pub fn references(text: &str) -> Vec<ContextReference<'_>> {
    let needle = "](s1-context://v1/";
    if !text.contains(needle) {
        return Vec::new();
    }
    let ranges = code_ranges(text);
    let mut code = ranges.iter().peekable();
    let mut end = 0;
    text.match_indices(needle)
        .filter_map(|(marker, _)| {
            let reference = reference_at(text, marker)?;
            while code
                .peek()
                .is_some_and(|(range, _)| range.end <= reference.range.start)
            {
                code.next();
            }
            if reference.range.start < end
                || code.peek().is_some_and(|(range, inline)| {
                    if *inline {
                        range.start <= reference.range.start && reference.range.end <= range.end
                    } else {
                        range.start < reference.range.end
                    }
                })
            {
                return None;
            }
            end = reference.range.end;
            Some(reference)
        })
        .collect()
}
