use s1_client_core::FrameChange;
use s1_protocol::ids::{ItemId, ThreadId};

use crate::state::{LOCAL, SUBSCRIBERS, ThreadKey, local, with_scene, with_store};
use crate::views::{
    self, AgentView, ApprovalView, EnvironmentView, ItemUpdate, ItemView, ProjectView, SceneView,
    SettingsView, ThreadView, TurnView,
};

pub fn environment_list() -> Vec<EnvironmentView> {
    let (connection, error) = crate::state::connection();
    vec![EnvironmentView {
        env_id: LOCAL.into(),
        kind: "local".into(),
        name: String::new(),
        connection: connection.into(),
        transport: "local".into(),
        error,
    }]
}

pub fn project_list(env_id: &str) -> Vec<ProjectView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_store(|s| {
        s.env()
            .projects()
            .map(|p| views::project(env_id, p))
            .collect()
    })
    .unwrap_or_default()
}

pub fn thread_list(env_id: &str) -> Vec<ThreadView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_store(|s| {
        let mut list: Vec<ThreadView> = s
            .env()
            .threads()
            .map(|t| views::thread(env_id, t, s.status(t)))
            .collect();
        list.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        list
    })
    .unwrap_or_default()
}

pub fn agent_list(env_id: &str) -> Vec<AgentView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_store(|s| s.env().agents().iter().map(views::agent).collect()).unwrap_or_default()
}

pub fn settings_view(env_id: &str) -> SettingsView {
    if !local(env_id) {
        return SettingsView::default();
    }
    with_store(|s| views::settings(s.env().settings()))
        .unwrap_or_else(|| views::settings(&s1_protocol::settings::Settings::default()))
}

pub fn approval_list() -> Vec<ApprovalView> {
    with_store(|s| {
        let mut list: Vec<ApprovalView> = s
            .env()
            .permissions()
            .map(|p| views::approval(LOCAL, p))
            .collect();
        list.sort_by(|a, b| a.created_at.total_cmp(&b.created_at));
        list
    })
    .unwrap_or_default()
}

pub fn item_ids(env_id: &str, thread_id: &str) -> Vec<String> {
    if !local(env_id) {
        return Vec::new();
    }
    with_store(|s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.item_ids().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn turn_list(env_id: &str, thread_id: &str) -> Vec<TurnView> {
    if !local(env_id) {
        return Vec::new();
    }
    with_store(|s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.turns().iter().map(views::turn).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn item_view(env_id: &str, item_id: &str) -> Option<ItemView> {
    if !local(env_id) {
        return None;
    }
    with_store(|s| {
        s.find_item(&ItemId::from_raw(item_id))
            .map(|(_, item)| views::item(item))
    })
    .flatten()
}

pub fn scene_view() -> SceneView {
    with_scene(|scene| {
        let r = &scene.replay;
        SceneView {
            name: scene.name.clone(),
            mode: scene.mode.as_str().into(),
            frame: r.cursor() as u32,
            frames: r.len() as u32,
            position_ms: r.position_ms() as f64,
            duration_ms: r.duration_ms() as f64,
            finished: r.is_finished(),
            held: scene.held,
        }
    })
    .unwrap_or_default()
}

pub fn post_environments() {
    let environments = environment_list();
    SUBSCRIBERS.with(|s| s.borrow().environments.post(&environments));
}

pub fn post_scene() {
    let scene = scene_view();
    SUBSCRIBERS.with(|s| s.borrow().scene.post(&scene));
}

pub fn publish_all() {
    let env_key = LOCAL.to_owned();
    let projects = project_list(LOCAL);
    let threads = thread_list(LOCAL);
    let agents = agent_list(LOCAL);
    let settings = settings_view(LOCAL);
    let approvals = approval_list();
    post_environments();
    SUBSCRIBERS.with(|s| {
        let s = s.borrow();
        s.projects.post(&env_key, &projects);
        s.threads.post(&env_key, &threads);
        s.agents.post(&env_key, &agents);
        s.settings.post(&env_key, &settings);
        s.approvals.post(&approvals);
    });
    post_scene();
    let keys: Vec<ThreadKey> = with_store(|s| {
        s.thread_ids()
            .map(|t| (LOCAL.to_owned(), t.to_string()))
            .collect()
    })
    .unwrap_or_default();
    for key in keys {
        let ids = item_ids(&key.0, &key.1);
        let turns = turn_list(&key.0, &key.1);
        SUBSCRIBERS.with(|s| {
            let s = s.borrow();
            s.items.post(&key, &ids);
            s.turns.post(&key, &turns);
        });
    }
}

pub fn publish_reset(previous: Vec<ThreadId>) {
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

pub fn previous_threads() -> Vec<ThreadId> {
    with_store(|s| s.thread_ids().cloned().collect()).unwrap_or_default()
}

pub fn publish(change: &FrameChange) {
    let env_key = LOCAL.to_owned();
    if change.env.projects {
        let projects = project_list(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().projects.post(&env_key, &projects));
    }
    if change.env.thread_list || !change.env.threads.is_empty() {
        let threads = thread_list(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().threads.post(&env_key, &threads));
    }
    if change.env.agents {
        let agents = agent_list(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().agents.post(&env_key, &agents));
    }
    if change.env.settings {
        let settings = settings_view(LOCAL);
        SUBSCRIBERS.with(|s| s.borrow().settings.post(&env_key, &settings));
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
                Some(text) => ItemUpdate {
                    kind: "append".into(),
                    item: None,
                    text: text.to_owned(),
                },
                None => ItemUpdate {
                    kind: "full".into(),
                    item: item_view(LOCAL, item_id.as_str()),
                    text: String::new(),
                },
            };
            SUBSCRIBERS.with(|s| s.borrow().item.post(&item_key, &update));
        }
    }
}
