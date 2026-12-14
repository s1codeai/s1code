use s1_protocol::ids::ThreadId;
use serde::{Deserialize, Serialize};

use super::Context;
use crate::mcp::args::Name;
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
use crate::mcp::roster::Mark;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundWaitArgs {
    task_ids: Vec<Name>,
    #[serde(default = "waiting_by_default")]
    waiting: bool,
    #[serde(default)]
    needs_user_action: bool,
}

fn waiting_by_default() -> bool {
    true
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundWaitResult {
    matched: Vec<String>,
    unmatched: Vec<String>,
}

pub fn background_wait(
    cx: &Context<'_>,
    args: BackgroundWaitArgs,
) -> ToolResult<BackgroundWaitResult> {
    if args.task_ids.is_empty() || args.task_ids.len() > 20 {
        return Err(ToolError::invalid(
            "taskIds must contain between 1 and 20 task IDs.",
        ));
    }
    let thread = cx.caller()?;
    let offered = cx
        .engine
        .agents()
        .iter()
        .find(|agent| agent.agent_id == thread.agent_id)
        .is_some_and(|agent| crate::mcp::roster::offers_background_wait(agent.kind));
    if !offered {
        return Err(ToolError::invalid(
            "This provider cannot mark background work as awaited.",
        ));
    }
    let requested: Vec<String> = args.task_ids.into_iter().map(Name::into_string).collect();
    let mark = if args.waiting {
        Mark::Waiting {
            needs_user_action: args.needs_user_action,
        }
    } else {
        Mark::Cleared
    };
    let matched = cx
        .engine
        .mcp()
        .rosters
        .mark(&thread.thread_id, &requested, mark)
        .ok_or_else(|| ToolError::refused("This thread has no live provider session."))?;
    if matched.is_empty() && args.waiting {
        return Err(ToolError::invalid(UNMATCHED));
    }
    cx.engine.publish_background(&thread.thread_id);
    cx.engine.notices().status_changed();
    Ok(BackgroundWaitResult {
        unmatched: requested
            .into_iter()
            .filter(|id| !matched.contains(id))
            .collect(),
        matched,
    })
}

const UNMATCHED: &str = "None of these IDs is running background work on this thread, so this request registers no wait for them. If the task already finished, read its output now. Otherwise pass the task ID of a background command or Monitor you started. Subagent, Agent tool, and Workflow runs already keep the thread working until they finish, and delegate_task IDs don't go here either.";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStopArgs {
    environment_id: Option<String>,
    thread_id: ThreadId,
    #[serde(rename = "subagentId")]
    _subagent_id: Name,
}

#[derive(Debug, Serialize)]
pub struct WorkflowStopped {}

pub fn workflow_stop(cx: &Context<'_>, args: WorkflowStopArgs) -> ToolResult<WorkflowStopped> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let target = cx.thread(&args.thread_id, "The thread was not found.")?;
    cx.within_limits(&caller, &target)?;
    Err(ToolError::invalid("This workflow is no longer running."))
}
