use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use regex::Regex;
use s1_protocol::attachment::Attachment;
use s1_protocol::context::plain_context_text;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::model::{ThreadSummary, Timestamp, now_ms};
use s1_protocol::ops::ThreadUpdateParams;
use s1_provider::TextError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::Engine;
use crate::git::text_generation::TextGenerator;
use crate::mcp::time::IsoTime;
use crate::store::{Store, StoreResult, background::maintenance_command};
use crate::sync::LockExt;

const MAX_CONTEXT: usize = 8_000;
const MAX_MESSAGE: usize = 2_000;
const OMITTED: &str = "[Earlier content truncated]\n\n";
const TRUNCATED: &str = "\n[Content truncated]\n";
const MAX_TITLE_CHARS: usize = 120;
const MAX_FAILURE_CHARS: usize = 300;
pub const NEW_THREAD: &str = "New thread";

pub(crate) fn replaceable_title(title: &str, seed: &str) -> bool {
    let title = title.trim();
    title.is_empty()
        || title == NEW_THREAD
        || title == seed.trim()
        || maintenance_command(title)
        || title.rsplit_once(" thread ").is_some_and(|(_, number)| {
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleRegeneration {
    pub request_id: String,
    pub started_at: String,
}

impl TitleRegeneration {
    fn new(request_id: &str, at: Timestamp) -> Self {
        Self {
            request_id: request_id.to_owned(),
            started_at: IsoTime(at).format(),
        }
    }
}

#[derive(Default)]
pub struct TitleJobs {
    current: Mutex<HashMap<ThreadId, TitleRegeneration>>,
}

impl TitleJobs {
    pub fn start(&self, thread: &ThreadId, request_id: &str, at: Timestamp) -> TitleRegeneration {
        let job = TitleRegeneration::new(request_id, at);
        self.current.locked().insert(thread.clone(), job.clone());
        job
    }

    pub(crate) fn update_thread(
        &self,
        store: &Store,
        patch: &ThreadUpdateParams,
        session: Option<&str>,
    ) -> StoreResult<ThreadSummary> {
        let jobs =
            (patch.title.is_some() || patch.archived == Some(true)).then(|| self.current.locked());
        let updated = store.update_thread(patch, session, now_ms())?;
        if let Some(mut jobs) = jobs {
            jobs.remove(&patch.thread_id);
        }
        Ok(updated)
    }

    pub fn cancel(&self, thread: &ThreadId) {
        self.current.locked().remove(thread);
    }

    pub fn current(&self, thread: &ThreadId) -> Option<TitleRegeneration> {
        self.current.locked().get(thread).cloned()
    }

    fn is_current(&self, thread: &ThreadId, request_id: &str) -> bool {
        self.current
            .locked()
            .get(thread)
            .is_some_and(|job| job.request_id == request_id)
    }

    fn finish(&self, thread: &ThreadId, request_id: &str, apply: impl FnOnce()) -> bool {
        let mut current = self.current.locked();
        if current
            .get(thread)
            .is_some_and(|job| job.request_id == request_id)
        {
            current.remove(thread);
            apply();
            true
        } else {
            false
        }
    }
}

impl Engine {
    fn apply_title(&self, thread: &ThreadId, title: &str) -> StoreResult<()> {
        if let Some(updated) = self.store().set_generated_title(thread, title, now_ms())? {
            self.hub().thread_upserted(&updated);
        }
        Ok(())
    }

    pub(crate) fn start_initial_title(
        self: &Arc<Self>,
        thread: &ThreadId,
        message_id: &ClientMsgId,
        seed: &str,
        message: &str,
        attachments: &[Attachment],
    ) {
        if attachments.is_empty() && (message.trim().is_empty() || maintenance_command(message)) {
            return;
        }
        let seed = if seed.trim().is_empty() {
            attachments.first().map_or("", |item| item.name.as_str())
        } else {
            seed.trim()
        };
        let mut current = self.titles().current.locked();
        if current.contains_key(thread) {
            return;
        }
        match self.store().can_seed_title(thread, seed, message_id) {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                tracing::warn!(%thread, %error, "checking the initial thread title failed");
                return;
            }
        }
        if !seed.is_empty()
            && let Err(error) = self.apply_title(thread, seed)
        {
            tracing::warn!(%thread, %error, "setting the initial thread title failed");
            return;
        }
        let request_id = format!("s1-launch:{thread}:{message_id}:title");
        current.insert(
            thread.clone(),
            TitleRegeneration::new(&request_id, now_ms()),
        );
        drop(current);
        spawn(
            self.clone(),
            thread.clone(),
            request_id,
            Kind::Initial(Context {
                message: message.to_owned(),
                attachments: attachments.to_vec(),
            }),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    fn prefix(self) -> &'static str {
        match self {
            Self::User => "USER:\n",
            Self::Assistant => "ASSISTANT:\n",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub attachments: Vec<Attachment>,
}

pub fn messages(items: &[Item]) -> Vec<Message> {
    items
        .iter()
        .filter_map(|item| match &item.body {
            ItemBody::UserMsg {
                text,
                client_msg_id,
                attachments,
                moved_from: None,
                ..
            } if !client_msg_id
                .as_ref()
                .is_some_and(s1_protocol::ids::ClientMsgId::is_wake) =>
            {
                Some(Message {
                    role: Role::User,
                    text: plain_context_text(text).into_owned(),
                    attachments: attachments.clone(),
                })
            }
            ItemBody::AgentMsg { text } | ItemBody::SentMessage { text } => Some(Message {
                role: Role::Assistant,
                text: text.clone(),
                attachments: Vec::new(),
            }),
            ItemBody::UserMsg { .. }
            | ItemBody::Thought { .. }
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
            | ItemBody::HandoffRequest { .. }
            | ItemBody::LinkRequest { .. }
            | ItemBody::SecretRequest { .. }
            | ItemBody::HtmlRender { .. }
            | ItemBody::Ask { .. }
            | ItemBody::ProjectFile { .. }
            | ItemBody::TaskNews { .. } => None,
        })
        .collect()
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

pub fn limit_message(text: &str, budget: usize) -> String {
    let len = char_len(text);
    if len <= budget {
        return text.to_owned();
    }
    let marker = char_len(TRUNCATED);
    if budget <= marker {
        return String::new();
    }
    let available = budget - marker;
    let head = available.div_ceil(2);
    let tail = available - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(len - tail).collect();
    format!("{start}{TRUNCATED}{end}")
}

fn limit_section(text: &str, max: usize) -> String {
    if char_len(text) <= max {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}\n\n[truncated]")
}

struct Section<'a> {
    index: usize,
    message: &'a Message,
}

impl Section<'_> {
    fn contents(&self) -> String {
        let text = self.message.text.trim();
        let names: Vec<&str> = self
            .message
            .attachments
            .iter()
            .map(|attachment| attachment.name.as_str())
            .collect();
        let mut parts = Vec::new();
        if !text.is_empty() {
            parts.push(text.to_owned());
        }
        if !names.is_empty() {
            parts.push(format!("[Attachments: {}]", names.join(", ")));
        }
        parts.join("\n")
    }

    fn prefix(&self) -> &'static str {
        self.message.role.prefix()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub message: String,
    pub attachments: Vec<Attachment>,
}

struct Selection {
    texts: HashMap<usize, String>,
    remaining: i64,
}

impl Selection {
    fn add(&mut self, section: &Section<'_>, budget: i64) {
        if self.texts.contains_key(&section.index) {
            return;
        }
        let limit = budget.min(self.remaining) - char_len(section.prefix()) as i64 - 2;
        if limit <= char_len(TRUNCATED) as i64 {
            return;
        }
        let contents = limit_message(&section.contents(), limit as usize);
        if contents.is_empty() {
            return;
        }
        let text = format!("{}{contents}", section.prefix());
        self.remaining -= char_len(&text) as i64 + 2;
        self.texts.insert(section.index, text);
    }

    fn expand(&mut self, section: &Section<'_>) {
        let Some(previous) = self.texts.get(&section.index).cloned() else {
            return;
        };
        let budget = (char_len(&previous) as i64 + self.remaining
            - char_len(section.prefix()) as i64)
            .max(0);
        let expanded = format!(
            "{}{}",
            section.prefix(),
            limit_message(&section.contents(), budget as usize)
        );
        self.remaining -= char_len(&expanded) as i64 - char_len(&previous) as i64;
        self.texts.insert(section.index, expanded);
    }
}

fn select_sections(sections: &[Section<'_>], first_user: Option<&Section<'_>>) -> Selection {
    let mut selection = Selection {
        texts: HashMap::new(),
        remaining: (MAX_CONTEXT - char_len(OMITTED)) as i64,
    };
    if let Some(first) = first_user {
        selection.add(first, MAX_MESSAGE as i64);
    }
    let latest = |role: Role| {
        sections
            .iter()
            .rev()
            .filter(move |section| section.message.role == role)
    };
    for section in latest(Role::User) {
        let budget = (MAX_MESSAGE as i64).min(selection.remaining - 2_000);
        selection.add(section, budget);
    }
    for section in latest(Role::Assistant) {
        selection.add(section, MAX_MESSAGE as i64);
    }
    for role in [Role::User, Role::Assistant] {
        for section in latest(role) {
            selection.expand(section);
        }
    }
    selection
}

pub fn format_context(messages: &[Message]) -> Context {
    let sections: Vec<Section<'_>> = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| !message.text.trim().is_empty() || !message.attachments.is_empty())
        .map(|(index, message)| Section { index, message })
        .collect();
    let first_user = sections
        .iter()
        .find(|section| section.message.role == Role::User);
    let selected = select_sections(&sections, first_user).texts;
    let retained: Vec<&Section<'_>> = sections
        .iter()
        .filter(|section| selected.contains_key(&section.index))
        .collect();
    let truncated = retained.iter().any(|section| {
        selected.get(&section.index).map(String::as_str)
            != Some(format!("{}{}", section.prefix(), section.contents()).as_str())
    });
    let body = retained
        .iter()
        .filter_map(|section| selected.get(&section.index).cloned())
        .collect::<Vec<_>>()
        .join("\n\n");
    let marker = if truncated || retained.len() < sections.len() {
        OMITTED
    } else {
        ""
    };
    Context {
        message: format!("{marker}{body}"),
        attachments: context_attachments(first_user, &retained),
    }
}

fn context_attachments(
    first_user: Option<&Section<'_>>,
    retained: &[&Section<'_>],
) -> Vec<Attachment> {
    let first_attachment =
        first_user.and_then(|section| section.message.attachments.first().cloned());
    let recent: Vec<Attachment> = retained
        .iter()
        .flat_map(|section| section.message.attachments.iter().cloned())
        .filter(|attachment| {
            first_attachment
                .as_ref()
                .is_none_or(|first| first.id != attachment.id)
        })
        .collect();
    let keep = if first_attachment.is_some() { 3 } else { 4 };
    let mut attachments: Vec<Attachment> = first_attachment.into_iter().collect();
    attachments.extend(
        recent
            .iter()
            .skip(recent.len().saturating_sub(keep))
            .cloned(),
    );
    attachments
}

fn avoid_rule(project: Option<&str>, others: &str) -> String {
    match project.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!(
            "- Never include the project name ({}); the UI already shows it next to the title. Avoid {others}.",
            Value::String(name.to_owned())
        ),
        None => format!("- Avoid project names already visible in the UI, {others}."),
    }
}

const LENGTH_RULE: &str = "- 3-8 words, fewer than 40 characters.";
const COMPACT_RULE: &str = "- Use a compact noun phrase or clear action phrase.";
const THREAD_BEHAVIOR_RULE: &str = r#"- When asked about thread behavior, never include the referenced titles' topics. "[Fix login] why didn't this thread start?" means "Thread Startup Failure". Use linked topics only for requests about that work."#;
const TOOLING_RULE: &str = "- Models, subagents, tools, output formats, and monitoring instructions do not belong in the title unless they are themselves the topic.";
const UNFINISHED_RULE: &str = "- Do not claim the work is complete.";
const SOURCE_RULES: &str = r#"- Use attached images as primary context for UI issues.
- When a URL or attachment is the only source of the subject, use available tools to inspect it directly.
- Local git history is not evidence of what a linked PR or issue is about. Never title the thread after branch names, commit messages, or merged commits found in the checkout.
- If a linked PR or issue cannot be read, fall back to the user's stated action plus its number, such as "Take Over PR 8588". This is the one case where a PR or issue number belongs in the title."#;

fn initial_prompt(project: Option<&str>) -> String {
    format!(
        r#"Generate a title that will help the user recognize this s1code thread weeks later.
Return JSON with keys title and needsRefinement.
Set needsRefinement to true only if the subject is still unknown, such as an unresolved link, "fix this", or an unexplained attachment. Otherwise set it to false.

Before answering, silently reduce the request to:
- Subject: What system, feature, or problem is this really about?
- Outcome: What does the user ultimately want to understand or change?
- Incidental instructions: What only describes how the agent should do the work?

Title the subject and outcome. Discard incidental instructions.

Editorial rules:
{LENGTH_RULE}
{COMPACT_RULE}
- Capture the umbrella goal when the request lists several symptoms or steps.
{THREAD_BEHAVIOR_RULE}
- Name the product change, not the mock, plan, report, branch, or PR used to produce it.
{TOOLING_RULE}
- For reviews, name what is being reviewed and the relevant concern. Avoid generic titles such as "Review PR 123" when linked or attached context reveals the subject.
- For research, name the question domain rather than the requested research process.
{UNFINISHED_RULE}
- Do not copy and truncate the user's message.
{}
{SOURCE_RULES}"#,
        avoid_rule(project, "quotes, labels, filler, and trailing punctuation")
    )
}

fn regenerate_prompt(previous: &str, project: Option<&str>) -> String {
    format!(
        r#"Regenerate the title for an existing s1code thread so the user can recognize it weeks later.
The previous title was {}.
Return JSON with keys title and needsRefinement. Set needsRefinement to false.

Determine the title in this order:
1. Read the USER messages first. Identify the latest explicit durable goal. The original subject remains the subject until the user clearly changes what the thread is about.
2. Use ASSISTANT messages to resolve vague links, unnamed code, and discovered product nouns. Do not promote one assistant finding into the thread subject unless the user adopts it as a new goal.
3. Compare that subject with the previous title. Preserve accurate scope words, especially when earlier content is truncated. Replace the previous title when it is generic, artifact-based, a completion update, or contradicted by the thread.
4. Title the durable subject and desired outcome, not the current workflow state.

Editorial rules:
{LENGTH_RULE}
{COMPACT_RULE}
- Preserve the umbrella subject when later messages focus on one finding, provider, platform, or implementation detail.
{THREAD_BEHAVIOR_RULE}
- A thread progressing through research, planning, implementation, review, CI, merge, and monitoring has usually not changed subjects.
- Ignore deliverables and operations such as mocks, plans, HTML, branches, PRs, tests, CI, commits, merging, and monitoring unless they are the actual topic.
{TOOLING_RULE}
- Treat final operational follow-ups and assistant completion summaries as weak evidence of subject.
- For reviews, name the reviewed feature or system and its durable concern, not one finding from the review.
- For research, name the question domain rather than the research process.
{UNFINISHED_RULE}
- Do not copy and truncate a thread message.
{}
{SOURCE_RULES}
- Keep the previous title unchanged if it is already accurate. Otherwise return a meaningfully improved title, not a cosmetic paraphrase.

Examples of the distinction:
- A subagent-monitoring review that finds a Codex roster bug remains "Review Subagent Monitoring Risks," not "Codex Roster Bug Review."
- A vague failing-test request later identified as a lazy thread-feed mismatch becomes "Fix Lazy Thread Feed Test," not "Prevent Mobile Feed Regressions."
- A QR-sharing overhaul that ends with CI and merge work remains about QR sharing, not the PR lifecycle."#,
        Value::String(previous.to_owned()),
        avoid_rule(
            project,
            "PR numbers, quotes, labels, filler, and trailing punctuation"
        )
    )
}

fn preserve_end(message: &str) -> String {
    let (already, contents) = match message.strip_prefix(OMITTED) {
        Some(rest) => (true, rest),
        None => (false, message),
    };
    let len = char_len(contents);
    if !already && len <= MAX_CONTEXT {
        return contents.to_owned();
    }
    let tail: String = contents
        .chars()
        .skip(len.saturating_sub(MAX_CONTEXT))
        .collect();
    format!("{OMITTED}{tail}")
}

fn suffix(attachments: &[Attachment]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = attachments
        .iter()
        .map(|a| format!("- {} ({}, {} bytes)", a.name, a.mime_type, a.size_bytes))
        .collect();
    format!(
        "\n\nAttachment metadata:\n{}",
        limit_section(&lines.join("\n"), 4_000)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Initial(Context),
    Regenerate { previous: String },
}

pub fn prompt(kind: &Kind, project: Option<&str>, context: &Context) -> String {
    match kind {
        Kind::Initial(_) => format!(
            "{}\n\nUser message:\n{}{}",
            initial_prompt(project),
            limit_message(&plain_context_text(&context.message), MAX_CONTEXT),
            suffix(&context.attachments)
        ),
        Kind::Regenerate { previous } => format!(
            "{}\n\nThread contents:\n{}{}",
            regenerate_prompt(previous, project),
            preserve_end(&context.message),
            suffix(&context.attachments)
        ),
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "needsRefinement": { "type": "boolean" }
        },
        "required": ["title", "needsRefinement"],
        "additionalProperties": false
    })
}

fn unquote(text: &str) -> &str {
    for quote in ['\'', '"', '`'] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
            .filter(|inner| !inner.contains(quote))
        {
            return inner;
        }
    }
    text
}

pub fn sanitize(raw: &str) -> String {
    let decoded = serde_json::from_str::<Value>(raw.trim())
        .ok()
        .and_then(|value| {
            value
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let title = plain_context_text(decoded.as_deref().unwrap_or(raw));
    let first = title.trim().lines().next().unwrap_or_default().trim();
    let normalized = unquote(first)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return NEW_THREAD.to_owned();
    }
    if char_len(&normalized) <= MAX_TITLE_CHARS {
        return normalized;
    }
    let cut: String = normalized.chars().take(MAX_TITLE_CHARS - 3).collect();
    format!("{}...", cut.trim_end())
}

pub fn failure_message(error: &TextError) -> String {
    let Some(detail) = error
        .detail
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
    else {
        return "Title generation failed.".to_owned();
    };
    if char_len(detail) <= MAX_FAILURE_CHARS {
        return detail.to_owned();
    }
    let cut: String = detail.chars().take(MAX_FAILURE_CHARS - 1).collect();
    format!("{cut}…")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Renamed(String),
    Unchanged,
    Failed(String),
}

pub fn spawn(engine: Arc<Engine>, thread: ThreadId, request_id: String, kind: Kind) {
    tokio::spawn(async move {
        let (engine, thread, request_id, kind) = (&engine, &thread, &request_id, &kind);
        let outcome = generate_with_retry(matches!(kind, Kind::Initial(_)), || async {
            if !engine.titles().is_current(thread, request_id) {
                return None;
            }
            Some(generate(engine, thread, kind).await)
        })
        .await;
        if let Some(outcome) = outcome {
            complete(engine, thread, request_id, outcome);
        }
    });
}

async fn generate_with_retry<F: Future<Output = Option<Outcome>>>(
    initial: bool,
    mut generate: impl FnMut() -> F,
) -> Option<Outcome> {
    static REFUSAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:40[13]|forbidden|unauthori[sz]ed|quota|usage limit)\b")
            .expect("valid title provider refusal pattern")
    });
    let mut outcome = generate().await?;
    if initial {
        for delay in [Duration::from_secs(2), Duration::from_secs(4)] {
            if !matches!(&outcome, Outcome::Failed(message) if !REFUSAL.is_match(message)) {
                break;
            }
            tokio::time::sleep(delay).await;
            outcome = generate().await?;
        }
    }
    Some(outcome)
}

fn complete(engine: &Engine, thread: &ThreadId, request_id: &str, outcome: Outcome) {
    engine
        .titles()
        .finish(thread, request_id, || match outcome {
            Outcome::Renamed(title) => {
                if let Err(err) = engine.apply_title(thread, &title) {
                    tracing::warn!(%thread, "applying the generated title failed: {err}");
                }
            }
            Outcome::Unchanged => {}
            Outcome::Failed(message) => {
                tracing::warn!(%thread, "thread title generation failed: {message}")
            }
        });
}

async fn generate(engine: &Engine, thread_id: &ThreadId, kind: &Kind) -> Outcome {
    let Ok(thread) = engine.store().thread(thread_id) else {
        return Outcome::Failed("Title generation failed.".into());
    };
    let Ok(project) = engine.store().project(&thread.project_id) else {
        return Outcome::Failed("This thread's project no longer exists.".into());
    };
    let context = match kind {
        Kind::Initial(context) => context.clone(),
        Kind::Regenerate { .. } => {
            let items = match engine.store().message_items(thread_id) {
                Ok(items) => items,
                Err(error) => return Outcome::Failed(error.to_string()),
            };
            format_context(&messages(&items))
        }
    };
    if context.message.is_empty() && context.attachments.is_empty() {
        return Outcome::Failed("This thread has no messages to title yet.".into());
    }
    let Some(generator) = TextGenerator::resolve(
        engine.launcher(),
        engine.settings().text_generation_model_selection.as_ref(),
        Some(&thread.agent_id),
    ) else {
        return Outcome::Unchanged;
    };
    let cwd = thread
        .worktree_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from(&project.workspace_root));
    let request = generator.generate(cwd, prompt(kind, Some(&project.name), &context), schema());
    let generated = match request.await {
        Ok(value) => value,
        Err(error) => return Outcome::Failed(failure_message(&error)),
    };
    let raw = generated
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let title = sanitize(raw);
    if title.eq_ignore_ascii_case("title") {
        return Outcome::Failed("The model returned the placeholder title \"title\".".into());
    }
    let unchanged = title == NEW_THREAD
        || matches!(kind, Kind::Regenerate { previous } if title == previous.trim());
    if unchanged {
        Outcome::Unchanged
    } else {
        Outcome::Renamed(title)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: Role, text: &str) -> Message {
        Message {
            role,
            text: text.into(),
            attachments: Vec::new(),
        }
    }

    #[test]
    fn generated_titles_use_context_labels() {
        assert_eq!(
            sanitize(
                r#"{"title":"Review [parser.rs +13 to +14](s1-context://v1/review-comment/ctx_1)"}"#
            ),
            "Review parser.rs +13 to +14"
        );
    }

    #[test]
    fn sanitizes_titles() {
        assert_eq!(sanitize("  \"Fix Login Flow\"  \nmore"), "Fix Login Flow");
        assert_eq!(
            sanitize(r#"{"title":"Thread Startup Failure"}"#),
            "Thread Startup Failure"
        );
        assert_eq!(sanitize("   "), NEW_THREAD);
        assert_eq!(sanitize("a   b\tc"), "a b c");
        let long = "x".repeat(130);
        let cut = sanitize(&long);
        assert_eq!(cut.chars().count(), 120);
        assert!(cut.ends_with("..."));
    }

    #[test]
    fn truncates_the_middle_of_long_messages() {
        let text = "a".repeat(50) + &"b".repeat(50);
        let limited = limit_message(&text, 60);
        assert_eq!(limited.chars().count(), 60);
        assert!(limited.starts_with("aaaa") && limited.ends_with("bbbb"));
        assert!(limited.contains("[Content truncated]"));
        assert_eq!(limit_message("short", 60), "short");
        assert_eq!(limit_message(&text, 5), "");
    }

    #[test]
    fn formats_user_and_assistant_turns() {
        let context = format_context(&[
            message(Role::User, "Fix the login bug"),
            message(Role::Assistant, "  The token expired.  "),
            message(Role::User, ""),
        ]);
        assert_eq!(
            context.message,
            "USER:\nFix the login bug\n\nASSISTANT:\nThe token expired."
        );
    }

    #[test]
    fn long_threads_keep_the_first_and_latest_user_messages() {
        let mut all = vec![message(Role::User, "First goal")];
        for i in 0..20 {
            all.push(message(
                Role::Assistant,
                &format!("{i}{}", "z".repeat(1_500)),
            ));
        }
        all.push(message(Role::User, "Latest goal"));
        let context = format_context(&all);
        assert!(context.message.starts_with(OMITTED));
        assert!(context.message.contains("USER:\nFirst goal"));
        assert!(context.message.contains("USER:\nLatest goal"));
        assert!(context.message.chars().count() <= MAX_CONTEXT);
    }

    #[test]
    fn failure_messages_keep_the_last_line() {
        assert_eq!(
            failure_message(&TextError::new(
                "Claude CLI command failed: x\n\n  rate limited  "
            )),
            "rate limited"
        );
        assert_eq!(
            failure_message(&TextError::new(" \n")),
            "Title generation failed."
        );
        let long = failure_message(&TextError::new("y".repeat(400)));
        assert_eq!(long.chars().count(), 300);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn regenerate_prompts_name_the_previous_title() {
        let text = prompt(
            &Kind::Regenerate {
                previous: "Old".into(),
            },
            Some("repo"),
            &Context {
                message: "USER:\nhi".into(),
                attachments: Vec::new(),
            },
        );
        assert!(text.contains("The previous title was \"Old\"."));
        assert!(text.contains("Never include the project name (\"repo\")"));
        assert!(text.ends_with("Thread contents:\nUSER:\nhi"));
    }

    #[tokio::test(start_paused = true)]
    async fn initial_title_retries_on_the_virtual_clock() {
        let started = tokio::time::Instant::now();
        let mut attempts = Vec::new();
        let outcome = generate_with_retry(true, || {
            attempts.push(started.elapsed());
            std::future::ready(Some(Outcome::Failed("retry".into())))
        })
        .await;
        assert_eq!(outcome, Some(Outcome::Failed("retry".into())));
        assert_eq!(
            attempts,
            [
                Duration::ZERO,
                Duration::from_secs(2),
                Duration::from_secs(6)
            ]
        );
        for failure in [
            "403 Forbidden",
            "Unauthorized",
            "usage limit exceeded",
            "quota",
        ] {
            let mut attempts = 0;
            generate_with_retry(true, || {
                attempts += 1;
                std::future::ready(Some(Outcome::Failed(failure.into())))
            })
            .await;
            assert_eq!(attempts, 1);
        }
    }

    #[test]
    fn rename_and_archive_discard_late_titles_even_after_restore() {
        let jobs = TitleJobs::default();
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/repo", "repo", None, 0).unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 1)
            .unwrap()
            .thread_id;
        let mut patch = ThreadUpdateParams::new(thread.clone());
        jobs.start(&thread, "first", 2);
        patch.pinned = Some(true);
        jobs.update_thread(&store, &patch, None).unwrap();
        assert!(jobs.is_current(&thread, "first"));
        patch.title = Some("Chosen name".into());
        jobs.update_thread(&store, &patch, None).unwrap();
        assert!(!jobs.finish(&thread, "first", || panic!("overwrote manual rename")));
        jobs.start(&thread, "next", 3);
        let mut archive = ThreadUpdateParams::new(thread.clone());
        for value in [true, false] {
            archive.archived = Some(value);
            jobs.update_thread(&store, &archive, None).unwrap();
        }
        assert!(!jobs.finish(&thread, "next", || panic!("overwrote restored title")));
        assert_eq!(store.thread(&thread).unwrap().title, "Chosen name");
    }

    #[test]
    fn jobs_only_complete_the_current_request() {
        let jobs = TitleJobs::default();
        let thread = ThreadId::from_raw("thr_1");
        jobs.start(&thread, "a", 0);
        jobs.start(&thread, "b", 0);
        assert!(!jobs.finish(&thread, "a", || panic!("stale title")));
        assert!(jobs.finish(&thread, "b", || {}));
        assert!(jobs.current(&thread).is_none());
    }
}
