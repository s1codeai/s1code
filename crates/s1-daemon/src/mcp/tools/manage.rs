use crate::titles::{self, TitleRegeneration};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::{Organization, SettledOverride, ThreadSummary, Timestamp, now_ms};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::launch::{ModelSelection, ModelSelectionArg, inherited_selection, validate_selection};
use super::tasks::{effort_of, first_line_title, service_tier_of};
use super::threads::Status;
use super::{Context, effective_model};
use crate::engine::Engine;
use crate::mcp::args::{RequestKey, Text};
use crate::mcp::error::{FailureCode, ToolError, ToolResult, ensure_local};
use crate::mcp::time::IsoTime;
use crate::mcp::wake::WAKE_CLIENT_PREFIX;

const SETTLE_AFTER_RUN_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

fn refused(message: impl Into<String>) -> ToolError {
    ToolError::new(FailureCode::OrchestrationError, message)
}

fn sequence_of(engine: &Engine, thread: &ThreadSummary) -> u64 {
    engine
        .store()
        .thread(&thread.thread_id)
        .map_or(thread.last_seq, |fresh| fresh.last_seq)
}

fn publish(engine: &Engine, thread: &ThreadSummary) {
    engine.hub().publish_env(&EnvEvent::ThreadUpserted {
        thread: Box::new(thread.clone()),
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateAction {
    Rename,
    RegenerateTitle,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateFields {
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    action: UpdateAction,
    title: Option<Text<512>>,
    client_request_id: Option<RequestKey>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "UpdateFields")]
pub struct UpdateArgs {
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    action: UpdateAction,
    title: Option<Text<512>>,
    client_request_id: Option<RequestKey>,
}

impl TryFrom<UpdateFields> for UpdateArgs {
    type Error = &'static str;

    fn try_from(fields: UpdateFields) -> Result<Self, Self::Error> {
        if (fields.action == UpdateAction::Rename) != fields.title.is_some() {
            return Err("rename requires title; regenerate_title does not accept one.");
        }
        Ok(Self {
            environment_id: fields.environment_id,
            thread_id: fields.thread_id,
            action: fields.action,
            title: fields.title,
            client_request_id: fields.client_request_id,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    thread_id: ThreadId,
    action: UpdateAction,
    command_id: String,
    sequence: u64,
    title: String,
    title_regeneration: Option<TitleRegeneration>,
    linked_pull_request: Option<()>,
    updated_at: String,
}

pub async fn update(cx: &Context<'_>, args: UpdateArgs) -> ToolResult<UpdateResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let id = args
        .thread_id
        .clone()
        .unwrap_or_else(|| cx.scope.thread_id.clone());
    let target = cx.thread(&id, &format!("Thread {id} was not found."))?;
    cx.within_limits(&caller, &target)?;
    let action_name = match args.action {
        UpdateAction::Rename => "rename",
        UpdateAction::RegenerateTitle => "regenerate_title",
    };
    let key = args.client_request_id.as_ref().map_or_else(
        || uuid::Uuid::new_v4().to_string(),
        |key| key.as_str().to_owned(),
    );
    let command = format!(
        "command:mcp:{}:thread-update:{id}:{action_name}:{key}",
        cx.scope.provider_session_id
    );
    if let Some(stored) = cx.store().receipt(&command)? {
        return Ok(serde_json::from_value(stored)?);
    }
    let (thread, title_regeneration) = match args.title {
        Some(title) => {
            let title = first_line_title(&title).unwrap_or_else(|| title.into_string());
            cx.engine.mcp().titles.cancel(&id);
            let thread = cx
                .engine
                .update_thread(&ThreadUpdateParams {
                    pinned: None,

                    thread_id: id.clone(),
                    title: Some(title),
                    permission_mode: None,
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    agent_id: None,
                    archived: None,
                    interaction_mode: None,
                })
                .await
                .map_err(|err| {
                    refused(format!("Unable to {action_name} for thread {id}: {err}"))
                })?;
            (thread, None)
        }
        None => {
            let job = cx.engine.mcp().titles.start(&id, &command, now_ms());
            titles::spawn(
                cx.engine.clone(),
                id.clone(),
                command.clone(),
                titles::Kind::Regenerate {
                    previous: target.title.clone(),
                },
            );
            (target.clone(), Some(job))
        }
    };
    let result = UpdateResult {
        thread_id: id,
        action: args.action,
        command_id: command.clone(),
        sequence: thread.last_seq,
        title: thread.title.clone(),
        title_regeneration,
        linked_pull_request: None,
        updated_at: IsoTime(thread.updated_at).format(),
    };
    cx.store()
        .save_receipt(&command, &serde_json::to_value(&result)?, now_ms())?;
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeAction {
    Pin,
    Unpin,
    Snooze,
    Unsnooze,
    Settle,
    Unsettle,
    Archive,
    Unarchive,
    MarkUnread,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizeArgs {
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    action: OrganizeAction,
    snoozed_until: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum OrganizeResult {
    Applied {
        sequence: u64,
    },
    #[serde(rename_all = "camelCase")]
    Deferred {
        settles_when_turn_ends: bool,
    },
}

fn has_pending_approval(engine: &Engine, thread: &ThreadId) -> ToolResult<bool> {
    Ok(engine
        .store()
        .pending_permissions()?
        .iter()
        .any(|permission| permission.thread_id == *thread))
}

fn has_queued_user_message(engine: &Engine, thread: &ThreadId) -> ToolResult<bool> {
    Ok(engine.store().queued(thread)?.iter().any(|entry| {
        !entry
            .client_msg_id
            .as_ref()
            .is_some_and(|id| id.as_str().starts_with(WAKE_CLIENT_PREFIX))
    }))
}

fn active_run(engine: &Engine, thread: &ThreadId) -> ToolResult<Option<TurnId>> {
    Ok(engine
        .store()
        .runs(thread)?
        .pop()
        .filter(|run| run.ended_at.is_none())
        .map(|run| run.turn_id))
}

fn settle_blocker(engine: &Engine, thread: &ThreadSummary) -> ToolResult<Option<String>> {
    let id = &thread.thread_id;
    if thread.archived {
        return Ok(Some(format!("Thread {id} is archived.")));
    }
    if has_pending_approval(engine, id)? {
        return Ok(Some(format!(
            "Thread {id} is waiting on an approval or question. Answer it before settling."
        )));
    }
    if active_run(engine, id)?.is_some() {
        return Ok(Some(format!(
            "Thread {id} is still running. Stop it before settling."
        )));
    }
    if has_queued_user_message(engine, id)? {
        return Ok(Some(format!(
            "Thread {id} has a queued message. Send it or remove it from the queue before settling."
        )));
    }
    if engine
        .mcp()
        .rosters
        .get(id)
        .is_some_and(|roster| roster.holds())
    {
        return Ok(Some(format!(
            "Thread {id} is still running background agents or commands, and settling would end them. Wait for them to finish, or press Stop, then settle."
        )));
    }
    Ok(None)
}

fn settled(mut organization: Organization, now: Timestamp) -> Organization {
    let keep = organization.settled() && organization.pinned_at.is_none();
    organization.settled_override = Some(SettledOverride::Settled);
    organization.settled_at = if keep {
        organization.settled_at.or(Some(now))
    } else {
        Some(now)
    };
    organization.pinned_at = None;
    organization.pin_order_key = None;
    organization.snoozed_until = None;
    organization.snoozed_at = None;
    organization.unsettled_at = None;
    organization
}

fn retire_snooze(organization: &mut Organization, now: Timestamp) {
    if let Some(until) = organization.snoozed_until.take() {
        organization.snoozed_at = None;
        organization.last_snooze_wake_at = Some(if until <= now { until } else { now });
    }
}

pub fn key_before(smallest: Option<&str>) -> String {
    let Some(smallest) = smallest.filter(|key| !key.is_empty()) else {
        return "n".to_owned();
    };
    let mut key = String::new();
    for digit in smallest.chars() {
        if digit > 'b' {
            key.push(char::from(b'a' + (digit as u8 - b'a') / 2));
            return key;
        }
        if digit == 'b' {
            key.push_str("an");
            return key;
        }
        key.push('a');
    }
    key.pop();
    if key.is_empty() {
        key.push('0');
    }
    key
}

fn parse_iso(raw: &str) -> Option<Timestamp> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .ok()
        .map(|at| (at.unix_timestamp_nanos() / 1_000_000) as Timestamp)
}

pub async fn organize(cx: &Context<'_>, args: OrganizeArgs) -> ToolResult<OrganizeResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.live_caller()?;
    let id = args
        .thread_id
        .clone()
        .unwrap_or_else(|| cx.scope.thread_id.clone());
    let target = cx.thread(&id, "The thread was not found.")?;
    cx.within_limits(&caller, &target)?;
    let now = cx.engine.clock().now_ms();
    let mut organization = target.organization.clone();
    let archived_refusal = || refused(format!("Thread {id} is archived."));
    let touch = match args.action {
        OrganizeAction::Settle => {
            if caller.thread_id == target.thread_id
                && let Some(run) = active_run(cx.engine, &id)?
            {
                spawn_settle_after_run(cx.engine.clone(), id.clone(), run, now_ms());
                return Ok(OrganizeResult::Deferred {
                    settles_when_turn_ends: true,
                });
            }
            if let Some(blocker) = settle_blocker(cx.engine, &target)? {
                return Err(refused(blocker));
            }
            let touch = !(organization.settled() && organization.snoozed_until.is_none());
            organization = settled(organization, now);
            touch
        }
        OrganizeAction::Unsettle => {
            if target.archived {
                return Err(archived_refusal());
            }
            let already = organization.settled_override == Some(SettledOverride::Active);
            organization.settled_override = Some(SettledOverride::Active);
            organization.settled_at = None;
            if !already {
                organization.unsettled_at = Some(now);
            }
            !already
        }
        OrganizeAction::Snooze => {
            let Some(raw) = args.snoozed_until.as_deref() else {
                return Err(ToolError::invalid("snooze requires snoozedUntil."));
            };
            if target.archived {
                return Err(archived_refusal());
            }
            let until = parse_iso(raw).filter(|until| *until > now).ok_or_else(|| {
                refused(format!(
                    "Thread {id} snooze wake time {raw} is not in the future."
                ))
            })?;
            if has_pending_approval(cx.engine, &id)? {
                return Err(refused(format!(
                    "Thread {id} has a pending approval and cannot be snoozed."
                )));
            }
            if has_queued_user_message(cx.engine, &id)? {
                return Err(refused(format!(
                    "Thread {id} has a queued run and cannot be snoozed."
                )));
            }
            organization.snoozed_until = Some(until);
            organization.snoozed_at = Some(now);
            true
        }
        OrganizeAction::Unsnooze => {
            if target.archived {
                return Err(archived_refusal());
            }
            let was = organization.snoozed_until.is_some();
            organization.snoozed_until = None;
            organization.snoozed_at = None;
            if was {
                organization.last_snooze_wake_at = Some(now);
            }
            was
        }
        OrganizeAction::Pin => {
            if target.archived {
                return Err(archived_refusal());
            }
            let newly = organization.pinned_at.is_none();
            let promoted = organization.settled();
            if newly {
                organization.pinned_at = Some(now);
                organization.pin_order_key =
                    Some(key_before(cx.store().smallest_pin_order_key()?.as_deref()));
            }
            if promoted {
                organization.settled_override = Some(SettledOverride::Active);
                organization.settled_at = None;
                organization.unsettled_at = Some(now);
            }
            if organization.snoozed_until.is_some() {
                organization.snoozed_until = None;
                organization.snoozed_at = None;
                organization.last_snooze_wake_at = Some(now);
            }
            newly || promoted
        }
        OrganizeAction::Unpin => {
            if target.archived {
                return Err(archived_refusal());
            }
            let was = organization.pinned_at.is_some();
            organization.pinned_at = None;
            organization.pin_order_key = None;
            was
        }
        OrganizeAction::MarkUnread => {
            let completed = cx
                .store()
                .runs(&id)?
                .into_iter()
                .rev()
                .find_map(|run| run.ended_at);
            let Some(completed) = completed else {
                return Err(refused(format!(
                    "Thread {id} has no completed run to mark unread."
                )));
            };
            organization.last_visited_at = Some(completed - 1);
            if organization.snoozed_until.is_some_and(|until| until <= now) {
                retire_snooze(&mut organization, now);
            }
            false
        }
        OrganizeAction::Archive | OrganizeAction::Unarchive => {
            return archive(cx, &target, args.action == OrganizeAction::Archive).await;
        }
    };
    let thread = cx
        .store()
        .set_organization(&id, &organization, touch, now_ms())?;
    publish(cx.engine, &thread);
    if args.action == OrganizeAction::Settle {
        cx.engine.request_worktree_cleanup();
    }
    Ok(OrganizeResult::Applied {
        sequence: thread.last_seq,
    })
}

async fn archive(
    cx: &Context<'_>,
    target: &ThreadSummary,
    archive: bool,
) -> ToolResult<OrganizeResult> {
    let id = &target.thread_id;
    if archive {
        cx.engine.mcp().titles.cancel(id);
        if target.archived {
            return Err(refused(format!("Thread {id} is already archived.")));
        }
        let running = cx
            .store()
            .tasks_for_parent(id)?
            .iter()
            .any(|task| task.child_thread_id.is_some() && !task.status.is_terminal());
        if running {
            return Err(refused(format!(
                "Thread {id} has running delegated tasks. Wait for them or cancel them before archiving."
            )));
        }
        cx.engine
            .mutate_queue(id, crate::store::QueueMutation::Clear)?;
        cx.engine.interrupt(id);
    } else if !target.archived {
        return Err(refused(format!("Thread {id} is not archived.")));
    }
    let thread = cx
        .engine
        .update_thread(&ThreadUpdateParams {
            pinned: None,

            thread_id: id.clone(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            agent_id: None,
            archived: Some(archive),
            interaction_mode: None,
        })
        .await?;
    Ok(OrganizeResult::Applied {
        sequence: thread.last_seq,
    })
}

fn spawn_settle_after_run(
    engine: Arc<Engine>,
    thread: ThreadId,
    run: TurnId,
    requested_at: Timestamp,
) {
    tokio::spawn(async move {
        let mut changes = engine.notices().subscribe();
        let deadline = tokio::time::Instant::now() + SETTLE_AFTER_RUN_WAIT;
        loop {
            changes.borrow_and_update();
            match settle_when_done(&engine, &thread, &run, requested_at) {
                Ok(Some(())) | Err(_) => return,
                Ok(None) => {}
            }
            if !matches!(
                tokio::time::timeout_at(deadline, changes.changed()).await,
                Ok(Ok(()))
            ) {
                return;
            }
        }
    });
}

fn settle_when_done(
    engine: &Engine,
    thread: &ThreadId,
    run: &TurnId,
    requested_at: Timestamp,
) -> ToolResult<Option<()>> {
    let runs = engine.store().runs(thread)?;
    let Some(position) = runs.iter().position(|candidate| candidate.turn_id == *run) else {
        return Ok(Some(()));
    };
    let finished = &runs[position];
    if finished.ended_at.is_none() {
        return Ok(None);
    }
    if Status::of_run(finished) != Status::Completed
        || runs.len() > position + 1
        || has_queued_user_message(engine, thread)?
    {
        return Ok(Some(()));
    }
    let current = engine.store().thread(thread)?;
    if current.updated_at < requested_at || settle_blocker(engine, &current)?.is_some() {
        return Ok(Some(()));
    }
    let organization = settled(current.organization.clone(), engine.clock().now_ms());
    let updated = engine
        .store()
        .set_organization(thread, &organization, true, now_ms())?;
    publish(engine, &updated);
    engine.request_worktree_cleanup();
    Ok(Some(()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureArgs {
    environment_id: Option<String>,
    thread_id: Option<ThreadId>,
    model_selection: Option<ModelSelectionArg>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ConfigureResult {
    #[serde(rename_all = "camelCase")]
    Read {
        thread_id: ThreadId,
        model_selection: ModelSelection,
        runtime_mode: PermissionMode,
        interaction_mode: InteractionMode,
    },
    Written {
        sequence: u64,
    },
}

pub async fn configure(cx: &Context<'_>, args: ConfigureArgs) -> ToolResult<ConfigureResult> {
    ensure_local(args.environment_id.as_deref())?;
    let id = args
        .thread_id
        .clone()
        .unwrap_or_else(|| cx.scope.thread_id.clone());
    let Some(selection) = args.model_selection else {
        let target = cx.thread(&id, "The thread was not found.")?;
        return Ok(ConfigureResult::Read {
            thread_id: target.thread_id.clone(),
            model_selection: inherited_selection(cx, &target),
            runtime_mode: target.permission_mode,
            interaction_mode: target.interaction_mode,
        });
    };
    let caller = cx.live_caller()?;
    let target = cx.thread(&id, "The thread was not found.")?;
    cx.within_limits(&caller, &target)?;
    let selection = validate_selection(&cx.engine.agents(), selection)?;
    let switching = selection.instance_id != target.agent_id;
    if switching && active_run(cx.engine, &id)?.is_some() {
        return Err(ToolError::invalid(format!(
            "Thread {id} has an active turn. Wait for it to finish, then retry the provider selection change."
        )));
    }
    let unchanged_model =
        effective_model(cx.engine, &target).as_deref() == Some(selection.model.as_str());
    let thread = cx
        .engine
        .update_thread(&ThreadUpdateParams {
            pinned: None,

            thread_id: id.clone(),
            title: None,
            permission_mode: None,
            model_id: (!unchanged_model || switching).then(|| selection.model.clone()),
            effort: Some(effort_of(&selection.options).unwrap_or_default()),
            service_tier: Some(service_tier_of(&selection.options).unwrap_or_default()),
            agent_id: switching.then(|| selection.instance_id.clone()),
            archived: None,
            interaction_mode: None,
        })
        .await?;
    Ok(ConfigureResult::Written {
        sequence: sequence_of(cx.engine, &thread),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rename_and_regenerate_validate_like_t3() {
        let missing =
            serde_json::from_value::<UpdateArgs>(json!({ "action": "rename" })).unwrap_err();
        assert!(
            missing
                .to_string()
                .contains("rename requires title; regenerate_title does not accept one.")
        );
        assert!(
            serde_json::from_value::<UpdateArgs>(
                json!({ "action": "regenerate_title", "title": "x" })
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<UpdateArgs>(json!({ "action": "rename", "title": "x" }))
                .is_ok()
        );
    }

    #[test]
    fn pin_keys_sort_ahead_of_the_smallest() {
        assert_eq!(key_before(None), "n");
        for smallest in ["n", "b", "an", "aan", "z", "aaa", "a"] {
            let key = key_before(Some(smallest));
            assert!(key.as_str() < smallest, "{key} < {smallest}");
        }
    }

    #[test]
    fn settling_clears_pins_and_snoozes_like_t3() {
        let organization = Organization {
            pinned_at: Some(1),
            pin_order_key: Some("n".into()),
            snoozed_until: Some(10),
            snoozed_at: Some(2),
            ..Organization::default()
        };
        let settled = settled(organization, 5);
        assert!(settled.settled());
        assert_eq!(settled.settled_at, Some(5));
        assert_eq!(settled.pinned_at, None);
        assert_eq!(settled.snoozed_until, None);
        assert_eq!(
            parse_iso("2026-12-01T00:00:00.000Z"),
            Some(1_796_083_200_000)
        );
    }
}
