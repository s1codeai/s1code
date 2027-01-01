use crate::titles::{self, TitleRegeneration};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::{DoneBlocker, Organization, ThreadSummary, Timestamp, now_ms};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::permission::PermissionMode;
use s1_protocol::pull_request::ThreadPullRequestKey;
use s1_protocol::task::InteractionMode;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::status::Status;
use super::target::{
    ModelSelection, ModelSelectionArg, effort_of, inherited_selection, service_tier_of,
    validate_selection,
};
use super::text::first_line_title;
use super::{Context, active_run, effective_model, last_finished_run};
use crate::engine::Engine;
use crate::mcp::Role;
use crate::mcp::args::{RequestKey, Text};
use crate::mcp::error::{ToolError, ToolResult, ensure_local};
use crate::mcp::time::IsoTime;
use crate::store::UpdatedAt;

const DONE_AFTER_RUN_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

fn sequence_of(engine: &Engine, thread: &ThreadSummary) -> u64 {
    engine
        .store()
        .thread(&thread.thread_id)
        .map_or(thread.last_seq, |fresh| fresh.last_seq)
}

s1_protocol::string_enum! {
    pub enum UpdateAction {
        Rename => "rename",
        RegenerateTitle => "regenerate_title",
    }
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
    let id = cx.own_or(args.thread_id.as_ref());
    let (_, target) = cx.authorize(&id, &format!("Thread {id} was not found."))?;
    let action_name = args.action.as_str();
    let key = RequestKey::or_random(args.client_request_id.as_ref());
    let command = format!(
        "command:mcp:{}:thread-update:{id}:{action_name}:{key}",
        cx.scope.provider_session_id
    );
    if let Some(stored) = cx.replay(&command)? {
        return Ok(stored);
    }
    let (thread, title_regeneration) = match args.title {
        Some(title) => (rename(cx, &id, title, action_name).await?, None),
        None => (
            target.clone(),
            Some(regenerate_title(cx, &target, &command)),
        ),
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
    cx.remember(&command, &result)?;
    Ok(result)
}

async fn rename(
    cx: &Context<'_>,
    id: &ThreadId,
    title: Text<512>,
    action_name: &str,
) -> ToolResult<ThreadSummary> {
    let title = first_line_title(&title).unwrap_or_else(|| title.into_string());
    cx.engine
        .update_thread(&ThreadUpdateParams {
            title: Some(title),
            ..ThreadUpdateParams::new(id.clone())
        })
        .await
        .map_err(|err| {
            ToolError::refused(format!("Unable to {action_name} for thread {id}: {err}"))
        })
}

fn regenerate_title(cx: &Context<'_>, target: &ThreadSummary, command: &str) -> TitleRegeneration {
    let id = &target.thread_id;
    let job = cx.engine.titles().start(id, command, now_ms());
    titles::spawn(
        cx.engine.clone(),
        id.clone(),
        command.to_owned(),
        titles::Kind::Regenerate {
            previous: target.title.clone(),
        },
    );
    job
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeAction {
    Pin,
    Unpin,
    Snooze,
    Unsnooze,
    MarkDone,
    Reopen,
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
        done_when_turn_ends: bool,
    },
}

fn blocker_text(id: &ThreadId, blocker: DoneBlocker) -> String {
    match blocker {
        DoneBlocker::Archived => format!("Thread {id} is archived."),
        DoneBlocker::PendingRequest => {
            format!(
                "Thread {id} is waiting on an approval or question. Answer it before marking it done."
            )
        }
        DoneBlocker::Running => {
            format!("Thread {id} is still running. Stop it before marking it done.")
        }
        DoneBlocker::QueuedMessage => format!(
            "Thread {id} has a queued message. Send it or remove it from the queue before marking it done."
        ),
        DoneBlocker::BackgroundWork => format!(
            "Thread {id} is still running background agents or commands, and marking it done would end them. Wait for them to finish, or press Stop, then mark it done."
        ),
    }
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
    if args.thread_id.is_none() && cx.scope.role == Role::ProjectLead {
        return Err(ToolError::invalid(
            "Pass `threadId`. Without it this would change the Project itself.",
        ));
    }
    let id = cx.own_or(args.thread_id.as_ref());
    let (caller, target) = cx.authorize(&id, "The thread was not found.")?;
    if target.workstream.is_some()
        && matches!(
            args.action,
            OrganizeAction::MarkDone | OrganizeAction::Archive
        )
    {
        return Err(ToolError::refused(format!(
            "Thread {id} is a Project. Only the user marks a Project done, from its menu in the sidebar."
        )));
    }
    let now = cx.engine.clock().now_ms();
    let mut organization = target.organization.clone();
    let updated_at = match args.action {
        OrganizeAction::MarkDone => {
            if let Some(deferred) = defer_done(cx, &caller, &target)? {
                return Ok(deferred);
            }
            return mark_done(cx.engine, &target);
        }
        OrganizeAction::Reopen => reopen(&target, &mut organization, now)?,
        OrganizeAction::Snooze => snooze(
            cx.engine,
            &target,
            &mut organization,
            args.snoozed_until.as_deref(),
            now,
        )?,
        OrganizeAction::Unsnooze => unsnooze(&target, &mut organization, now)?,
        OrganizeAction::Pin => pin(cx.engine, &target, &mut organization, now)?,
        OrganizeAction::Unpin => unpin(&target, &mut organization)?,
        OrganizeAction::MarkUnread => mark_unread(cx.engine, &target, &mut organization, now)?,
        OrganizeAction::Archive => return archive(cx, &target).await,
        OrganizeAction::Unarchive => return unarchive(cx, &target).await,
    };
    let thread = cx
        .store()
        .set_organization(&id, &organization, updated_at, now_ms())?;
    cx.engine.hub().thread_upserted(&thread);
    Ok(OrganizeResult::Applied {
        sequence: thread.last_seq,
    })
}

fn bump_if(changed: bool) -> UpdatedAt {
    if changed {
        UpdatedAt::Bump
    } else {
        UpdatedAt::Keep
    }
}

fn refuse_archived(target: &ThreadSummary) -> ToolResult<()> {
    if target.archived {
        return Err(ToolError::refused(format!(
            "Thread {} is archived.",
            target.thread_id
        )));
    }
    Ok(())
}

fn defer_done(
    cx: &Context<'_>,
    caller: &ThreadSummary,
    target: &ThreadSummary,
) -> ToolResult<Option<OrganizeResult>> {
    let id = &target.thread_id;
    if caller.thread_id != *id {
        return Ok(None);
    }
    let Some(run) = active_run(cx.store(), id)? else {
        return Ok(None);
    };
    let request = DoneRequest {
        run: run.turn_id,
        at: now_ms(),
        watching: watches(target),
    };
    spawn_done_after_run(cx.engine.clone(), id.clone(), request);
    Ok(Some(OrganizeResult::Deferred {
        done_when_turn_ends: true,
    }))
}

fn mark_done(engine: &Engine, target: &ThreadSummary) -> ToolResult<OrganizeResult> {
    if let Some(blocker) = engine.done_blocker(target)? {
        return Err(ToolError::refused(blocker_text(&target.thread_id, blocker)));
    }
    Ok(OrganizeResult::Applied {
        sequence: engine.mark_done(target)?.last_seq,
    })
}

fn reopen(
    target: &ThreadSummary,
    organization: &mut Organization,
    now: Timestamp,
) -> ToolResult<UpdatedAt> {
    refuse_archived(target)?;
    Ok(bump_if(organization.reopen(now)))
}

fn snooze(
    engine: &Engine,
    target: &ThreadSummary,
    organization: &mut Organization,
    snoozed_until: Option<&str>,
    now: Timestamp,
) -> ToolResult<UpdatedAt> {
    let Some(raw) = snoozed_until else {
        return Err(ToolError::invalid("snooze requires snoozedUntil."));
    };
    refuse_archived(target)?;
    let id = &target.thread_id;
    let until = parse_iso(raw).filter(|until| *until > now).ok_or_else(|| {
        ToolError::refused(format!(
            "Thread {id} snooze wake time {raw} is not in the future."
        ))
    })?;
    if engine.has_pending_request(id)? {
        return Err(ToolError::refused(format!(
            "Thread {id} has a pending approval and cannot be snoozed."
        )));
    }
    if engine.has_queued_user_message(id)? {
        return Err(ToolError::refused(format!(
            "Thread {id} has a queued run and cannot be snoozed."
        )));
    }
    organization.snoozed_until = Some(until);
    organization.snoozed_at = Some(now);
    Ok(UpdatedAt::Bump)
}

fn unsnooze(
    target: &ThreadSummary,
    organization: &mut Organization,
    now: Timestamp,
) -> ToolResult<UpdatedAt> {
    refuse_archived(target)?;
    let was = organization.snoozed_until.is_some();
    organization.snoozed_until = None;
    organization.snoozed_at = None;
    if was {
        organization.last_snooze_wake_at = Some(now);
    }
    Ok(bump_if(was))
}

fn pin(
    engine: &Engine,
    target: &ThreadSummary,
    organization: &mut Organization,
    now: Timestamp,
) -> ToolResult<UpdatedAt> {
    refuse_archived(target)?;
    let newly = organization.pinned_at.is_none();
    let promoted = organization.is_done();
    if newly {
        organization.pinned_at = Some(now);
        organization.pin_order_key = Some(key_before(
            engine.store().smallest_pin_order_key()?.as_deref(),
        ));
    }
    if promoted {
        organization.reopen(now);
    }
    if organization.snoozed_until.is_some() {
        organization.snoozed_until = None;
        organization.snoozed_at = None;
        organization.last_snooze_wake_at = Some(now);
    }
    Ok(bump_if(newly || promoted))
}

fn unpin(target: &ThreadSummary, organization: &mut Organization) -> ToolResult<UpdatedAt> {
    refuse_archived(target)?;
    let was = organization.pinned_at.is_some();
    organization.pinned_at = None;
    organization.pin_order_key = None;
    Ok(bump_if(was))
}

fn mark_unread(
    engine: &Engine,
    target: &ThreadSummary,
    organization: &mut Organization,
    now: Timestamp,
) -> ToolResult<UpdatedAt> {
    let id = &target.thread_id;
    let completed = last_finished_run(engine.store(), id)?.and_then(|run| run.ended_at);
    let Some(completed) = completed else {
        return Err(ToolError::refused(format!(
            "Thread {id} has no completed run to mark unread."
        )));
    };
    organization.last_visited_at = Some(completed - 1);
    if organization.snoozed_until.is_some_and(|until| until <= now) {
        retire_snooze(organization, now);
    }
    Ok(UpdatedAt::Keep)
}

async fn archive(cx: &Context<'_>, target: &ThreadSummary) -> ToolResult<OrganizeResult> {
    let id = &target.thread_id;
    if target.archived {
        return Err(ToolError::refused(format!(
            "Thread {id} is already archived."
        )));
    }
    let running = cx
        .store()
        .tasks_for_parent(id)?
        .iter()
        .any(|task| task.child_thread_id.is_some() && !task.status.is_terminal());
    if running {
        return Err(ToolError::refused(format!(
            "Thread {id} has running delegated tasks. Wait for them or cancel them before archiving."
        )));
    }
    cx.engine
        .mutate_queue(id, crate::store::QueueMutation::Clear)?;
    cx.engine.interrupt(id);
    write_archived(cx, id, true).await
}

async fn unarchive(cx: &Context<'_>, target: &ThreadSummary) -> ToolResult<OrganizeResult> {
    if !target.archived {
        return Err(ToolError::refused(format!(
            "Thread {} is not archived.",
            target.thread_id
        )));
    }
    write_archived(cx, &target.thread_id, false).await
}

async fn write_archived(
    cx: &Context<'_>,
    id: &ThreadId,
    archived: bool,
) -> ToolResult<OrganizeResult> {
    let thread = cx
        .engine
        .update_thread(&ThreadUpdateParams {
            archived: Some(archived),
            ..ThreadUpdateParams::new(id.clone())
        })
        .await?;
    Ok(OrganizeResult::Applied {
        sequence: thread.last_seq,
    })
}

type Watching = Vec<(ThreadPullRequestKey, String)>;

struct DoneRequest {
    run: TurnId,
    at: Timestamp,
    watching: Watching,
}

fn watches(thread: &ThreadSummary) -> Watching {
    thread
        .pull_requests
        .iter()
        .filter_map(|link| {
            let watch = link.watch.as_ref()?;
            Some((link.identity.key.clone(), watch.started_at.clone()))
        })
        .collect()
}

fn spawn_done_after_run(engine: Arc<Engine>, thread: ThreadId, request: DoneRequest) {
    tokio::spawn(async move {
        let deadline = tokio::time::Instant::now() + DONE_AFTER_RUN_WAIT;
        let _ = engine
            .notices()
            .settle(deadline, || finish_when_idle(&engine, &thread, &request))
            .await;
    });
}

fn finish_when_idle(
    engine: &Engine,
    thread: &ThreadId,
    request: &DoneRequest,
) -> ToolResult<Option<()>> {
    let runs = engine.store().runs(thread)?;
    let Some(position) = runs
        .iter()
        .position(|candidate| candidate.turn_id == request.run)
    else {
        return Ok(Some(()));
    };
    let finished = &runs[position];
    if finished.is_active() {
        return Ok(None);
    }
    if Status::of_run(finished) != Status::Completed
        || runs.len() > position + 1
        || engine.has_queued_user_message(thread)?
    {
        return Ok(Some(()));
    }
    let current = engine.store().thread(thread)?;
    let watched_since = watches(&current)
        .iter()
        .any(|watch| !request.watching.contains(watch));
    if current.updated_at < request.at || watched_since || engine.done_blocker(&current)?.is_some()
    {
        return Ok(Some(()));
    }
    engine.mark_done(&current)?;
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
    let id = cx.own_or(args.thread_id.as_ref());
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
    if switching && active_run(cx.store(), &id)?.is_some() {
        return Err(ToolError::invalid(format!(
            "Thread {id} has an active turn. Wait for it to finish, then retry the provider selection change."
        )));
    }
    let unchanged_model =
        effective_model(cx.engine, &target).as_deref() == Some(selection.model.as_str());
    let thread = cx
        .engine
        .update_thread(&ThreadUpdateParams {
            model_id: (!unchanged_model || switching).then(|| selection.model.clone()),
            effort: Some(effort_of(&selection.options).unwrap_or_default()),
            service_tier: Some(service_tier_of(&selection.options).unwrap_or_default()),
            agent_id: switching.then(|| selection.instance_id.clone()),
            ..ThreadUpdateParams::new(id.clone())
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
    fn rename_and_regenerate_validate() {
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

    #[tokio::test]
    async fn a_deferred_done_yields_to_a_watch_started_after_it() {
        use s1_protocol::event::{StopReason, TurnTrigger};
        use s1_provider::{AgentRegistry, Env};

        use crate::agent::launcher::Launcher;
        use crate::forge::pull_requests::Repository;
        use crate::store::Store;

        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
        let engine = Engine::new(store.clone(), launcher, "deferred-done");
        let dir = tempfile::tempdir().unwrap();
        let project = store
            .create_project(dir.path().to_str().unwrap(), "Work", None, 1)
            .unwrap();
        let repo = Repository::new("github.com", "s1-test/demo").unwrap();
        let watch = |thread: &ThreadId, number: u32| {
            let identity = repo.identity(std::num::NonZeroU32::new(number).unwrap());
            engine
                .set_pull_request_watch(thread, identity, true, None, None)
                .unwrap();
        };
        let finished = |watch_after_request: bool| {
            let thread = store
                .create_thread(
                    crate::store::fixtures::new_thread(project.project_id.clone()),
                    2,
                )
                .unwrap()
                .thread_id;
            let run = TurnId::new();
            store
                .start_turn(&thread, &run, TurnTrigger::User, 3)
                .unwrap();
            watch(&thread, 1);
            let request = DoneRequest {
                run: run.clone(),
                at: 0,
                watching: watches(&store.thread(&thread).unwrap()),
            };
            if watch_after_request {
                watch(&thread, 2);
            }
            assert!(
                finish_when_idle(&engine, &thread, &request)
                    .unwrap()
                    .is_none()
            );
            store
                .end_turn(&run, StopReason::EndTurn, Default::default(), 4)
                .unwrap();
            assert!(
                finish_when_idle(&engine, &thread, &request)
                    .unwrap()
                    .is_some()
            );
            store.thread(&thread).unwrap()
        };
        let kept = finished(true);
        assert!(!kept.organization.is_done());
        assert!(kept.pull_requests.iter().all(|link| link.watch.is_some()));
        let done = finished(false);
        assert!(done.organization.is_done());
        assert!(done.pull_requests[0].watch.is_none());
        assert!(done.pull_requests[0].ended_watch.is_some());
    }

    #[test]
    fn iso_times_parse_to_milliseconds() {
        assert_eq!(
            parse_iso("2026-12-01T00:00:00.000Z"),
            Some(1_796_083_200_000)
        );
    }
}
