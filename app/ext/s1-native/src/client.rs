use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use s1_protocol::permission::PermissionMode;

#[cfg(not(target_arch = "wasm32"))]
use crate::live;
use crate::publish::{
    agent_list, approval_list, environment_list, item_ids, item_view, project_list, scene_view,
    settings_view, thread_list, turn_list,
};
use crate::scene;
use crate::state::{Mode, SUBSCRIBERS, is_scene, local};
use crate::views::{
    ActionResult, AgentView, ApprovalView, DaemonInfoView, EnvironmentView, FailureCode,
    ItemUpdate, ItemView, ProjectView, SceneView, SettingsView, ThreadView, TurnView,
};

fn offline_code() -> ActionResult {
    if is_scene() {
        ActionResult::failed(FailureCode::SceneReadOnly)
    } else {
        ActionResult::failed(FailureCode::Disconnected)
    }
}

fn check_thread(env_id: &str, thread_id: &str) -> Option<ActionResult> {
    if !local(env_id) {
        return Some(ActionResult::failed(FailureCode::UnknownEnvironment));
    }
    if is_scene() && !scene::known_thread(thread_id) {
        return Some(ActionResult::failed(FailureCode::UnknownThread));
    }
    None
}

#[module]
pub struct Client;

#[module]
impl Client {
    pub fn can_connect() -> bool {
        cfg!(not(target_arch = "wasm32"))
    }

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

    pub fn agents(env_id: String) -> Vec<AgentView> {
        agent_list(&env_id)
    }

    pub fn on_agents(env_id: String, #[args(agents)] listener: Callback<Vec<AgentView>>) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().agents.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().agents.remove(&env_id, id)))
    }

    pub fn settings(env_id: String) -> SettingsView {
        settings_view(&env_id)
    }

    pub fn on_settings(env_id: String, #[args(settings)] listener: Callback<SettingsView>) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().settings.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().settings.remove(&env_id, id)))
    }

    pub fn app_version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    pub async fn update_settings(env_id: String, patch: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::update_settings(session, patch).await;
        }
        let _ = patch;
        offline_code()
    }

    pub async fn refresh_agents(env_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::refresh_agents(session).await;
        }
        offline_code()
    }

    pub async fn daemon_info(env_id: String) -> Option<DaemonInfoView> {
        if !local(&env_id) {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::daemon_info(session).await;
        }
        None
    }

    pub async fn restart_daemon(env_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let Some(info) = live::daemon_info(session).await else {
                return ActionResult::failed(FailureCode::Disconnected);
            };
            let status = std::process::Command::new("kill")
                .arg("-TERM")
                .arg(info.pid.to_string())
                .status();
            return match status {
                Ok(s) if s.success() => ActionResult::ok(),
                _ => ActionResult::failed(FailureCode::RestartFailed),
            };
        }
        offline_code()
    }

    pub fn reveal_path(path: String) -> bool {
        #[cfg(target_os = "macos")]
        return std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn()
            .is_ok();
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            false
        }
    }

    pub fn open_path(path: String) -> bool {
        #[cfg(target_os = "macos")]
        return std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .is_ok();
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            false
        }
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
        let (first, id) = SUBSCRIBERS.with(|s| {
            let mut s = s.borrow_mut();
            let first = !s.items.has(&key);
            (first, s.items.add(key.clone(), listener))
        });
        #[cfg(not(target_arch = "wasm32"))]
        if first {
            live::watch(&key.1);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = first;
        Stop::new(move || {
            let last = SUBSCRIBERS.with(|s| {
                let mut s = s.borrow_mut();
                s.items.remove(&key, id);
                !s.items.has(&key)
            });
            #[cfg(not(target_arch = "wasm32"))]
            if last {
                live::unwatch(&key.1);
            }
            #[cfg(target_arch = "wasm32")]
            let _ = last;
        })
    }

    pub fn has_older(env_id: String, thread_id: String) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if local(&env_id) {
            return live::has_more(&thread_id);
        }
        let _ = (env_id, thread_id);
        false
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
        scene::start(&name, Mode::parse(&mode))
    }

    pub fn connect_local(_cx: &mut ModuleCx) -> ActionResult {
        #[cfg(not(target_arch = "wasm32"))]
        return live::start();
        #[cfg(target_arch = "wasm32")]
        ActionResult::failed(FailureCode::LiveUnavailable)
    }

    pub async fn pick_folder(title: String) -> Option<String> {
        match pick_paths(OpenDialog::folders().title(title)).await {
            Ok(Some(paths)) => paths.first().map(|p| p.display().to_string()),
            _ => None,
        }
    }

    pub async fn create_project(env_id: String, workspace_root: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        if workspace_root.trim().is_empty() {
            return ActionResult::failed(FailureCode::InvalidParams);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::create_project(session, workspace_root).await;
        }
        offline_code()
    }

    pub async fn create_thread(
        env_id: String,
        project_id: String,
        agent_id: String,
        permission_mode: String,
        model: String,
        effort: String,
        title: String,
    ) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::create_thread(
                session,
                live::NewThread {
                    project_id,
                    agent_id,
                    permission_mode,
                    model,
                    effort,
                    title,
                },
            )
            .await;
        }
        let _ = (project_id, agent_id, permission_mode, model, effort, title);
        offline_code()
    }

    pub async fn resolve_permission(
        env_id: String,
        request_id: String,
        decision: String,
    ) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        if is_scene() {
            return scene::resolve(&request_id, &decision);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::resolve(session, request_id, &decision).await;
        }
        offline_code()
    }

    pub async fn send_message(env_id: String, thread_id: String, text: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        if text.trim().is_empty() {
            return ActionResult::failed(FailureCode::EmptyMessage);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::send_message(session, thread_id, text).await;
        }
        offline_code()
    }

    pub async fn cancel_run(env_id: String, thread_id: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::cancel_run(session, thread_id).await;
        }
        offline_code()
    }

    pub async fn fresh_context(env_id: String, thread_id: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::fresh_context(session, thread_id).await;
        }
        offline_code()
    }

    pub async fn update_thread(
        env_id: String,
        thread_id: String,
        permission_mode: String,
    ) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        let Some(mode) = PermissionMode::parse(&permission_mode) else {
            return ActionResult::failed(FailureCode::UnknownPermissionMode);
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                permission_mode: Some(mode),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        let _ = mode;
        offline_code()
    }

    pub async fn update_thread_model(
        env_id: String,
        thread_id: String,
        model: String,
        effort: String,
    ) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                model_id: Some(model),
                effort: Some(effort),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        let _ = (model, effort);
        offline_code()
    }

    pub async fn set_archived(env_id: String, thread_id: String, archived: bool) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                archived: Some(archived),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        let _ = archived;
        offline_code()
    }

    pub async fn set_pinned(env_id: String, thread_id: String, pinned: bool) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                pinned: Some(pinned),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        let _ = pinned;
        offline_code()
    }

    pub async fn rename_thread(env_id: String, thread_id: String, title: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        let title = title.trim().to_owned();
        if title.is_empty() {
            return ActionResult::failed(FailureCode::InvalidParams);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                title: Some(title),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        let _ = title;
        offline_code()
    }

    pub async fn delete_thread(env_id: String, thread_id: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::delete_thread(session, thread_id).await;
        }
        offline_code()
    }

    pub async fn rename_project(env_id: String, project_id: String, name: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        if name.trim().is_empty() {
            return ActionResult::failed(FailureCode::InvalidParams);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::update_project(session, project_id, Some(name), None).await;
        }
        let _ = (project_id, name);
        offline_code()
    }

    pub async fn set_project_agent(
        env_id: String,
        project_id: String,
        agent_id: String,
    ) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::update_project(session, project_id, None, Some(agent_id)).await;
        }
        let _ = (project_id, agent_id);
        offline_code()
    }

    pub async fn remove_project(env_id: String, project_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::remove_project(session, project_id).await;
        }
        let _ = project_id;
        offline_code()
    }

    pub async fn archive_thread(env_id: String, thread_id: String) -> ActionResult {
        if let Some(rejected) = check_thread(&env_id, &thread_id) {
            return rejected;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            let patch = live::ThreadPatch {
                archived: Some(true),
                ..live::ThreadPatch::default()
            };
            return live::update_thread(session, thread_id, patch).await;
        }
        offline_code()
    }

    pub async fn load_older(env_id: String, thread_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = live::session() {
            return live::load_older(session, thread_id).await;
        }
        let _ = thread_id;
        ActionResult::ok()
    }
}
