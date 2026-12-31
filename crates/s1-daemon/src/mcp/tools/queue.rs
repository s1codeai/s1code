use std::collections::BTreeSet;

use s1_protocol::ids::{RequestId, TaskId, ThreadId, TurnId};
use s1_protocol::item::{ItemBody, ItemStatus, Question};
use s1_protocol::model::{Actor, ThreadStatus, ThreadSummary, now_ms};
use s1_protocol::task::CompletionDelivery;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::text::{cut_graphemes, output_request_problem};
use super::{Context, active_run};
use crate::mcp::args::{Limit, nullable, page};
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
use crate::mcp::wake::{WAKE_CLIENT_PREFIX, is_wake};
use crate::store::{QueuedMessage, TaskUpdate};

const LIST_TEXT_CHARS: usize = 1_000;
const READ_TEXT_CHARS: usize = 16_000;
const DEFAULT_LIST_LIMIT: usize = 20;
const TEXT_MAX_CHARS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueAction {
    List,
    Read,
    Edit,
    Cancel,
    Reorder,
    PromoteToSteer,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueArgs {
    action: QueueAction,
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    queued_run_id: Option<TurnId>,
    text: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    before_run_id: Option<Option<TurnId>>,
    target_run_id: Option<TurnId>,
    #[serde(default)]
    cursor: usize,
    limit: Option<Limit<100>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    queued_run_id: TurnId,
    text: String,
    truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum QueueResult {
    #[serde(rename_all = "camelCase")]
    List {
        items: Vec<QueueEntry>,
        next_cursor: Option<usize>,
    },
    Entry(QueueEntry),
    Written {
        sequence: u64,
    },
}

fn required<T>(value: Option<T>, name: &str) -> ToolResult<T> {
    value.ok_or_else(|| ToolError::invalid(format!("This action needs `{name}`.")))
}

fn entry_view(entry: &QueuedMessage, max_chars: usize) -> QueueEntry {
    let (text, truncated) = cut_graphemes(&entry.text, max_chars);
    QueueEntry {
        queued_run_id: entry.turn_id.clone(),
        text: text.to_owned(),
        truncated,
    }
}

fn target_thread(cx: &Context<'_>, thread_id: Option<&ThreadId>) -> ToolResult<ThreadSummary> {
    let id = thread_id.unwrap_or(&cx.scope.thread_id);
    cx.thread(id, "The thread was not found.")
}

fn written(cx: &Context<'_>, thread: &ThreadId) -> ToolResult<QueueResult> {
    cx.engine.notices().status_changed();
    Ok(QueueResult::Written {
        sequence: cx.store().thread(thread)?.last_seq,
    })
}

pub fn queue(cx: &Context<'_>, args: QueueArgs) -> ToolResult<QueueResult> {
    ensure_local(args.environment_id.as_deref())?;
    match args.action {
        QueueAction::List => list_queue(cx, args),
        QueueAction::Read => read_queued(cx, args),
        QueueAction::Edit => {
            let queued = Writable::load(cx, &args)?;
            edit_queued(cx, &queued, args.text)
        }
        QueueAction::Cancel => {
            let queued = Writable::load(cx, &args)?;
            cancel_queued(cx, &queued)
        }
        QueueAction::Reorder => {
            let queued = Writable::load(cx, &args)?;
            reorder_queued(cx, &queued, args.before_run_id)
        }
        QueueAction::PromoteToSteer => {
            let queued = Writable::load(cx, &args)?;
            promote_queued(cx, &queued, args.target_run_id)
        }
    }
}

fn list_queue(cx: &Context<'_>, args: QueueArgs) -> ToolResult<QueueResult> {
    let thread = target_thread(cx, args.thread_id.as_ref())?;
    let entries = cx.store().queued(&thread.thread_id)?;
    let limit = Limit::or(args.limit, DEFAULT_LIST_LIMIT);
    let (entries, next_cursor) = page(entries, args.cursor, limit);
    Ok(QueueResult::List {
        items: entries
            .iter()
            .map(|entry| entry_view(entry, LIST_TEXT_CHARS))
            .collect(),
        next_cursor,
    })
}

fn read_queued(cx: &Context<'_>, args: QueueArgs) -> ToolResult<QueueResult> {
    let thread = target_thread(cx, args.thread_id.as_ref())?;
    let entries = cx.store().queued(&thread.thread_id)?;
    let run = required(args.queued_run_id, "queuedRunId")?;
    let entry = entries
        .iter()
        .find(|entry| entry.turn_id == run)
        .ok_or_else(|| ToolError::invalid("The queued message was not found."))?;
    Ok(QueueResult::Entry(entry_view(entry, READ_TEXT_CHARS)))
}

struct Writable {
    thread: ThreadSummary,
    run: TurnId,
    entries: Vec<QueuedMessage>,
}

impl Writable {
    fn load(cx: &Context<'_>, args: &QueueArgs) -> ToolResult<Self> {
        let caller = cx.live_caller()?;
        let thread = target_thread(cx, args.thread_id.as_ref())?;
        cx.within_limits(&caller, &thread)?;
        let run = required(args.queued_run_id.clone(), "queuedRunId")?;
        let entries = cx.store().queued(&thread.thread_id)?;
        Ok(Self {
            thread,
            run,
            entries,
        })
    }

    fn entry(&self) -> Option<&QueuedMessage> {
        self.entries.iter().find(|entry| entry.turn_id == self.run)
    }

    fn queued_entry(&self) -> ToolResult<&QueuedMessage> {
        self.entry()
            .ok_or_else(|| ToolError::refused(format!("Run {} is not queued.", self.run)))
    }
}

fn edit_queued(
    cx: &Context<'_>,
    queued: &Writable,
    text: Option<String>,
) -> ToolResult<QueueResult> {
    let text = required(text, "text")?;
    if text.chars().count() > TEXT_MAX_CHARS {
        return Err(ToolError::invalid(
            "text must be at most 100000 characters.",
        ));
    }
    if text.trim().eq_ignore_ascii_case("/logout") {
        return Err(ToolError::invalid(
            "A queued message cannot be edited into a provider sign-out.",
        ));
    }
    let entry = queued.queued_entry()?;
    if text.trim().is_empty() {
        return Err(ToolError::refused(format!(
            "Queued run {} cannot be edited to an empty message.",
            queued.run
        )));
    }
    if is_wake(entry) {
        return Err(ToolError::refused(
            "Automatic completion deliveries cannot be edited.",
        ));
    }
    if let Some(problem) = entry
        .output_schema
        .as_ref()
        .and_then(|schema| output_request_problem(schema, &text))
    {
        return Err(ToolError::refused(problem));
    }
    cx.engine.mutate_queue(
        &entry.thread_id,
        crate::store::QueueMutation::Edit(entry, &text),
    )?;
    written(cx, &queued.thread.thread_id)
}

fn cancel_queued(cx: &Context<'_>, queued: &Writable) -> ToolResult<QueueResult> {
    let entry = queued.queued_entry()?;
    cx.engine.mutate_queue(
        &entry.thread_id,
        crate::store::QueueMutation::Remove(&entry.queue_id),
    )?;
    if is_wake(entry) {
        dispose_wake(cx, entry)?;
    }
    written(cx, &queued.thread.thread_id)
}

fn reorder_queued(
    cx: &Context<'_>,
    queued: &Writable,
    before: Option<Option<TurnId>>,
) -> ToolResult<QueueResult> {
    let before = required(before, "beforeRunId")?;
    let entry = queued.queued_entry()?;
    if is_wake(entry) {
        return Err(ToolError::refused(
            "Automatic completion deliveries cannot be reordered.",
        ));
    }
    let before_entry = match &before {
        Some(before) => Some(
            queued
                .entries
                .iter()
                .find(|candidate| candidate.turn_id == *before)
                .ok_or_else(|| {
                    ToolError::refused(format!("Queue target {before} is not queued."))
                })?,
        ),
        None => None,
    };
    if before_entry.is_some_and(is_wake) {
        return Err(ToolError::refused(
            "Queued messages cannot be reordered ahead of automatic completion delivery.",
        ));
    }
    cx.engine.mutate_queue(
        &queued.thread.thread_id,
        crate::store::QueueMutation::Move(
            &entry.queue_id,
            before_entry.map(|candidate| candidate.queue_id.as_str()),
        ),
    )?;
    written(cx, &queued.thread.thread_id)
}

fn promote_queued(
    cx: &Context<'_>,
    queued: &Writable,
    target_run: Option<TurnId>,
) -> ToolResult<QueueResult> {
    let thread = &queued.thread;
    if !cx
        .engine
        .launcher()
        .capabilities(&thread.agent_id)
        .is_some_and(|caps| caps.steer)
    {
        return Err(ToolError::refused(
            "The selected provider cannot steer a running turn.",
        ));
    }
    let target_run = required(target_run, "targetRunId")?;
    let Some(active) = active_run(cx.store(), &thread.thread_id)? else {
        return Err(ToolError::refused(format!(
            "Thread {} is not active.",
            thread.thread_id
        )));
    };
    let entry = queued
        .entry()
        .ok_or_else(|| ToolError::refused(format!("Queued run {} is not queued.", queued.run)))?;
    if let Some(problem) = steer_problem(entry) {
        return Err(ToolError::refused(problem));
    }
    if active.turn_id != target_run || thread.status != ThreadStatus::Running {
        return Err(ToolError::refused(
            "The current turn is not running yet. Try again once it is.",
        ));
    }
    if cx.store().steerable_turn(&thread.thread_id)?.as_ref() != Some(&target_run) {
        return Err(ToolError::refused(
            "The current turn cannot be steered. The queued message starts when it ends.",
        ));
    }
    cx.engine
        .steer_queued(&thread.thread_id, &entry.turn_id, &target_run);
    written(cx, &thread.thread_id)
}

fn steer_problem(entry: &QueuedMessage) -> Option<&'static str> {
    if is_wake(entry) {
        return Some("Automatic completion deliveries cannot be promoted to Steer.");
    }
    if entry.fresh_context {
        return Some("A message that starts a fresh session can't steer the current turn.");
    }
    if entry.output_schema.is_some() {
        return Some("A message that asks for a result can't steer the current turn.");
    }
    if entry.is_maintenance() {
        return Some("This command must run as a separate turn.");
    }
    None
}

fn dispose_wake(cx: &Context<'_>, entry: &QueuedMessage) -> ToolResult<()> {
    let ids = entry
        .client_msg_id
        .as_ref()
        .and_then(|id| id.as_str().strip_prefix(WAKE_CLIENT_PREFIX))
        .unwrap_or_default();
    for task in ids.split(',').filter(|id| !id.is_empty()) {
        cx.store().update_task(
            &TaskId::from_raw(task),
            TaskUpdate::delivery(CompletionDelivery::Disposed),
            now_ms(),
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingAction {
    List,
    Read,
    Respond,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingArgs {
    action: PendingAction,
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    request_id: Option<RequestId>,
    answers: Option<Map<String, Value>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionView {
    id: String,
    header: String,
    question: String,
    options: Vec<OptionView>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    multi_select: bool,
}

#[derive(Debug, Serialize)]
pub struct OptionView {
    label: String,
    description: String,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum PendingResult {
    #[serde(rename_all = "camelCase")]
    List {
        request_ids: Vec<RequestId>,
    },
    #[serde(rename_all = "camelCase")]
    Read {
        request_id: RequestId,
        questions: Vec<QuestionView>,
    },
    Responded {
        sequence: u64,
    },
}

struct Asked {
    status: ItemStatus,
    questions: Vec<Question>,
}

fn questions_in(cx: &Context<'_>, thread: &ThreadId) -> ToolResult<Vec<(RequestId, Asked)>> {
    Ok(cx
        .store()
        .question_items(thread)?
        .into_iter()
        .filter_map(|item| {
            let ItemBody::Question {
                request_id,
                questions,
                ..
            } = item.body
            else {
                return None;
            };
            Some((
                request_id,
                Asked {
                    status: item.status,
                    questions,
                },
            ))
        })
        .collect())
}

fn pending_question(
    cx: &Context<'_>,
    thread: &ThreadId,
    request_id: &RequestId,
) -> ToolResult<Vec<Question>> {
    let asked = questions_in(cx, thread)?
        .into_iter()
        .find(|(id, _)| id == request_id)
        .map(|(_, asked)| asked)
        .ok_or_else(|| ToolError::invalid("The pending user-input request was not found."))?;
    match asked.status {
        ItemStatus::Pending | ItemStatus::Running => Ok(asked.questions),
        ItemStatus::Completed => Err(ToolError::invalid(
            "The user-input request was already answered.",
        )),
        ItemStatus::Failed => Err(ToolError::invalid(
            "The user-input request is no longer pending (expired).",
        )),
        ItemStatus::Cancelled => Err(ToolError::invalid(
            "The user-input request is no longer pending (cancelled).",
        )),
    }
}

fn unwrap_quoted_id(key: &str, ids: &BTreeSet<&str>) -> Option<String> {
    let stripped = key.strip_prefix('"')?.strip_suffix('"')?;
    if let Ok(parsed) = serde_json::from_str::<String>(key)
        && ids.contains(parsed.as_str())
    {
        return Some(parsed);
    }
    ids.contains(stripped).then(|| stripped.to_owned())
}

pub fn normalize_answer_keys(
    answers: Map<String, Value>,
    ids: &BTreeSet<&str>,
) -> Map<String, Value> {
    let mut remapped: Vec<(String, String)> = Vec::new();
    for key in answers.keys() {
        if ids.contains(key.as_str()) {
            continue;
        }
        if let Some(target) =
            unwrap_quoted_id(key, ids).filter(|target| !answers.contains_key(target))
        {
            remapped.push((key.clone(), target));
        }
    }
    let unique =
        |target: &String| remapped.iter().filter(|(_, other)| other == target).count() == 1;
    answers
        .into_iter()
        .map(|(key, value)| {
            match remapped
                .iter()
                .find(|(from, target)| *from == key && unique(target))
            {
                Some((_, target)) => (target.clone(), value),
                None => (key, value),
            }
        })
        .collect()
}

fn answer_values(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(text) => Some(vec![text.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Value::Object(map) => map.get("answers").and_then(answer_values),
        _ => None,
    }
}

pub async fn pending_request(cx: &Context<'_>, args: PendingArgs) -> ToolResult<PendingResult> {
    ensure_local(args.environment_id.as_deref())?;
    if args.action == PendingAction::Respond {
        let caller = cx.live_caller()?;
        let thread = target_thread(cx, args.thread_id.as_ref())?;
        cx.within_limits(&caller, &thread)?;
        let request_id = required(args.request_id, "requestId")?;
        let answers = required(args.answers, "answers")?;
        let questions = pending_question(cx, &thread.thread_id, &request_id)?;
        let ids: BTreeSet<&str> = questions
            .iter()
            .map(|question| question.id.as_str())
            .collect();
        let answers = normalize_answer_keys(answers, &ids);
        if let Some(unknown) = answers.keys().find(|key| !ids.contains(key.as_str())) {
            return Err(ToolError::refused(format!(
                "No question has the id \"{unknown}\". Key each answer by a question id."
            )));
        }
        let mut decoded = std::collections::BTreeMap::new();
        for (id, value) in answers {
            let values = answer_values(&value)
                .ok_or_else(|| ToolError::refused("The operation could not be completed."))?;
            decoded.insert(id, values);
        }
        cx.engine
            .answer_question(&thread.thread_id, request_id, decoded, Actor::Agent)
            .await
            .map_err(|err| ToolError::refused(err.to_string()))?;
        return Ok(PendingResult::Responded {
            sequence: cx.store().thread(&thread.thread_id)?.last_seq,
        });
    }
    let thread = target_thread(cx, args.thread_id.as_ref())?;
    match args.action {
        PendingAction::List => Ok(PendingResult::List {
            request_ids: questions_in(cx, &thread.thread_id)?
                .into_iter()
                .filter(|(_, asked)| {
                    matches!(asked.status, ItemStatus::Pending | ItemStatus::Running)
                })
                .map(|(id, _)| id)
                .collect(),
        }),
        PendingAction::Read | PendingAction::Respond => {
            let request_id = required(args.request_id, "requestId")?;
            let questions = pending_question(cx, &thread.thread_id, &request_id)?;
            Ok(PendingResult::Read {
                request_id,
                questions: questions
                    .into_iter()
                    .map(|question| QuestionView {
                        id: question.id,
                        header: question.header,
                        question: question.question,
                        options: question
                            .options
                            .into_iter()
                            .map(|option| OptionView {
                                label: option.label,
                                description: option.description,
                            })
                            .collect(),
                        multi_select: question.multi_select,
                    })
                    .collect(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn before_run_id_keeps_null_apart_from_absent() {
        let explicit: QueueArgs =
            serde_json::from_value(json!({ "action": "reorder", "beforeRunId": null })).unwrap();
        assert_eq!(explicit.before_run_id, Some(None));
        let absent: QueueArgs = serde_json::from_value(json!({ "action": "reorder" })).unwrap();
        assert_eq!(absent.before_run_id, None);
    }

    #[test]
    fn queued_text_is_cut_at_whole_graphemes() {
        let entry = QueuedMessage {
            transition: None,
            queue_id: "q".into(),
            thread_id: ThreadId::new(),
            client_msg_id: None,
            item_id: s1_protocol::ids::ItemId::new(),
            turn_id: s1_protocol::ids::TurnId::new(),
            text: "ab🇯🇵".into(),
            delegated_from: None,
            moved_from: None,
            fresh_context: false,
            output_schema: None,
            own_turn: false,
            attachments: Vec::new(),
            context: None,
            created_at: 0,
        };
        let cut = entry_view(&entry, 3);
        assert_eq!((cut.text.as_str(), cut.truncated), ("ab", true));
        let whole = entry_view(&entry, 4);
        assert_eq!((whole.text.as_str(), whole.truncated), ("ab🇯🇵", false));
    }

    #[test]
    fn list_results_serialize() {
        let list = QueueResult::List {
            items: Vec::new(),
            next_cursor: None,
        };
        assert_eq!(
            serde_json::to_value(list).unwrap(),
            json!({ "items": [], "nextCursor": null })
        );
        assert_eq!(
            serde_json::to_value(QueueResult::Written { sequence: 3 }).unwrap(),
            json!({ "sequence": 3 })
        );
    }
}
