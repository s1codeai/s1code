use crate::views::ModelSelectionView;
use s1_client_core::draft::Draft;
use std::{cell::RefCell, collections::BTreeMap};

use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use s1_protocol::context::MessageContext;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::settings::{ChatDefaults, SettingsUpdateParams};
use s1_protocol::workbench::{WorkspaceSearchKind, WorkspaceSearchRoot};

use crate::action::{self, Action, NewThread, ThreadPatch};
use crate::codes::{Decision, EditorKind, FollowUp, InteractionMode, PermissionMode};
use crate::failure::{ActionResult, FailureCode};
use crate::live;
use crate::publish::{
    agent_list, approval_list, environment_list, item_ids, item_view, project_list, settings_view,
    thread_list, turn_list,
};
use crate::session;
use crate::state::{SUBSCRIBERS, local};
use crate::views::{
    AgentView, AnswerView, ApprovalView, ContextReportView, DaemonInfoView, EditorsView,
    EnvironmentView, GitCommitsView, GitDiffOptions, GitDiffView, GitRefsView, GitSummaryView,
    ItemUpdate, ItemView, ProjectView, RollbackView, SettingsView, ThreadOptions, ThreadView,
    TurnView, UsageSummaryView, WorkspaceCatalogView, WorkspaceEntriesView, WorkspaceSearchView,
    WorktreeOptionsView,
};
use crate::workbench::{self, Fallible};

fn remote<V: Fallible>(env_id: &str) -> Option<V> {
    (!local(env_id)).then(|| workbench::failed(FailureCode::UnknownEnvironment))
}

pub fn replace_draft(thread_id: String, draft: Draft) {
    DRAFTS.with_borrow_mut(|drafts| {
        if draft.text().is_empty() {
            drafts.remove(&thread_id);
        } else {
            drafts.insert(thread_id, draft);
        }
    });
}

async fn run(env_id: &str, action: Result<Action, FailureCode>) -> ActionResult {
    if !local(env_id) {
        return ActionResult::failed(FailureCode::UnknownEnvironment);
    }
    let action = match action {
        Ok(action) => action,
        Err(code) => return ActionResult::failed(code),
    };
    match session::current() {
        Some(session) => action::perform(session, action).await,
        None => ActionResult::failed(FailureCode::Disconnected),
    }
}

thread_local! {
    static DRAFTS: RefCell<BTreeMap<String, Draft>> = const { RefCell::new(BTreeMap::new()) };
}

#[module]
pub struct Client;

#[module]
impl Client {
    pub fn plain_context_text(text: String) -> String {
        s1_protocol::context::plain_context_text(&text).into_owned()
    }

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

    pub fn picker_selection(
        agent_id: String,
        model_id: Option<String>,
        current: Option<ModelSelectionView>,
    ) -> ModelSelectionView {
        let current = current.map(s1_protocol::model_selection::ModelSelection::from);
        crate::state::with_store(|store| {
            let env = store.env();
            let agent = env
                .agents()
                .iter()
                .find(|agent| agent.agent_id == agent_id)?;
            Some(
                s1_client_core::model_picker::picker_selection(
                    env.settings(),
                    agent,
                    model_id.as_deref(),
                    current.as_ref(),
                )
                .into(),
            )
        })
        .flatten()
        .or_else(|| {
            current
                .filter(|choice| {
                    choice.agent_id == agent_id
                        && model_id.as_ref().is_none_or(|id| *id == choice.model_id)
                })
                .map(Into::into)
        })
        .unwrap_or_else(|| ModelSelectionView {
            agent_id,
            model_id: model_id.unwrap_or_default(),
            ..ModelSelectionView::default()
        })
    }

    pub fn new_thread_selection(
        project_agent: Option<String>,
        forced_agent: Option<String>,
        carried: Option<ModelSelectionView>,
    ) -> Option<ModelSelectionView> {
        let carried = carried.map(Into::into);
        crate::state::with_store(|store| {
            let env = store.env();
            s1_client_core::model_picker::new_thread_selection(
                env.settings(),
                env.agents(),
                project_agent.as_deref(),
                forced_agent.as_deref(),
                carried.as_ref(),
            )
            .map(Into::into)
        })
        .flatten()
    }

    pub async fn remember_model(
        env_id: String,
        selection: ModelSelectionView,
        options_only: bool,
    ) -> ActionResult {
        let params = SettingsUpdateParams {
            remember_model: Some(s1_protocol::model_selection::ModelMemoryUpdate {
                selection: selection.into(),
                options_only,
            }),
            ..SettingsUpdateParams::default()
        };
        run(&env_id, Ok(Action::UpdateSettings(Box::new(params)))).await
    }

    pub fn app_version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    pub async fn update_settings(env_id: String, patch: String) -> ActionResult {
        let params = serde_json::from_str(&patch).map_err(|_| FailureCode::InvalidParams);
        run(&env_id, params.map(Box::new).map(Action::UpdateSettings)).await
    }

    pub async fn update_chat_defaults(
        env_id: String,
        agent_id: String,
        permission_mode: PermissionMode,
        follow_up: FollowUp,
    ) -> ActionResult {
        let defaults = ChatDefaults {
            agent_id: Some(agent_id).filter(|id| !id.trim().is_empty()),
            permission_mode: Some(permission_mode.into()),
            follow_up: Some(follow_up.into())
                .filter(|mode| *mode != s1_protocol::settings::FollowUp::default()),
        };
        let params = SettingsUpdateParams {
            defaults: Some(defaults),
            ..SettingsUpdateParams::default()
        };
        run(&env_id, Ok(Action::UpdateSettings(Box::new(params)))).await
    }

    pub async fn acp_registry_search(query: String) -> crate::acp_registry::RegistryCatalogView {
        crate::acp_registry::search(&query).await
    }

    pub async fn acp_registry_prepare(
        agent_id: String,
        version: String,
        distribution: crate::acp_registry::RegistryDistribution,
        install: bool,
    ) -> Option<crate::acp_registry::RegistryFailure> {
        crate::acp_registry::prepare(agent_id, version, distribution, install).await
    }

    pub async fn refresh_agents(env_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RefreshAgents)).await
    }

    pub async fn refresh_provider(env_id: String, instance_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RefreshProvider(instance_id))).await
    }

    pub async fn provider_login(env_id: String, instance_id: String) -> crate::views::TerminalView {
        if !local(&env_id) {
            return crate::terminal::failed_view(FailureCode::Disconnected);
        }
        crate::terminal::provider_login(instance_id).await
    }

    pub async fn daemon_info(env_id: String) -> Option<DaemonInfoView> {
        match session::current() {
            Some(session) if local(&env_id) => action::daemon_info(session).await,
            _ => None,
        }
    }

    pub async fn restart_daemon(env_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RestartDaemon)).await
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
        if first {
            live::watch(&key.1);
        }
        Stop::new(move || {
            let last = SUBSCRIBERS.with(|s| {
                let mut s = s.borrow_mut();
                s.items.remove(&key, id);
                !s.items.has(&key)
            });
            if last {
                live::unwatch(&key.1);
            }
        })
    }

    pub fn has_older(env_id: String, thread_id: String) -> bool {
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

    pub fn web_opened(namespace: String, #[args(frame)] send: Callback<String>) {
        #[cfg(target_arch = "wasm32")]
        live::opened(namespace, send);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (namespace, send);
    }

    pub fn web_received(frame: String) {
        #[cfg(target_arch = "wasm32")]
        live::receive(&frame);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = frame;
    }

    pub fn web_closed() {
        #[cfg(target_arch = "wasm32")]
        live::closed();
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
        let action = Some(workspace_root)
            .filter(|root| !root.trim().is_empty())
            .map(|workspace_root| Action::CreateProject { workspace_root })
            .ok_or(FailureCode::InvalidParams);
        run(&env_id, action).await
    }

    pub async fn ensure_scratch_project(env_id: String) -> ActionResult {
        run(&env_id, Ok(Action::EnsureScratchProject)).await
    }

    pub async fn create_thread(
        env_id: String,
        project_id: String,
        agent_id: String,
        permission_mode: PermissionMode,
        model: String,
        effort: String,
        title: String,
    ) -> ActionResult {
        Self::create_thread_with_options(
            env_id,
            project_id,
            agent_id,
            ThreadOptions {
                initial_message: None,
                workspace: None,
                permission_mode,
                interaction_mode: InteractionMode::Default,
                model,
                effort,
                service_tier: None,
                title,
            },
        )
        .await
    }

    pub async fn create_thread_with_options(
        env_id: String,
        project_id: String,
        agent_id: String,
        options: ThreadOptions,
    ) -> ActionResult {
        let ThreadOptions {
            initial_message,
            workspace,
            permission_mode,
            interaction_mode,
            model,
            effort,
            service_tier,
            title,
        } = options;
        let action = Action::CreateThread(NewThread {
            initial_message,
            workspace_strategy: workspace.map(Into::into),
            interaction_mode: interaction_mode.into(),
            project_id,
            agent_id,
            permission_mode: permission_mode.into(),
            model,
            effort,
            service_tier,
            title,
        });
        run(&env_id, Ok(action)).await
    }

    pub async fn resolve_permission(
        env_id: String,
        request_id: String,
        decision: Decision,
    ) -> ActionResult {
        let decision = decision.into();
        let action = Action::Resolve {
            request_id,
            decision,
        };
        run(&env_id, Ok(action)).await
    }

    pub async fn answer_question(
        env_id: String,
        thread_id: String,
        request_id: String,
        answers: Vec<AnswerView>,
    ) -> ActionResult {
        run(
            &env_id,
            Ok(Action::Answer {
                thread_id,
                request_id,
                answers,
            }),
        )
        .await
    }

    pub fn drafts_restore(saved: String) {
        DRAFTS.with_borrow_mut(|drafts| *drafts = serde_json::from_str(&saved).unwrap_or_default());
    }

    pub fn drafts_snapshot() -> String {
        DRAFTS.with_borrow(|drafts| serde_json::to_string(drafts).unwrap_or_default())
    }

    pub fn draft_text(thread_id: String) -> String {
        DRAFTS.with_borrow(|drafts| {
            drafts
                .get(&thread_id)
                .map(Draft::text)
                .unwrap_or_default()
                .to_owned()
        })
    }

    pub fn draft_set_text(thread_id: String, text: String) {
        DRAFTS.with_borrow_mut(|drafts| {
            if text.is_empty() {
                drafts.remove(&thread_id);
            } else {
                drafts.entry(thread_id).or_default().set_text(text);
            }
        });
    }

    pub fn draft_add_context(thread_id: String, json: String) -> Option<String> {
        let record = serde_json::from_str(&json).ok()?;
        DRAFTS.with_borrow_mut(|drafts| drafts.entry(thread_id).or_default().add_context(record))
    }

    pub fn draft_reference_offsets(thread_id: String, text: String) -> Vec<u32> {
        DRAFTS.with_borrow(|drafts| {
            drafts
                .get(&thread_id)
                .map_or_else(Vec::new, |draft| draft.reference_offsets(&text))
        })
    }

    pub fn draft_context(thread_id: String, text: String) -> Option<String> {
        let context = DRAFTS.with_borrow(|drafts| drafts.get(&thread_id)?.context_for(&text))?;
        serde_json::to_string(&context).ok()
    }

    pub async fn send_message(
        env_id: String,
        thread_id: String,
        text: String,
        fresh_context: bool,
        draft_context: Option<String>,
    ) -> ActionResult {
        let action = if text.trim().is_empty() {
            Err(FailureCode::EmptyMessage)
        } else {
            let context = match draft_context {
                Some(json) => match serde_json::from_str::<MessageContext>(&json) {
                    Ok(context) => Some(context),
                    Err(_) => return ActionResult::failed(FailureCode::InvalidParams),
                },
                None => None,
            };
            Ok(Action::SendMessage {
                thread_id,
                text,
                fresh_context,
                initial: false,
                context,
            })
        };
        run(&env_id, action).await
    }

    pub async fn send_initial_message(
        env_id: String,
        thread_id: String,
        text: String,
    ) -> ActionResult {
        if text.trim().is_empty() {
            return ActionResult::failed(FailureCode::EmptyMessage);
        }
        run(
            &env_id,
            Ok(Action::SendMessage {
                thread_id,
                text,
                fresh_context: false,
                initial: true,
                context: None,
            }),
        )
        .await
    }

    pub async fn cancel_run(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::CancelRun { thread_id })).await
    }

    pub async fn update_thread(
        env_id: String,
        thread_id: String,
        permission_mode: PermissionMode,
    ) -> ActionResult {
        let patch = ThreadPatch {
            permission_mode: Some(permission_mode.into()),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn set_interaction_mode(
        env_id: String,
        thread_id: String,
        mode: InteractionMode,
    ) -> ActionResult {
        let patch = ThreadPatch {
            interaction_mode: Some(mode.into()),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn switch_agent(
        env_id: String,
        thread_id: String,
        permission_mode: PermissionMode,
        mode: InteractionMode,
        selection: ModelSelectionView,
    ) -> ActionResult {
        let patch = ThreadPatch {
            agent_id: Some(selection.agent_id),
            permission_mode: Some(permission_mode.into()),
            interaction_mode: Some(mode.into()),
            model_id: Some(selection.model_id),
            effort: Some(selection.effort),
            service_tier: Some(selection.service_tier),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn update_thread_model(
        env_id: String,
        thread_id: String,
        selection: ModelSelectionView,
    ) -> ActionResult {
        let patch = ThreadPatch {
            model_id: Some(selection.model_id),
            effort: Some(selection.effort),
            service_tier: Some(selection.service_tier),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn set_archived(env_id: String, thread_id: String, archived: bool) -> ActionResult {
        let patch = ThreadPatch {
            archived: Some(archived),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn set_pinned(env_id: String, thread_id: String, pinned: bool) -> ActionResult {
        let patch = ThreadPatch {
            pinned: Some(pinned),
            ..ThreadPatch::default()
        };
        run(&env_id, Ok(Action::UpdateThread { thread_id, patch })).await
    }

    pub async fn rename_thread(env_id: String, thread_id: String, title: String) -> ActionResult {
        let title = title.trim().to_owned();
        let action = if title.is_empty() {
            Err(FailureCode::InvalidParams)
        } else {
            let patch = ThreadPatch {
                title: Some(title),
                ..ThreadPatch::default()
            };
            Ok(Action::UpdateThread { thread_id, patch })
        };
        run(&env_id, action).await
    }

    pub async fn delete_thread(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::DeleteThread { thread_id })).await
    }

    pub async fn rename_project(env_id: String, project_id: String, name: String) -> ActionResult {
        let action = if name.trim().is_empty() {
            Err(FailureCode::InvalidParams)
        } else {
            Ok(Action::UpdateProject {
                project_id,
                name: Some(name),
                default_agent_id: None,
            })
        };
        run(&env_id, action).await
    }

    pub async fn set_project_agent(
        env_id: String,
        project_id: String,
        agent_id: String,
    ) -> ActionResult {
        let action = Action::UpdateProject {
            project_id,
            name: None,
            default_agent_id: Some(agent_id),
        };
        run(&env_id, Ok(action)).await
    }

    pub async fn remove_project(env_id: String, project_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RemoveProject { project_id })).await
    }

    pub async fn load_older(env_id: String, thread_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        if let Some(session) = live::session() {
            return live::load_older(session, thread_id).await;
        }
        let _ = thread_id;
        ActionResult::ok()
    }

    pub async fn move_to_worktree(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::MoveToWorktree { thread_id })).await
    }

    pub async fn cancel_setup(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::CancelSetup(thread_id))).await
    }

    pub async fn retry_setup(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RetrySetup(thread_id))).await
    }

    pub async fn use_local_checkout(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::UseLocal(thread_id))).await
    }

    pub async fn restore_worktree(env_id: String, thread_id: String) -> ActionResult {
        run(&env_id, Ok(Action::RestoreWorktree { thread_id })).await
    }

    pub async fn fork_thread(
        env_id: String,
        parent_thread_id: String,
        title: Option<String>,
    ) -> ActionResult {
        let action = Action::ForkThread {
            parent_thread_id,
            title,
        };
        run(&env_id, Ok(action)).await
    }

    pub async fn usage_summary(
        env_id: String,
        since: f64,
        history_since: Option<f64>,
        bucket_starts: Vec<f64>,
        history_starts: Vec<f64>,
    ) -> UsageSummaryView {
        match remote(&env_id) {
            Some(view) => view,
            None => {
                workbench::usage_summary(since, history_since, bucket_starts, history_starts).await
            }
        }
    }

    pub async fn thread_context(env_id: String, thread_id: String) -> ContextReportView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::context(thread_id).await,
        }
    }

    pub async fn refresh_git_status(env_id: String, thread_id: String) {
        if local(&env_id) {
            workbench::refresh_git_status(thread_id).await;
        }
    }

    pub async fn project_worktree_options(
        env_id: String,
        project_id: String,
    ) -> Option<WorktreeOptionsView> {
        if !local(&env_id) {
            return None;
        }
        workbench::project_worktree_options(project_id).await
    }

    pub fn on_worktree_disk_pressure(
        env_id: String,
        #[args(pressure)] listener: Callback<Option<crate::worktree::WorktreeDiskPressureView>>,
    ) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().disk_pressure.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().disk_pressure.remove(&env_id, id)))
    }

    pub fn on_worktree_cleanup(
        env_id: String,
        #[args(report)] listener: Callback<Option<crate::worktree::WorktreeCleanupReportView>>,
    ) -> Stop {
        let id = SUBSCRIBERS.with(|s| s.borrow_mut().worktrees.add(env_id.clone(), listener));
        Stop::new(move || SUBSCRIBERS.with(|s| s.borrow_mut().worktrees.remove(&env_id, id)))
    }

    pub async fn managed_worktrees(
        env_id: String,
        refresh_sizes: bool,
    ) -> Option<crate::worktree::WorktreeListView> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::list(refresh_sizes).await
    }

    pub async fn remove_worktree(
        env_id: String,
        path: String,
    ) -> Option<crate::worktree::WorktreeRemovalView> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::remove(path).await
    }

    pub async fn preview_bulk_worktrees(
        env_id: String,
        project_id: String,
    ) -> Option<Vec<crate::worktree::WorktreeBulkEntryView>> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::bulk_preview(project_id).await
    }

    pub async fn remove_bulk_worktrees(
        env_id: String,
        project_id: String,
        entries: Vec<crate::worktree::WorktreeBulkEntryView>,
    ) -> Option<Vec<crate::worktree::WorktreeRemovalView>> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::bulk_remove(project_id, entries).await
    }

    pub async fn clear_worktree_caches(
        env_id: String,
        path: Option<String>,
        project_id: Option<String>,
    ) -> Option<crate::worktree::WorktreeCacheReportView> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::clear_caches(path, project_id).await
    }

    pub async fn run_worktree_cleanup(
        env_id: String,
    ) -> Option<crate::worktree::WorktreeCleanupReportView> {
        if !local(&env_id) {
            return None;
        }
        crate::worktree::cleanup().await
    }

    pub async fn update_worktree_cleanup(
        env_id: String,
        rules: crate::worktree::WorktreeCleanupRulesView,
    ) -> ActionResult {
        run(
            &env_id,
            Ok(Action::UpdateSettings(Box::new(SettingsUpdateParams {
                worktree_cleanup: Some(rules.into()),
                ..SettingsUpdateParams::default()
            }))),
        )
        .await
    }

    pub async fn git_action_info(
        env_id: String,
        thread_id: String,
    ) -> Option<crate::views::GitActionInfoView> {
        if !local(&env_id) {
            return None;
        }
        workbench::git_action_info(thread_id).await
    }

    pub async fn git_commit(
        env_id: String,
        thread_id: String,
        options: crate::views::GitCommitOptions,
    ) -> crate::views::GitActionView {
        if !local(&env_id) {
            return crate::views::GitActionView {
                code: Some(FailureCode::UnknownEnvironment),
                ..Default::default()
            };
        }
        workbench::git_commit(thread_id, options).await
    }

    pub async fn git_commit_message(
        env_id: String,
        thread_id: String,
        file_paths: Vec<String>,
    ) -> crate::views::GitActionView {
        if !local(&env_id) {
            return crate::views::GitActionView {
                code: Some(FailureCode::UnknownEnvironment),
                ..Default::default()
            };
        }
        workbench::git_commit_message(thread_id, file_paths).await
    }

    pub async fn git_pull(env_id: String, thread_id: String) -> crate::views::GitActionView {
        if !local(&env_id) {
            return crate::views::GitActionView {
                code: Some(FailureCode::UnknownEnvironment),
                ..Default::default()
            };
        }
        workbench::git_pull(thread_id).await
    }

    pub async fn git_push(
        env_id: String,
        thread_id: String,
        expected_branch: Option<String>,
        confirm_default: bool,
        confirm_destination: Option<String>,
    ) -> crate::views::GitActionView {
        if !local(&env_id) {
            return crate::views::GitActionView {
                code: Some(FailureCode::UnknownEnvironment),
                ..Default::default()
            };
        }
        workbench::git_push(
            thread_id,
            expected_branch,
            confirm_default,
            confirm_destination,
        )
        .await
    }

    pub async fn git_summary(env_id: String, thread_id: String) -> GitSummaryView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::summary(thread_id).await,
        }
    }

    pub async fn git_diff(
        env_id: String,
        thread_id: String,
        options: GitDiffOptions,
    ) -> GitDiffView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::diff(thread_id, options).await,
        }
    }

    pub async fn rollback_checkpoint(
        env_id: String,
        thread_id: String,
        turn_id: String,
        restore_files: bool,
    ) -> RollbackView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::rollback(thread_id, turn_id, restore_files).await,
        }
    }

    pub async fn git_refs(env_id: String, thread_id: String) -> GitRefsView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::refs(thread_id).await,
        }
    }

    pub async fn git_commits(
        env_id: String,
        thread_id: String,
        base: Option<String>,
    ) -> GitCommitsView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::commits(thread_id, base).await,
        }
    }

    pub async fn workspace_entries(
        env_id: String,
        thread_id: String,
        dir: String,
    ) -> WorkspaceEntriesView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::entries(thread_id, dir).await,
        }
    }

    pub async fn workspace_search(
        env_id: String,
        thread_id: String,
        query: String,
        limit: u32,
    ) -> WorkspaceSearchView {
        match remote(&env_id) {
            Some(view) => view,
            None => {
                workbench::search(
                    WorkspaceSearchRoot::ThreadId(ThreadId::from_raw(thread_id)),
                    query,
                    limit,
                    WorkspaceSearchKind::Paths,
                )
                .await
            }
        }
    }

    pub async fn composer_search(
        env_id: String,
        project_id: String,
        thread_id: Option<String>,
        query: String,
    ) -> WorkspaceSearchView {
        let root = match thread_id {
            Some(id) => WorkspaceSearchRoot::ThreadId(ThreadId::from_raw(id)),
            None => WorkspaceSearchRoot::ProjectId(ProjectId::from_raw(project_id)),
        };
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::search(root, query, 8, WorkspaceSearchKind::Files).await,
        }
    }

    pub async fn workspace_catalog(
        env_id: String,
        agent_id: String,
        project_id: String,
        thread_id: Option<String>,
    ) -> WorkspaceCatalogView {
        let root = match thread_id {
            Some(id) => WorkspaceSearchRoot::ThreadId(ThreadId::from_raw(id)),
            None => WorkspaceSearchRoot::ProjectId(ProjectId::from_raw(project_id)),
        };
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::workspace_catalog(agent_id, root).await,
        }
    }

    pub async fn editor_list(env_id: String) -> EditorsView {
        match remote(&env_id) {
            Some(view) => view,
            None => workbench::editors().await,
        }
    }

    pub async fn editor_open(
        env_id: String,
        thread_id: String,
        editor: EditorKind,
        path: Option<String>,
        line: Option<u32>,
    ) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        workbench::open_editor(thread_id, editor, path, line).await
    }

    pub async fn workspace_file_read(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> crate::views::FileTextView {
        if !local(&env_id) {
            return crate::views::FileTextView {
                path,
                error: Some(FailureCode::UnknownEnvironment),
                ..crate::views::FileTextView::default()
            };
        }
        crate::workspace::read(thread_id, path).await
    }

    pub async fn workspace_image_read(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> Option<String> {
        if !local(&env_id) {
            return None;
        }
        crate::workspace::read_image(thread_id, path).await
    }

    pub async fn tool_output_image_read(
        env_id: String,
        thread_id: String,
        item_id: String,
        index: u32,
    ) -> Option<String> {
        if !local(&env_id) {
            return None;
        }
        crate::workspace::read_tool_image(thread_id, item_id, index).await
    }

    pub async fn terminal_open(
        env_id: String,
        thread_id: String,
        cols: f64,
        rows: f64,
    ) -> crate::views::TerminalView {
        if !local(&env_id) {
            return crate::views::TerminalView {
                error: Some(FailureCode::UnknownEnvironment),
                ..crate::views::TerminalView::default()
            };
        }
        crate::terminal::open(thread_id, cols, rows).await
    }

    pub async fn terminal_list(
        env_id: String,
        thread_id: String,
    ) -> crate::views::TerminalListView {
        if !local(&env_id) {
            return crate::views::TerminalListView {
                error: Some(FailureCode::UnknownEnvironment),
                ..crate::views::TerminalListView::default()
            };
        }
        crate::terminal::list(thread_id).await
    }

    pub async fn terminal_write(env_id: String, terminal_id: String, data: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        crate::terminal::write(terminal_id, data).await
    }

    pub async fn terminal_resize(
        env_id: String,
        terminal_id: String,
        cols: f64,
        rows: f64,
    ) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        crate::terminal::resize(terminal_id, cols, rows).await
    }

    pub async fn terminal_close(env_id: String, terminal_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        crate::terminal::close(terminal_id).await
    }

    pub fn on_terminal(
        env_id: String,
        terminal_id: String,
        #[args(chunk)] listener: Callback<crate::views::TerminalChunk>,
    ) -> Stop {
        if !local(&env_id) {
            return Stop::new(|| {});
        }
        let id = crate::terminal::subscribe(terminal_id.clone(), listener);
        Stop::new(move || crate::terminal::unsubscribe(&terminal_id, id))
    }

    pub async fn terminal_attach(env_id: String, terminal_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        crate::terminal::attach(terminal_id).await
    }

    pub async fn terminal_detach(env_id: String, terminal_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        crate::terminal::detach(terminal_id).await
    }
}
