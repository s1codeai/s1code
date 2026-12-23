use super::*;
use crate::mcp::{
    args::{Prompt, Text},
    error::{ToolError, ToolResult},
    tools::{Context, active_run},
};
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProposalArgs {
    environment_id: Option<Text<256>>,
    project_id: Option<Text<256>>,
    continuation_prompt: Option<Prompt>,
}

pub(crate) async fn propose(cx: &Context<'_>, input: ProposalArgs) -> ToolResult<Value> {
    let caller = cx.live_caller()?;
    let id = &caller.thread_id;
    let _guard = cx
        .engine
        .reserve_request(&format!("move-decision:{id}"))
        .await;
    let host = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let thread = cx.store().thread(id)?;
    targets::eligible(cx.engine, &thread)
        .map_err(|reason| ToolError::refused(format!("This thread cannot be moved ({reason}).")))?;
    let run = active_run(cx.store(), id)?
        .filter(|_| caller.agent_id == cx.scope.agent_id && !cx.scope.subagent)
        .ok_or_else(|| ToolError::refused("Only this thread's active agent can propose a move."))?;
    let environment_id = input.environment_id.map(Text::into_string);
    if environment_id.as_ref().is_some_and(|target| {
        target == &host.identity.id.to_string() || target == crate::mcp::LOCAL_ENVIRONMENT
    }) {
        return Err(ToolError::invalid("Suggest a different machine."));
    }
    let label = if let Some(env) = &environment_id
        && uuid::Uuid::parse_str(env).is_ok()
    {
        host.peers
            .load(env)
            .map_err(|_| ToolError::refused("Could not read the machine link."))?
            .map(|stored| stored.summary.label)
    } else {
        None
    };
    let project_id = environment_id
        .as_ref()
        .and(input.project_id)
        .map(|value| ProjectId::from_raw(value.into_string()));
    for previous in cx.store().pending_moves(id)? {
        decline(cx.engine, id, &previous)
            .map_err(|_| ToolError::refused("The previous request changed."))?;
    }
    let request = Proposal {
        environment_id,
        project_id,
        label,
        continuation_prompt: input.continuation_prompt.map(Text::into_string),
    };
    let mut result =
        json!({"status":"pending","environmentId":request.environment_id,"label":request.label});
    let item = Item::new(
        run.turn_id,
        ItemStatus::Pending,
        ItemBody::HandoffRequest {
            request: Box::new(request),
        },
        cx.engine.clock().now_ms(),
    );
    result["turnItemId"] = json!(item.item_id);
    let (seq, event) = cx.store().save_request_card(id, item, None)?;
    cx.engine.hub().publish_thread(id, seq, &event);
    Ok(result)
}

fn card(engine: &Engine, thread: &ThreadId, item: &ItemId) -> Result<Item, Problem> {
    engine
        .store()
        .item(thread, item)
        .map_err(storage)?
        .filter(|entry| matches!(entry.body, ItemBody::HandoffRequest { .. }))
        .ok_or(Problem::Changed)
}

pub(super) fn proposal(
    engine: &Engine,
    thread: &ThreadId,
    item: &ItemId,
    status: ItemStatus,
) -> Result<Box<Proposal>, Problem> {
    let asked = card(engine, thread, item)?;
    if asked.status != status {
        return Err(Problem::Changed);
    }
    let ItemBody::HandoffRequest { request } = asked.body else {
        return Err(Problem::Changed);
    };
    Ok(request)
}

pub(super) fn decline(engine: &Engine, thread: &ThreadId, item: &ItemId) -> Result<(), Problem> {
    let mut current = card(engine, thread, item)?;
    if current.status != ItemStatus::Pending {
        return Err(Problem::Changed);
    }
    current.status = ItemStatus::Cancelled;
    current.updated_at = engine.clock().now_ms();
    let (seq, event) = engine
        .store()
        .save_request_card(thread, current, None)
        .map_err(storage)?;
    engine.hub().publish_thread(thread, seq, &event);
    Ok(())
}
