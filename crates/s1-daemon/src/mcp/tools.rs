use std::sync::Arc;

use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::model::{AgentInfo, ThreadStatus, ThreadSummary};
use serde_json::{Map, Value, json};

use super::registry::Scope;
use super::thread_link;
use super::time::iso;
use crate::engine::Engine;

pub const IMPLEMENTED: &[&str] = &[
    "orchestrator_capabilities",
    "delegate_task",
    "task_status",
    "task_cancel",
    "s1_thread_list",
    "s1_thread_read",
    "s1_project_list",
    "s1_project_read",
];

const LISTED_MODEL_LIMIT: usize = 8;
const DEFAULT_THREAD_LIST_LIMIT: usize = 10;
const DEFAULT_THREAD_READ_LIMIT: usize = 10;
const DEFAULT_ITEM_MAX_CHARS: usize = 500;
const THREAD_READ_RESULT_MAX_BYTES: usize = 30_000;

type Page<'a> = (Vec<(usize, &'a Item)>, bool, Option<usize>, Option<usize>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

type Outcome = Result<Value, Failure>;

pub async fn call(engine: &Arc<Engine>, scope: &Scope, name: &str, args: Value) -> Outcome {
    match name {
        "orchestrator_capabilities" => capabilities(engine, scope, &args),
        "delegate_task" => super::delegation::delegate(engine, scope, &args).await,
        "task_status" => super::delegation::task_status(engine, scope, &args),
        "task_cancel" => super::delegation::task_cancel(engine, scope, &args),
        "s1_thread_list" => thread_list(engine, scope, &args),
        "s1_thread_read" => thread_read(engine, &args),
        "s1_project_list" => project_list(engine, &args),
        "s1_project_read" => project_read(engine, &args),
        other => Err(Failure::new(
            "invalid_request",
            format!("Unknown tool: {other}"),
        )),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(Value::as_u64).map(|n| n as usize)
}

fn bool_arg(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn require_local(args: &Value) -> Result<(), Failure> {
    match str_arg(args, "environmentId") {
        None => Ok(()),
        Some(id) => Err(Failure::new(
            "invalid_request",
            format!(
                "Environment {id} is not linked. Linked environments are not enabled here; say to enable Settings → Labs → Linked environments."
            ),
        )),
    }
}

pub fn driver_kind(kind: Option<&str>) -> &'static str {
    match kind {
        Some("claude") => "claudeAgent",
        Some("codex") => "codex",
        _ => "fake",
    }
}

pub fn effort_option_id(kind: Option<&str>) -> &'static str {
    match kind {
        Some("codex") => "reasoningEffort",
        _ => "effort",
    }
}

pub fn thread_status(status: ThreadStatus) -> &'static str {
    match status {
        ThreadStatus::Idle => "idle",
        ThreadStatus::Running => "running",
        ThreadStatus::WaitingApproval => "waiting",
        ThreadStatus::WaitingChildren | ThreadStatus::Completed => "completed",
        ThreadStatus::Failed => "failed",
        ThreadStatus::Cancelled => "cancelled",
        ThreadStatus::Interrupted => "interrupted",
    }
}

fn agent_kind<'a>(agents: &'a [AgentInfo], agent_id: &str) -> Option<&'a str> {
    agents
        .iter()
        .find(|a| a.agent_id == agent_id)
        .and_then(|a| a.kind.as_deref())
}

fn effective_model(engine: &Engine, thread: &ThreadSummary) -> String {
    thread
        .model_id
        .clone()
        .or_else(|| {
            engine
                .settings()
                .agent_or_default(&thread.agent_id)
                .default_model
        })
        .unwrap_or_default()
}

fn capabilities(engine: &Arc<Engine>, scope: &Scope, args: &Value) -> Outcome {
    require_local(args)?;
    let thread = engine
        .store()
        .thread(&scope.thread_id)
        .map_err(|_| Failure::new("thread_not_found", "This thread no longer exists."))?;
    let agents = engine.agent_infos();
    let kind = agent_kind(&agents, &thread.agent_id);
    let terms: Vec<String> = str_arg(args, "search")
        .map(|s| {
            s.to_lowercase()
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let providers: Vec<Value> = agents
        .iter()
        .filter(|a| a.enabled && a.kind.as_deref() != Some("fake") || a.agent_id == thread.agent_id)
        .map(|agent| provider_capability(agent, &terms))
        .collect();
    let inherited_options: Vec<Value> = thread
        .effort
        .iter()
        .map(|effort| json!({ "id": effort_option_id(kind), "value": effort }))
        .collect();
    Ok(json!({
        "parentThreadId": scope.thread_id,
        "inheritedProviderInstanceId": thread.agent_id,
        "inheritedModel": Some(effective_model(engine, &thread)).filter(|m| !m.is_empty()),
        "inheritedOptions": inherited_options,
        "runtimeMode": thread.permission_mode.as_str(),
        "interactionMode": "default",
        "providers": providers,
        "features": {
            "appOwnedSubagents": true,
            "asyncPolling": true,
            "cancellation": true,
            "batchThreadCreation": true,
            "threadManagement": true,
            "incrementalThreadRead": true,
            "scheduledTasks": false,
            "maxBatchThreads": 20,
        },
    }))
}

fn provider_capability(agent: &AgentInfo, terms: &[String]) -> Value {
    let kind = agent.kind.as_deref();
    let provider_text =
        format!("{} {} {}", agent.agent_id, driver_kind(kind), agent.name).to_lowercase();
    let provider_words: Vec<&str> = provider_text.split_whitespace().collect();
    let visible: Vec<_> = agent.models.iter().filter(|m| !m.hidden).collect();
    let model_terms: Vec<&String> = terms
        .iter()
        .filter(|t| !provider_words.contains(&t.as_str()))
        .collect();
    let (listed, omitted) = if model_terms.is_empty() {
        (visible.clone(), 0)
    } else {
        let matches: Vec<_> = visible
            .iter()
            .copied()
            .filter(|m| {
                let text = format!("{} {}", m.model_id, m.name).to_lowercase();
                model_terms.iter().all(|t| text.contains(t.as_str()))
            })
            .collect();
        let listed: Vec<_> = matches.iter().copied().take(LISTED_MODEL_LIMIT).collect();
        let omitted = matches.len() - listed.len();
        (listed, omitted)
    };
    let models: Vec<Value> = listed
        .iter()
        .map(|model| {
            let mut entry = Map::new();
            entry.insert("id".into(), json!(model.model_id));
            if model.name != model.model_id && !model.name.is_empty() {
                entry.insert("label".into(), json!(model.name));
            }
            let mut options = Vec::new();
            if !model.efforts.is_empty() {
                let mut option = json!({ "id": effort_option_id(kind), "values": model.efforts });
                if let Some(default) = &model.default_effort {
                    option["default"] = json!(default);
                }
                options.push(option);
            }
            if !model.service_tiers.is_empty() {
                options.push(json!({
                    "id": "serviceTier",
                    "values": model.service_tiers.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                }));
            }
            if !options.is_empty() {
                entry.insert("options".into(), Value::Array(options));
            }
            Value::Object(entry)
        })
        .collect();
    let ready = agent.available && agent.status.as_deref().is_none_or(|s| s == "ready");
    let mut constraints = Vec::new();
    if !ready {
        constraints.push(format!(
            "{} is unavailable{}.",
            agent.name,
            agent
                .status
                .as_deref()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default()
        ));
    }
    let mut capability = json!({
        "providerInstanceId": agent.agent_id,
        "driverKind": driver_kind(kind),
        "displayName": agent.name,
        "models": models,
        "runtimeModes": ["approval-required", "auto-accept-edits", "auto", "full-access"],
        "canRunChildTask": ready,
        "canRunCrossProviderChildTask": ready,
        "constraints": constraints,
    });
    if omitted > 0 {
        capability["omittedModels"] = json!(omitted);
    }
    capability
}

fn list_item(engine: &Engine, thread: &ThreadSummary, item_count: usize) -> Value {
    let child = thread.parent_thread_id.is_some();
    json!({
        "threadId": thread.thread_id,
        "projectId": thread.project_id,
        "title": thread.title,
        "link": thread_link(thread.thread_id.as_str()),
        "createdBy": if child { "agent" } else { "user" },
        "creationSource": if child { "mcp" } else { "app" },
        "status": thread_status(thread.status),
        "latestRunId": engine.store().runs(&thread.thread_id).ok().and_then(|r| r.last().map(|r| r.turn_id.to_string())),
        "providerInstanceId": thread.agent_id,
        "model": effective_model(engine, thread),
        "runtimeMode": thread.permission_mode.as_str(),
        "interactionMode": "default",
        "linkedPullRequest": Value::Null,
        "settled": false,
        "settledAt": Value::Null,
        "snoozed": false,
        "snoozedUntil": Value::Null,
        "pinned": false,
        "parentThreadId": thread.parent_thread_id,
        "relationshipToParent": if child { json!("subagent") } else { Value::Null },
        "itemCount": item_count,
        "createdAt": iso(thread.created_at),
        "updatedAt": iso(thread.updated_at),
    })
}

fn thread_list(engine: &Arc<Engine>, scope: &Scope, args: &Value) -> Outcome {
    require_local(args)?;
    let all_projects = bool_arg(args, "allProjects");
    let project = match str_arg(args, "projectId") {
        Some(id) => Some(ProjectId::from_raw(id.to_owned())),
        None if all_projects => None,
        None => engine
            .store()
            .thread(&scope.thread_id)
            .ok()
            .map(|t| t.project_id),
    };
    let include_subagents = bool_arg(args, "includeSubagents");
    let statuses: Vec<String> = args
        .get("statuses")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let title = str_arg(args, "titleContains").map(str::to_lowercase);
    let settled_filter = args.get("settled").and_then(Value::as_bool);
    let snoozed_filter = args.get("snoozed").and_then(Value::as_bool);
    let mut threads: Vec<ThreadSummary> = engine
        .store()
        .threads()
        .map_err(|e| Failure::new("orchestration_error", e.to_string()))?
        .into_iter()
        .filter(|t| !t.archived)
        .filter(|t| project.as_ref().is_none_or(|p| *p == t.project_id))
        .filter(|t| include_subagents || t.parent_thread_id.is_none())
        .filter(|t| statuses.is_empty() || statuses.iter().any(|s| s == thread_status(t.status)))
        .filter(|t| {
            title
                .as_ref()
                .is_none_or(|q| t.title.to_lowercase().contains(q))
        })
        .filter(|_| settled_filter != Some(true) && snoozed_filter != Some(true))
        .collect();
    threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    let total = threads.len();
    let cursor = usize_arg(args, "cursor").unwrap_or(0);
    let limit = usize_arg(args, "limit")
        .unwrap_or(DEFAULT_THREAD_LIST_LIMIT)
        .clamp(1, 100);
    let page: Vec<Value> = threads
        .iter()
        .skip(cursor)
        .take(limit)
        .map(|t| {
            let count = engine
                .store()
                .timeline(&t.thread_id)
                .map(|i| i.len())
                .unwrap_or(0);
            list_item(engine, t, count)
        })
        .collect();
    let next = (cursor + page.len() < total).then_some(cursor + page.len());
    Ok(json!({
        "projectId": project,
        "currentThreadId": scope.thread_id,
        "threads": page,
        "nextCursor": next,
        "total": total,
    }))
}

fn item_type(body: &ItemBody) -> &'static str {
    match body {
        ItemBody::UserMsg { .. } => "user_message",
        ItemBody::AgentMsg { .. } => "assistant_message",
        ItemBody::Thought { .. } => "reasoning",
        ItemBody::Plan { .. } => "plan",
        ItemBody::ReadSearch { .. } => "read_search",
        ItemBody::EditDiff { .. } => "file_change",
        ItemBody::ExecCommand { .. } => "command_execution",
        ItemBody::Delegation { .. } => "subagent",
        ItemBody::Generic { .. } => "tool_call",
        ItemBody::ContextReset { .. } => "context_reset",
        ItemBody::System { .. } => "system",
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
                .map(|e| serde_json::to_string(e).unwrap_or_default())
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

fn char_slice(text: &str, offset: usize, max: usize) -> (String, bool, Option<usize>) {
    let total = text.chars().count();
    let start = offset.min(total);
    let end = (start + max).min(total);
    let slice: String = text.chars().skip(start).take(end - start).collect();
    let truncated = end < total;
    (slice, truncated, truncated.then_some(end))
}

fn timeline_item(
    thread: &ThreadId,
    position: usize,
    item: &Item,
    offset: usize,
    max_chars: usize,
) -> Value {
    let (text, truncated, next) = match item_text(&item.body) {
        Some(text) => {
            let (slice, truncated, next) = char_slice(&text, offset, max_chars);
            (Some(slice), truncated, next)
        }
        None => (None, false, None),
    };
    json!({
        "position": position,
        "visibility": "local",
        "sourceThreadId": thread,
        "itemId": item.item_id,
        "runId": item.turn_id,
        "messageId": Value::Null,
        "createdBy": Value::Null,
        "creationSource": Value::Null,
        "type": item_type(&item.body),
        "status": serde_json::to_value(item.status).unwrap_or(Value::Null),
        "title": Value::Null,
        "text": text,
        "textTruncated": truncated,
        "nextTextOffset": next,
        "updatedAt": iso(item.updated_at),
    })
}

fn thread_read(engine: &Arc<Engine>, args: &Value) -> Outcome {
    require_local(args)?;
    let thread_id = str_arg(args, "threadId")
        .map(|s| ThreadId::from_raw(s.to_owned()))
        .ok_or_else(|| Failure::new("invalid_request", "threadId is required."))?;
    let thread = engine
        .store()
        .thread(&thread_id)
        .map_err(|_| Failure::new("thread_not_found", format!("Thread {thread_id} not found.")))?;
    let all = engine
        .store()
        .timeline(&thread_id)
        .map_err(|e| Failure::new("orchestration_error", e.to_string()))?;
    let view_activity = str_arg(args, "view") == Some("activity");
    let positioned: Vec<(usize, &Item)> = all
        .iter()
        .enumerate()
        .filter(|(_, item)| view_activity || is_message(&item.body))
        .collect();
    let max_chars = usize_arg(args, "maxCharsPerItem")
        .unwrap_or(DEFAULT_ITEM_MAX_CHARS)
        .clamp(1, 20_000);
    let limit = usize_arg(args, "limit")
        .unwrap_or(DEFAULT_THREAD_READ_LIMIT)
        .clamp(1, 100);
    let runs = engine.store().runs(&thread_id).unwrap_or_default();
    let run_limit = usize_arg(args, "runLimit").unwrap_or(10).clamp(1, 50);
    let model = effective_model(engine, &thread);
    let recent_runs: Vec<Value> = runs
        .iter()
        .enumerate()
        .rev()
        .take(run_limit)
        .map(|(index, run)| {
            json!({
                "runId": run.turn_id,
                "ordinal": index + 1,
                "status": match (run.ended_at, run.stop_reason.as_deref()) {
                    (None, _) => "running",
                    (Some(_), Some("cancelled")) => "cancelled",
                    (Some(_), Some("failed")) => "failed",
                    (Some(_), Some("interrupted")) => "interrupted",
                    (Some(_), _) => "completed",
                },
                "providerInstanceId": thread.agent_id,
                "model": model,
                "requestedAt": iso(run.started_at),
                "startedAt": iso(run.started_at),
                "completedAt": run.ended_at.map(iso),
            })
        })
        .collect();
    let detail = {
        let mut detail = list_item(engine, &thread, all.len());
        detail["activeRunId"] = json!(
            runs.iter()
                .rev()
                .find(|r| r.ended_at.is_none())
                .map(|r| r.turn_id.to_string())
        );
        detail["branch"] = json!(thread.branch);
        detail["worktreePath"] = json!(thread.worktree_path);
        detail["runCount"] = json!(runs.len());
        detail["pendingRequestCount"] = json!(0);
        detail["archived"] = json!(thread.archived);
        detail["titleRegeneration"] = Value::Null;
        detail
    };
    if let Some(item_id) = str_arg(args, "itemId") {
        let offset = usize_arg(args, "textOffset").unwrap_or(0);
        let Some((position, item)) = all
            .iter()
            .enumerate()
            .find(|(_, item)| item.item_id.as_str() == item_id)
        else {
            return Err(Failure::new(
                "invalid_request",
                format!("Item {item_id} not found."),
            ));
        };
        return Ok(json!({
            "thread": detail,
            "recentRuns": recent_runs,
            "items": [timeline_item(&thread_id, position, item, offset, max_chars)],
            "nextPosition": Value::Null,
            "hasMore": false,
        }));
    }
    let after = args.get("afterPosition").and_then(Value::as_i64);
    let before = usize_arg(args, "beforePosition");
    let (selected, has_more, next_position, earlier): Page<'_> = if let Some(after) = after {
        let rest: Vec<_> = positioned
            .iter()
            .copied()
            .filter(|(p, _)| (*p as i64) > after)
            .collect();
        let page: Vec<_> = rest.iter().copied().take(limit).collect();
        let more = rest.len() > page.len();
        let next = if more {
            page.last().map(|(p, _)| *p)
        } else {
            None
        };
        (page, more, next, None)
    } else {
        let older: Vec<_> = positioned
            .iter()
            .copied()
            .filter(|(p, _)| before.is_none_or(|b| *p < b))
            .collect();
        let skip = older.len().saturating_sub(limit);
        let page: Vec<_> = older[skip..].to_vec();
        let more = skip > 0;
        let earlier = if more {
            page.first().map(|(p, _)| *p)
        } else {
            None
        };
        (page, more, None, earlier)
    };
    let mut items = Vec::new();
    let mut used = 0usize;
    let newest_first = after.is_none();
    let ordered: Vec<(usize, &Item)> = if newest_first {
        selected.iter().rev().copied().collect()
    } else {
        selected
    };
    for (position, item) in ordered {
        let entry = timeline_item(&thread_id, position, item, 0, max_chars);
        let bytes = serde_json::to_string(&entry).map(|s| s.len()).unwrap_or(0);
        if used + bytes > THREAD_READ_RESULT_MAX_BYTES && !items.is_empty() {
            break;
        }
        used += bytes;
        items.push(entry);
    }
    let mut result = json!({
        "thread": detail,
        "recentRuns": recent_runs,
        "items": items,
        "nextPosition": next_position,
        "hasMore": has_more,
    });
    if newest_first {
        result["earlierPosition"] = json!(earlier);
    }
    Ok(result)
}

fn project_value(project: &s1_protocol::model::ProjectSummary) -> Value {
    json!({
        "id": project.project_id,
        "title": project.name,
        "workspaceRoot": project.workspace_root,
        "defaultModelSelection": project.default_agent_id.as_ref().map(|a| json!({ "instanceId": a })),
        "scripts": [],
        "createdAt": iso(project.created_at),
        "updatedAt": iso(project.updated_at),
    })
}

fn project_list(engine: &Arc<Engine>, args: &Value) -> Outcome {
    require_local(args)?;
    let projects = engine
        .store()
        .projects()
        .map_err(|e| Failure::new("orchestration_error", e.to_string()))?;
    let cursor = usize_arg(args, "cursor").unwrap_or(0);
    let limit = usize_arg(args, "limit").unwrap_or(100).clamp(1, 100);
    let page: Vec<Value> = projects
        .iter()
        .skip(cursor)
        .take(limit)
        .map(project_value)
        .collect();
    let next = (cursor + page.len() < projects.len()).then_some(cursor + page.len());
    Ok(json!({ "projects": page, "nextCursor": next }))
}

fn project_read(engine: &Arc<Engine>, args: &Value) -> Outcome {
    require_local(args)?;
    let id = str_arg(args, "projectId")
        .ok_or_else(|| Failure::new("invalid_request", "projectId is required."))?;
    let project = engine
        .store()
        .project(&ProjectId::from_raw(id.to_owned()))
        .map_err(|_| Failure::new("invalid_request", format!("Project {id} not found.")))?;
    Ok(project_value(&project))
}
