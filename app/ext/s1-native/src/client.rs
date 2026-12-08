use std::num::NonZeroU32;

use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use s1_protocol::ids::{ProjectId, RequestId, ThreadId};
use s1_protocol::ops::{
    AgentRefresh, Empty, PermissionResolve, PermissionResolveParams, ProjectCloneCancel,
    ProjectCloneRetry, ProjectCloneStart, ProjectEnsureScratch, ProjectRemove, ProjectUpdate,
    ProjectUpdateParams, ProviderRefresh, ProviderRefreshParams, QuestionAnswer,
    QuestionAnswerParams, RunCancel, SettingsUpdate, ThreadLinkPullRequest, ThreadMoveToWorktree,
    ThreadUnlinkPullRequest, ThreadUpdate, ThreadUpdateParams, WorktreeRestore,
    WorktreeSetupCancel, WorktreeSetupLocal, WorktreeSetupRetry,
};
use s1_protocol::project_clone::{ProjectCloneActionParams, ProjectCloneStartParams};
use s1_protocol::pull_request::{
    ThreadLinkPullRequestParams, ThreadPullRequestKey, ThreadUnlinkPullRequestParams,
};
use s1_protocol::settings::{ChatDefaults, SettingsUpdateParams};
use s1_protocol::workbench::{WorkspaceSearchKind, WorkspaceSearchRoot};
use s1_protocol::worktree::ThreadMoveToWorktreeParams;

use crate::acp_registry::{self, RegistryCatalogView};
use crate::actions::{self, thread_patch};
use crate::branches::{self, BranchActionView, BranchPickerView};
use crate::bridge::ActionResult;
use crate::codes::ForgeListKind;
use crate::codes::{
    Decision, EditorKind, FailureCode, FollowUp, InteractionMode, PermissionMode,
    RegistryDistribution, RegistryFailure,
};
use crate::codes::{PullRequestMergeMethod, PullRequestPanelTab};
use crate::forge_list::{self, ForgeListOptions, ForgeListView, ForgeTargetView, ForgeThreadView};
use crate::git_history::{self, GitHistoryView, HistoryLanesView};
use crate::issues::{self, IssueActionResult, IssueKeyView, IssueLoad};
use crate::pr_panel::{
    self, PullRequestPanelKey, PullRequestPanelLoad, PullRequestStackLoad, StackPinView,
    StackRebaseResult,
};
use crate::rpc::{self, project_ref, thread_ref};
use crate::source_control::{
    self, AppSignInView, NewProjectView, PublishPreviewView, PublishRepositoryOptions,
    PublishRepositoryView, RepositoryLookupView, SourceControlDiscoveryView,
};
use crate::state::local;
use crate::terminal::{self, TerminalChunk, TerminalListView, TerminalView};
use crate::view::env::{
    AgentView, DaemonInfoView, EnvironmentView, ModelSelectionView, ProjectView, SettingsView,
};
use crate::view::item::{AnswerView, ItemUpdate, ItemView};
use crate::view::thread::{ApprovalView, ThreadOptions, ThreadView, TurnView};
use crate::workbench::{
    self, ContextReportView, EditorsView, GitActionInfoView, GitActionProgressView, GitActionView,
    GitAutoPullView, GitCommitsView, GitDiffOptions, GitDiffView, GitRefsView,
    GitStackedActionOptions, GitSummaryView, RollbackView, UsageSummaryView, WorkspaceCatalogView,
    WorkspaceEntriesView, WorkspaceSearchView, WorktreeOptionsView,
};
use crate::workspace::{self, FileTextView};
use crate::worktree::{
    self, WorktreeBulkEntryView, WorktreeCacheReportView, WorktreeCleanupReportView,
    WorktreeCleanupRulesView, WorktreeDiskPressureView, WorktreeListView, WorktreeRemovalView,
};
use crate::{drafts, live, topics};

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
        topics::environment_list()
    }

    pub fn on_environments(#[args(environments)] listener: Callback<Vec<EnvironmentView>>) -> Stop {
        topics::listen(|s| &mut s.environments, (), listener)
    }

    pub fn projects(env_id: String) -> Vec<ProjectView> {
        topics::project_list(&env_id)
    }

    pub fn on_projects(
        env_id: String,
        #[args(projects)] listener: Callback<Vec<ProjectView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.projects, env_id, listener)
    }

    pub fn threads(env_id: String) -> Vec<ThreadView> {
        topics::thread_list(&env_id)
    }

    pub fn on_threads(
        env_id: String,
        #[args(threads)] listener: Callback<Vec<ThreadView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.threads, env_id, listener)
    }

    pub fn agents(env_id: String) -> Vec<AgentView> {
        topics::agent_list(&env_id)
    }

    pub fn on_agents(env_id: String, #[args(agents)] listener: Callback<Vec<AgentView>>) -> Stop {
        topics::listen(|s| &mut s.agents, env_id, listener)
    }

    pub fn settings(env_id: String) -> SettingsView {
        topics::settings_view(&env_id)
    }

    pub fn on_settings(env_id: String, #[args(settings)] listener: Callback<SettingsView>) -> Stop {
        topics::listen(|s| &mut s.settings, env_id, listener)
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
        actions::perform::<SettingsUpdate>(&env_id, &params).await
    }

    pub fn app_version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    pub async fn update_settings(env_id: String, patch: String) -> ActionResult {
        actions::done(actions::update_settings(&env_id, &patch).await)
    }

    pub async fn update_git_fetch_interval(env_id: String, seconds: u32) -> ActionResult {
        let params = SettingsUpdateParams {
            automatic_git_fetch_interval: Some(s1_protocol::settings::GitFetchInterval(
                u64::from(seconds) * 1_000,
            )),
            ..SettingsUpdateParams::default()
        };
        actions::perform::<SettingsUpdate>(&env_id, &params).await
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
        actions::perform::<SettingsUpdate>(&env_id, &params).await
    }

    pub async fn acp_registry_search(query: String) -> RegistryCatalogView {
        acp_registry::search(&query).await
    }

    pub async fn discover_source_control(env_id: String) -> SourceControlDiscoveryView {
        source_control::discover(&env_id).await
    }

    pub async fn start_github_app_sign_in(env_id: String) -> AppSignInView {
        source_control::start_app_sign_in(&env_id).await
    }

    pub async fn wait_github_app_sign_in(env_id: String) -> AppSignInView {
        source_control::wait_app_sign_in(&env_id).await
    }

    pub async fn cancel_github_app_sign_in(env_id: String, sign_out: bool) -> ActionResult {
        source_control::cancel_app_sign_in(&env_id, sign_out).await
    }

    pub async fn github_app_access(
        env_id: String,
        repository: String,
    ) -> Option<crate::codes::AppAccessStatus> {
        source_control::app_access(&env_id, repository).await
    }

    pub async fn lookup_source_repository(
        env_id: String,
        repository: String,
    ) -> RepositoryLookupView {
        source_control::lookup(&env_id, repository).await
    }

    pub async fn create_named_project(env_id: String, name: String) -> NewProjectView {
        source_control::create_project(&env_id, name).await
    }

    pub async fn publish_repository_preview(
        env_id: String,
        repository: String,
    ) -> PublishPreviewView {
        source_control::publish_preview(&env_id, repository).await
    }

    pub async fn publish_repository(
        env_id: String,
        cwd: String,
        options: PublishRepositoryOptions,
    ) -> PublishRepositoryView {
        source_control::publish(&env_id, cwd, options).await
    }

    pub async fn acp_registry_prepare(
        agent_id: String,
        version: String,
        distribution: RegistryDistribution,
        install: bool,
    ) -> Option<RegistryFailure> {
        acp_registry::prepare(agent_id, version, distribution, install).await
    }

    pub async fn refresh_agents(env_id: String) -> ActionResult {
        actions::perform::<AgentRefresh>(&env_id, &Empty {}).await
    }

    pub async fn refresh_provider(env_id: String, instance_id: String) -> ActionResult {
        let params = ProviderRefreshParams { instance_id };
        actions::perform::<ProviderRefresh>(&env_id, &params).await
    }

    pub async fn provider_login(env_id: String, instance_id: String) -> TerminalView {
        terminal::provider_login(&env_id, instance_id).await
    }

    pub async fn daemon_info(env_id: String) -> Option<DaemonInfoView> {
        actions::daemon_info(&env_id).await
    }

    pub async fn restart_daemon(env_id: String) -> ActionResult {
        actions::restart_daemon(&env_id).await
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
        topics::approval_list()
    }

    pub fn on_approvals(#[args(approvals)] listener: Callback<Vec<ApprovalView>>) -> Stop {
        topics::listen(|s| &mut s.approvals, (), listener)
    }

    pub fn thread_items(env_id: String, thread_id: String) -> Vec<String> {
        topics::item_ids(&env_id, &thread_id)
    }

    pub fn on_thread_items(
        env_id: String,
        thread_id: String,
        #[args(ids)] listener: Callback<Vec<String>>,
    ) -> Stop {
        topics::listen_items((env_id, thread_id), listener)
    }

    pub fn has_older(env_id: String, thread_id: String) -> bool {
        local(&env_id) && live::has_more(&thread_id)
    }

    pub fn item(env_id: String, item_id: String) -> Option<ItemView> {
        topics::item_view(&env_id, &item_id)
    }

    pub fn on_item(
        env_id: String,
        item_id: String,
        #[args(update)] listener: Callback<ItemUpdate>,
    ) -> Stop {
        topics::listen(|s| &mut s.item, (env_id, item_id), listener)
    }

    pub fn turns(env_id: String, thread_id: String) -> Vec<TurnView> {
        topics::turn_list(&env_id, &thread_id)
    }

    pub fn on_turns(
        env_id: String,
        thread_id: String,
        #[args(turns)] listener: Callback<Vec<TurnView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.turns, (env_id, thread_id), listener)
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
        actions::created(actions::create_project(&env_id, workspace_root).await)
    }

    pub async fn start_project_clone(
        env_id: String,
        remote_url: String,
        destination_path: String,
        title: String,
        created_at: f64,
    ) -> ActionResult {
        let Some(session) = live::session() else {
            return ActionResult::failed(FailureCode::Disconnected);
        };
        let input = ProjectCloneStartParams {
            project_id: ProjectId::from_raw(format!(
                "{}{}",
                ProjectId::PREFIX,
                live::client_msg_id(&session)
            )),
            title,
            created_at: created_at as s1_protocol::Timestamp,
            remote_url,
            destination_path,
            protocol: None,
        };
        match rpc::call::<ProjectCloneStart>(&env_id, &input).await {
            Ok(clone) => ActionResult::with_id(clone.project_id.to_string()),
            Err(error) => {
                let mut result = ActionResult::failed(error.code);
                result.detail = error.text("reason").map(str::to_owned);
                result
            }
        }
    }

    pub async fn cancel_project_clone(env_id: String, project_id: String) -> ActionResult {
        actions::perform::<ProjectCloneCancel>(
            &env_id,
            &ProjectCloneActionParams {
                project_id: ProjectId::from_raw(project_id),
            },
        )
        .await
    }

    pub async fn retry_project_clone(env_id: String, project_id: String) -> ActionResult {
        actions::perform::<ProjectCloneRetry>(
            &env_id,
            &ProjectCloneActionParams {
                project_id: ProjectId::from_raw(project_id),
            },
        )
        .await
    }

    pub async fn ensure_scratch_project(env_id: String) -> ActionResult {
        let project = rpc::call::<ProjectEnsureScratch>(&env_id, &Empty {}).await;
        actions::created(project.map(|project| project.project_id.to_string()))
    }

    pub async fn create_thread_with_options(
        env_id: String,
        project_id: String,
        agent_id: String,
        options: ThreadOptions,
    ) -> ActionResult {
        actions::created(actions::create_thread(&env_id, project_id, agent_id, options).await)
    }

    pub async fn resolve_pull_request(
        env_id: String,
        cwd: String,
        reference: String,
    ) -> crate::pr_thread::PullRequestResolutionView {
        crate::pr_thread::resolve(&env_id, cwd, reference).await
    }

    pub fn pull_request_reference(reference: String) -> Option<String> {
        s1_protocol::pull_request::checkout_reference(&reference)
    }

    pub async fn prepare_pull_request_thread(
        env_id: String,
        cwd: String,
        reference: String,
        mode: crate::pr_thread::PullRequestCheckoutMode,
    ) -> crate::pr_thread::PullRequestPreparationView {
        crate::pr_thread::prepare(&env_id, cwd, reference, mode).await
    }

    pub async fn resolve_permission(
        env_id: String,
        request_id: String,
        decision: Decision,
    ) -> ActionResult {
        let params = PermissionResolveParams {
            request_id: RequestId::from_raw(request_id),
            decision: decision.into(),
        };
        actions::perform::<PermissionResolve>(&env_id, &params).await
    }

    pub async fn answer_question(
        env_id: String,
        thread_id: String,
        request_id: String,
        answers: Vec<AnswerView>,
    ) -> ActionResult {
        let params = QuestionAnswerParams {
            thread_id: ThreadId::from_raw(thread_id),
            request_id: RequestId::from_raw(request_id),
            answers: answers
                .into_iter()
                .map(|a| (a.question_id, a.values))
                .collect(),
        };
        actions::perform::<QuestionAnswer>(&env_id, &params).await
    }

    pub fn drafts_restore(saved: String) {
        drafts::restore(&saved);
    }

    pub fn drafts_snapshot() -> String {
        drafts::snapshot()
    }

    pub fn draft_text(thread_id: String) -> String {
        drafts::text(&thread_id)
    }

    pub fn draft_set_text(thread_id: String, text: String) {
        drafts::set_text(thread_id, text);
    }

    pub fn draft_add_context(thread_id: String, json: String) -> Option<String> {
        drafts::add_context(thread_id, &json)
    }

    pub fn draft_reference_offsets(thread_id: String, text: String) -> Vec<u32> {
        drafts::reference_offsets(&thread_id, &text)
    }

    pub fn draft_context(thread_id: String, text: String) -> Option<String> {
        drafts::context(&thread_id, &text)
    }

    pub async fn send_message(
        env_id: String,
        thread_id: String,
        text: String,
        fresh_context: bool,
        draft_context: Option<String>,
    ) -> ActionResult {
        let sent =
            actions::send_message(&env_id, thread_id, text, fresh_context, draft_context).await;
        actions::created(sent)
    }

    pub async fn send_initial_message(
        env_id: String,
        thread_id: String,
        text: String,
    ) -> ActionResult {
        actions::created(actions::send_initial_message(&env_id, thread_id, text).await)
    }

    pub async fn cancel_run(env_id: String, thread_id: String) -> ActionResult {
        actions::perform::<RunCancel>(&env_id, &thread_ref(thread_id)).await
    }

    pub async fn update_thread(
        env_id: String,
        thread_id: String,
        permission_mode: PermissionMode,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            permission_mode: Some(permission_mode.into()),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn set_interaction_mode(
        env_id: String,
        thread_id: String,
        mode: InteractionMode,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            interaction_mode: Some(mode.into()),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn switch_agent(
        env_id: String,
        thread_id: String,
        permission_mode: PermissionMode,
        mode: InteractionMode,
        selection: ModelSelectionView,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            agent_id: Some(selection.agent_id),
            permission_mode: Some(permission_mode.into()),
            interaction_mode: Some(mode.into()),
            model_id: Some(selection.model_id),
            effort: Some(selection.effort),
            service_tier: Some(selection.service_tier),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn update_thread_model(
        env_id: String,
        thread_id: String,
        selection: ModelSelectionView,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            model_id: Some(selection.model_id),
            effort: Some(selection.effort),
            service_tier: Some(selection.service_tier),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn set_archived(env_id: String, thread_id: String, archived: bool) -> ActionResult {
        let params = ThreadUpdateParams {
            archived: Some(archived),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn set_pinned(env_id: String, thread_id: String, pinned: bool) -> ActionResult {
        let params = ThreadUpdateParams {
            pinned: Some(pinned),
            ..thread_patch(thread_id)
        };
        actions::perform::<ThreadUpdate>(&env_id, &params).await
    }

    pub async fn rename_thread(env_id: String, thread_id: String, title: String) -> ActionResult {
        actions::done(actions::rename_thread(&env_id, thread_id, title).await)
    }

    pub async fn delete_thread(env_id: String, thread_id: String) -> ActionResult {
        actions::delete_thread(&env_id, thread_id).await
    }

    pub async fn rename_project(env_id: String, project_id: String, name: String) -> ActionResult {
        actions::done(actions::rename_project(&env_id, project_id, name).await)
    }

    pub async fn set_project_agent(
        env_id: String,
        project_id: String,
        agent_id: String,
    ) -> ActionResult {
        let params = ProjectUpdateParams {
            project_id: ProjectId::from_raw(project_id),
            name: None,
            default_agent_id: Some(agent_id),
            worktree_sparse_patterns_path: None,
        };
        actions::perform::<ProjectUpdate>(&env_id, &params).await
    }

    pub async fn remove_project(env_id: String, project_id: String) -> ActionResult {
        actions::perform::<ProjectRemove>(&env_id, &project_ref(project_id)).await
    }

    pub async fn set_project_sparse_patterns(
        env_id: String,
        project_id: String,
        path: Option<String>,
    ) -> ActionResult {
        let params = ProjectUpdateParams {
            project_id: ProjectId::from_raw(project_id),
            name: None,
            default_agent_id: None,
            worktree_sparse_patterns_path: Some(path),
        };
        actions::perform::<ProjectUpdate>(&env_id, &params).await
    }

    pub async fn load_older(env_id: String, thread_id: String) -> ActionResult {
        if !local(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        match live::session() {
            Some(session) => live::load_older(session, thread_id).await,
            None => ActionResult::ok(),
        }
    }

    pub async fn move_to_worktree(env_id: String, thread_id: String) -> ActionResult {
        let params = ThreadMoveToWorktreeParams {
            thread_id: ThreadId::from_raw(thread_id),
            branch: None,
            base_ref: None,
            start_from_origin: None,
        };
        actions::perform::<ThreadMoveToWorktree>(&env_id, &params).await
    }

    pub async fn cancel_setup(env_id: String, thread_id: String) -> ActionResult {
        actions::perform::<WorktreeSetupCancel>(&env_id, &thread_ref(thread_id)).await
    }

    pub async fn retry_setup(env_id: String, thread_id: String) -> ActionResult {
        actions::perform::<WorktreeSetupRetry>(&env_id, &thread_ref(thread_id)).await
    }

    pub async fn use_local_checkout(env_id: String, thread_id: String) -> ActionResult {
        actions::perform::<WorktreeSetupLocal>(&env_id, &thread_ref(thread_id)).await
    }

    pub async fn restore_worktree(env_id: String, thread_id: String) -> ActionResult {
        actions::perform::<WorktreeRestore>(&env_id, &thread_ref(thread_id)).await
    }

    pub async fn fork_thread(
        env_id: String,
        parent_thread_id: String,
        title: Option<String>,
    ) -> ActionResult {
        actions::created(actions::fork_thread(&env_id, parent_thread_id, title).await)
    }

    pub async fn usage_summary(
        env_id: String,
        since: f64,
        history_since: Option<f64>,
        bucket_starts: Vec<f64>,
        history_starts: Vec<f64>,
    ) -> UsageSummaryView {
        workbench::usage_summary(&env_id, since, history_since, bucket_starts, history_starts).await
    }

    pub async fn thread_context(env_id: String, thread_id: String) -> ContextReportView {
        workbench::context(&env_id, thread_id).await
    }

    pub async fn refresh_git_status(env_id: String, thread_id: String) {
        workbench::refresh_git_status(&env_id, thread_id).await;
    }

    pub async fn link_pull_request(env_id: String, thread_id: String, url: String) -> ActionResult {
        actions::perform::<ThreadLinkPullRequest>(
            &env_id,
            &ThreadLinkPullRequestParams {
                thread_id: ThreadId::from_raw(thread_id),
                url,
            },
        )
        .await
    }

    pub async fn link_issue(env_id: String, thread_id: String, url: String) -> IssueActionResult {
        issues::link(&env_id, thread_id, url).await
    }

    pub async fn unlink_issue(
        env_id: String,
        thread_id: String,
        key: IssueKeyView,
    ) -> IssueActionResult {
        issues::unlink(&env_id, thread_id, key).await
    }

    pub async fn forge_list(
        env_id: String,
        options: ForgeListOptions,
        more: bool,
    ) -> ForgeListView {
        forge_list::list(&env_id, options, more).await
    }

    pub fn forge_threads(
        env_id: String,
        kind: ForgeListKind,
        target: ForgeTargetView,
    ) -> Vec<ForgeThreadView> {
        forge_list::threads(&env_id, kind, target)
    }

    pub async fn forge_pull_request(
        env_id: String,
        target: ForgeTargetView,
        tab: PullRequestPanelTab,
        cursor: Option<String>,
    ) -> PullRequestPanelLoad {
        forge_list::pull_request(&env_id, target, tab, cursor).await
    }

    pub async fn forge_issue(env_id: String, target: ForgeTargetView) -> IssueLoad {
        forge_list::issue(&env_id, target).await
    }

    pub async fn issue_detail(env_id: String, thread_id: String, key: IssueKeyView) -> IssueLoad {
        issues::load(&env_id, thread_id, key).await
    }

    pub async fn set_issue_state(
        env_id: String,
        thread_id: String,
        key: IssueKeyView,
        state: String,
    ) -> IssueActionResult {
        issues::set_state(&env_id, thread_id, key, state).await
    }

    pub async fn pull_request_panel(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        tab: PullRequestPanelTab,
        cursor: Option<String>,
    ) -> PullRequestPanelLoad {
        pr_panel::load(&env_id, thread_id, key, tab, cursor).await
    }

    pub fn preferred_pull_request_merge_method(
        env_id: String,
        project_id: String,
        allowed: Vec<PullRequestMergeMethod>,
        current: Option<PullRequestMergeMethod>,
        last_selected: PullRequestMergeMethod,
    ) -> Option<PullRequestMergeMethod> {
        if !local(&env_id) {
            return None;
        }
        let methods = allowed.into_iter().map(Into::into).collect::<Vec<_>>();
        crate::state::with_store(|store| {
            store
                .env()
                .preferred_pull_request_merge_method(
                    &ProjectId::from_raw(project_id),
                    &methods,
                    current.map(Into::into),
                    last_selected.into(),
                )
                .map(Into::into)
        })
        .flatten()
    }

    pub async fn merge_pull_request(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        method: PullRequestMergeMethod,
        expected_head_sha: String,
        pin: Option<StackPinView>,
    ) -> ActionResult {
        use s1_protocol::pull_request::panel::PullRequestPanelAction;
        let action = if let Some(pin) = pin {
            let Some((stack_number, expected_stack_heads)) = pin.into_pin() else {
                return ActionResult::failed(FailureCode::InvalidParams);
            };
            PullRequestPanelAction::MergeStack {
                method: method.into(),
                expected_head_sha,
                stack_number,
                expected_stack_heads,
            }
        } else {
            PullRequestPanelAction::Merge {
                method: method.into(),
                expected_head_sha,
            }
        };
        pr_panel::act(&env_id, thread_id, key, action).await
    }

    pub async fn pull_request_stack(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
    ) -> PullRequestStackLoad {
        pr_panel::load_stack(&env_id, thread_id, key).await
    }

    pub async fn rebase_pull_request_stack(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        pin: StackPinView,
    ) -> StackRebaseResult {
        pr_panel::rebase_stack(&env_id, thread_id, key, pin).await
    }

    pub async fn mark_pull_request_ready(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
    ) -> ActionResult {
        pr_panel::act(
            &env_id,
            thread_id,
            key,
            s1_protocol::pull_request::panel::PullRequestPanelAction::Ready,
        )
        .await
    }

    pub async fn unlink_pull_request(
        env_id: String,
        thread_id: String,
        host: String,
        repository: String,
        number: u32,
    ) -> ActionResult {
        let Some(number) = NonZeroU32::new(number) else {
            return ActionResult::failed(FailureCode::InvalidParams);
        };
        actions::perform::<ThreadUnlinkPullRequest>(
            &env_id,
            &ThreadUnlinkPullRequestParams {
                thread_id: ThreadId::from_raw(thread_id),
                key: ThreadPullRequestKey {
                    host,
                    repository,
                    number,
                },
            },
        )
        .await
    }

    pub async fn branch_picker_load(
        env_id: String,
        thread_id: String,
        query: String,
        more: bool,
        refresh: bool,
    ) -> Option<BranchPickerView> {
        branches::load(
            &env_id,
            s1_protocol::ThreadId::from_raw(thread_id),
            &query,
            more,
            refresh,
        )
        .await
    }

    pub async fn branch_picker_select(
        env_id: String,
        thread_id: String,
        name: String,
        create: bool,
    ) -> BranchActionView {
        branches::pick(
            &env_id,
            s1_protocol::ThreadId::from_raw(thread_id),
            name,
            create,
        )
        .await
    }

    pub async fn project_worktree_options(
        env_id: String,
        project_id: String,
    ) -> Option<WorktreeOptionsView> {
        workbench::project_worktree_options(&env_id, project_id).await
    }

    pub fn on_worktree_disk_pressure(
        env_id: String,
        #[args(pressure)] listener: Callback<Option<WorktreeDiskPressureView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.disk_pressure, env_id, listener)
    }

    pub fn on_worktree_cleanup(
        env_id: String,
        #[args(report)] listener: Callback<Option<WorktreeCleanupReportView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.worktrees, env_id, listener)
    }

    pub async fn managed_worktrees(
        env_id: String,
        refresh_sizes: bool,
    ) -> Option<WorktreeListView> {
        worktree::list(&env_id, refresh_sizes).await
    }

    pub async fn remove_worktree(env_id: String, path: String) -> Option<WorktreeRemovalView> {
        worktree::remove(&env_id, path).await
    }

    pub async fn preview_bulk_worktrees(
        env_id: String,
        project_id: String,
    ) -> Option<Vec<WorktreeBulkEntryView>> {
        worktree::bulk_preview(&env_id, project_id).await
    }

    pub async fn remove_bulk_worktrees(
        env_id: String,
        project_id: String,
        entries: Vec<WorktreeBulkEntryView>,
    ) -> Option<Vec<WorktreeRemovalView>> {
        worktree::bulk_remove(&env_id, project_id, entries).await
    }

    pub async fn clear_worktree_caches(
        env_id: String,
        path: Option<String>,
        project_id: Option<String>,
    ) -> Option<WorktreeCacheReportView> {
        worktree::clear_caches(&env_id, path, project_id).await
    }

    pub async fn run_worktree_cleanup(env_id: String) -> Option<WorktreeCleanupReportView> {
        worktree::cleanup(&env_id).await
    }

    pub async fn update_worktree_cleanup(
        env_id: String,
        rules: WorktreeCleanupRulesView,
    ) -> ActionResult {
        let params = SettingsUpdateParams {
            worktree_cleanup: Some(rules.into()),
            ..SettingsUpdateParams::default()
        };
        actions::perform::<SettingsUpdate>(&env_id, &params).await
    }

    pub async fn git_action_info(env_id: String, thread_id: String) -> Option<GitActionInfoView> {
        workbench::git_action_info(&env_id, thread_id).await
    }

    pub async fn vcs_init(env_id: String, cwd: String) -> ActionResult {
        let params = s1_protocol::git_action::VcsInitParams { cwd };
        actions::perform::<s1_protocol::ops::VcsInit>(&env_id, &params).await
    }

    pub fn new_git_action_id() -> Option<String> {
        live::session().map(|session| live::client_msg_id(&session).into_string())
    }

    pub fn git_progress(env_id: String, thread_id: String) -> Vec<GitActionProgressView> {
        topics::git_progress_list(&env_id, &thread_id)
    }

    pub fn on_git_progress(
        env_id: String,
        thread_id: String,
        #[args(progress)] listener: Callback<Vec<GitActionProgressView>>,
    ) -> Stop {
        topics::listen_git_progress((env_id, thread_id), listener)
    }

    pub async fn git_run_stacked_action(
        env_id: String,
        thread_id: String,
        options: GitStackedActionOptions,
    ) -> GitActionView {
        workbench::git_run_stacked_action(&env_id, thread_id, options).await
    }

    pub async fn git_commit_message(
        env_id: String,
        thread_id: String,
        file_paths: Vec<String>,
    ) -> GitActionView {
        workbench::git_commit_message(&env_id, thread_id, file_paths).await
    }

    pub async fn git_pull(env_id: String, thread_id: String) -> GitActionView {
        workbench::git_pull(&env_id, thread_id).await
    }

    pub fn on_git_auto_pull(
        env_id: String,
        #[args(pull)] listener: Callback<GitAutoPullView>,
    ) -> Stop {
        topics::listen(|s| &mut s.git_auto_pull, env_id, listener)
    }

    pub async fn git_summary(env_id: String, thread_id: String) -> GitSummaryView {
        workbench::summary(&env_id, thread_id).await
    }

    pub async fn git_history(
        env_id: String,
        thread_id: String,
        cursor: Option<String>,
        previous: Option<HistoryLanesView>,
    ) -> GitHistoryView {
        git_history::history(&env_id, thread_id, cursor, previous).await
    }

    pub async fn git_diff(
        env_id: String,
        thread_id: String,
        options: GitDiffOptions,
    ) -> GitDiffView {
        workbench::diff(&env_id, thread_id, options).await
    }

    pub async fn rollback_checkpoint(
        env_id: String,
        thread_id: String,
        turn_id: String,
        restore_files: bool,
    ) -> RollbackView {
        workbench::rollback(&env_id, thread_id, turn_id, restore_files).await
    }

    pub async fn git_refs(env_id: String, thread_id: String) -> GitRefsView {
        workbench::refs(&env_id, thread_id).await
    }

    pub async fn git_commits(
        env_id: String,
        thread_id: String,
        base: Option<String>,
    ) -> GitCommitsView {
        workbench::commits(&env_id, thread_id, base).await
    }

    pub async fn workspace_entries(
        env_id: String,
        thread_id: String,
        dir: String,
    ) -> WorkspaceEntriesView {
        workbench::entries(&env_id, thread_id, dir).await
    }

    pub async fn workspace_search(
        env_id: String,
        thread_id: String,
        query: String,
        limit: u32,
    ) -> WorkspaceSearchView {
        let root = WorkspaceSearchRoot::ThreadId(ThreadId::from_raw(thread_id));
        workbench::search(&env_id, root, query, limit, WorkspaceSearchKind::Paths).await
    }

    pub async fn composer_search(
        env_id: String,
        project_id: String,
        thread_id: Option<String>,
        query: String,
    ) -> WorkspaceSearchView {
        let root = workbench::search_root(project_id, thread_id);
        workbench::search(&env_id, root, query, 8, WorkspaceSearchKind::Files).await
    }

    pub async fn workspace_catalog(
        env_id: String,
        agent_id: String,
        project_id: String,
        thread_id: Option<String>,
    ) -> WorkspaceCatalogView {
        let root = workbench::search_root(project_id, thread_id);
        workbench::workspace_catalog(&env_id, agent_id, root).await
    }

    pub async fn editor_list(env_id: String) -> EditorsView {
        workbench::editors(&env_id).await
    }

    pub async fn editor_open(
        env_id: String,
        thread_id: String,
        editor: EditorKind,
        path: Option<String>,
        line: Option<u32>,
    ) -> ActionResult {
        workbench::open_editor(&env_id, thread_id, editor, path, line).await
    }

    pub async fn workspace_file_read(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> FileTextView {
        workspace::read(&env_id, thread_id, path).await
    }

    pub async fn workspace_image_read(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> Option<String> {
        workspace::read_image(&env_id, thread_id, path).await
    }

    pub async fn tool_output_image_read(
        env_id: String,
        thread_id: String,
        item_id: String,
        index: u32,
    ) -> Option<String> {
        workspace::read_tool_image(&env_id, thread_id, item_id, index).await
    }

    pub async fn terminal_open(
        env_id: String,
        thread_id: String,
        cols: f64,
        rows: f64,
    ) -> TerminalView {
        terminal::open(&env_id, thread_id, cols, rows).await
    }

    pub async fn terminal_list(env_id: String, thread_id: String) -> TerminalListView {
        terminal::list(&env_id, thread_id).await
    }

    pub async fn terminal_write(env_id: String, terminal_id: String, data: String) -> ActionResult {
        terminal::write(&env_id, terminal_id, data).await
    }

    pub async fn terminal_resize(
        env_id: String,
        terminal_id: String,
        cols: f64,
        rows: f64,
    ) -> ActionResult {
        terminal::resize(&env_id, terminal_id, cols, rows).await
    }

    pub async fn terminal_close(env_id: String, terminal_id: String) -> ActionResult {
        terminal::close(&env_id, terminal_id).await
    }

    pub fn on_terminal(
        env_id: String,
        terminal_id: String,
        #[args(chunk)] listener: Callback<TerminalChunk>,
    ) -> Stop {
        if !local(&env_id) {
            return Stop::new(|| {});
        }
        let id = terminal::subscribe(terminal_id.clone(), listener);
        Stop::new(move || terminal::unsubscribe(&terminal_id, id))
    }

    pub async fn terminal_attach(env_id: String, terminal_id: String) -> ActionResult {
        terminal::attach(&env_id, terminal_id).await
    }

    pub async fn terminal_detach(env_id: String, terminal_id: String) -> ActionResult {
        terminal::detach(&env_id, terminal_id).await
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use super::*;
    use crate::state::LOCAL;

    const FOREIGN: &str = "elsewhere";

    fn wait<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn id() -> String {
        "id".to_owned()
    }

    #[test]
    fn actions_report_a_foreign_environment_then_a_missing_session() {
        let foreign = wait(Client::cancel_run(FOREIGN.into(), id()));
        assert_eq!(foreign.code, Some(FailureCode::UnknownEnvironment));
        let offline = wait(Client::cancel_run(LOCAL.into(), id()));
        assert_eq!(offline.code, Some(FailureCode::Disconnected));
        let restart = wait(Client::restart_daemon(FOREIGN.into()));
        assert_eq!(restart.code, Some(FailureCode::UnknownEnvironment));
        let restart = wait(Client::restart_daemon(LOCAL.into()));
        assert_eq!(restart.code, Some(FailureCode::Disconnected));
    }

    #[test]
    fn validation_runs_between_the_environment_and_the_session() {
        let rename = |env: &str| wait(Client::rename_thread(env.into(), id(), "  ".into()));
        assert_eq!(rename(FOREIGN).code, Some(FailureCode::UnknownEnvironment));
        assert_eq!(rename(LOCAL).code, Some(FailureCode::InvalidParams));
        let project = wait(Client::create_project(LOCAL.into(), " ".into()));
        assert_eq!(project.code, Some(FailureCode::InvalidParams));
        let settings = wait(Client::update_settings(LOCAL.into(), "not json".into()));
        assert_eq!(settings.code, Some(FailureCode::InvalidParams));
        let settings = wait(Client::update_settings(FOREIGN.into(), "not json".into()));
        assert_eq!(settings.code, Some(FailureCode::UnknownEnvironment));
    }

    #[test]
    fn message_checks_keep_their_own_order() {
        let send = |env: &str, text: &str, context: Option<&str>| {
            let context = context.map(str::to_owned);
            wait(Client::send_message(
                env.into(),
                id(),
                text.into(),
                false,
                context,
            ))
            .code
        };
        assert_eq!(
            send(FOREIGN, "", None),
            Some(FailureCode::UnknownEnvironment)
        );
        assert_eq!(send(LOCAL, "", None), Some(FailureCode::EmptyMessage));
        assert_eq!(
            send(FOREIGN, "hi", Some("{")),
            Some(FailureCode::InvalidParams)
        );
        assert_eq!(
            send(FOREIGN, "hi", None),
            Some(FailureCode::UnknownEnvironment)
        );
        assert_eq!(send(LOCAL, "hi", None), Some(FailureCode::Disconnected));
        let initial = wait(Client::send_initial_message(
            FOREIGN.into(),
            id(),
            "".into(),
        ));
        assert_eq!(initial.code, Some(FailureCode::EmptyMessage));
    }

    #[test]
    fn reads_fail_in_the_shape_of_their_view() {
        let summary = wait(Client::git_summary(FOREIGN.into(), id()));
        assert_eq!(summary.error, Some(FailureCode::UnknownEnvironment));
        let summary = wait(Client::git_summary(LOCAL.into(), id()));
        assert_eq!(summary.error, Some(FailureCode::Disconnected));
        let pull = wait(Client::git_pull(FOREIGN.into(), id()));
        assert_eq!(pull.code, Some(FailureCode::UnknownEnvironment));
        assert!(!pull.ok && pull.pull.is_none() && pull.stdout.is_empty());
        let rollback = wait(Client::rollback_checkpoint(LOCAL.into(), id(), id(), false));
        assert_eq!(rollback.error, Some(FailureCode::Disconnected));
        assert_eq!(rollback.reason, None);
        let file = wait(Client::workspace_file_read(
            FOREIGN.into(),
            id(),
            "a.rs".into(),
        ));
        assert_eq!(file.path, "a.rs");
        assert_eq!(file.error, Some(FailureCode::UnknownEnvironment));
        assert!(wait(Client::managed_worktrees(FOREIGN.into(), false)).is_none());
        assert!(wait(Client::daemon_info(LOCAL.into())).is_none());
        assert!(!Client::has_older(LOCAL.into(), id()));
    }

    #[test]
    fn the_irregular_fallbacks_stay_irregular() {
        let login = wait(Client::provider_login(FOREIGN.into(), id()));
        assert_eq!(login.error, Some(FailureCode::Disconnected));
        let open = wait(Client::terminal_open(FOREIGN.into(), id(), 80.0, 24.0));
        assert_eq!(open.error, Some(FailureCode::UnknownEnvironment));
        let detach = wait(Client::terminal_detach(FOREIGN.into(), id()));
        assert_eq!(detach.code, Some(FailureCode::UnknownEnvironment));
        assert!(wait(Client::terminal_detach(LOCAL.into(), id())).ok);
        let attach = wait(Client::terminal_attach(LOCAL.into(), id()));
        assert_eq!(attach.code, Some(FailureCode::Disconnected));
        let older = wait(Client::load_older(FOREIGN.into(), id()));
        assert_eq!(older.code, Some(FailureCode::UnknownEnvironment));
        assert!(wait(Client::load_older(LOCAL.into(), id())).ok);
        let registry = wait(Client::acp_registry_search(String::new()));
        assert_eq!(registry.error, Some(RegistryFailure::Disconnected));
    }
}
