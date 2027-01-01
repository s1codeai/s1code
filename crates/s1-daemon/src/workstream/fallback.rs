use s1_protocol::RpcError;
use s1_protocol::ids::{ClientMsgId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::{ItemBody, SystemCode};
use s1_protocol::model::{ThreadSummary, Timestamp, UsageLimits};
use s1_protocol::model_selection::ModelSelection;

use crate::engine::Engine;
use crate::store::{Fallback, NewMessage, Placement, QueuedTransition, StoreResult};

const FALLBACK_WAKE: &str = "fallback:";
const RETRY_AFTER_MS: i64 = 60 * 60 * 1_000;
const LIMIT_WORDS: &[&str] = &[
    "usage limit",
    "rate limit",
    "session limit",
    "weekly limit",
    "limit reached",
    "quota",
    "overloaded",
    "out of credits",
    "insufficient credit",
];

pub(crate) fn takes_over(id: &ClientMsgId) -> bool {
    id.as_str()
        .strip_prefix(WAKE_CLIENT_PREFIX)
        .is_some_and(|key| key.starts_with(FALLBACK_WAKE))
}

fn names_a_limit(text: &str) -> bool {
    let text = text.to_lowercase();
    LIMIT_WORDS.iter().any(|word| text.contains(word))
}

fn used_up(limits: &UsageLimits, now: Timestamp) -> Option<Timestamp> {
    limits
        .windows
        .iter()
        .filter(|window| window.used_percent >= 100)
        .filter_map(|window| window.resets_at)
        .filter(|at| *at > now)
        .max()
}

fn same(a: &ModelSelection, b: &ModelSelection) -> bool {
    a.agent_id == b.agent_id && a.model_id == b.model_id
}

fn out_until(engine: &Engine, thread: &ThreadSummary) -> StoreResult<Option<Timestamp>> {
    let now = engine.clock().now_ms();
    let Some(run) = engine.store().latest_run(&thread.thread_id, true)? else {
        return Ok(None);
    };
    let Some(ItemBody::System { code, params }) = engine
        .store()
        .latest_system_item(&thread.thread_id, &run.turn_id)?
        .map(|item| item.body)
    else {
        return Ok(None);
    };
    let agents = engine.agents();
    let resets = agents
        .iter()
        .find(|agent| agent.agent_id == thread.agent_id)
        .and_then(|agent| agent.limits.as_ref())
        .and_then(|limits| used_up(limits, now));
    let detail = params
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let out = match code {
        SystemCode::AgentAuthRequired
        | SystemCode::AgentNotInstalled
        | SystemCode::AgentNotFound
        | SystemCode::AgentDisabled => true,
        SystemCode::AgentError | SystemCode::AgentExited => {
            resets.is_some() || names_a_limit(detail)
        }
        SystemCode::Interrupted
        | SystemCode::RestartContinuation
        | SystemCode::CloudAgentNotStarted
        | SystemCode::SideChatContext
        | SystemCode::BranchNotRenamed
        | SystemCode::WorktreeSubmodulesFailed => false,
    };
    Ok(out.then(|| resets.unwrap_or(now + RETRY_AFTER_MS)))
}

fn change(
    engine: &Engine,
    thread: &ThreadSummary,
    selection: ModelSelection,
) -> Result<Box<QueuedTransition>, RpcError> {
    let mut transition = engine.prepare_selection(thread, selection)?;
    transition.automatic = true;
    Ok(transition)
}

pub(crate) fn take_over(
    engine: &Engine,
    project: &ThreadId,
    thread: &ThreadId,
) -> Result<bool, RpcError> {
    let Some(fallback) = engine
        .store()
        .thread(project)?
        .workstream
        .and_then(|stream| stream.fallback_model)
    else {
        return Ok(false);
    };
    let current = engine.store().thread(thread)?;
    let primary = ModelSelection::from(&current);
    if current.archived || current.cloud.is_some() || same(&primary, &fallback) {
        return Ok(false);
    }
    let Some(until) = out_until(engine, &current)? else {
        return Ok(false);
    };
    let transition = match change(engine, &current, fallback) {
        Ok(transition) => transition,
        Err(error) => {
            tracing::warn!(%thread, ?error, "the project's fallback model is unavailable");
            return Ok(false);
        }
    };
    engine.store().set_fallback(
        thread,
        Some(&Fallback {
            primary,
            until: Some(until),
        }),
    )?;
    engine.send_message(
        thread,
        &ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}{FALLBACK_WAKE}{until}")),
        NewMessage {
            transition: Some(transition),
            own_turn: true,
            placement: Placement::Front,
            ..NewMessage::text(
                "The model that was working on this ran out or cannot be reached. Continue its last request from where it stopped.",
            )
        },
    )?;
    Ok(true)
}

pub(crate) fn way_back(
    engine: &Engine,
    thread: &ThreadSummary,
) -> Result<Option<Box<QueuedTransition>>, RpcError> {
    let store = engine.store();
    let Some(kept) = store.fallback(&thread.thread_id)? else {
        return Ok(None);
    };
    let fallback = match store.workstream_root(&thread.thread_id)? {
        Some(project) => store
            .thread(&project)?
            .workstream
            .and_then(|stream| stream.fallback_model),
        None => None,
    };
    let current = ModelSelection::from(thread);
    if fallback.is_none_or(|fallback| !same(&current, &fallback)) {
        store.set_fallback(&thread.thread_id, None)?;
        return Ok(None);
    }
    if kept
        .until
        .is_some_and(|until| until > engine.clock().now_ms())
    {
        return Ok(None);
    }
    store.set_fallback(&thread.thread_id, None)?;
    match change(engine, thread, kept.primary) {
        Ok(transition) => Ok(Some(transition)),
        Err(error) => {
            tracing::warn!(thread = %thread.thread_id, ?error, "the first model is unavailable");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::model::{LimitWindow, LimitWindowKind};

    use super::*;

    #[test]
    fn a_full_window_says_when_the_model_is_back() {
        let window = |used, reset| LimitWindow::new(LimitWindowKind::Session, used, Some(reset));
        let limits = |windows| UsageLimits {
            windows,
            ..Default::default()
        };
        let now = 1_800_000_000_000;
        assert_eq!(
            used_up(&limits(vec![window(80.0, 1_800_000_600)]), now),
            None
        );
        assert_eq!(
            used_up(&limits(vec![window(100.0, 1_800_000_600)]), now),
            Some(1_800_000_600_000)
        );
        assert_eq!(
            used_up(&limits(vec![window(100.0, 1_700_000_000)]), now),
            None
        );
    }

    #[test]
    fn only_capacity_errors_name_a_limit() {
        for (text, limit) in [
            ("Claude usage limit reached. Resets at 5pm", true),
            ("API Error: 529 Overloaded", true),
            ("You exceeded your current quota", true),
            ("connection closed", false),
            ("Unlimited access is off", false),
        ] {
            assert_eq!(names_a_limit(text), limit, "{text}");
        }
    }
}
