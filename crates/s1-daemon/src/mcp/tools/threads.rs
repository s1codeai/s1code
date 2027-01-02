use std::cmp::Reverse;
use std::collections::BTreeSet;

use s1_protocol::ids::{ItemId, ProjectId, RequestId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{Actor, CreationSource, ThreadSummary, Timestamp, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{BackgroundKind, BackgroundWork, CompletionDelivery, InteractionMode};
use s1_protocol::workstream::ask::AskAbout;
use serde::{Deserialize, Serialize};

use super::messaging::{is_provider_subagent, live_question_ids};
use super::status::Status;
use super::{Context, effective_model, last_finished_run};
use crate::engine::Engine;
use crate::mcp::args::{Limit, Text, page};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::mcp::time::IsoTime;
use crate::store::{RunRow, TaskUpdate, TimelinePage};

const DEFAULT_LIST_LIMIT: usize = 10;
const DEFAULT_READ_LIMIT: usize = 10;
const DEFAULT_RUN_LIMIT: usize = 1;
const DEFAULT_ITEM_MAX_CHARS: usize = 500;
const READ_RESULT_MAX_BYTES: usize = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relationship {
    Subagent,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    environment_id: Option<String>,
    project_id: Option<ProjectId>,
    #[serde(default)]
    all_projects: bool,
    #[serde(default)]
    statuses: Vec<Status>,
    title_contains: Option<Text<256>>,
    done: Option<bool>,
    snoozed: Option<bool>,
    #[serde(default)]
    include_subagents: bool,
    #[serde(default)]
    cursor: usize,
    limit: Option<Limit<100>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItem {
    thread_id: ThreadId,
    project_id: ProjectId,
    title: String,
    link: String,
    created_by: Actor,
    creation_source: CreationSource,
    status: Status,
    latest_run_id: Option<TurnId>,
    provider_instance_id: String,
    model: String,
    runtime_mode: PermissionMode,
    interaction_mode: InteractionMode,
    linked_pull_request: Option<()>,
    done: bool,
    done_at: Option<IsoTime>,
    snoozed: bool,
    snoozed_until: Option<IsoTime>,
    pinned: bool,
    pending_background_tasks: Vec<PendingBackgroundTask>,
    waiting_for_input: bool,
    parent_thread_id: Option<ThreadId>,
    relationship_to_parent: Option<Relationship>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
    item_count: u64,
    created_at: IsoTime,
    updated_at: IsoTime,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadList {
    project_id: Option<ProjectId>,
    current_thread_id: Option<ThreadId>,
    threads: Vec<ListItem>,
    next_cursor: Option<usize>,
    total: usize,
}

struct ThreadFacts {
    runs: Vec<RunRow>,
    item_count: u64,
    model: String,
}

impl ThreadFacts {
    fn load(engine: &Engine, thread: &ThreadSummary) -> ToolResult<Self> {
        Ok(Self {
            runs: engine.store().runs(&thread.thread_id)?,
            item_count: engine.store().item_count(&thread.thread_id)?,
            model: effective_model(engine, thread).unwrap_or_default(),
        })
    }
}
fn effective_status(thread: &ThreadSummary, work: &[BackgroundWork]) -> Status {
    let status = Status::from(thread.status);
    if status != Status::Failed && work.iter().any(BackgroundWork::holds) {
        Status::Waiting
    } else {
        status
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingBackgroundTask {
    task_id: String,
    kind: BackgroundKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    child_thread_id: Option<ThreadId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pull_request_number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    awaited: Option<bool>,
}

fn pending_tasks(thread: &ThreadSummary, facts: &ThreadFacts) -> Vec<BackgroundWork> {
    thread.pending_background(thread.status.is_busy() || facts.runs.iter().any(RunRow::is_active))
}

fn pending_task_views(pending: Vec<BackgroundWork>) -> Vec<PendingBackgroundTask> {
    pending
        .into_iter()
        .map(|task| PendingBackgroundTask {
            task_id: task.task_id,
            kind: task.kind,
            description: task.label,
            child_thread_id: task.child_thread_id,
            pull_request_number: task.pull_request_number,
            awaited: task.awaited.then_some(true),
        })
        .collect()
}

fn read_only(thread: &ThreadSummary) -> Option<bool> {
    is_provider_subagent(thread).then_some(true)
}

fn list_item(thread: &ThreadSummary, facts: &ThreadFacts, now: Timestamp) -> ListItem {
    let child = thread.is_subagent();
    let organization = &thread.organization;
    let pending = pending_tasks(thread, facts);
    ListItem {
        thread_id: thread.thread_id.clone(),
        project_id: thread.project_id.clone(),
        title: thread.title.clone(),
        link: thread_link(&thread.thread_id, Some(&thread.title)),
        created_by: thread.created_by,
        creation_source: thread.creation_source,
        status: effective_status(thread, &pending),
        latest_run_id: facts.runs.last().map(|run| run.turn_id.clone()),
        provider_instance_id: thread.agent_id.clone(),
        model: facts.model.clone(),
        runtime_mode: thread.permission_mode,
        interaction_mode: thread.interaction_mode,
        linked_pull_request: None,
        done: organization.is_done(),
        done_at: organization.done_at.map(IsoTime),
        snoozed: organization.snoozed(now),
        snoozed_until: organization.snoozed_until.map(IsoTime),
        pinned: organization.pinned_at.is_some(),
        pending_background_tasks: pending_task_views(pending),
        waiting_for_input: thread.pending_request.is_some(),
        parent_thread_id: thread.parent_thread_id.clone(),
        relationship_to_parent: child.then_some(Relationship::Subagent),
        read_only: read_only(thread),
        item_count: facts.item_count,
        created_at: IsoTime(thread.created_at),
        updated_at: IsoTime(thread.updated_at),
    }
}

pub(super) fn is_listed(thread: &ThreadSummary, own: &BTreeSet<ThreadId>) -> bool {
    !thread.is_subagent() || (own.contains(&thread.thread_id) && !is_provider_subagent(thread))
}

pub fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<ThreadList> {
    ensure_local(args.environment_id.as_deref())?;
    let own = cx.project_chats()?;
    let only_own = !own.is_empty() && args.project_id.is_none() && !args.all_projects;
    let project = match args.project_id {
        Some(project) => Some(project),
        None if args.all_projects || only_own => None,
        None => Some(cx.caller()?.project_id),
    };
    let title = args.title_contains.as_deref().map(str::to_lowercase);
    let now = cx.engine.clock().now_ms();
    let mut threads: Vec<ThreadSummary> = cx
        .store()
        .listed_threads(project.as_ref(), args.include_subagents || !own.is_empty())?
        .into_iter()
        .filter(|t| !only_own || own.contains(&t.thread_id))
        .filter(|t| args.include_subagents || is_listed(t, &own))
        .filter(|t| {
            args.done
                .is_none_or(|done| t.organization.is_done() == done)
        })
        .filter(|t| {
            args.snoozed
                .is_none_or(|snoozed| t.organization.snoozed(now) == snoozed)
        })
        .filter(|t| {
            title
                .as_ref()
                .is_none_or(|q| t.title.to_lowercase().contains(q))
        })
        .collect();
    if !args.statuses.is_empty() {
        let mut matching = Vec::new();
        for thread in threads {
            let pending = thread.pending_background(thread.status.is_busy());
            let status = if !pending.is_empty()
                && super::active_run(cx.store(), &thread.thread_id)?.is_some()
            {
                thread.status.into()
            } else {
                effective_status(&thread, &pending)
            };
            if args.statuses.contains(&status) {
                matching.push(thread);
            }
        }
        threads = matching;
    }
    threads.sort_by_key(|t| Reverse(t.updated_at));
    let total = threads.len();
    let limit = Limit::or(args.limit, DEFAULT_LIST_LIMIT);
    let (threads, next_cursor) = page(threads, args.cursor, limit);
    let items = threads
        .iter()
        .map(|thread| {
            Ok(list_item(
                thread,
                &ThreadFacts::load(cx.engine, thread)?,
                now,
            ))
        })
        .collect::<ToolResult<Vec<_>>>()?;
    Ok(ThreadList {
        project_id: project,
        current_thread_id: Some(cx.scope.thread_id.clone()),
        threads: items,
        next_cursor,
        total,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Messages,
    Activity,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadArgs {
    environment_id: Option<String>,
    thread_id: ThreadId,
    item_id: Option<ItemId>,
    text_offset: Option<usize>,
    #[serde(default)]
    view: View,
    after_position: Option<i64>,
    before_position: Option<usize>,
    limit: Option<Limit<100>>,
    run_limit: Option<Limit<50>>,
    max_chars_per_item: Option<Limit<20_000>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    thread_id: ThreadId,
    project_id: ProjectId,
    title: String,
    link: String,
    created_by: Actor,
    creation_source: CreationSource,
    status: Status,
    latest_run_id: Option<TurnId>,
    active_run_id: Option<TurnId>,
    provider_instance_id: String,
    model: String,
    runtime_mode: PermissionMode,
    interaction_mode: InteractionMode,
    linked_pull_request: Option<()>,
    title_regeneration: Option<crate::titles::TitleRegeneration>,
    branch: Option<String>,
    worktree_path: Option<String>,
    parent_thread_id: Option<ThreadId>,
    relationship_to_parent: Option<Relationship>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
    run_count: usize,
    item_count: u64,
    pending_request_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pending_question_request_ids: Vec<RequestId>,
    archived: bool,
    done: bool,
    done_at: Option<IsoTime>,
    snoozed: bool,
    snoozed_until: Option<IsoTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pinned: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pending_background_tasks: Vec<PendingBackgroundTask>,
    created_at: IsoTime,
    updated_at: IsoTime,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    run_id: TurnId,
    ordinal: usize,
    status: Status,
    provider_instance_id: String,
    model: String,
    requested_at: IsoTime,
    started_at: Option<IsoTime>,
    completed_at: Option<IsoTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Local,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    position: usize,
    visibility: Visibility,
    source_thread_id: ThreadId,
    item_id: ItemId,
    run_id: Option<TurnId>,
    message_id: Option<String>,
    created_by: Option<Actor>,
    creation_source: Option<CreationSource>,
    #[serde(rename = "type")]
    kind: &'static str,
    status: ItemStatus,
    title: Option<String>,
    text: Option<String>,
    text_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_text_offset: Option<usize>,
    updated_at: IsoTime,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRead {
    thread: Detail,
    recent_runs: Vec<Run>,
    items: Vec<TimelineItem>,
    next_position: Option<usize>,
    has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    earlier_position: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
}

const TRUNCATED_NOTE: &str = "Some items are cut off (`textTruncated`). For the rest, raise `maxCharsPerItem`, or read again with that `itemId` and `textOffset=nextTextOffset`.";

fn item_type(body: &ItemBody) -> &'static str {
    match body {
        ItemBody::UserMsg { .. } => "user_message",
        ItemBody::AgentMsg { .. } | ItemBody::SentMessage { .. } | ItemBody::TaskNews { .. } => {
            "assistant_message"
        }
        ItemBody::Thought { .. } => "reasoning",
        ItemBody::Plan { .. } => "todo_list",
        ItemBody::ProposedPlan { .. } => "proposed_plan",
        ItemBody::Question { .. } | ItemBody::Ask { .. } => "user_input_request",
        ItemBody::ReadSearch { .. } => "file_search",
        ItemBody::EditDiff { .. } => "file_change",
        ItemBody::ExecCommand { .. } => "command_execution",
        ItemBody::Delegation { .. } => "subagent",
        ItemBody::Generic { .. } => "dynamic_tool",
        ItemBody::ContextReset { .. } | ItemBody::System { .. } => "system_notice",
        ItemBody::HandoffRequest { .. } => "handoff_request",
        ItemBody::LinkRequest { .. } => "link_request",
        ItemBody::SecretRequest { .. } => "secret_request",
        ItemBody::HtmlRender { .. } | ItemBody::ProjectFile { .. } => "dynamic_tool",
    }
}

fn item_text(body: &ItemBody) -> Option<String> {
    match body {
        ItemBody::UserMsg { text, .. }
        | ItemBody::AgentMsg { text }
        | ItemBody::SentMessage { text }
        | ItemBody::Thought { text, .. } => Some(text.clone()),
        ItemBody::Plan { entries } => Some(
            entries
                .iter()
                .map(|entry| entry.content.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        ItemBody::ProposedPlan { text } => Some(text.clone()),
        ItemBody::Question { questions, .. } => Some(
            questions
                .iter()
                .map(|question| question.question.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        ItemBody::ReadSearch { target, .. } => Some(target.clone()),
        ItemBody::EditDiff {
            path,
            added,
            removed,
            ..
        } => Some(format!("{path} (+{added} -{removed})")),
        ItemBody::ExecCommand {
            command, exit_code, ..
        } => Some(match exit_code {
            Some(code) => format!("{command} (exit {code})"),
            None => command.clone(),
        }),
        ItemBody::Delegation {
            task, conclusion, ..
        } => Some(conclusion.clone().unwrap_or_else(|| task.clone())),
        ItemBody::Generic { tool, target, .. } => Some(match target {
            Some(target) => format!("{tool} {target}"),
            None => tool.clone(),
        }),
        ItemBody::HandoffRequest { request } => request.label.clone(),
        ItemBody::LinkRequest { request } => request.reason.clone(),
        ItemBody::SecretRequest {
            label,
            secret_status,
            ..
        } => Some(format!("{label} ({secret_status})")),
        ItemBody::HtmlRender { title, .. } => Some(title.clone()),
        ItemBody::ProjectFile { path, .. } => Some(path.clone()),
        ItemBody::TaskNews { news } => {
            let lines: Vec<String> = news
                .iter()
                .map(|news| format!("{} ({})", news.title, news.kind))
                .collect();
            Some(lines.join("\n"))
        }
        ItemBody::Ask { ask } => match &ask.about {
            AskAbout::Input { item } => item_text(&item.body),
            AskAbout::Approval { permission, .. } => permission
                .command
                .clone()
                .or_else(|| permission.path.clone())
                .or_else(|| permission.title.clone()),
            AskAbout::Decision { title, answer, .. } => Some(match answer {
                Some(answer) => format!("{title}\n{answer}"),
                None => title.clone(),
            }),
        },
        ItemBody::System { .. } => body.notice(),
        ItemBody::ContextReset { .. } => None,
    }
}

struct Slice {
    text: String,
    truncated: bool,
    next_offset: Option<usize>,
}

fn slice_chars(text: &str, offset: usize, max: usize) -> Slice {
    let total = text.chars().count();
    let start = offset.min(total);
    let end = start.saturating_add(max).min(total);
    let truncated = end < total;
    Slice {
        text: text.chars().skip(start).take(end - start).collect(),
        truncated,
        next_offset: truncated.then_some(end),
    }
}

fn timeline_item(
    thread: &ThreadId,
    position: usize,
    item: &Item,
    offset: usize,
    max_chars: usize,
) -> TimelineItem {
    let slice = item_text(&item.body).map(|text| slice_chars(&text, offset, max_chars));
    let (created_by, creation_source) = match &item.body {
        ItemBody::UserMsg { .. } if !item.body.is_user_authored() => {
            (Some(Actor::Agent), Some(CreationSource::Mcp))
        }
        ItemBody::UserMsg { .. } => (Some(Actor::User), Some(CreationSource::Web)),
        ItemBody::AgentMsg { .. }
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
        | ItemBody::SentMessage { .. }
        | ItemBody::Ask { .. }
        | ItemBody::ProjectFile { .. }
        | ItemBody::TaskNews { .. } => (None, None),
    };
    TimelineItem {
        position,
        visibility: Visibility::Local,
        source_thread_id: thread.clone(),
        item_id: item.item_id.clone(),
        run_id: Some(item.turn_id.clone()),
        message_id: None,
        created_by,
        creation_source,
        kind: item_type(&item.body),
        status: item.status,
        title: None,
        text_truncated: slice.as_ref().is_some_and(|s| s.truncated),
        next_text_offset: slice.as_ref().and_then(|s| s.next_offset),
        text: slice.map(|s| s.text),
        updated_at: IsoTime(item.updated_at),
    }
}

struct Requests {
    pending: usize,
    questions: Vec<RequestId>,
}

fn detail(
    thread: &ThreadSummary,
    facts: &ThreadFacts,
    requests: Requests,
    now: Timestamp,
) -> Detail {
    let organization = &thread.organization;
    let pending = pending_tasks(thread, facts);
    Detail {
        thread_id: thread.thread_id.clone(),
        project_id: thread.project_id.clone(),
        title: thread.title.clone(),
        link: thread_link(&thread.thread_id, Some(&thread.title)),
        created_by: thread.created_by,
        creation_source: thread.creation_source,
        status: effective_status(thread, &pending),
        latest_run_id: facts.runs.last().map(|run| run.turn_id.clone()),
        active_run_id: facts
            .runs
            .iter()
            .rev()
            .find(|run| run.is_active())
            .map(|run| run.turn_id.clone()),
        provider_instance_id: thread.agent_id.clone(),
        model: facts.model.clone(),
        runtime_mode: thread.permission_mode,
        interaction_mode: thread.interaction_mode,
        linked_pull_request: None,
        title_regeneration: None,
        branch: thread.branch.clone(),
        worktree_path: thread.worktree_path.clone(),
        parent_thread_id: thread.parent_thread_id.clone(),
        relationship_to_parent: thread
            .parent_thread_id
            .is_some()
            .then_some(Relationship::Subagent),
        read_only: read_only(thread),
        run_count: facts.runs.len(),
        item_count: facts.item_count,
        pending_request_count: requests.pending,
        pending_question_request_ids: requests.questions,
        archived: thread.archived,
        done: organization.is_done(),
        done_at: organization.done_at.map(IsoTime),
        snoozed: organization.snoozed(now),
        snoozed_until: organization.snoozed_until.map(IsoTime),
        pinned: organization.pinned_at.is_some().then_some(true),
        pending_background_tasks: pending_task_views(pending),
        created_at: IsoTime(thread.created_at),
        updated_at: IsoTime(thread.updated_at),
    }
}

fn run_entry(thread: &ThreadSummary, model: &str, ordinal: usize, run: &RunRow) -> Run {
    Run {
        run_id: run.turn_id.clone(),
        ordinal,
        status: Status::of_run(run),
        provider_instance_id: thread.agent_id.clone(),
        model: model.to_owned(),
        requested_at: IsoTime(run.started_at),
        started_at: Some(IsoTime(run.started_at)),
        completed_at: run.ended_at.map(IsoTime),
    }
}

pub fn read(cx: &Context<'_>, args: ReadArgs) -> ToolResult<ThreadRead> {
    ensure_local(args.environment_id.as_deref())?;
    let thread = cx.store().thread(&args.thread_id).map_err(|_| {
        ToolError::new(
            FailureCode::ThreadNotFound,
            format!("Thread {} not found.", args.thread_id),
        )
    })?;
    let timeline = cx.store().timeline_page(
        &thread.thread_id,
        args.item_id.as_ref(),
        args.view == View::Activity,
        args.after_position,
        args.before_position,
        Limit::or(args.limit, DEFAULT_READ_LIMIT),
    )?;
    if let Some(id) = &args.item_id
        && timeline.items.is_empty()
    {
        return Err(ToolError::invalid(format!("Item {id} not found.")));
    }
    let facts = ThreadFacts {
        runs: cx.store().runs(&thread.thread_id)?,
        item_count: timeline.item_count,
        model: effective_model(cx.engine, &thread).unwrap_or_default(),
    };
    let requests = Requests {
        pending: timeline.pending_requests,
        questions: live_question_ids(cx.store(), &thread.thread_id)?,
    };
    let first_page = args.after_position.is_none()
        && args.item_id.is_none()
        && args
            .before_position
            .is_none_or(|before| before as u64 >= timeline.item_count);
    let run_limit = match args.run_limit {
        Some(limit) => limit.get(),
        None if first_page => DEFAULT_RUN_LIMIT,
        None => 0,
    };
    let recent_runs: Vec<Run> = facts
        .runs
        .iter()
        .enumerate()
        .rev()
        .take(run_limit)
        .map(|(index, run)| run_entry(&thread, &facts.model, index + 1, run))
        .collect();
    let mut thread_detail = detail(&thread, &facts, requests, cx.engine.clock().now_ms());
    thread_detail.title_regeneration = cx.engine.titles().current(&thread.thread_id);
    let mut result = ThreadRead {
        thread: thread_detail,
        recent_runs,
        items: Vec::new(),
        next_position: None,
        has_more: false,
        earlier_position: None,
        note: None,
    };
    let envelope = serde_json::to_vec(&result).map_or(0, |encoded| encoded.len());
    let budget = READ_RESULT_MAX_BYTES
        .saturating_sub(envelope)
        .max(READ_RESULT_MAX_BYTES / 2);
    let renderer = Renderer {
        thread: &thread.thread_id,
        max_chars: Limit::or(args.max_chars_per_item, DEFAULT_ITEM_MAX_CHARS),
        budget,
    };
    let offset = args.item_id.and(args.text_offset).unwrap_or(0);
    let page = renderer.page(&timeline, offset);
    acknowledge_child_result(cx, &thread, &timeline, &page)?;
    result.next_position = page.items.last().map(|item| item.position);
    result.has_more = page.has_more;
    result.earlier_position = page.earlier_position;
    result.note = page
        .items
        .iter()
        .any(|item| item.text_truncated)
        .then_some(TRUNCATED_NOTE);
    result.items = page.items;
    Ok(result)
}

fn acknowledge_child_result(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    timeline: &TimelinePage,
    page: &Page,
) -> ToolResult<()> {
    let Some(task) = cx.store().task_for_child(&thread.thread_id)? else {
        return Ok(());
    };
    if task.parent_thread_id != cx.scope.thread_id
        || !task.status.is_terminal()
        || task.completion_delivery == Some(CompletionDelivery::Delivered)
    {
        return Ok(());
    }
    let shows_text = page
        .items
        .iter()
        .any(|item| item.text.as_deref().is_some_and(|t| !t.is_empty()));
    let Some(result_turn) = last_finished_run(cx.store(), &thread.thread_id)? else {
        return Ok(());
    };
    let shows_result = timeline
        .items
        .iter()
        .take(page.items.len())
        .any(|(_, item)| {
            item.turn_id == result_turn.turn_id
                && matches!(
                    item.body,
                    ItemBody::AgentMsg { .. } | ItemBody::System { .. }
                )
        });
    if shows_text && shows_result {
        cx.store().update_task(
            &task.task_id,
            TaskUpdate::delivery(CompletionDelivery::Delivered),
            now_ms(),
        )?;
    }
    Ok(())
}

struct Page {
    items: Vec<TimelineItem>,
    has_more: bool,
    earlier_position: Option<usize>,
}

struct Renderer<'a> {
    thread: &'a ThreadId,
    max_chars: usize,
    budget: usize,
}

fn encoded_len(item: &TimelineItem) -> usize {
    serde_json::to_vec(item).map_or(0, |encoded| encoded.len())
}

impl Renderer<'_> {
    fn render(
        &self,
        position: usize,
        item: &Item,
        offset: usize,
        max_chars: usize,
    ) -> TimelineItem {
        timeline_item(self.thread, position, item, offset, max_chars)
    }

    fn within_budget(&self, position: usize, item: &Item, offset: usize) -> TimelineItem {
        let mut max_chars = self.max_chars;
        loop {
            let entry = self.render(position, item, offset, max_chars);
            let bytes = encoded_len(&entry);
            if bytes <= self.budget || max_chars <= 1 {
                return entry;
            }
            max_chars = (max_chars * self.budget / bytes).clamp(1, max_chars - 1);
        }
    }

    fn page(&self, timeline: &TimelinePage, offset: usize) -> Page {
        let mut items = Vec::new();
        let mut bytes = 0;
        for (position, item) in &timeline.items {
            let entry = self.render(*position, item, offset, self.max_chars);
            bytes += encoded_len(&entry) + usize::from(!items.is_empty());
            if bytes <= self.budget {
                items.push(entry);
                continue;
            }
            if items.is_empty() {
                items.push(self.within_budget(*position, item, offset));
            }
            break;
        }
        let truncated = items.len() < timeline.items.len();
        if timeline.newest_first {
            items.reverse();
        }
        Page {
            has_more: timeline.has_more || (!timeline.newest_first && truncated),
            earlier_position: if timeline.has_earlier || (timeline.newest_first && truncated) {
                items.first().map(|item| item.position)
            } else {
                None
            },
            items,
        }
    }
}
