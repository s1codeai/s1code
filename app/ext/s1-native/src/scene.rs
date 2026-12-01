use std::time::Duration;

use nsh_core::prelude::*;
use s1_client_core::{FrameChange, Replay};
use s1_protocol::ids::RequestId;

use crate::publish::{post_scene, previous_threads, publish, publish_reset};
use crate::state::{Mode, Scene, Source, generation, replace, with_scene};
use crate::views::{ActionResult, FailureCode};

const APPROVAL_SCENE: &str = "approval";

enum Next {
    Stop,
    Hold,
    Wait(u64),
}

fn next_step(expected: u64) -> Next {
    if generation() != expected {
        return Next::Stop;
    }
    with_scene(|scene| {
        if scene.mode == Mode::Manual && scene.replay.next_resolution().is_some() {
            scene.held = true;
            return Next::Hold;
        }
        match scene.replay.next_t_ms() {
            Some(t) => Next::Wait(t),
            None => Next::Stop,
        }
    })
    .unwrap_or(Next::Stop)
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
        loop {
            let target = match next_step(expected) {
                Next::Stop => break,
                Next::Hold => {
                    post_scene();
                    break;
                }
                Next::Wait(t) => t,
            };
            let wait = Duration::from_millis(target.saturating_sub(base_ms));
            timer_until(origin + wait).await;
            if !matches!(next_step(expected), Next::Wait(t) if t <= target) {
                continue;
            }
            if let Some(change) = step_once(expected) {
                publish(&change);
                post_scene();
            }
        }
    });
}

pub fn start(name: &str, mode: Mode) -> ActionResult {
    if name != APPROVAL_SCENE {
        return ActionResult::failed(FailureCode::UnknownScene);
    }
    let Ok(mut replay) = Replay::approval() else {
        return ActionResult::failed(FailureCode::SceneUnreadable);
    };
    if mode == Mode::Final {
        replay.play_to_end();
    }
    let previous = previous_threads();
    let generation = replace(Source::Scene(Box::new(Scene {
        replay,
        name: name.to_owned(),
        mode,
        held: false,
    })));
    publish_reset(previous);
    if mode != Mode::Final {
        schedule(generation, 0);
    }
    ActionResult::ok()
}

pub fn resolve(request_id: &str, decision: &str) -> ActionResult {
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
    if decision == "deny" {
        return ActionResult::failed(FailureCode::SceneRecordsApproval);
    }
    let expected = crate::state::STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation += 1;
        s.generation
    });
    let change = with_scene(|scene| {
        scene.held = false;
        scene.replay.advance_through_resolution(&request)
    })
    .flatten();
    if let Some(change) = change {
        publish(&change);
        post_scene();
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
