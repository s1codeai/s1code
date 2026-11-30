use std::cell::RefCell;
use std::time::Duration;

use nsh_core::prelude::*;
use s1_client_core::{FrameChange, Replay};
use s1_protocol::ids::{ItemId, RequestId, ThreadId};

use crate::listeners::{Keyed, Listeners};
use crate::views::{
    self, ActionResult, ApprovalView, EnvironmentView, ItemUpdate, ItemView, ProjectView,
    SceneView, ThreadView, TurnView,
};

const LOCAL: &str = "local";
const APPROVAL_SCENE: &str = "approval";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Live,
    Manual,
    Final,
}

impl Mode {
    fn parse(value: &str) -> Self {
        match value {
            "manual" => Mode::Manual,
            "final" => Mode::Final,
            _ => Mode::Live,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Mode::Live => "live",
            Mode::Manual => "manual",
            Mode::Final => "final",
        }
    }
}

struct State {
    replay: Option<Replay>,
    scene: String,
    mode: Mode,
    generation: u64,
    held: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            replay: None,
            scene: String::new(),
            mode: Mode::Live,
            generation: 0,
            held: false,
        }
    }
}

type ThreadKey = (String, String);

#[derive(Default)]
struct Subscribers {
    environments: Listeners<Vec<EnvironmentView>>,
    projects: Keyed<String, Vec<ProjectView>>,
    threads: Keyed<String, Vec<ThreadView>>,
    approvals: Listeners<Vec<ApprovalView>>,
    items: Keyed<ThreadKey, Vec<String>>,
    turns: Keyed<ThreadKey, Vec<TurnView>>,
    item: Keyed<ThreadKey, ItemUpdate>,
    scene: Listeners<SceneView>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static SUBSCRIBERS: RefCell<Subscribers> = RefCell::new(Subscribers::default());
}

fn with_replay<T>(f: impl FnOnce(&Replay) -> T) -> Option<T> {
    STATE.with(|s| s.borrow().replay.as_ref().map(f))
}

fn local(env_id: &str) -> bool {
    env_id == LOCAL
}

fn environment_list() -> Vec<EnvironmentView> {
    vec![EnvironmentView {
        env_id: LOCAL.into(),
        kind: "local".into(),
        name: String::new(),
        connection: "online".into(),
        transport: "local".into(),
    }]
}

fn project_list(env_id: &str) -> Vec<ProjectView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_replay(|r| {
        r.env()
            .projects()
            .map(|p| views::project(env_id, p))
            .collect()
    })
    .unwrap_or_default()
}

fn thread_list(env_id: &str) -> Vec<ThreadView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_replay(|r| {
        let mut list: Vec<ThreadView> = r
            .env()
            .threads()
            .filter(|t| !t.archived)
            .map(|t| views::thread(env_id, t))
            .collect();
        list.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        list
    })
    .unwrap_or_default()
}

fn approval_list() -> Vec<ApprovalView> {
    with_replay(|r| {
        let mut list: Vec<ApprovalView> = r
            .env()
            .permissions()
            .map(|p| views::approval(LOCAL, p))
            .collect();
        list.sort_by(|a, b| a.created_at.total_cmp(&b.created_at));
        list
    })
    .unwrap_or_default()
}

fn item_ids(env_id: &str, thread_id: &str) -> Vec<String> {
    if !local(env_id) {
        return Vec::new();
    }
    with_replay(|r| {
        r.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.item_ids().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

fn turn_list(env_id: &str, thread_id: &str) -> Vec<TurnView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_replay(|r| {
        r.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.turns().iter().map(views::turn).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

fn item_view(env_id: &str, item_id: &str) -> Option<ItemView> {
    if !local(env_id) {
        return None;
    }
    with_replay(|r| {
        r.find_item(&ItemId::from_raw(item_id))
            .map(|(_, item)| views::item(item))
    })
    .flatten()
}

fn scene_view() -> SceneView {
    STATE.with(|s| {
        let s = s.borrow();
        let Some(r) = s.replay.as_ref() else {
            return SceneView::default();
        };
        SceneView {
            name: s.scene.clone(),
            mode: s.mode.as_str().into(),
            frame: r.cursor() as u32,
            frames: r.len() as u32,
            position_ms: r.position_ms() as f64,
            duration_ms: r.duration_ms() as f64,
            finished: r.is_finished(),
            held: s.held,
        }
    })
}

fn publish_all() {
    let environments = environment_list();
    let projects = project_list(LOCAL);
    let threads = thread_list(LOCAL);
    let approvals = approval_list();
    let scene = scene_view();
    let thread_keys: Vec<ThreadKey> = with_replay(|r| {
        r.thread_ids()
            .map(|t| (LOCAL.to_owned(), t.to_string()))
            .collect()
    })
    .unwrap_or_default();
    SUBSCRIBERS.with(|s| {
        let s = s.borrow();
        s.environments.post(&environments);
        s.projects.post(&LOCAL.to_owned(), &projects);
        s.threads.post(&LOCAL.to_owned(), &threads);
        s.approvals.post(&approvals);
        s.scene.post(&scene);
    });
    for key in thread_keys {
        let ids = item_ids(&key.0, &key.1);
        let turns = turn_list(&key.0, &key.1);
        SUBSCRIBERS.with(|s| {
            let s = s.borrow();
            s.items.post(&key, &ids);
            s.turns.post(&key, &turns);
        });
    }
}

fn publish_reset(previous: Vec<ThreadId>) {
    SUBSCRIBERS.with(|s| {
        let s = s.borrow();
        for thread in previous {
            let key = (LOCAL.to_owned(), thread.to_string());
            s.items.post(&key, &Vec::new());
            s.turns.post(&key, &Vec::new());
        }
    });
    publish_all();
}

fn publish(change: &FrameChange) {
    let env_key = LOCAL.to_owned();
    if change.env.projects {
        let projects = project_list(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().projects.post(&env_key, &projects));
    }
    if change.env.thread_list || !change.env.threads.is_empty() {
        let threads = thread_list(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().threads.post(&env_key, &threads));
    }
    let permissions =
        change.env.permissions || change.threads.iter().any(|(_, c)| c.permissions_changed);
    if permissions {
        let approvals = approval_list();
        SUBSCRIBERS.with(|s| s.borrow().approvals.post(&approvals));
    }
    for (thread_id, thread_change) in &change.threads {
        let key = (LOCAL.to_owned(), thread_id.to_string());
        if thread_change.list_changed {
            let ids = item_ids(LOCAL, thread_id.as_str());
            SUBSCRIBERS.with(|s| s.borrow().items.post(&key, &ids));
        }
        if thread_change.turns_changed {
            let turns = turn_list(LOCAL, thread_id.as_str());
            SUBSCRIBERS.with(|s| s.borrow().turns.post(&key, &turns));
        }
        for item_id in &thread_change.items {
            let item_key = (LOCAL.to_owned(), item_id.to_string());
            if !SUBSCRIBERS.with(|s| s.borrow().item.has(&item_key)) {
                continue;
            }
            let update = match change.delta(item_id) {
                Some(text) if !thread_change.list_changed => ItemUpdate {
                    kind: "append".into(),
                    item: None,
                    text: text.to_owned(),
                },
                _ => ItemUpdate {
                    kind: "full".into(),
                    item: item_view(LOCAL, item_id.as_str()),
                    text: String::new(),
                },
            };
            SUBSCRIBERS.with(|s| s.borrow().item.post(&item_key, &update));
        }
    }
    let scene = scene_view();
    SUBSCRIBERS.with(|s| s.borrow().scene.post(&scene));
}

enum Next {
    Stop,
    Hold,
    Wait(u64),
}

fn next_step(generation: u64) -> Next {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.generation != generation {
            return Next::Stop;
        }
        let manual = s.mode == Mode::Manual;
        let Some(replay) = s.replay.as_ref() else {
            return Next::Stop;
        };
        if manual && replay.next_resolution().is_some() {
            s.held = true;
            return Next::Hold;
        }
        match replay.next_t_ms() {
            Some(t) => Next::Wait(t),
            None => Next::Stop,
        }
    })
}

fn step_once(generation: u64) -> Option<FrameChange> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.generation != generation {
            return None;
        }
        s.replay.as_mut().and_then(Replay::step)
    })
}

fn schedule(generation: u64, base_ms: u64) {
    spawn(async move {
        let origin = nsh_core::time::now();
        loop {
            let target = match next_step(generation) {
                Next::Stop => break,
                Next::Hold => {
                    let scene = scene_view();
                    SUBSCRIBERS.with(|s| s.borrow().scene.post(&scene));
                    break;
                }
                Next::Wait(t) => t,
            };
            let wait = Duration::from_millis(target.saturating_sub(base_ms));
            timer_until(origin + wait).await;
            if !matches!(next_step(generation), Next::Wait(t) if t <= target) {
                continue;
            }
            if let Some(change) = step_once(generation) {
                publish(&change);
            }
        }
    });
}

fn start(name: &str, mode: Mode) -> ActionResult {
    if name != APPROVAL_SCENE {
        return ActionResult::failed("unknown_scene");
    }
    let replay = match Replay::approval() {
        Ok(replay) => replay,
        Err(_) => return ActionResult::failed("scene_unreadable"),
    };
    let previous: Vec<ThreadId> =
        with_replay(|r| r.thread_ids().cloned().collect()).unwrap_or_default();
    let generation = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation += 1;
        s.replay = Some(replay);
        s.scene = name.to_owned();
        s.mode = mode;
        s.held = false;
        s.generation
    });
    if mode == Mode::Final {
        STATE.with(|s| {
            if let Some(r) = s.borrow_mut().replay.as_mut() {
                r.play_to_end();
            }
        });
        publish_reset(previous);
        return ActionResult::ok();
    }
    publish_reset(previous);
    schedule(generation, 0);
    ActionResult::ok()
}

fn resolve(env_id: &str, request_id: &str, decision: &str) -> ActionResult {
    if !local(env_id) {
        return ActionResult::failed("unknown_environment");
    }
    let request = RequestId::from_raw(request_id);
    let pending =
        with_replay(|r| r.env().permissions().any(|p| p.request_id == request)).unwrap_or(false);
    if !pending {
        return ActionResult::failed("permission_not_pending");
    }
    if decision == "deny" {
        return ActionResult::failed("scene_records_approval");
    }
    let generation = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation += 1;
        s.held = false;
        s.generation
    });
    let change = STATE.with(|s| {
        s.borrow_mut()
            .replay
            .as_mut()
            .and_then(|r| r.advance_through_resolution(&request))
    });
    if let Some(change) = change {
        publish(&change);
    }
    let base = with_replay(|r| r.position_ms()).unwrap_or(0);
    schedule(generation, base);
    ActionResult::ok()
}

fn known_thread(env_id: &str, thread_id: &str) -> bool {
    local(env_id)
        && with_replay(|r| r.env().thread(&ThreadId::from_raw(thread_id)).is_some())
            .unwrap_or(false)
}

#[module]
pub struct Client;

#[module]
impl Client {
    pub fn environments() -> Vec<EnvironmentView> {
        environment_list()
    }

    pub fn on_environments(#[args(environments)] listener: Callback<Vec<EnvironmentView>>) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().environments.add(listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().environments.remove(id)))
    }

    pub fn projects(env_id: String) -> Vec<ProjectView> {
        project_list(&env_id)
    }

    pub fn on_projects(
        env_id: String,
        #[args(projects)] listener: Callback<Vec<ProjectView>>,
    ) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().projects.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().projects.remove(&env_id, id)))
    }

    pub fn threads(env_id: String) -> Vec<ThreadView> {
        thread_list(&env_id)
    }

    pub fn on_threads(
        env_id: String,
        #[args(threads)] listener: Callback<Vec<ThreadView>>,
    ) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().threads.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().threads.remove(&env_id, id)))
    }

    pub fn approvals() -> Vec<ApprovalView> {
        approval_list()
    }

    pub fn on_approvals(#[args(approvals)] listener: Callback<Vec<ApprovalView>>) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().approvals.add(listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().approvals.remove(id)))
    }

    pub fn thread_items(env_id: String, thread_id: String) -> Vec<String> {
        item_ids(&env_id, &thread_id)
    }

    pub fn on_thread_items(
        env_id: String,
        thread_id: String,
        #[args(ids)] listener: Callback<Vec<String>>,
    ) -> Stop {
        let key = (env_id, thread_id);
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().items.add(key.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().items.remove(&key, id)))
    }

    pub fn item(env_id: String, item_id: String) -> Option<ItemView> {
        item_view(&env_id, &item_id)
    }

    pub fn on_item(
        env_id: String,
        item_id: String,
        #[args(update)] listener: Callback<ItemUpdate>,
    ) -> Stop {
        let key = (env_id, item_id);
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().item.add(key.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().item.remove(&key, id)))
    }

    pub fn turns(env_id: String, thread_id: String) -> Vec<TurnView> {
        turn_list(&env_id, &thread_id)
    }

    pub fn on_turns(
        env_id: String,
        thread_id: String,
        #[args(turns)] listener: Callback<Vec<TurnView>>,
    ) -> Stop {
        let key = (env_id, thread_id);
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().turns.add(key.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().turns.remove(&key, id)))
    }

    pub fn scene() -> SceneView {
        scene_view()
    }

    pub fn on_scene(#[args(scene)] listener: Callback<SceneView>) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().scene.add(listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().scene.remove(id)))
    }

    pub fn start_scene(name: String, mode: String, _cx: &mut ModuleCx) -> ActionResult {
        start(&name, Mode::parse(&mode))
    }

    pub fn resolve_permission(
        env_id: String,
        request_id: String,
        decision: String,
        _cx: &mut ModuleCx,
    ) -> ActionResult {
        resolve(&env_id, &request_id, &decision)
    }

    pub fn send_message(env_id: String, thread_id: String, text: String) -> ActionResult {
        if !known_thread(&env_id, &thread_id) {
            return ActionResult::failed("unknown_thread");
        }
        if text.trim().is_empty() {
            return ActionResult::failed("empty_message");
        }
        ActionResult::failed("scene_read_only")
    }

    pub fn cancel_run(env_id: String, thread_id: String) -> ActionResult {
        if !known_thread(&env_id, &thread_id) {
            return ActionResult::failed("unknown_thread");
        }
        ActionResult::failed("scene_read_only")
    }

    pub fn update_thread(
        env_id: String,
        thread_id: String,
        permission_mode: String,
    ) -> ActionResult {
        if !known_thread(&env_id, &thread_id) {
            return ActionResult::failed("unknown_thread");
        }
        if s1_protocol::permission::PermissionMode::parse(&permission_mode).is_none() {
            return ActionResult::failed("unknown_permission_mode");
        }
        ActionResult::failed("scene_read_only")
    }
}
