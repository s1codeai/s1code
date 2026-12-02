use std::cmp::Reverse;

use s1_protocol::event::StopReason;
use s1_protocol::ids::{ItemId, ProjectId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{Actor, CreationSource, ThreadStatus, ThreadSummary, Timestamp, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{BackgroundKind, CompletionDelivery, InteractionMode};
use serde::{Deserialize, Serialize};

use super::{Context, effective_model};
use crate::engine::Engine;
use crate::mcp::args::{Limit, Text};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::roster::Roster;
use crate::mcp::thread_link;
use crate::mcp::time::IsoTime;
use crate::store::{RunRow, TaskUpdate};

const DEFAULT_LIST_LIMIT: usize = 10;
const DEFAULT_READ_LIMIT: usize = 10;
const DEFAULT_RUN_LIMIT: usize = 10;
const DEFAULT_ITEM_MAX_CHARS: usize = 500;
const READ_RESULT_MAX_BYTES: usize = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Idle,
    Preparing,
    Queued,
    Starting,
    Running,
    Waiting,
    Completed,
    Interrupted,
    Failed,
    Cancelled,
    RolledBack,
}

impl From<ThreadStatus> for Status {
    fn from(status: ThreadStatus) -> Self {
        match status {
            ThreadStatus::Idle => Self::Idle,
            ThreadStatus::Running => Self::Running,
            ThreadStatus::WaitingApproval => Self::Waiting,
            ThreadStatus::Completed => Self::Completed,
            ThreadStatus::Failed => Self::Failed,
            ThreadStatus::Cancelled => Self::Cancelled,
            ThreadStatus::Interrupted => Self::Interrupted,
        }
    }
}

impl Status {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Interrupted | Self::Failed | Self::Cancelled | Self::RolledBack
        )
    }

    pub fn of_run(run: &RunRow) -> Self {
        match (run.ended_at, run.stop_reason) {
            (None, _) => Self::Running,
            (Some(_), Some(StopReason::Cancelled)) => Self::Cancelled,
            (Some(_), Some(StopReason::Failed)) => Self::Failed,
            (Some(_), _) => Self::Completed,
        }
    }
}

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
    settled: Option<bool>,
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
    settled: bool,
    settled_at: Option<IsoTime>,
    snoozed: bool,
    snoozed_until: Option<IsoTime>,
    pinned: bool,
    pending_background_tasks: Vec<PendingBackgroundTask>,
    parent_thread_id: Option<ThreadId>,
    relationship_to_parent: Option<Relationship>,
    item_count: usize,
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
    item_count: usize,
    model: String,
    roster: Option<Roster>,
}

impl ThreadFacts {
    fn load(engine: &Engine, thread: &ThreadSummary) -> ToolResult<Self> {
        Ok(Self {
            runs: engine.store().runs(&thread.thread_id)?,
            item_count: engine.store().timeline(&thread.thread_id)?.len(),
            model: effective_model(engine, thread).unwrap_or_default(),
            roster: engine.mcp().rosters.get(&thread.thread_id),
        })
    }

    fn active(&self) -> bool {
        self.runs.last().is_some_and(|run| run.ended_at.is_none())
    }

    fn pending_background(&self) -> Vec<PendingBackgroundTask> {
        let Some(roster) = self.roster.as_ref().filter(|_| !self.active()) else {
            return Vec::new();
        };
        roster
            .tasks
            .iter()
            .map(|task| PendingBackgroundTask {
                task_id: task.task_id.clone(),
                kind: task.kind,
                description: task.description.clone(),
                awaited: roster.awaits(task).then_some(true),
            })
            .collect()
    }

    fn status(&self, thread: &ThreadSummary) -> Status {
        let status = Status::from(thread.status);
        let holds = !self.active() && self.roster.as_ref().is_some_and(Roster::holds);
        if holds && status != Status::Failed {
            Status::Waiting
        } else {
            status
        }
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
    awaited: Option<bool>,
}

fn list_item(thread: &ThreadSummary, facts: &ThreadFacts, now: Timestamp) -> ListItem {
    let child = thread.parent_thread_id.is_some();
    let organization = &thread.organization;
    ListItem {
        thread_id: thread.thread_id.clone(),
        project_id: thread.project_id.clone(),
        title: thread.title.clone(),
        link: thread_link(&thread.thread_id, Some(&thread.title)),
        created_by: thread.created_by,
        creation_source: thread.creation_source,
        status: facts.status(thread),
        latest_run_id: facts.runs.last().map(|run| run.turn_id.clone()),
        provider_instance_id: thread.agent_id.clone(),
        model: facts.model.clone(),
        runtime_mode: thread.permission_mode,
        interaction_mode: thread.interaction_mode,
        linked_pull_request: None,
        settled: organization.settled(),
        settled_at: organization.settled_at.map(IsoTime),
        snoozed: organization.snoozed(now),
        snoozed_until: organization.snoozed_until.map(IsoTime),
        pinned: organization.pinned_at.is_some(),
        pending_background_tasks: facts.pending_background(),
        parent_thread_id: thread.parent_thread_id.clone(),
        relationship_to_parent: child.then_some(Relationship::Subagent),
        item_count: facts.item_count,
        created_at: IsoTime(thread.created_at),
        updated_at: IsoTime(thread.updated_at),
    }
}

pub fn list(cx: &Context<'_>, args: ListArgs) -> ToolResult<ThreadList> {
    ensure_local(args.environment_id.as_deref())?;
    let project = match args.project_id {
        Some(project) => Some(project),
        None if args.all_projects => None,
        None => Some(cx.caller()?.project_id),
    };
    let title = args.title_contains.as_deref().map(str::to_lowercase);
    let now = cx.engine.clock().now_ms();
    let mut threads: Vec<ThreadSummary> = cx
        .store()
        .threads()?
        .into_iter()
        .filter(|t| !t.archived)
        .filter(|t| {
            args.settled
                .is_none_or(|settled| t.organization.settled() == settled)
        })
        .filter(|t| {
            args.snoozed
                .is_none_or(|snoozed| t.organization.snoozed(now) == snoozed)
        })
        .filter(|t| project.as_ref().is_none_or(|p| *p == t.project_id))
        .filter(|t| args.include_subagents || t.parent_thread_id.is_none())
        .filter(|t| args.statuses.is_empty() || args.statuses.contains(&t.status.into()))
        .filter(|t| {
            title
                .as_ref()
                .is_none_or(|q| t.title.to_lowercase().contains(q))
        })
        .collect();
    threads.sort_by_key(|t| Reverse(t.updated_at));
    let total = threads.len();
    let limit = Limit::or(args.limit, DEFAULT_LIST_LIMIT);
    let page = threads
        .iter()
        .skip(args.cursor)
        .take(limit)
        .map(|thread| {
            Ok(list_item(
                thread,
                &ThreadFacts::load(cx.engine, thread)?,
                now,
            ))
        })
        .collect::<ToolResult<Vec<_>>>()?;
    let end = args.cursor + page.len();
    Ok(ThreadList {
        project_id: project,
        current_thread_id: Some(cx.scope.thread_id.clone()),
        threads: page,
        next_cursor: (end < total).then_some(end),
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
    run_count: usize,
    item_count: usize,
    pending_request_count: usize,
    archived: bool,
    settled: bool,
    settled_at: Option<IsoTime>,
    snoozed: bool,
    snoozed_until: Option<IsoTime>,
    pinned: bool,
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
    earlier_position: Option<usize>,
}

fn item_type(body: &ItemBody) -> &'static str {
    match body {
        ItemBody::UserMsg { .. } => "user_message",
        ItemBody::AgentMsg { .. } => "assistant_message",
        ItemBody::Thought { .. } => "reasoning",
        ItemBody::Plan { .. } => "todo_list",
        ItemBody::ProposedPlan { .. } => "proposed_plan",
        ItemBody::Question { .. } => "user_input_request",
        ItemBody::ReadSearch { .. } => "file_search",
        ItemBody::EditDiff { .. } => "file_change",
        ItemBody::ExecCommand { .. } => "command_execution",
        ItemBody::Delegation { .. } => "subagent",
        ItemBody::Generic { .. } => "dynamic_tool",
        ItemBody::ContextReset { .. } | ItemBody::System { .. } => "system_notice",
    }
}

fn item_text(body: &ItemBody) -> Option<String> {
    match body {
        ItemBody::UserMsg { text, .. }
        | ItemBody::AgentMsg { text }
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
        ItemBody::ContextReset { .. } | ItemBody::System { .. } => None,
    }
}

fn is_message(body: &ItemBody) -> bool {
    matches!(body, ItemBody::UserMsg { .. } | ItemBody::AgentMsg { .. })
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
        ItemBody::UserMsg {
            delegated_from: Some(_),
            ..
        } => (Some(Actor::Agent), Some(CreationSource::Mcp)),
        ItemBody::UserMsg { .. } => (Some(Actor::User), Some(CreationSource::Web)),
        _ => (None, None),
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

fn detail(
    thread: &ThreadSummary,
    facts: &ThreadFacts,
    pending_requests: usize,
    now: Timestamp,
) -> Detail {
    let base = list_item(thread, facts, now);
    Detail {
        thread_id: base.thread_id,
        project_id: base.project_id,
        title: base.title,
        link: base.link,
        created_by: base.created_by,
        creation_source: base.creation_source,
        status: base.status,
        latest_run_id: base.latest_run_id,
        active_run_id: facts
            .runs
            .iter()
            .rev()
            .find(|run| run.ended_at.is_none())
            .map(|run| run.turn_id.clone()),
        provider_instance_id: base.provider_instance_id,
        model: base.model,
        runtime_mode: base.runtime_mode,
        interaction_mode: base.interaction_mode,
        linked_pull_request: None,
        title_regeneration: None,
        branch: thread.branch.clone(),
        worktree_path: thread.worktree_path.clone(),
        parent_thread_id: base.parent_thread_id,
        relationship_to_parent: base.relationship_to_parent,
        run_count: facts.runs.len(),
        item_count: facts.item_count,
        pending_request_count: pending_requests,
        archived: thread.archived,
        settled: base.settled,
        settled_at: base.settled_at,
        snoozed: base.snoozed,
        snoozed_until: base.snoozed_until,
        pinned: base.pinned,
        pending_background_tasks: base.pending_background_tasks,
        created_at: base.created_at,
        updated_at: base.updated_at,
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
    let timeline = cx.store().timeline(&thread.thread_id)?;
    let facts = ThreadFacts {
        runs: cx.store().runs(&thread.thread_id)?,
        item_count: timeline.len(),
        model: effective_model(cx.engine, &thread).unwrap_or_default(),
        roster: cx.engine.mcp().rosters.get(&thread.thread_id),
    };
    let pending_requests = cx
        .store()
        .pending_permissions()?
        .iter()
        .filter(|p| p.thread_id == thread.thread_id)
        .count()
        + timeline
            .iter()
            .filter(|item| {
                matches!(item.body, ItemBody::Question { .. })
                    && matches!(item.status, ItemStatus::Pending | ItemStatus::Running)
            })
            .count();
    let run_limit = Limit::or(args.run_limit, DEFAULT_RUN_LIMIT);
    let recent_runs: Vec<Run> = facts
        .runs
        .iter()
        .enumerate()
        .rev()
        .take(run_limit)
        .map(|(index, run)| run_entry(&thread, &facts.model, index + 1, run))
        .collect();
    let mut thread_detail = detail(
        &thread,
        &facts,
        pending_requests,
        cx.engine.clock().now_ms(),
    );
    thread_detail.title_regeneration = cx.engine.mcp().titles.current(&thread.thread_id);
    let mut result = ThreadRead {
        thread: thread_detail,
        recent_runs,
        items: Vec::new(),
        next_position: None,
        has_more: false,
        earlier_position: None,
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
    let page = match &args.item_id {
        Some(item_id) => {
            let (position, item) = timeline
                .iter()
                .enumerate()
                .find(|(_, item)| item.item_id == *item_id)
                .ok_or_else(|| ToolError::invalid(format!("Item {item_id} not found.")))?;
            Page {
                items: vec![renderer.within_budget(position, item, args.text_offset.unwrap_or(0))],
                has_more: false,
                earlier_position: None,
            }
        }
        None => {
            let candidates: Vec<(usize, &Item)> = timeline
                .iter()
                .enumerate()
                .filter(|(_, item)| args.view == View::Activity || is_message(&item.body))
                .collect();
            Window {
                after: args.after_position,
                before: args.before_position,
                limit: Limit::or(args.limit, DEFAULT_READ_LIMIT),
            }
            .select(&candidates, &renderer)
        }
    };
    acknowledge_child_result(cx, &thread, &timeline, &page)?;
    result.next_position = page.items.last().map(|item| item.position);
    result.has_more = page.has_more;
    result.earlier_position = page.earlier_position;
    result.items = page.items;
    Ok(result)
}

fn acknowledge_child_result(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    timeline: &[Item],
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
    let Some(result_turn) = cx
        .store()
        .runs(&thread.thread_id)?
        .into_iter()
        .rev()
        .find(|run| run.ended_at.is_some())
        .map(|run| run.turn_id)
    else {
        return Ok(());
    };
    let shows_result = page.items.iter().any(|entry| {
        timeline.get(entry.position).is_some_and(|item| {
            item.turn_id == result_turn && matches!(item.body, ItemBody::AgentMsg { .. })
        })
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
}

struct Window {
    after: Option<i64>,
    before: Option<usize>,
    limit: usize,
}

impl Window {
    fn select(&self, candidates: &[(usize, &Item)], renderer: &Renderer<'_>) -> Page {
        let newest_first = self.before.is_some() || self.after.is_none();
        let after = self.after.unwrap_or(-1);
        let past_after = |position: usize| i64::try_from(position).is_ok_and(|p| p > after);
        let has_earlier_rows = candidates
            .iter()
            .any(|(position, _)| !past_after(*position));
        let (window, timeline_has_more, has_earlier): (Vec<(usize, &Item)>, bool, bool) =
            if newest_first {
                let end = self.before.unwrap_or(usize::MAX);
                let before: Vec<_> = candidates
                    .iter()
                    .copied()
                    .filter(|(position, _)| past_after(*position) && *position < end)
                    .collect();
                let start = before.len().saturating_sub(self.limit);
                (
                    before[start..].to_vec(),
                    candidates.iter().any(|(position, _)| *position >= end),
                    has_earlier_rows || start > 0,
                )
            } else {
                let rest: Vec<_> = candidates
                    .iter()
                    .copied()
                    .filter(|(position, _)| past_after(*position))
                    .collect();
                let more = rest.len() > self.limit;
                (
                    rest.into_iter().take(self.limit).collect(),
                    more,
                    has_earlier_rows,
                )
            };
        let ordered: Vec<&(usize, &Item)> = if newest_first {
            window.iter().rev().collect()
        } else {
            window.iter().collect()
        };
        let mut items = Vec::new();
        let mut bytes = 0;
        for (position, item) in ordered {
            let entry = renderer.render(*position, item, 0, renderer.max_chars);
            bytes += encoded_len(&entry) + usize::from(!items.is_empty());
            if bytes <= renderer.budget {
                items.push(entry);
                continue;
            }
            if items.is_empty() {
                items.push(renderer.within_budget(*position, item, 0));
            }
            break;
        }
        if newest_first {
            items.reverse();
        }
        let start = if newest_first {
            window.len() - items.len()
        } else {
            0
        };
        Page {
            has_more: timeline_has_more || (!newest_first && items.len() < window.len()),
            earlier_position: if has_earlier || start > 0 {
                items.first().map(|item| item.position)
            } else {
                None
            },
            items,
        }
    }
}
