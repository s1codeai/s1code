use std::time::Duration;

use nsh_core::prelude::*;
use s1_client_core::{FrameChange, Replay};
use s1_protocol::ids::RequestId;
use s1_protocol::permission::Decision;

use crate::codes::SceneMode;
use crate::failure::{ActionResult, FailureCode};
use crate::publish::{previous_threads, publish, publish_reset};
use crate::state::{Scene, Source, generation, replace, with_scene};

const APPROVAL_SCENE: &str = "approval";

fn next_step(expected: u64) -> Option<u64> {
    if generation() != expected {
        return None;
    }
    with_scene(|scene| {
        if scene.mode == SceneMode::Manual && scene.replay.next_resolution().is_some() {
            return None;
        }
        scene.replay.next_t_ms()
    })
    .flatten()
}

fn step_once(expected: u64) -> Option<FrameChange> {
    if generation() != expected {
        return None;
    }
    with_scene(|scene| scene.replay.step()).flatten()
}

fn schedule(expected: u64, base_ms: u64) {
    spawn(async move {
        let origin = nsh_core::time::now();
        while let Some(target) = next_step(expected) {
            let wait = Duration::from_millis(target.saturating_sub(base_ms));
            timer_until(origin + wait).await;
            if !next_step(expected).is_some_and(|t| t <= target) {
                continue;
            }
            if let Some(change) = step_once(expected) {
                publish(&change);
            }
        }
    });
}

pub fn start(name: &str, mode: SceneMode) -> ActionResult {
    if name != APPROVAL_SCENE {
        return ActionResult::failed(FailureCode::UnknownScene);
    }
    let Ok(mut replay) = Replay::approval() else {
        return ActionResult::failed(FailureCode::SceneUnreadable);
    };
    if mode == SceneMode::Final {
        replay.play_to_end();
    }
    let previous = previous_threads();
    let generation = replace(Source::Scene(Box::new(Scene { replay, mode })));
    publish_reset(previous);
    if mode != SceneMode::Final {
        schedule(generation, 0);
    }
    ActionResult::ok()
}

pub fn resolve(request_id: &str, decision: Decision) -> ActionResult {
    let request = RequestId::from_raw(request_id);
    let pending = with_scene(|scene| {
        scene
            .replay
            .env()
            .permissions()
            .any(|p| p.request_id == request)
    })
    .unwrap_or(false);
    if !pending {
        return ActionResult::failed(FailureCode::PermissionNotPending);
    }
    if decision == Decision::Deny {
        return ActionResult::failed(FailureCode::SceneRecordsApproval);
    }
    let expected = crate::state::STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation += 1;
        s.generation
    });
    let change = with_scene(|scene| scene.replay.advance_through_resolution(&request)).flatten();
    if let Some(change) = change {
        publish(&change);
    }
    let base = with_scene(|scene| scene.replay.position_ms()).unwrap_or(0);
    schedule(expected, base);
    ActionResult::ok()
}

pub fn known_thread(thread_id: &str) -> bool {
    with_scene(|scene| {
        scene
            .replay
            .env()
            .thread(&s1_protocol::ids::ThreadId::from_raw(thread_id))
            .is_some()
    })
    .unwrap_or(false)
}
