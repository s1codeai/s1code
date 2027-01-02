use crate::review::{
    self, CheckLogsLoad, FilesViewedLoad, ForgeCandidatesLoad, ForgeLinkedThreadsLoad,
    IssueCommentInputView, IssueSetStateView, IssueTimelineLoad, IssueUpdateView,
    PullRequestActivityLoad, PullRequestCommentView, PullRequestDiffLoad, PullRequestUpdateView,
    RequestReviewersView, ReviewWriteResult, RunActionView, SetFilesViewedView, SetLabelsView,
    SetReactionView, SubmitReviewView, ThreadReplyView, ThreadResolutionView,
};
use crate::review_guide::{self, GuideRunsView, ReviewGuideLoad};
use s1_protocol::{ops, review as r};
use std::num::NonZeroU32;

use nsh_core::prelude::*;
use s1_client_core::ask::Reply;
use s1_client_core::links::LinkChange;
use s1_protocol::ids::{ItemId, ProjectId, ProjectTaskId, RequestId, ThreadId};
use s1_protocol::ops::{
    AgentRefresh, AgentRefreshParams, Empty, PermissionResolve, PermissionResolveParams,
    ProjectCloneCancel, ProjectCloneRetry, ProjectCloneStart, ProjectEnsureScratch, ProjectRemove,
    ProjectUpdateParams, ProviderRefresh, ProviderRefreshParams, QuestionAnswer,
    QuestionAnswerParams, QuestionDismiss, QuestionDismissParams, SecretAnswer, SecretAnswerParams,
    SecretReply, ThreadLinkPullRequest, ThreadMoveToWorktree, ThreadUnlinkPullRequest,
    ThreadUpdateParams, WorktreeRestore, WorktreeSetupCancel, WorktreeSetupLocal,
    WorktreeSetupRetry,
};
use s1_protocol::project_clone::{ProjectCloneActionParams, ProjectCloneStartParams};
use s1_protocol::pull_request::{
    PullRequestIdentity, ThreadLinkPullRequestParams, ThreadPullRequestKey,
    ThreadUnlinkPullRequestParams,
};
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workbench::{WorkspaceSearchKind, WorkspaceSearchRoot};
use s1_protocol::workstream::feed::PostEdit;
use s1_protocol::workstream::folder::{FileEdit, MemoryEdit};
use s1_protocol::workstream::routine::RoutineEdit;
use s1_protocol::workstream::task::{BodyEdit, TaskEdit};
use s1_protocol::workstream::watch::WatchEdit;
use s1_protocol::worktree::ThreadMoveToWorktreeParams;

use crate::access::{self, CreatePairingOptions, HostAccessView, IssuedPairingLink};
use crate::acp_registry::{self, RegistryAgentView, RegistryCatalogView};
use crate::actions::{self, thread_patch};
use crate::assets::{AssetAction, AssetInput, AssetView, RecentAsset};
use crate::attachments::{self, AttachOutcome, AttachmentInput, RejectedAttachment};
use crate::branches::{self, BranchActionView, BranchPickerView};
use crate::bridge::{ActionResult, Bridge};
use crate::browser::{self, BrowserHit, BrowserNotice, BrowserPorts, BrowserTarget};
use crate::codes::UpdateChannel;
use crate::codes::{AgentPolicy, PairingScope, PeerAccess, PostVote, RouteNetwork};
use crate::codes::{
    Decision, EditorKind, FailureCode, FollowUp, InteractionMode, PermissionMode,
    RegistryDistribution, RegistryFailure,
};
use crate::codes::{ForgeFilterKind, ForgeListKind};
use crate::codes::{PullRequestMergeMethod, PullRequestPanelTab};
use crate::forge_list::{
    self, ForgeListOptions, ForgeListView, ForgeRepositoryView, ForgeTargetView, ForgeThreadView,
};
use crate::git_history::{self, GitHistoryView, HistoryLanesView};
use crate::issues::{self, IssueActionResult, IssueCommentsLoad, IssueKeyView, IssueLoad};
use crate::live::browser_host::BrowserRequest;
use crate::live::remote::{IncomingPairing, PairingPreview, SshPromptView, SshStage};
use crate::peers::handoff::{MoveInput, MoveOptions, MoveResult};
use crate::peers::reading::LinkedThreadView;
use crate::peers::{
    self, MachineNamesView, PeerListView, PeerOutcome, PeerPreviewView, PeerRemoval,
};
use crate::pr_panel::{
    self, MergePlanView, PullRequestActionOutcome, PullRequestPanelKey, PullRequestPanelLoad,
    PullRequestStackLoad, StackPinView, StackRebaseResult,
};
use crate::reads::{
    self, RecentActivity, RecentCatalog, RecentDirectory, RecentImage, RecentIssue, RecentList,
    RecentMove, RecentOutput, RecentPanel, RecentRegistry, RecentTimeline,
};
use crate::rpc::{self, project_ref, thread_ref};
use crate::source_control::{
    self, AppSignInView, NewProjectView, PublishPreviewView, PublishRepositoryOptions,
    PublishRepositoryView, RepositoryLookupView, RepositorySearchView, SourceControlDiscoveryView,
};
use crate::state::known;
use crate::terminal::{self, TerminalChunk, TerminalListView, TerminalView};
use crate::updates::{AppUpdateOffer, AppUpdateOp, UpdateFailureKind, UpdatesView};
use crate::uploads::{self, UploadView};
use crate::view::env::{
    AgentView, DaemonInfoView, EnvironmentView, ModelSelectionView, ProjectGroupView, ProjectView,
    SettingsView, TrackedFolderView,
};
use crate::view::item::{
    AnswerView, AttachmentView, CommandOutputView, ItemSnapshot, SecretValueView,
    SelectionContextView,
};
use crate::view::thread::{
    ApprovalView, MessageOptions, ThreadListUpdate, ThreadOptions, ThreadView, WithdrawnMessage,
};
use crate::workbench::{
    self, ContextReportView, EditorsView, FolderBrowseView, GitActionInfoView,
    GitActionProgressView, GitActionView, GitAutoPullView, GitCommitsView, GitDiffOptions,
    GitDiffView, GitRefsView, GitStackedActionOptions, GitSummaryView, RollbackView, UsageView,
    WorkspaceCatalogView, WorkspaceEntriesView, WorkspaceSearchView, WorktreeOptionsView,
};
use crate::workspace::{self, FileTextView};
use crate::workstream::tasks::{self, TaskPageView, TaskStep};
use crate::workstream::{
    self, MemoryTextView, RoutineChange, WorkstreamBookView, WorkstreamPatch, WorkstreamStart,
};
use crate::worktree::{
    self, WorktreeBulkEntryView, WorktreeCacheReportView, WorktreeCleanupReportView,
    WorktreeCleanupRulesView, WorktreeListView, WorktreeRemovalView,
};
use crate::{background, drafts, live, topics, updates};

use crate::connect::host_requests::{self, ConnectHostRequestView, ConnectHostRequestsView};
use crate::connect::{
    self, ConnectAccountView, ConnectHostView, ConnectListView, ConnectSignInView,
};
use s1_protocol::connect::HostAction;

use crate::codes::{CallbackMode, TerminalStep};
use crate::onboarding::{
    self, AuthView, FirstRunView, InstallView, SessionImportView, SessionScanView,
};
use s1_protocol::onboarding as setup;
use s1_protocol::ops::{
    AgentSessionImport, ProviderAuthCancel, ProviderAuthComplete, ProviderAuthRespond,
    ProviderAuthStart, ProviderAuthState, ProviderInstallCancel, ProviderInstallStart,
    ProviderInstallState, ProviderSetupTerminal,
};

#[module]
pub struct Client;

#[module]
impl Client {
    pub fn first_run_workspace(catalog_ready: bool, started: bool) -> FirstRunView {
        onboarding::first_run(catalog_ready, started)
    }
    pub async fn agent_session_scan(env_id: String) -> SessionScanView {
        onboarding::scan(&env_id).await
    }
    pub async fn agent_session_import(
        env_id: String,
        project_id: String,
        expected_workspace_root: String,
    ) -> SessionImportView {
        rpc::read::<AgentSessionImport, _>(
            &env_id,
            &setup::ImportParams {
                project_id: ProjectId::from_raw(project_id),
                expected_workspace_root,
            },
            Into::into,
        )
        .await
    }
    pub async fn provider_install_state(
        env_id: String,
        instance_id: String,
        after_revision: Option<u32>,
    ) -> InstallView {
        rpc::read::<ProviderInstallState, _>(
            &env_id,
            &setup::StateQuery {
                instance_id,
                after_revision,
            },
            Into::into,
        )
        .await
    }
    pub async fn start_provider_install(env_id: String, instance_id: String) -> InstallView {
        rpc::read::<ProviderInstallStart, _>(
            &env_id,
            &ProviderRefreshParams { instance_id },
            Into::into,
        )
        .await
    }
    pub async fn cancel_provider_install(
        env_id: String,
        instance_id: String,
        operation_id: String,
    ) -> InstallView {
        rpc::read::<ProviderInstallCancel, _>(
            &env_id,
            &setup::InstallCancel {
                instance_id,
                operation_id,
            },
            Into::into,
        )
        .await
    }
    pub async fn provider_setup_terminal(
        env_id: String,
        instance_id: String,
        step: TerminalStep,
    ) -> TerminalView {
        rpc::read::<ProviderSetupTerminal, _>(
            &env_id,
            &setup::SetupTerminal {
                terminal: s1_protocol::terminal::ProviderLoginParams {
                    instance_id,
                    cols: 80,
                    rows: 20,
                },
                step: step.into(),
            },
            Into::into,
        )
        .await
    }
    pub async fn provider_auth_state(
        env_id: String,
        instance_id: String,
        after_revision: Option<u32>,
    ) -> AuthView {
        rpc::read::<ProviderAuthState, _>(
            &env_id,
            &setup::StateQuery {
                instance_id,
                after_revision,
            },
            Into::into,
        )
        .await
    }
    pub async fn start_provider_auth(
        env_id: String,
        instance_id: String,
        callback_mode: CallbackMode,
        method_id: Option<String>,
    ) -> AuthView {
        rpc::read::<ProviderAuthStart, _>(
            &env_id,
            &setup::AuthStart {
                instance_id,
                method_id,
                callback_mode: callback_mode.into(),
            },
            Into::into,
        )
        .await
    }
    pub async fn cancel_provider_auth(
        env_id: String,
        instance_id: String,
        flow_id: String,
    ) -> AuthView {
        rpc::read::<ProviderAuthCancel, _>(
            &env_id,
            &setup::AuthFlow {
                instance_id,
                flow_id,
            },
            Into::into,
        )
        .await
    }
    pub async fn respond_provider_auth(
        env_id: String,
        instance_id: String,
        flow_id: String,
        interaction_id: String,
        field: String,
        value: String,
    ) -> AuthView {
        rpc::read::<ProviderAuthRespond, _>(
            &env_id,
            &setup::AuthRespond {
                flow: setup::AuthFlow {
                    instance_id,
                    flow_id,
                },
                interaction_id,
                values: [(field, value)].into(),
            },
            Into::into,
        )
        .await
    }
    pub async fn complete_provider_auth(
        env_id: String,
        instance_id: String,
        flow_id: String,
        callback_url: String,
    ) -> AuthView {
        rpc::read::<ProviderAuthComplete, _>(
            &env_id,
            &setup::AuthComplete {
                flow: setup::AuthFlow {
                    instance_id,
                    flow_id,
                },
                callback_url,
            },
            Into::into,
        )
        .await
    }
    pub fn connect_defaults() -> connect::ConnectConfigView {
        connect::built_in_config()
    }
    pub async fn connect_account(sys: System) -> ConnectAccountView {
        live::configure(sys);
        connect::account().await
    }
    pub async fn begin_connect_sign_in(
        relay: String,
        clerk: String,
        client_id: String,
        sys: System,
    ) -> ConnectSignInView {
        live::configure(sys);
        connect::begin(relay, clerk, client_id).await
    }
    pub async fn open_connect_browser(url: String) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        return connect::browser::open(url).await;
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = url;
            false
        }
    }
    pub async fn finish_connect_sign_in(attempt_id: u32) -> ActionResult {
        connect::finish(attempt_id).await
    }
    pub fn cancel_connect_sign_in(attempt_id: u32) {
        connect::cancel(attempt_id)
    }
    pub async fn sign_out_connect() -> ActionResult {
        connect::sign_out().await
    }
    pub async fn list_connect_environments() -> ConnectListView {
        connect::list().await
    }
    pub async fn list_connect_host_requests() -> ConnectHostRequestsView {
        host_requests::list().await
    }
    pub async fn approve_connect_host_request(request: ConnectHostRequestView) -> ActionResult {
        host_requests::decide(request, true).await
    }
    pub async fn reject_connect_host_request(request: ConnectHostRequestView) -> ActionResult {
        host_requests::decide(request, false).await
    }
    pub async fn unlink_discovered_environment(env_id: String) -> ActionResult {
        connect::unlink_discovered(env_id).await
    }
    pub async fn check_connect_environment(env_id: String) -> ActionResult {
        connect::check(env_id).await
    }
    pub async fn connect_environment(
        env_id: String,
        device_name: String,
        ask: bool,
    ) -> ActionResult {
        connect::join(env_id, device_name, ask).await
    }
    pub async fn connect_host(env_id: String) -> ConnectHostView {
        connect::host(&env_id, HostAction::Status).await
    }
    pub async fn wait_connect_host(env_id: String, revision: String) -> ConnectHostView {
        connect::wait(&env_id, revision).await
    }
    pub async fn link_connect_host(env_id: String) -> ConnectHostView {
        connect::link_host(&env_id).await
    }
    pub async fn unlink_connect_host(env_id: String) -> ConnectHostView {
        connect::unlink_host(&env_id).await
    }
    pub async fn release_connect_host(env_id: String) {
        connect::release_host(&env_id).await;
    }
    pub async fn leave_connect_route(env_id: String) -> ActionResult {
        connect::leave_route(&env_id).await
    }
    pub async fn set_connect_approval(env_id: String, required: bool) -> ConnectHostView {
        connect::host(&env_id, HostAction::Policy { required }).await
    }
    pub async fn approve_connect_device(env_id: String, key: String) -> ConnectHostView {
        connect::host(&env_id, HostAction::Approve { key }).await
    }
    pub async fn deny_connect_device(env_id: String, key: String) -> ConnectHostView {
        connect::host(&env_id, HostAction::Deny { key }).await
    }
    pub async fn device_code() -> Option<String> {
        connect::device_code().await
    }
    pub fn plain_context_text(text: String) -> String {
        s1_protocol::context::plain_context_text(&text).into_owned()
    }

    pub fn can_connect() -> bool {
        cfg!(not(target_arch = "wasm32"))
    }

    pub fn local_environment_enabled() -> bool {
        live::local_environment_enabled()
    }

    pub async fn set_local_environment_enabled(enabled: bool) -> ActionResult {
        live::set_local_enabled(enabled).await
    }

    pub async fn close_ssh_tunnels() {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = live::remote::offload(s1_client_core::net::remote::ssh::close_all()).await;
    }

    pub async fn stop_local_for_quit() -> ActionResult {
        #[cfg(not(target_arch = "wasm32"))]
        return live::stop_local_for_quit().await;
        #[cfg(target_arch = "wasm32")]
        ActionResult::failed(FailureCode::Unsupported)
    }

    pub async fn refresh_environments() -> ActionResult {
        live::remote::reconcile(true).await
    }
    pub async fn restore_environments(expects_primary: Option<bool>, sys: System) -> ActionResult {
        live::configure(sys);
        background::serve();
        if let Err(code) = crate::state::begin_discovery(expects_primary) {
            return ActionResult::failed(code);
        }
        connect::refresh_discovery();
        live::remote::restore().await
    }
    pub async fn pair_environment(raw_link: String, sys: System) -> PairingPreview {
        live::configure(sys);
        live::remote::preview(raw_link, None, None).await
    }
    pub fn open_pairing_url(raw: String) -> Option<IncomingPairing> {
        live::remote::open_incoming(&raw)
    }
    pub async fn preview_pairing(
        address_or_link: String,
        code: Option<String>,
        expected_env_id: Option<String>,
        sys: System,
    ) -> PairingPreview {
        live::configure(sys);
        live::remote::preview(address_or_link, code, expected_env_id).await
    }
    pub fn on_ssh_prompts(#[args(prompts)] listener: Callback<Vec<SshPromptView>>) -> Stop {
        live::remote::listen_ssh(listener)
    }

    pub fn on_ssh_stage(#[args(stage)] listener: Callback<Option<SshStage>>) -> Stop {
        live::remote::listen_ssh_stage(listener)
    }

    pub fn answer_ssh_prompt(id: String, answer: Option<String>, keep: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use s1_client_core::net::remote::ssh;
            ssh::answer(&id, answer.map(|value| ssh::Answer { value, keep }));
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (id, answer, keep);
    }

    pub fn cancel_ssh_preview() {
        live::remote::cancel_ssh_preview();
    }

    pub async fn preview_ssh_pairing(
        target: String,
        user: String,
        port: String,
        expected_env_id: Option<String>,
        sys: System,
    ) -> PairingPreview {
        live::configure(sys);
        live::remote::preview_ssh(target, user, port, expected_env_id).await
    }
    pub async fn ssh_hosts() -> Vec<String> {
        live::remote::ssh_hosts().await
    }
    pub async fn rename_environment(env_id: String, name: String) -> ActionResult {
        let access = crate::state::rename_access(&env_id);
        actions::done_without_detail(match access.allowed() {
            Ok(()) => {
                let change = SettingsUpdateParams {
                    environment_name: Some(name),
                    ..Default::default()
                };
                actions::save_settings(&env_id, change).await
            }
            Err(code) => Err(FailureCode::from(code).into()),
        })
    }
    pub async fn set_environment_pinned(env_id: String, pinned: bool) -> ActionResult {
        live::remote::set_pinned(env_id, pinned).await
    }
    pub async fn set_environment_enabled(env_id: String, enabled: bool) -> ActionResult {
        live::remote::edit(
            env_id,
            s1_client_core::net::remote::CatalogEdit::Enabled(enabled),
        )
        .await
    }
    pub async fn set_environment_ssh_alias(env_id: String, alias: Option<String>) -> ActionResult {
        live::remote::edit(
            env_id,
            s1_client_core::net::remote::CatalogEdit::SshAlias(alias),
        )
        .await
    }
    pub async fn reorder_environment_routes(
        env_id: String,
        route_ids: Vec<String>,
    ) -> ActionResult {
        live::remote::edit(
            env_id,
            s1_client_core::net::remote::CatalogEdit::Order(route_ids),
        )
        .await
    }
    pub async fn stop_environment_routes(env_id: String, route_ids: Vec<String>) -> ActionResult {
        live::remote::edit(
            env_id,
            s1_client_core::net::remote::CatalogEdit::Stop(route_ids),
        )
        .await
    }
    pub async fn remove_environment_route(env_id: String, route_id: String) -> ActionResult {
        live::remote::edit(
            env_id,
            s1_client_core::net::remote::CatalogEdit::RemoveRoute(route_id),
        )
        .await
    }
    pub async fn confirm_pairing(
        attempt_id: String,
        device_name: String,
        access: crate::computers::ComputerAccess,
    ) -> ActionResult {
        live::remote::confirm(attempt_id, device_name, access).await
    }
    pub fn cancel_pairing(attempt_id: String) {
        live::remote::cancel(&attempt_id)
    }
    pub fn install_browser_host(page: String, #[args(request)] callback: Callback<BrowserRequest>) {
        #[cfg(target_arch = "wasm32")]
        {
            live::name_page(page);
            live::browser_host::install(callback);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (page, callback);
    }
    pub fn browser_host_result(id: u32, value: Option<String>) {
        #[cfg(target_arch = "wasm32")]
        live::browser_host::result(id, value);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (id, value);
    }
    pub fn wake_connections(online: bool, resumed: bool, _cx: &mut ModuleCx) {
        live::remote::wake_system(online, resumed);
        if online {
            connect::refresh_discovery();
            updates::woke();
        }
    }
    pub fn refresh_connect_discovery(_cx: &mut ModuleCx) {
        connect::focus_discovery();
    }
    pub fn set_network_available(online: bool, _cx: &mut ModuleCx) {
        live::remote::network(online);
    }
    pub fn retry_environment(env_id: String) -> ActionResult {
        #[cfg(not(target_arch = "wasm32"))]
        if env_id == crate::state::LOCAL {
            return live::retry_local();
        }
        live::remote::retry(&env_id)
    }
    pub fn place_for_route(env_id: String, network: RouteNetwork, connect: bool) -> u32 {
        live::remote::place_for(&env_id, network.into(), connect)
    }
    pub fn check_environment_routes(env_id: String) {
        live::remote::survey(&env_id);
    }
    pub async fn forget_environment(env_id: String) -> ActionResult {
        live::remote::forget(env_id).await
    }

    pub async fn set_network_access(env_id: String, enabled: bool) -> ActionResult {
        match rpc::call::<s1_protocol::ops::NetworkAccessConfigure>(
            &env_id,
            &s1_protocol::remote::NetworkAccessOptions { enabled },
        )
        .await
        {
            Ok(_) => actions::restart_daemon(&env_id).await,
            Err(e) => ActionResult::failed(e.code),
        }
    }
    pub async fn set_tailscale_serve(
        env_id: String,
        enabled: bool,
        port: Option<u32>,
    ) -> ActionResult {
        let port = match port.map(u16::try_from).transpose() {
            Ok(p) => p,
            Err(_) => return ActionResult::failed(FailureCode::InvalidParams),
        };
        match rpc::call::<s1_protocol::ops::ServeConfigure>(
            &env_id,
            &s1_protocol::remote::ServeOptions { enabled, port },
        )
        .await
        {
            Ok(_) => ActionResult::ok(),
            Err(e) => {
                let detail = e.text("reason").map(str::to_owned);
                ActionResult {
                    detail,
                    ..ActionResult::failed(e.code)
                }
            }
        }
    }
    pub fn on_linked_thread(
        source: String,
        environment: String,
        thread: String,
        #[args(page)] listener: Callback<LinkedThreadView>,
    ) -> Stop {
        peers::reading::watch(&source, environment, thread, listener)
    }

    pub fn earlier_linked_thread(key: String) -> bool {
        peers::reading::earlier(&key)
    }

    pub async fn move_options(
        env_id: String,
        thread_id: String,
        card: Option<String>,
    ) -> MoveOptions {
        peers::handoff::options(&env_id, thread_id, card).await
    }

    pub fn recent_move_options(
        env_id: String,
        thread_id: String,
        card: bool,
    ) -> Option<RecentMove> {
        peers::handoff::recent(&env_id, &thread_id, card)
    }

    pub async fn decide_move(env_id: String, thread_id: String, input: MoveInput) -> MoveResult {
        peers::handoff::decide(&env_id, thread_id, input).await
    }

    pub async fn answer_link_request(
        env_id: String,
        thread_id: String,
        item_id: String,
        target: Option<String>,
    ) -> ActionResult {
        use s1_protocol::peer::{Answer, Decision};
        let params = Answer {
            thread_id: ThreadId::from_raw(thread_id),
            item_id: s1_protocol::ids::ItemId::from_raw(item_id),
            decision: target.map_or(Decision::Decline, |environment_id| Decision::UseExisting {
                environment_id,
            }),
        };
        actions::perform::<s1_protocol::ops::PeerAnswer>(&env_id, &params).await
    }

    pub async fn pair_through_peer(
        source: String,
        target: String,
        label: String,
    ) -> PairingPreview {
        peers::pair(source, target, label).await
    }
    pub async fn machine_names(source: String) -> MachineNamesView {
        peers::names(&source).await
    }

    pub async fn peer_links(source: String) -> PeerListView {
        peers::list(&source).await
    }
    pub async fn preview_peer(
        source: String,
        targets: Vec<String>,
        access: PeerAccess,
        renew: bool,
    ) -> PeerPreviewView {
        peers::preview(&source, targets, access, renew).await
    }
    pub async fn link_peer(
        source: String,
        target: String,
        access: PeerAccess,
        back: bool,
        via: Option<String>,
        renew: bool,
        allow_lan: bool,
    ) -> PeerOutcome {
        let options = s1_client_core::net::peers::LinkOptions { renew, allow_lan };
        peers::link(&source, &target, access, back, via, options).await
    }
    pub fn peer_link_uses_lan(address: String) -> bool {
        s1_client_core::net::peers::manual_uses_lan(&address)
    }
    pub async fn link_peer_with_code(
        source: String,
        address: String,
        code: String,
        access: PeerAccess,
        expected: Option<String>,
        renew: bool,
        allow_lan: bool,
    ) -> PeerOutcome {
        let options = s1_client_core::net::peers::LinkOptions { renew, allow_lan };
        peers::manual(&source, &address, &code, access, expected, options).await
    }
    pub async fn unlink_peer(source: String, target: String, grant_id: String) -> PeerRemoval {
        peers::remove(&source, target, grant_id).await
    }

    pub async fn host_access(env_id: String) -> HostAccessView {
        access::snapshot(&env_id).await
    }
    pub async fn invite_computer() -> IssuedPairingLink {
        access::invite_computer().await
    }
    pub async fn wait_for_computer(id: String) -> ActionResult {
        crate::computers::wait(id).await
    }
    pub async fn set_tailnet_access(env_id: String, enabled: bool) -> ActionResult {
        access::set_tailnet(&env_id, enabled).await
    }
    pub fn toggle_pairing_scope(
        held: Vec<PairingScope>,
        selected: Vec<PairingScope>,
        scope: PairingScope,
        enabled: bool,
    ) -> Vec<PairingScope> {
        access::toggle_scope(held, selected, scope, enabled)
    }

    pub async fn create_pairing_link(
        env_id: String,
        options: CreatePairingOptions,
    ) -> IssuedPairingLink {
        access::issue(&env_id, options).await
    }
    pub async fn revoke_pairing_link(env_id: String, id: String) -> ActionResult {
        actions::perform::<s1_protocol::ops::PairRevoke>(
            &env_id,
            &s1_protocol::remote::DeviceRef { id },
        )
        .await
    }
    pub async fn revoke_authorized_client(
        env_id: String,
        id: String,
        session_only: bool,
    ) -> ActionResult {
        use s1_protocol::remote::SessionRevocation;
        let target = if session_only {
            SessionRevocation::Session { session_id: id }
        } else {
            SessionRevocation::Device { id }
        };
        actions::perform::<s1_protocol::ops::SessionRevoke>(&env_id, &target).await
    }
    pub async fn remove_device(env_id: String, id: String) -> ActionResult {
        access::remove_device(&env_id, id).await
    }
    pub async fn set_device_access(
        env_id: String,
        id: String,
        scopes: Vec<PairingScope>,
    ) -> ActionResult {
        access::set_device_access(&env_id, id, scopes).await
    }
    pub async fn set_sharing(env_id: String, enabled: bool) -> ActionResult {
        access::share(&env_id, Some(enabled), None).await
    }
    pub async fn set_agent_policy(env_id: String, policy: AgentPolicy) -> ActionResult {
        access::share(&env_id, None, Some(policy)).await
    }
    pub fn request_access(env_id: String) -> ActionResult {
        live::remote::request(&env_id)
    }
    pub fn introduce_device(name: String) {
        s1_client_core::net::remote::introduce(&name);
    }
    pub async fn revoke_other_clients(env_id: String) -> ActionResult {
        actions::perform::<s1_protocol::ops::OtherSessionsRevoke>(&env_id, &Empty {}).await
    }

    pub fn environments() -> Vec<EnvironmentView> {
        topics::environment_list()
    }

    pub fn on_environments(
        #[args(environments)] listener: Callback<Vec<EnvironmentView>>,
        sys: System,
    ) -> Stop {
        live::configure(sys);
        topics::listen(|s| &mut s.environments, (), listener)
    }

    pub fn projects(env_id: String) -> Vec<ProjectView> {
        topics::project_list(&env_id)
    }

    pub fn project_groups() -> Vec<ProjectGroupView> {
        topics::project_groups()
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
        #[args(update)] listener: Callback<ThreadListUpdate>,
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

    pub fn picker_selection_in(
        env_id: String,
        agent_id: String,
        model_id: Option<String>,
        current: Option<ModelSelectionView>,
    ) -> ModelSelectionView {
        let current = current.map(s1_protocol::model_selection::ModelSelection::from);
        crate::state::with_store(&env_id, |store| {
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

    pub fn new_thread_selection_in(
        env_id: String,
        project_id: Option<String>,
        forced_agent: Option<String>,
        carried: Option<ModelSelectionView>,
    ) -> Option<ModelSelectionView> {
        let carried = carried.map(Into::into);
        crate::state::with_store(&env_id, |store| {
            let env = store.env();
            let project_agent = project_id.as_deref().and_then(|id| {
                env.projects()
                    .find(|project| project.project_id.as_str() == id)
                    .and_then(|project| project.default_agent_id.as_deref())
            });
            s1_client_core::model_picker::new_thread_selection(
                env.settings(),
                env.agents(),
                project_agent,
                forced_agent.as_deref(),
                carried.as_ref(),
            )
            .map(Into::into)
        })
        .flatten()
    }

    pub fn new_thread_permission(env_id: String, project_id: Option<String>) -> PermissionMode {
        crate::state::with_store(&env_id, |store| {
            let settings = store.env().settings();
            project_id.map_or_else(
                || settings.permission_mode(),
                |id| settings.project_permission_mode(&ProjectId::from_raw(id)),
            )
        })
        .unwrap_or(s1_protocol::permission::PermissionMode::ApprovalRequired)
        .into()
    }

    pub fn project_follow_up(env_id: String, project_id: String) -> FollowUp {
        crate::state::with_store(&env_id, |store| {
            store
                .env()
                .settings()
                .project_follow_up(&ProjectId::from_raw(project_id))
        })
        .unwrap_or_default()
        .into()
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
        actions::done(actions::save_settings(&env_id, params).await)
    }

    pub fn app_version() -> String {
        updates::VERSION.to_owned()
    }

    pub fn newer_than_app(version: String) -> bool {
        updates::newer_than_app(&version)
    }

    pub fn updates() -> UpdatesView {
        updates::view()
    }

    pub fn on_updates(listener: Callback<UpdatesView>) -> Stop {
        topics::listen(|topics| &mut topics.updates, (), listener)
    }

    pub fn check_updates(_cx: &mut ModuleCx) {
        updates::check();
    }

    pub fn start_updates(keys: Vec<String>, _cx: &mut ModuleCx) -> ActionResult {
        updates::start(&keys)
    }

    pub async fn update_agents(env_id: Option<String>, agent_id: Option<String>) -> ActionResult {
        updates::update_agents(env_id, agent_id).await
    }

    pub fn retry_updates(id: u32, _cx: &mut ModuleCx) -> ActionResult {
        updates::resume(id, None)
    }

    pub fn install_updates(id: u32, interrupted: u32, _cx: &mut ModuleCx) -> ActionResult {
        updates::resume(id, Some(interrupted))
    }

    pub fn dismiss_updates(_cx: &mut ModuleCx) {
        updates::dismiss();
    }

    pub fn install_app_updater(
        can_switch_channel: bool,
        upgraded_to: Option<String>,
        desktop_not_applied: Option<String>,
        driver: Callback<AppUpdateOp>,
        _cx: &mut ModuleCx,
    ) {
        updates::install_app_updater(can_switch_channel, upgraded_to, desktop_not_applied, driver);
    }

    pub fn set_update_channel(channel: UpdateChannel, _cx: &mut ModuleCx) -> ActionResult {
        updates::set_channel(channel)
    }

    pub fn report_app_update(
        id: u32,
        offer: Option<AppUpdateOffer>,
        failure: Option<UpdateFailureKind>,
        _cx: &mut ModuleCx,
    ) {
        updates::report_app_check(id, offer, failure);
    }

    pub fn report_app_progress(id: u32, percent: Option<u32>, _cx: &mut ModuleCx) {
        updates::report_app_progress(id, percent);
    }

    pub fn finish_app_update_op(
        id: u32,
        ok: bool,
        failure: Option<UpdateFailureKind>,
        _cx: &mut ModuleCx,
    ) {
        updates::finish_app_op(id, ok, failure);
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
        actions::done(actions::save_settings(&env_id, params).await)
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

    pub async fn search_source_repositories(env_id: String, query: String) -> RepositorySearchView {
        source_control::search_repositories(&env_id, query).await
    }

    pub async fn browse_folders(env_id: String, partial_path: String) -> FolderBrowseView {
        workbench::browse_folders(&env_id, partial_path).await
    }

    pub async fn create_named_project(
        env_id: String,
        name: String,
        path: Option<String>,
        tracked_folders: Vec<TrackedFolderView>,
    ) -> NewProjectView {
        let folders = TrackedFolderView::into_folders(tracked_folders);
        source_control::create_project(&env_id, name, path, folders).await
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

    pub async fn acp_registry_prepare_in(
        env_id: String,
        agent_id: String,
        version: String,
        distribution: RegistryDistribution,
        install: bool,
    ) -> Option<RegistryFailure> {
        acp_registry::prepare(&env_id, agent_id, version, distribution, install).await
    }

    pub async fn acp_registry(env_id: String) -> RegistryCatalogView {
        acp_registry::list(env_id).await
    }

    pub fn recent_acp_registry(env_id: String) -> Option<RecentRegistry> {
        RecentRegistry::get(env_id)
    }

    pub fn search_acp_registry(
        agents: Vec<RegistryAgentView>,
        query: String,
    ) -> Vec<RegistryAgentView> {
        acp_registry::search(agents, &query)
    }

    pub async fn refresh_agents(env_id: String) -> ActionResult {
        actions::perform::<AgentRefresh>(&env_id, &AgentRefreshParams::default()).await
    }

    pub async fn check_agent_setup(env_id: String) -> ActionResult {
        actions::perform::<AgentRefresh>(
            &env_id,
            &AgentRefreshParams {
                limits_only: true,
                fresh: false,
                setup: true,
            },
        )
        .await
    }

    pub async fn refresh_usage_limits(env_id: String, fresh: bool) -> ActionResult {
        actions::perform::<AgentRefresh>(
            &env_id,
            &AgentRefreshParams {
                limits_only: true,
                fresh,
                setup: false,
            },
        )
        .await
    }

    pub async fn refresh_provider(env_id: String, instance_id: String) -> ActionResult {
        let params = ProviderRefreshParams { instance_id };
        actions::perform::<ProviderRefresh>(&env_id, &params).await
    }

    pub async fn daemon_info(env_id: String) -> Option<DaemonInfoView> {
        actions::daemon_info(&env_id).await
    }

    pub async fn restart_daemon(env_id: String) -> ActionResult {
        actions::restart_daemon(&env_id).await
    }

    pub async fn reveal_path(path: String) -> bool {
        #[cfg(windows)]
        let path = path.replace('/', "\\");
        nsh_core::prelude::reveal_path(path).await.is_ok()
    }

    pub fn approvals() -> Vec<ApprovalView> {
        topics::approval_list()
    }

    pub fn on_approvals(#[args(approvals)] listener: Callback<Vec<ApprovalView>>) -> Stop {
        topics::listen(|s| &mut s.approvals, (), listener)
    }

    pub fn thread_items(env_id: String, thread_id: String) -> topics::TimelineUpdate {
        topics::open_items(&env_id, &thread_id)
    }

    pub fn retry_thread(env_id: String, thread_id: String) {
        live::unwatch(&env_id, &thread_id);
        live::watch(&env_id, &thread_id);
    }

    pub fn on_thread_items(
        env_id: String,
        thread_id: String,
        #[args(update)] listener: Callback<topics::TimelineUpdate>,
    ) -> Stop {
        topics::listen_items((env_id, thread_id), listener)
    }

    pub fn on_thread_load_error(
        env_id: String,
        thread_id: String,
        #[args(code)] listener: Callback<FailureCode>,
    ) -> Stop {
        topics::listen(|s| &mut s.thread_errors, (env_id, thread_id), listener)
    }

    pub fn has_older(env_id: String, thread_id: String) -> bool {
        live::has_more(&env_id, &thread_id)
    }

    pub fn item(env_id: String, thread_id: String, item_id: String) -> Option<ItemSnapshot> {
        topics::item_snapshot(
            &env_id,
            &ThreadId::from_raw(thread_id),
            &ItemId::from_raw(item_id),
        )
    }

    pub fn web_opened(#[args(frame)] send: Callback<String>, sys: System, _cx: &mut ModuleCx) {
        live::configure(sys);
        background::serve();
        live::remote::start_restore();
        #[cfg(target_arch = "wasm32")]
        live::opened(send);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = send;
    }

    pub fn web_received(frame: String, _cx: &mut ModuleCx) {
        #[cfg(target_arch = "wasm32")]
        live::receive(&frame);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = frame;
    }

    pub fn web_closed(_cx: &mut ModuleCx) {
        #[cfg(target_arch = "wasm32")]
        live::closed();
    }

    pub fn connect_local(sys: System, _cx: &mut ModuleCx) -> ActionResult {
        live::configure(sys);
        background::serve();
        live::remote::start_restore();
        #[cfg(not(target_arch = "wasm32"))]
        return live::connect_local();
        #[cfg(target_arch = "wasm32")]
        ActionResult::failed(FailureCode::LiveUnavailable)
    }

    pub async fn pick_folder(title: String) -> Option<String> {
        file_dialog()
            .title(title)
            .open_folder()
            .await
            .inspect_err(|error| eprintln!("Could not open the folder picker: {error}"))
            .ok()?
            .map(|path| path.display().to_string())
    }

    pub async fn pick_file_uris() -> Option<Vec<String>> {
        #[cfg(target_arch = "wasm32")]
        return None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let paths = file_dialog()
                .open_files()
                .await
                .inspect_err(|error| eprintln!("Could not open the file picker: {error}"))
                .ok()?;
            let uris = paths
                .iter()
                .filter_map(|path| s1_client_core::attachment::uri_of_path(path));
            Some(uris.collect())
        }
    }

    pub async fn create_project(
        env_id: String,
        workspace_root: String,
        name: Option<String>,
        tracked_folders: Vec<TrackedFolderView>,
        repository_key: Option<String>,
    ) -> ActionResult {
        let folders = TrackedFolderView::into_folders(tracked_folders);
        actions::created(
            actions::create_project(&env_id, workspace_root, name, folders, repository_key).await,
        )
    }

    pub async fn start_project_clone(
        env_id: String,
        remote_url: String,
        destination_path: String,
        title: String,
        created_at: f64,
        tracked_folders: Vec<TrackedFolderView>,
    ) -> ActionResult {
        let input = ProjectCloneStartParams {
            project_id: ProjectId::from_raw(format!(
                "{}{}",
                ProjectId::PREFIX,
                live::client_msg_id()
            )),
            title,
            created_at: created_at as s1_protocol::Timestamp,
            remote_url,
            destination_path,
            protocol: None,
            tracked_folders: TrackedFolderView::into_folders(tracked_folders),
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

    pub fn delivering(env_id: String, thread_id: String) -> bool {
        let id = ThreadId::from_raw(thread_id);
        crate::state::with_store(&env_id, |store| {
            store
                .thread(&id)
                .is_some_and(|thread| !thread.outbox.is_empty())
        })
        .unwrap_or(false)
    }

    pub fn launch_key(env_id: String) -> Option<String> {
        actions::reliable(&env_id).then(|| live::client_msg_id().into_string())
    }

    pub async fn create_thread_with_options(
        env_id: String,
        project_id: String,
        agent_id: String,
        options: ThreadOptions,
    ) -> ActionResult {
        actions::created(actions::create_thread(&env_id, project_id, agent_id, options).await)
    }

    pub fn supports_workstreams(env_id: String) -> bool {
        actions::capabilities(&env_id).workstreams
    }

    pub async fn create_workstream(
        env_id: String,
        project_id: String,
        agent_id: String,
        start: WorkstreamStart,
        options: ThreadOptions,
    ) -> ActionResult {
        actions::created(
            actions::create_workstream(&env_id, project_id, agent_id, start, options).await,
        )
    }

    pub async fn update_workstream(
        env_id: String,
        thread_id: String,
        patch: WorkstreamPatch,
    ) -> ActionResult {
        actions::done(workstream::update(&env_id, thread_id, patch).await)
    }

    pub fn workstream_book(env_id: String, thread_id: String) -> WorkstreamBookView {
        workstream::view(&env_id, &ThreadId::from_raw(thread_id))
    }

    pub fn on_workstream(
        env_id: String,
        thread_id: String,
        #[args(book)] listener: Callback<WorkstreamBookView>,
    ) -> Stop {
        workstream::listen(env_id, thread_id, listener)
    }

    pub async fn write_workstream_brief(
        env_id: String,
        thread_id: String,
        text: String,
    ) -> ActionResult {
        actions::done(workstream::write_brief(&env_id, thread_id, text).await)
    }

    pub async fn read_workstream_memory(
        env_id: String,
        thread_id: String,
        name: String,
    ) -> MemoryTextView {
        workstream::read_memory(&env_id, thread_id, name).await
    }

    pub async fn remember_in_workstream(
        env_id: String,
        thread_id: String,
        text: String,
    ) -> ActionResult {
        let edit = MemoryEdit::Remember { text };
        actions::done(workstream::edit_memory(&env_id, thread_id, edit).await)
    }

    pub async fn forget_in_workstream(
        env_id: String,
        thread_id: String,
        text: String,
    ) -> ActionResult {
        let edit = MemoryEdit::Forget { text };
        actions::done(workstream::edit_memory(&env_id, thread_id, edit).await)
    }

    pub async fn undo_workstream_note(env_id: String, thread_id: String, id: f64) -> ActionResult {
        let edit = MemoryEdit::Undo { id: id as u64 };
        actions::done(workstream::edit_memory(&env_id, thread_id, edit).await)
    }

    pub async fn write_workstream_memory(
        env_id: String,
        thread_id: String,
        name: String,
        before: String,
        text: String,
    ) -> ActionResult {
        let edit = MemoryEdit::Write { name, before, text };
        actions::done(workstream::edit_memory(&env_id, thread_id, edit).await)
    }

    pub async fn remove_workstream_memory(
        env_id: String,
        thread_id: String,
        name: String,
    ) -> ActionResult {
        let edit = MemoryEdit::Remove { name };
        actions::done(workstream::edit_memory(&env_id, thread_id, edit).await)
    }

    pub async fn make_workstream_folder(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> ActionResult {
        let edit = FileEdit::Folder { path };
        actions::done(workstream::edit_file(&env_id, thread_id, edit).await)
    }

    pub async fn move_workstream_file(
        env_id: String,
        thread_id: String,
        path: String,
        to: String,
    ) -> ActionResult {
        let edit = FileEdit::Move { path, to };
        actions::done(workstream::edit_file(&env_id, thread_id, edit).await)
    }

    pub async fn pin_workstream_file(
        env_id: String,
        thread_id: String,
        path: String,
        pinned: bool,
    ) -> ActionResult {
        let edit = FileEdit::Pin { path, pinned };
        actions::done(workstream::edit_file(&env_id, thread_id, edit).await)
    }

    pub async fn remove_workstream_file(
        env_id: String,
        thread_id: String,
        path: String,
    ) -> ActionResult {
        let edit = FileEdit::Remove { path };
        actions::done(workstream::edit_file(&env_id, thread_id, edit).await)
    }

    pub async fn reply_to_post(
        env_id: String,
        thread_id: String,
        post_id: String,
        text: String,
    ) -> ActionResult {
        let edit = PostEdit::Reply { text };
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn pick_post_option(
        env_id: String,
        thread_id: String,
        post_id: String,
        option: u32,
    ) -> ActionResult {
        let edit = PostEdit::Pick { option };
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn vote_post(
        env_id: String,
        thread_id: String,
        post_id: String,
        vote: Option<PostVote>,
    ) -> ActionResult {
        let edit = PostEdit::Vote {
            vote: vote.map(Into::into),
        };
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn take_post_step(
        env_id: String,
        thread_id: String,
        post_id: String,
        text: String,
    ) -> ActionResult {
        let edit = PostEdit::Step { text };
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn open_post(env_id: String, thread_id: String, post_id: String) -> ActionResult {
        let edit = PostEdit::Opened;
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn remove_post(env_id: String, thread_id: String, post_id: String) -> ActionResult {
        let edit = PostEdit::Remove;
        actions::done(workstream::edit_post(&env_id, thread_id, post_id, edit).await)
    }

    pub async fn show_more_posts(env_id: String, thread_id: String) -> ActionResult {
        actions::done(workstream::show_more(&env_id, thread_id).await)
    }

    pub async fn switch_watch(
        env_id: String,
        thread_id: String,
        watch_id: String,
        enabled: bool,
    ) -> ActionResult {
        let edit = WatchEdit::Switch {
            watch_id: watch_id.into(),
            enabled,
        };
        actions::done(workstream::edit_watch(&env_id, thread_id, edit).await)
    }

    pub async fn switch_topic(
        env_id: String,
        thread_id: String,
        topic: String,
        enabled: bool,
    ) -> ActionResult {
        actions::done(workstream::switch_topic(&env_id, thread_id, &topic, enabled).await)
    }

    pub async fn see_workstream_feed(env_id: String, thread_id: String, at: f64) -> ActionResult {
        actions::done(workstream::see_posts(&env_id, thread_id, at as i64).await)
    }

    pub async fn save_routine(
        env_id: String,
        thread_id: String,
        routine_id: Option<String>,
        change: RoutineChange,
    ) -> ActionResult {
        actions::done(workstream::save_routine(&env_id, thread_id, routine_id, change).await)
    }

    pub async fn run_routine(
        env_id: String,
        thread_id: String,
        routine_id: String,
    ) -> ActionResult {
        let edit = RoutineEdit::Run {
            routine_id: routine_id.into(),
        };
        actions::done(workstream::edit_routine(&env_id, thread_id, edit).await)
    }

    pub async fn remove_routine(
        env_id: String,
        thread_id: String,
        routine_id: String,
    ) -> ActionResult {
        let edit = RoutineEdit::Remove {
            routine_id: routine_id.into(),
        };
        actions::done(workstream::edit_routine(&env_id, thread_id, edit).await)
    }

    pub fn add_workstream_files(
        env_id: String,
        thread_id: String,
        folder: Option<String>,
        files: Vec<AttachmentInput>,
    ) -> Vec<RejectedAttachment> {
        workstream::add_files(&env_id, thread_id, folder.as_ref(), files)
    }

    pub fn add_workstream_uris(
        env_id: String,
        thread_id: String,
        folder: Option<String>,
        uris: Vec<String>,
    ) -> Vec<RejectedAttachment> {
        workstream::add_uris(&env_id, thread_id, folder.as_ref(), &uris)
    }

    pub fn dismiss_workstream_upload(id: String) {
        workstream::dismiss(&id);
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

    pub async fn dismiss_question(
        env_id: String,
        thread_id: String,
        request_id: String,
    ) -> ActionResult {
        let params = QuestionDismissParams {
            thread_id: ThreadId::from_raw(thread_id),
            request_id: RequestId::from_raw(request_id),
        };
        actions::perform::<QuestionDismiss>(&env_id, &params).await
    }

    pub fn supports_project_asks(env_id: String) -> bool {
        actions::capabilities(&env_id).project_asks
    }

    pub fn supports_work_models(env_id: String) -> bool {
        actions::capabilities(&env_id).work_models
    }

    pub fn supports_project_tasks(env_id: String) -> bool {
        actions::capabilities(&env_id).project_tasks
    }

    pub fn supports_post_sources(env_id: String) -> bool {
        actions::capabilities(&env_id).post_sources
    }

    pub fn supports_project_opening(env_id: String) -> bool {
        actions::capabilities(&env_id).project_opening
    }

    pub fn project_task_page(
        env_id: String,
        thread_id: String,
        task_id: String,
    ) -> Option<TaskPageView> {
        tasks::page(
            &env_id,
            &ThreadId::from_raw(thread_id),
            &ProjectTaskId::from_raw(task_id),
        )
    }

    pub fn new_project_task_id() -> String {
        ProjectTaskId::made_by(&live::client_msg_id()).into_string()
    }

    pub async fn create_project_task(
        env_id: String,
        thread_id: String,
        task_id: String,
        text: String,
        start: bool,
    ) -> ActionResult {
        let edit = TaskEdit::Create {
            task_id: task_id.into(),
            text,
            start,
        };
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub async fn rename_project_task(
        env_id: String,
        thread_id: String,
        task_id: String,
        title: String,
    ) -> ActionResult {
        let edit = TaskEdit::Write {
            task_id: task_id.into(),
            title: Some(title),
            body: None,
        };
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub async fn write_project_task(
        env_id: String,
        thread_id: String,
        task_id: String,
        before: String,
        text: String,
    ) -> ActionResult {
        let edit = TaskEdit::Write {
            task_id: task_id.into(),
            title: None,
            body: Some(BodyEdit { before, text }),
        };
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub async fn start_project_tasks(
        env_id: String,
        thread_id: String,
        task_ids: Vec<String>,
    ) -> ActionResult {
        let edit = TaskEdit::Start {
            task_ids: task_ids.into_iter().map(Into::into).collect(),
        };
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub async fn answer_project_task(
        env_id: String,
        thread_id: String,
        task_id: String,
        text: String,
    ) -> ActionResult {
        let edit = TaskEdit::Answer {
            task_id: task_id.into(),
            text,
        };
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub async fn move_project_task(
        env_id: String,
        thread_id: String,
        task_id: String,
        step: TaskStep,
    ) -> ActionResult {
        let edit = step.edit(task_id.into());
        actions::done(tasks::change(&env_id, thread_id, edit).await)
    }

    pub fn ask_card(source: String) -> String {
        s1_protocol::workstream::ask::card_for(&source).into_string()
    }

    pub async fn answer_ask(
        env_id: String,
        thread_id: String,
        item_id: String,
        answers: Vec<AnswerView>,
    ) -> ActionResult {
        let reply = Reply::Answers(
            answers
                .into_iter()
                .map(|a| (a.question_id, a.values))
                .collect(),
        );
        actions::settle_ask(&env_id, thread_id, item_id, reply).await
    }

    pub async fn decide_ask(
        env_id: String,
        thread_id: String,
        item_id: String,
        decision: Decision,
    ) -> ActionResult {
        let reply = Reply::Decide(decision.into());
        actions::settle_ask(&env_id, thread_id, item_id, reply).await
    }

    pub async fn save_ask_secret(
        env_id: String,
        thread_id: String,
        item_id: String,
        values: Vec<SecretValueView>,
    ) -> ActionResult {
        let values = values.into_iter().map(|entry| (entry.key, entry.value));
        let reply = Reply::Secret(values.collect());
        actions::settle_ask(&env_id, thread_id, item_id, reply).await
    }

    pub async fn skip_ask(env_id: String, thread_id: String, item_id: String) -> ActionResult {
        actions::settle_ask(&env_id, thread_id, item_id, Reply::Skip).await
    }

    pub fn secret_ready(
        env_id: String,
        thread_id: String,
        item_id: String,
        values: Vec<SecretValueView>,
    ) -> bool {
        secret_reply(&env_id, &thread_id, &item_id, values).is_some()
    }

    pub async fn answer_secret(
        env_id: String,
        thread_id: String,
        item_id: String,
        values: Vec<SecretValueView>,
    ) -> ActionResult {
        let Some(answer) = secret_reply(&env_id, &thread_id, &item_id, values) else {
            return ActionResult::failed(FailureCode::InvalidParams);
        };
        let params = SecretAnswerParams {
            thread_id: ThreadId::from_raw(thread_id),
            item_id: ItemId::from_raw(item_id),
            answer,
        };
        actions::perform::<SecretAnswer>(&env_id, &params).await
    }

    pub async fn decline_secret(
        env_id: String,
        thread_id: String,
        item_id: String,
    ) -> ActionResult {
        let params = SecretAnswerParams {
            thread_id: ThreadId::from_raw(thread_id),
            item_id: ItemId::from_raw(item_id),
            answer: SecretReply::Decline,
        };
        actions::perform::<SecretAnswer>(&env_id, &params).await
    }

    pub fn drafts_restore(saved: String) -> drafts::DraftRestore {
        drafts::restore(&saved)
    }

    pub fn move_drafts() -> bool {
        peers::handoff::follow();
        drafts::follow_moves()
    }

    pub fn drafts_snapshot() -> Option<String> {
        drafts::snapshot()
    }

    pub fn draft_key(env_id: String, thread_id: String) -> String {
        drafts::key(&env_id, &thread_id)
    }

    pub fn draft_text(thread_id: String) -> String {
        drafts::text(&thread_id)
    }

    pub fn draft_message(key: String) -> drafts::DraftMessageView {
        drafts::message(&key)
    }

    pub fn draft_edit_message(
        key: String,
        env_id: String,
        thread_id: String,
        item_id: String,
    ) -> bool {
        drafts::edit_message(
            key,
            &env_id,
            ThreadId::from_raw(thread_id),
            ItemId::from_raw(item_id),
        )
    }

    pub fn draft_set_text(thread_id: String, text: String) {
        drafts::set_text(thread_id, text);
    }

    pub fn draft_add_context(thread_id: String, json: String) -> Option<String> {
        drafts::add_context(thread_id, &json)
    }

    pub fn draft_contexts(key: String) -> Vec<SelectionContextView> {
        drafts::contexts(&key)
    }

    pub fn draft_remove_context(key: String, context_id: String) -> bool {
        drafts::remove_context(key, &context_id)
    }

    pub fn supports_result_context(env_id: String) -> bool {
        actions::supports_result_context(&env_id)
    }

    pub fn draft_reference_offsets(thread_id: String, text: String) -> Vec<u32> {
        drafts::reference_offsets(&thread_id, &text)
    }

    pub fn stage_message(
        env_id: String,
        thread_id: String,
        text: String,
        options: MessageOptions,
    ) -> ActionResult {
        actions::done(actions::stage_message(
            &env_id,
            ThreadId::from_raw(thread_id),
            text,
            options,
        ))
    }

    pub fn stage_text(
        env_id: String,
        thread_id: String,
        text: String,
        options: MessageOptions,
    ) -> ActionResult {
        actions::done(actions::stage_text(
            &env_id,
            ThreadId::from_raw(thread_id),
            text,
            options,
        ))
    }

    pub fn retry_message(env_id: String, thread_id: String, item_id: String) -> ActionResult {
        actions::done(actions::retry_message(
            &env_id,
            ThreadId::from_raw(thread_id),
            ItemId::from_raw(item_id),
        ))
    }

    pub fn withdraw_message(
        env_id: String,
        thread_id: String,
        item_id: String,
    ) -> WithdrawnMessage {
        let taken = actions::withdraw_message(
            &env_id,
            ThreadId::from_raw(thread_id),
            ItemId::from_raw(item_id),
        );
        WithdrawnMessage {
            fresh_context: matches!(taken, Ok(true)),
            result: actions::done(taken),
        }
    }

    pub fn on_delivery_failure(
        #[args(failure)] listener: Callback<topics::DeliveryFailure>,
    ) -> Stop {
        topics::listen(|s| &mut s.delivery_failures, (), listener)
    }

    pub fn draft_launch(env_id: String, key: String, launch: String) -> ActionResult {
        actions::done(actions::launch_draft(&env_id, key, launch))
    }

    pub fn draft_set_aside(key: String, id: String) {
        drafts::launch(key, id);
    }

    pub fn draft_hand_over(from: String, to: String, text: String) {
        drafts::hand_over(&from, to, &text);
    }

    pub fn draft_queue(env_id: String, launch: String) -> ActionResult {
        actions::done(actions::queue_launch(&env_id, &launch))
    }

    pub fn draft_started(env_id: String, thread_id: String, launch: String) {
        actions::complete_launch(&env_id, &ThreadId::from_raw(thread_id), &launch, false);
    }

    pub fn draft_return(launch: String) -> bool {
        drafts::return_launch(&launch)
    }

    pub fn draft_rejoin(launch: String) {
        drafts::rejoin_launch(&launch);
    }

    pub fn draft_finish(launch: String) {
        drafts::finish_launch(&launch);
    }

    pub fn stage_initial_message(
        env_id: String,
        thread_id: String,
        launch: String,
        text: String,
        title_seed: String,
        selection: Option<ModelSelectionView>,
    ) -> ActionResult {
        actions::done(actions::stage_initial(
            &env_id,
            ThreadId::from_raw(thread_id),
            &launch,
            text,
            title_seed,
            selection,
        ))
    }

    pub fn on_drafts_changed(#[args(changed)] listener: Callback<bool>) -> Stop {
        topics::listen(|s| &mut s.drafts, (), listener)
    }

    pub fn new_thread_draft_key(env_id: String, checkout: Option<String>) -> String {
        drafts::new_thread_key(&env_id, checkout.as_deref())
    }

    pub fn move_new_thread_draft(from: String, env_id: String, session: Option<String>) -> bool {
        drafts::move_new_thread(&from, &env_id, session.as_deref())
    }

    pub fn draft_attachments(key: String) -> Vec<AttachmentView> {
        drafts::attachment_views(&key)
    }

    pub fn draft_edit_attachments(
        key: String,
        positions: Vec<drafts::AttachmentPosition>,
        removed: Vec<String>,
    ) {
        drafts::edit_attachments(key, positions, removed);
    }

    pub fn draft_attach(
        env_id: String,
        key: String,
        files: Vec<AttachmentInput>,
        allow_files: bool,
    ) -> AttachOutcome {
        attachments::attach(&env_id, &key, files, allow_files)
    }

    pub fn draft_attach_files(
        env_id: String,
        key: String,
        uris: Vec<String>,
        allow_files: bool,
    ) -> AttachOutcome {
        attachments::attach_uris(&env_id, &key, &uris, allow_files)
    }

    pub fn draft_supply(id: String, data: Option<Vec<u8>>) {
        attachments::supply(&id, data);
    }

    pub fn upload(id: String) -> Option<UploadView> {
        uploads::view(&id)
    }

    pub fn on_upload(id: String, #[args(upload)] listener: Callback<UploadView>) -> Stop {
        topics::listen(|s| &mut s.upload, id, listener)
    }

    pub fn retry_upload(id: String) {
        uploads::retry(&id);
    }

    pub fn attachment_image_key(
        env_id: String,
        thread_id: Option<String>,
        attachment_id: String,
    ) -> String {
        reads::attachment_key(&env_id, thread_id.as_deref(), &attachment_id)
    }

    pub fn recent_image(key: String, workspace: bool) -> Option<RecentImage> {
        attachments::recent_image(key, workspace)
    }

    pub async fn attachment_image_read(
        env_id: String,
        thread_id: Option<String>,
        attachment_id: String,
        key: String,
    ) -> Option<String> {
        reads::load_image(env_id.clone(), key, async move {
            attachments::read_image(&env_id, thread_id, attachment_id).await
        })
        .await
    }

    pub async fn update_queued(
        env_id: String,
        thread_id: String,
        item_id: String,
        action: crate::codes::QueueAction,
        text: Option<String>,
    ) -> ActionResult {
        let update = actions::queue_update(&env_id, thread_id, item_id, action.into(), text);
        actions::update_queued(&env_id, update).await
    }

    pub async fn recall_queued(env_id: String, thread_id: String, item_id: String) -> ActionResult {
        let update =
            actions::queue_update(&env_id, thread_id, item_id, ops::QueueAction::Remove, None);
        actions::recall_queued(&env_id, update).await
    }

    pub async fn cancel_run(env_id: String, thread_id: String) -> ActionResult {
        actions::stop_run(&env_id, ThreadId::from_raw(thread_id)).await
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
        actions::done(actions::edit_thread(&env_id, &params).await)
    }

    pub async fn set_interaction_mode(
        env_id: String,
        thread_id: String,
        mode: InteractionMode,
        prompt: Option<String>,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            interaction_mode: Some(mode.into()),
            ..thread_patch(thread_id)
        };
        actions::done(actions::edit_and_stage(&env_id, &params, prompt).await)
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
        actions::done(actions::edit_thread(&env_id, &params).await)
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
        actions::done(actions::edit_thread(&env_id, &params).await)
    }

    pub async fn set_done(env_id: String, thread_id: String, done: bool) -> ActionResult {
        let id = ThreadId::from_raw(thread_id.clone());
        let archived = crate::state::with_store(&env_id, |store| {
            store
                .env()
                .thread(&id)
                .is_some_and(|thread| thread.archived)
        });
        let params = ThreadUpdateParams {
            done: Some(done),
            archived: (!done && archived == Some(true)).then_some(false),
            ..thread_patch(thread_id)
        };
        actions::done(actions::edit_thread(&env_id, &params).await)
    }

    pub async fn set_pinned(
        env_id: String,
        thread_id: String,
        pinned: bool,
        pinned_at: Option<f64>,
    ) -> ActionResult {
        let params = ThreadUpdateParams {
            pinned: Some(pinned),
            pinned_at: pinned_at.map(|at| at as i64),
            ..thread_patch(thread_id)
        };
        actions::done(actions::edit_thread(&env_id, &params).await)
    }

    pub async fn rename_thread(env_id: String, thread_id: String, title: String) -> ActionResult {
        actions::done(actions::rename_thread(&env_id, thread_id, title).await)
    }

    pub async fn discard_unused_side(env_id: String, thread_id: String) -> ActionResult {
        let result =
            rpc::call::<s1_protocol::ops::SideDiscard>(&env_id, &rpc::thread_ref(thread_id)).await;
        actions::done_without_detail(result)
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
            tracked_folders: None,
        };
        actions::done(actions::update_project(&env_id, params).await)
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
            tracked_folders: None,
        };
        actions::done(actions::update_project(&env_id, params).await)
    }

    pub async fn set_project_tracked_folders(
        env_id: String,
        project_id: String,
        folders: Vec<TrackedFolderView>,
    ) -> ActionResult {
        let params = ProjectUpdateParams {
            project_id: ProjectId::from_raw(project_id),
            name: None,
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            tracked_folders: Some(TrackedFolderView::into_folders(folders)),
        };
        actions::done(actions::update_project(&env_id, params).await)
    }

    pub async fn load_turn(env_id: String, thread_id: String, turn_id: String) -> ActionResult {
        if !known(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        live::load_turn(&env_id, thread_id, turn_id).await
    }

    pub async fn load_older(env_id: String, thread_id: String) -> ActionResult {
        if !known(&env_id) {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        live::load_older(&env_id, thread_id).await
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
        env_ids: Vec<String>,
        since: f64,
        history_since: Option<f64>,
        bucket_starts: Vec<f64>,
        history_starts: Vec<f64>,
        #[args(usage)] progress: Callback<UsageView>,
    ) -> UsageView {
        workbench::usage_summary(
            env_ids,
            since,
            history_since,
            bucket_starts,
            history_starts,
            progress,
        )
        .await
    }

    pub async fn thread_context(env_id: String, thread_id: String) -> ContextReportView {
        workbench::context(&env_id, thread_id).await
    }

    pub async fn refresh_git_status(env_id: String, thread_id: String) {
        workbench::refresh_git_status(&env_id, thread_id).await;
    }

    pub async fn link_pull_request(env_id: String, thread_id: String, url: String) -> ActionResult {
        let thread_id = ThreadId::from_raw(thread_id);
        let change = PullRequestIdentity::read(&url).map(LinkChange::AddPullRequest);
        let params = ThreadLinkPullRequestParams {
            thread_id: thread_id.clone(),
            url,
        };
        actions::done(
            actions::change_link::<ThreadLinkPullRequest>(&env_id, &thread_id, change, &params)
                .await,
        )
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

    pub async fn forge_pull_request_run_action(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: RunActionView,
    ) -> ReviewWriteResult {
        review::run_action(target, expected_head_sha, change).await
    }

    pub async fn forge_pull_request_update(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: PullRequestUpdateView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestUpdate, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_comment(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: PullRequestCommentView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestComment, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_submit_review(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: SubmitReviewView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestSubmitReview, _>(
            target,
            expected_head_sha,
            change.try_into(),
        )
        .await
    }

    pub async fn forge_pull_request_reply_to_thread(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: ThreadReplyView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestReplyToThread, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_set_thread_resolution(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: ThreadResolutionView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestSetThreadResolution, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub fn preview_pull_request_reactions(
        reactions: Vec<review::ForgeReactionView>,
        change: SetReactionView,
        viewer: Option<String>,
    ) -> Vec<review::ForgeReactionView> {
        let reactions = reactions
            .into_iter()
            .map(|item| r::ForgeReaction {
                content: item.content.into(),
                count: item.count,
                viewer_has_reacted: item.viewer_has_reacted,
                actors: item.actors,
            })
            .collect();
        s1_client_core::pull_requests::preview_reactions(
            reactions,
            &change.into(),
            viewer.as_deref(),
        )
        .bridge()
    }

    pub async fn forge_pull_request_set_reaction(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: SetReactionView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestSetReaction, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_request_reviewers(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: RequestReviewersView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestRequestReviewers, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_set_labels(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: SetLabelsView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestSetLabels, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_pull_request_set_files_viewed(
        target: ForgeTargetView,
        expected_head_sha: String,
        change: SetFilesViewedView,
    ) -> ReviewWriteResult {
        review::write_pull::<ops::ForgePullRequestSetFilesViewed, _>(
            target,
            expected_head_sha,
            Ok(change.into()),
        )
        .await
    }

    pub async fn forge_issue_comment(
        target: ForgeTargetView,
        change: IssueCommentInputView,
    ) -> ReviewWriteResult {
        review::write_issue::<ops::ForgeIssueComment, _>(target, change.into()).await
    }

    pub async fn forge_issue_update(
        target: ForgeTargetView,
        change: IssueUpdateView,
    ) -> ReviewWriteResult {
        review::write_issue::<ops::ForgeIssueUpdate, _>(target, change.into()).await
    }

    pub async fn forge_issue_set_state(
        target: ForgeTargetView,
        change: IssueSetStateView,
    ) -> ReviewWriteResult {
        review::write_issue::<ops::ForgeIssueSetState, _>(target, change.into()).await
    }

    pub async fn forge_issue_set_reaction(
        target: ForgeTargetView,
        change: SetReactionView,
    ) -> ReviewWriteResult {
        review::write_issue::<ops::ForgeIssueSetReaction, _>(target, change.into()).await
    }

    pub async fn forge_pull_request_reviewer_candidates(
        target: ForgeTargetView,
        query: Option<String>,
    ) -> ForgeCandidatesLoad {
        review::read::<ops::ForgePullRequestReviewerCandidates, _>(target, |target| {
            r::CandidatesInput { target, query }
        })
        .await
    }

    pub async fn forge_pull_request_label_candidates(
        target: ForgeTargetView,
        query: Option<String>,
    ) -> ForgeCandidatesLoad {
        review::read::<ops::ForgePullRequestLabelCandidates, _>(target, |target| {
            r::CandidatesInput { target, query }
        })
        .await
    }

    pub async fn forge_pull_request_files_viewed(target: ForgeTargetView) -> FilesViewedLoad {
        review::read::<ops::ForgePullRequestFilesViewed, _>(target, |target| target).await
    }

    pub async fn forge_pull_request_review_guide(target: ForgeTargetView) -> ReviewGuideLoad {
        review_guide::load::<ops::ForgePullRequestReviewGuide>(target).await
    }

    pub async fn forge_pull_request_generate_review_guide(
        target: ForgeTargetView,
    ) -> ReviewGuideLoad {
        review_guide::load::<ops::ForgePullRequestGenerateReviewGuide>(target).await
    }

    pub fn review_guide_runs(env_id: String) -> GuideRunsView {
        review_guide::runs(&env_id, &[])
    }

    pub fn on_review_guide_runs(
        env_id: String,
        #[args(runs)] listener: Callback<GuideRunsView>,
    ) -> Stop {
        topics::listen(|s| &mut s.review_guides, env_id, listener)
    }

    pub async fn forge_pull_request_check_logs(
        target: ForgeTargetView,
        expected_head_sha: String,
        name: Option<String>,
        url: Option<String>,
    ) -> CheckLogsLoad {
        review::read::<ops::ForgePullRequestCheckLogs, _>(target, |target| r::CheckLogsInput {
            target,
            expected_head_sha,
            name,
            url,
        })
        .await
    }

    pub fn recent_activity(key: String) -> Option<RecentActivity> {
        RecentActivity::get(key)
    }

    pub async fn forge_pull_request_activity(
        target: ForgeTargetView,
        cursor: Option<String>,
        cache_key: Option<String>,
    ) -> PullRequestActivityLoad {
        review::checked::<ops::ForgePullRequestActivity, PullRequestActivityLoad>(
            target,
            move |target| r::ActivityInput { target, cursor },
            &reads::ACTIVITY,
            cache_key,
            |result| result.value.as_ref().map(|_| 1),
        )
        .await
    }

    pub async fn forge_pull_request_diff(
        target: ForgeTargetView,
        commit: Option<String>,
        cursor: Option<String>,
        path: Option<String>,
    ) -> PullRequestDiffLoad {
        review::read::<ops::ForgePullRequestDiff, _>(target, |target| r::DiffInput {
            target,
            commit,
            cursor,
            path,
        })
        .await
    }

    pub async fn forge_pull_request_linked_threads(
        target: ForgeTargetView,
    ) -> ForgeLinkedThreadsLoad {
        review::read::<ops::ForgePullRequestLinkedThreads, _>(target, |target| target).await
    }

    pub async fn forge_issue_candidates(
        target: ForgeTargetView,
        query: Option<String>,
    ) -> ForgeCandidatesLoad {
        review::read::<ops::ForgeIssueCandidates, _>(target, |target| r::CandidatesInput {
            target,
            query,
        })
        .await
    }

    pub async fn forge_issue_linked_threads(target: ForgeTargetView) -> ForgeLinkedThreadsLoad {
        review::read::<ops::ForgeIssueLinkedThreads, _>(target, |target| target).await
    }

    pub fn recent_timeline(key: String) -> Option<RecentTimeline> {
        RecentTimeline::get(key)
    }

    pub async fn forge_issue_timeline(target: ForgeTargetView, key: String) -> IssueTimelineLoad {
        review::checked::<ops::ForgeIssueTimeline, IssueTimelineLoad>(
            target,
            |target| target,
            &reads::TIMELINES,
            Some(key),
            |r| r.value.is_some().then_some(1),
        )
        .await
    }

    pub async fn forge_filter_candidates(
        repositories: Vec<ForgeRepositoryView>,
        kind: ForgeFilterKind,
        query: String,
    ) -> ForgeCandidatesLoad {
        forge_list::filter_candidates(repositories, kind, query).await
    }

    pub fn recent_forge_list(kind: ForgeListKind, key: String) -> Option<RecentList> {
        reads::listing(kind, key)
    }

    pub fn recent_pull_request(key: String) -> Option<RecentPanel> {
        RecentPanel::get(key)
    }

    pub fn recent_issue(key: String) -> Option<RecentIssue> {
        RecentIssue::get(key)
    }

    pub async fn forge_list(
        options: ForgeListOptions,
        more: bool,
        key: String,
        #[args(page)] progress: Callback<ForgeListView>,
    ) -> ForgeListView {
        reads::load_list(options, more, key, progress).await
    }

    pub fn invalidate_forge(kind: ForgeListKind) {
        forge_list::invalidate(kind);
    }

    pub fn forge_threads(kind: ForgeListKind, target: ForgeTargetView) -> Vec<ForgeThreadView> {
        forge_list::threads(kind, target)
    }

    pub async fn forge_pull_request(
        target: ForgeTargetView,
        tab: PullRequestPanelTab,
        cursor: Option<String>,
        cache_key: Option<String>,
    ) -> PullRequestPanelLoad {
        forge_list::pull_request(target, tab, cursor, cache_key).await
    }

    pub async fn forge_issue(target: ForgeTargetView, cache_key: Option<String>) -> IssueLoad {
        forge_list::issue(target, cache_key).await
    }

    pub async fn issue_detail(
        env_id: String,
        thread_id: String,
        key: IssueKeyView,
        cache_key: Option<String>,
    ) -> IssueLoad {
        issues::load(&env_id, thread_id, key, cache_key).await
    }

    pub async fn issue_comments(
        env_id: String,
        thread_id: String,
        key: IssueKeyView,
        cursor: String,
    ) -> IssueCommentsLoad {
        issues::thread_comments(&env_id, thread_id, key, cursor).await
    }

    pub async fn forge_issue_comments(
        target: ForgeTargetView,
        cursor: String,
    ) -> IssueCommentsLoad {
        forge_list::issue_comments(target, cursor).await
    }

    pub async fn watch_pull_request(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        watching: bool,
    ) -> ActionResult {
        pr_panel::watch(&env_id, thread_id, key, watching).await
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
        cache_key: Option<String>,
    ) -> PullRequestPanelLoad {
        pr_panel::load(&env_id, thread_id, key, tab, cursor, cache_key).await
    }

    pub fn preferred_pull_request_merge_method(
        env_id: String,
        project_id: String,
        allowed: Vec<PullRequestMergeMethod>,
        current: Option<PullRequestMergeMethod>,
        last_selected: PullRequestMergeMethod,
    ) -> Option<PullRequestMergeMethod> {
        let methods = allowed.into_iter().map(Into::into).collect::<Vec<_>>();
        crate::state::with_store(&env_id, |store| {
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
        plan: MergePlanView,
        version: String,
        pin: Option<StackPinView>,
    ) -> PullRequestActionOutcome {
        use s1_protocol::pull_request::panel::PullRequestPanelAction;
        let action = if let Some(pin) = pin {
            let Some((stack_number, base, expected_stack_heads)) = pin.into_pin() else {
                return PullRequestActionOutcome::Failed;
            };
            PullRequestPanelAction::MergeStack {
                method: plan.method.into(),
                expected_head_sha: plan.head_sha,
                stack_number,
                expected_stack_base: Some(base),
                expected_stack_heads,
            }
        } else {
            PullRequestPanelAction::Merge {
                method: plan.method.into(),
                expected_head_sha: plan.head_sha,
                delete_branch: plan.delete_branch,
            }
        };
        pr_panel::act(&env_id, thread_id, key, action, Some(version)).await
    }

    pub async fn merge_pull_request_when_ready(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        plan: MergePlanView,
    ) -> PullRequestActionOutcome {
        let action = s1_protocol::pull_request::panel::PullRequestPanelAction::MergeWhenReady {
            method: plan.method.into(),
            expected_head_sha: plan.head_sha,
            delete_branch: plan.delete_branch,
        };
        pr_panel::act(&env_id, thread_id, key, action, None).await
    }

    pub async fn cancel_pull_request_merge_wait(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
    ) -> PullRequestActionOutcome {
        let action = s1_protocol::pull_request::panel::PullRequestPanelAction::CancelMergeWait;
        pr_panel::act(&env_id, thread_id, key, action, None).await
    }

    pub async fn update_pull_request_branch(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
        method: crate::codes::PullRequestUpdateMethod,
        expected_head_sha: String,
    ) -> PullRequestActionOutcome {
        let action = s1_protocol::pull_request::panel::PullRequestPanelAction::UpdateBranch {
            method: method.into(),
            expected_head_sha,
        };
        pr_panel::act(&env_id, thread_id, key, action, None).await
    }

    pub async fn rerun_pull_request_checks(
        env_id: String,
        thread_id: String,
        key: PullRequestPanelKey,
    ) -> PullRequestActionOutcome {
        let action = s1_protocol::pull_request::panel::PullRequestPanelAction::RerunFailedChecks;
        pr_panel::act(&env_id, thread_id, key, action, None).await
    }

    pub async fn forge_pull_request_stack(
        target: ForgeTargetView,
        base_branch: String,
        head_branch: String,
    ) -> PullRequestStackLoad {
        let env_id = target.env_id.clone();
        let Some(target) = target.target() else {
            return PullRequestStackLoad {
                stack: None,
                error: Some(FailureCode::InvalidParams),
            };
        };
        pr_panel::read_stack(
            &env_id,
            s1_protocol::pull_request::panel::PanelStackTarget::Project {
                target,
                base_branch,
                head_branch,
            },
        )
        .await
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
        version: String,
    ) -> PullRequestActionOutcome {
        pr_panel::act(
            &env_id,
            thread_id,
            key,
            s1_protocol::pull_request::panel::PullRequestPanelAction::Ready,
            Some(version),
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
        let thread_id = ThreadId::from_raw(thread_id);
        let key = ThreadPullRequestKey {
            host,
            repository,
            number,
        };
        let change = LinkChange::DropPullRequest(key.clone());
        let params = ThreadUnlinkPullRequestParams {
            thread_id: thread_id.clone(),
            key,
        };
        let result = actions::change_link::<ThreadUnlinkPullRequest>(
            &env_id,
            &thread_id,
            Some(change),
            &params,
        )
        .await;
        reads::invalidate(ForgeListKind::PullRequests);
        actions::done(result)
    }

    pub fn known_branches(
        env_id: String,
        thread_id: String,
        query: String,
    ) -> Option<BranchPickerView> {
        let root = s1_protocol::workbench::WorkspaceSearchRoot::ThreadId(
            s1_protocol::ThreadId::from_raw(thread_id),
        );
        branches::known(&env_id, &root, &query)
    }

    pub fn known_project_branches(
        env_id: String,
        project_id: String,
        query: String,
    ) -> Option<BranchPickerView> {
        let root =
            s1_protocol::workbench::WorkspaceSearchRoot::ProjectId(ProjectId::from_raw(project_id));
        branches::known(&env_id, &root, &query)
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
            s1_protocol::workbench::WorkspaceSearchRoot::ThreadId(s1_protocol::ThreadId::from_raw(
                thread_id,
            )),
            &query,
            more,
            refresh,
        )
        .await
    }

    pub async fn project_branch_picker_load(
        env_id: String,
        project_id: String,
        query: String,
        more: bool,
        refresh: bool,
    ) -> Option<BranchPickerView> {
        branches::load(
            &env_id,
            s1_protocol::workbench::WorkspaceSearchRoot::ProjectId(
                s1_protocol::ProjectId::from_raw(project_id),
            ),
            &query,
            more,
            refresh,
        )
        .await
    }

    pub async fn project_branch_picker_select(
        env_id: String,
        project_id: String,
        name: String,
        create: bool,
    ) -> BranchActionView {
        branches::pick_in_project(
            &env_id,
            s1_protocol::ProjectId::from_raw(project_id),
            name,
            create,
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

    pub fn known_worktree_options(
        env_id: String,
        project_id: String,
    ) -> Option<WorktreeOptionsView> {
        workbench::known_worktree_options(&env_id, project_id)
    }

    pub fn starts_in_checkout(env_id: String, project_id: String) -> bool {
        workbench::starts_in_checkout(&env_id, &ProjectId::from_raw(project_id))
    }

    pub async fn project_worktree_options(
        env_id: String,
        project_id: String,
    ) -> Option<WorktreeOptionsView> {
        workbench::project_worktree_options(&env_id, project_id).await
    }

    pub fn on_host_pressure(
        env_id: String,
        #[args(pressure)] listener: Callback<Option<crate::host::HostPressureView>>,
    ) -> Stop {
        topics::listen(|s| &mut s.host_pressure, env_id, listener)
    }

    pub async fn host_load(env_id: String) -> Option<crate::host::HostLoadView> {
        crate::host::load(&env_id).await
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

    pub async fn remove_worktree(
        env_id: String,
        path: String,
        close_sessions: Option<bool>,
    ) -> Option<WorktreeRemovalView> {
        worktree::remove(&env_id, path, close_sessions == Some(true)).await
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
        actions::done(actions::save_settings(&env_id, params).await)
    }

    pub async fn git_action_info(env_id: String, thread_id: String) -> Option<GitActionInfoView> {
        workbench::git_action_info(&env_id, thread_id).await
    }

    pub async fn vcs_init(env_id: String, cwd: String) -> ActionResult {
        let params = s1_protocol::git_action::VcsInitParams { cwd };
        actions::perform::<s1_protocol::ops::VcsInit>(&env_id, &params).await
    }

    pub fn new_git_action_id(env_id: String) -> Option<String> {
        live::session(&env_id).map(|_| live::client_msg_id().into_string())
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
        count: u32,
    ) -> GitHistoryView {
        git_history::history(&env_id, thread_id, cursor, previous, count).await
    }

    pub fn recent_git_diff(key: String) -> Option<GitDiffView> {
        reads::diff(&key)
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

    pub fn recent_directory(key: String) -> Option<RecentDirectory> {
        RecentDirectory::get(key)
    }

    pub async fn workspace_entries(
        env_id: String,
        thread_id: String,
        dir: String,
        key: String,
    ) -> WorkspaceEntriesView {
        workbench::entries(&env_id, thread_id, dir, key).await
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

    pub fn recent_workspace_catalog(
        env_id: String,
        agent_id: String,
        project_id: String,
        thread_id: Option<String>,
    ) -> Option<RecentCatalog> {
        let root = workbench::search_root(project_id, thread_id);
        workbench::recent_catalog(&env_id, &agent_id, &root)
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

    pub async fn web_asset_open(request: crate::assets::AssetStreamRequest) -> Option<u32> {
        #[cfg(target_arch = "wasm32")]
        return crate::assets::open(request).await;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = request;
            None
        }
    }

    pub async fn web_asset_read(id: u32) -> Option<Vec<u8>> {
        #[cfg(target_arch = "wasm32")]
        return crate::assets::next(id).await;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = id;
            None
        }
    }

    pub fn web_asset_close(id: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::assets::close(id);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = id;
    }

    pub fn on_asset_reset(env_id: String, #[args(reset)] listener: Callback<bool>) -> Stop {
        topics::listen(|s| &mut s.asset_resets, env_id, listener)
    }

    pub fn preview_kind(name: String, mime_type: Option<String>) -> crate::codes::PreviewKind {
        let (kind, _) = match mime_type {
            Some(mime) => s1_protocol::asset::preview_type(&name, &mime),
            None => s1_protocol::asset::workspace_preview(&name),
        };
        kind.into()
    }

    pub fn recent_asset(
        input: AssetInput,
        purpose: crate::codes::AssetPurpose,
    ) -> Option<RecentAsset> {
        crate::assets::recent(input, purpose.into())
    }

    pub async fn asset_url(
        input: AssetInput,
        purpose: crate::codes::AssetPurpose,
        renew: bool,
    ) -> Option<AssetView> {
        crate::assets::view(input, purpose.into(), renew).await
    }

    pub async fn asset_action(input: AssetInput, action: AssetAction) -> ActionResult {
        crate::assets::action(input, action).await
    }

    pub async fn asset_path(input: AssetInput) -> Option<String> {
        crate::assets::path(input).await
    }

    pub fn recent_file(key: String) -> Option<FileTextView> {
        reads::file(key)
    }

    pub async fn workspace_file_read(
        env_id: String,
        thread_id: String,
        path: String,
        cache_key: Option<String>,
    ) -> FileTextView {
        workspace::read(&env_id, thread_id, path, cache_key).await
    }

    pub async fn workspace_image_read(
        env_id: String,
        thread_id: String,
        path: String,
        key: String,
    ) -> Option<String> {
        workspace::read_image(&env_id, thread_id, path, key).await
    }

    pub fn recent_output(key: String) -> Option<RecentOutput> {
        RecentOutput::get(key)
    }

    pub async fn command_output(
        env_id: String,
        thread_id: String,
        item_id: String,
        key: Option<String>,
    ) -> CommandOutputView {
        let params = ops::CommandOutputParams {
            thread_id: ThreadId::from_raw(thread_id),
            item_id: ItemId::from_raw(item_id),
        };
        let owner = env_id.clone();
        let read = async move {
            match crate::rpc::call::<ops::CommandOutputRead>(&env_id, &params).await {
                Ok(output) => CommandOutputView {
                    head: output.head,
                    tail: output.tail,
                    omitted: output.omitted_bytes as f64,
                    error: None,
                },
                Err(error) => CommandOutputView {
                    error: Some(error.code),
                    ..Default::default()
                },
            }
        };
        reads::load(&reads::OUTPUTS, Some(owner), key, read, |output| {
            output.error.is_none().then_some(1)
        })
        .await
    }

    pub async fn viewed_image_read(
        env_id: String,
        thread_id: String,
        item_id: String,
        key: String,
    ) -> Option<String> {
        let params = ops::ViewedImageParams {
            thread_id: ThreadId::from_raw(thread_id),
            item_id: ItemId::from_raw(item_id),
        };
        reads::load_image(env_id.clone(), key, async move {
            rpc::call::<ops::ViewedImageRead>(&env_id, &params)
                .await
                .ok()
                .map(workspace::image_src)
        })
        .await
    }

    pub async fn tool_output_image_read(
        env_id: String,
        thread_id: String,
        item_id: String,
        index: u32,
        key: String,
    ) -> Option<String> {
        reads::load_image(env_id.clone(), key, async move {
            workspace::read_tool_image(&env_id, thread_id, item_id, index).await
        })
        .await
    }

    pub fn recent_html(key: String) -> Option<String> {
        reads::html(&key)
    }

    pub async fn html_render_read(
        env_id: String,
        thread_id: String,
        attachment_id: String,
        key: String,
    ) -> Option<String> {
        if let Some(page) = reads::html(&key) {
            return Some(page);
        }
        reads::load(
            &reads::PAGES,
            Some(env_id.clone()),
            Some(key),
            async move { workspace::read_html_render(&env_id, thread_id, attachment_id).await },
            |html| html.as_ref().map(String::len),
        )
        .await
    }

    pub fn browser_notes(
        target: BrowserTarget,
        notes: Vec<crate::browser::BrowserNoteInput>,
        options: MessageOptions,
    ) -> ActionResult {
        let result = browser::stage_notes(target, notes, options);
        if result.is_err() {
            crate::uploads::sweep();
        }
        actions::done(result)
    }

    pub fn supports_queue_restore(env_id: String) -> bool {
        actions::capabilities(&env_id).queue_restore
    }

    pub fn supports_automatic_cleanup(env_id: String) -> bool {
        actions::capabilities(&env_id).automatic_cleanup
    }

    pub fn supports_chat_retention(env_id: String) -> bool {
        actions::capabilities(&env_id).chat_retention
    }

    pub fn supports_browser(env_id: String) -> bool {
        actions::capabilities(&env_id).agent_browser
    }

    pub fn valid_browser_source(source: crate::codes::BrowserSource, address: String) -> bool {
        use s1_protocol::browser::{BrowserSettings, BrowserSource};
        let mut settings = BrowserSettings {
            source: source.into(),
            ..BrowserSettings::default()
        };
        match settings.source {
            BrowserSource::Connected => settings.endpoint = address.trim().into(),
            BrowserSource::Executable => settings.executable = address.trim().into(),
            BrowserSource::Automatic | BrowserSource::Managed | BrowserSource::Disabled => {
                return false;
            }
        }
        settings.validate().is_ok()
    }

    pub async fn browser_safari_version() -> Option<String> {
        browser::safari_version().await
    }

    pub async fn browser_snapshot(
        view: nsh_core::element::NodeRef,
        rect: browser::BrowserRect,
    ) -> Option<Vec<u8>> {
        browser::snapshot(view, rect).await
    }

    pub async fn browser_options(
        view: nsh_core::element::NodeRef,
        zoom: f64,
        appearance: crate::codes::BrowserAppearance,
        refresh: bool,
    ) -> bool {
        browser::options(view, zoom, appearance, refresh).await
    }

    pub async fn browser_runtime(env_id: String, action: String) -> browser::BrowserRuntimeView {
        browser::runtime(env_id, action).await
    }

    pub fn browser_address(env_id: String, address: String) -> Option<String> {
        browser::address(&env_id, &address)
    }

    pub fn browser_inspect(
        place: browser::BrowserPlace,
        width: f64,
        height: f64,
        selection: String,
    ) -> Option<BrowserHit> {
        browser::inspect(&place, width as u32, height as u32, &selection)
    }

    pub fn on_browser(
        env_id: String,
        thread_id: String,
        #[args(notice)] listener: Callback<BrowserNotice>,
    ) -> Stop {
        browser::subscribe(env_id, thread_id, listener)
    }

    pub fn browser_forward(
        env_id: String,
        port: f64,
        #[args(ports)] listener: Callback<BrowserPorts>,
    ) -> Stop {
        browser::forward(env_id, port as u16, listener)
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
        if !known(&env_id) {
            return Stop::new(|| {});
        }
        let id = terminal::subscribe(&env_id, terminal_id.clone(), listener);
        Stop::new(move || terminal::unsubscribe(&env_id, &terminal_id, id))
    }

    pub async fn terminal_attach(env_id: String, terminal_id: String) -> ActionResult {
        terminal::attach(&env_id, terminal_id).await
    }

    pub async fn terminal_detach(env_id: String, terminal_id: String) -> ActionResult {
        terminal::detach(&env_id, terminal_id).await
    }
}

fn secret_reply(
    env_id: &str,
    thread_id: &str,
    item_id: &str,
    values: Vec<SecretValueView>,
) -> Option<SecretReply> {
    let fields = topics::secret_fields(
        env_id,
        &ThreadId::from_raw(thread_id),
        &ItemId::from_raw(item_id),
    )?;
    let values = values
        .into_iter()
        .map(|entry| (entry.key, entry.value))
        .collect();
    s1_client_core::secret::reply(fields.as_deref(), &values)
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use super::*;
    use crate::state::LOCAL;

    const FOREIGN: &str = "elsewhere";

    fn wait<T>(future: impl Future<Output = T>) -> T {
        let home = tempfile::tempdir().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(s1_client_core::net::with_application_home(
                home.path().into(),
                future,
            ))
    }

    fn id() -> String {
        "id".to_owned()
    }

    #[test]
    fn browser_source_editors_validate_values_for_the_destination_machine() {
        use crate::codes::BrowserSource::{Connected, Executable};
        let valid = |kind, value: &str| Client::valid_browser_source(kind, value.into());
        assert!(valid(Connected, " http://127.0.0.1:9222 "));
        assert!(valid(Connected, "ws://[::1]:9222/devtools/browser/demo"));
        assert!(!valid(Connected, "http://example.test:9222"));
        assert!(!valid(Connected, "http://name@localhost:9222"));
        assert!(!valid(Connected, "http://127.0.0.1:9222/?extra=yes"));
        assert!(valid(Executable, r"C:\Program Files\Browser\browser.exe"));
        assert!(valid(Executable, "/Applications/Browser"));
        assert!(!valid(Executable, "relative/path"));
    }

    #[test]
    fn browser_connection_events_run_in_order_on_the_reactive_graph() {
        use nsh_core::element::{FunctionKind, Module};

        for name in [
            "webOpened",
            "webReceived",
            "webClosed",
            "wakeConnections",
            "setNetworkAvailable",
        ] {
            let event = Client::FUNCTIONS.iter().find(|f| f.name == name).unwrap();
            assert_eq!(event.call.kind(), FunctionKind::Op, "{name}");
        }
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
        let project = wait(Client::create_project(
            LOCAL.into(),
            " ".into(),
            None,
            Vec::new(),
            None,
        ));
        assert_eq!(project.code, Some(FailureCode::InvalidParams));
        let settings = wait(Client::update_settings(LOCAL.into(), "not json".into()));
        assert_eq!(settings.code, Some(FailureCode::InvalidParams));
        let settings = wait(Client::update_settings(FOREIGN.into(), "not json".into()));
        assert_eq!(settings.code, Some(FailureCode::UnknownEnvironment));
    }

    #[test]
    fn message_checks_keep_their_own_order() {
        let send = |env: &str, text: &str| {
            Client::stage_text(env.into(), id(), text.into(), MessageOptions::default()).code
        };
        assert_eq!(send(FOREIGN, ""), Some(FailureCode::UnknownEnvironment));
        assert_eq!(send(LOCAL, ""), Some(FailureCode::EmptyMessage));
        assert_eq!(send(LOCAL, "hi"), Some(FailureCode::Disconnected));
        let initial = |env: &str| {
            let (launch, text) = ("launch".into(), String::new());
            Client::stage_initial_message(env.into(), id(), launch, text, String::new(), None).code
        };
        assert_eq!(initial(FOREIGN), Some(FailureCode::UnknownEnvironment));
        assert_eq!(initial(LOCAL), Some(FailureCode::AlreadyResolved));
        let launch = |env: &str| Client::draft_launch(env.into(), id(), "launch".into()).code;
        assert_eq!(launch(FOREIGN), Some(FailureCode::UnknownEnvironment));
        assert_eq!(launch(LOCAL), Some(FailureCode::Disconnected));
    }

    #[test]
    fn queued_html_read_reuses_a_page_completed_after_the_view_checked() {
        let key = || serde_json::json!([LOCAL, "thread", "page"]).to_string();
        let read = || Client::html_render_read(LOCAL.into(), "thread".into(), "page".into(), key());
        assert_eq!(Client::recent_html(key()), None);
        let queued = read();
        let page = wait(reads::load(
            &reads::PAGES,
            Some(LOCAL.into()),
            Some(key()),
            async { Some("report".to_owned()) },
            |html| html.as_ref().map(String::len),
        ));
        assert_eq!(Client::recent_html(key()), page);
        assert_eq!(wait(queued), page);
        reads::reset(LOCAL);
        assert_eq!(wait(read()), None);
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
            None,
        ));
        assert_eq!(file.path, "a.rs");
        assert_eq!(file.error, Some(FailureCode::UnknownEnvironment));
        assert!(wait(Client::managed_worktrees(FOREIGN.into(), false)).is_none());
        assert!(wait(Client::daemon_info(LOCAL.into())).is_none());
        assert!(!Client::has_older(LOCAL.into(), id()));
    }

    #[test]
    fn the_irregular_fallbacks_stay_irregular() {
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
        let registry = wait(Client::acp_registry(LOCAL.into()));
        assert_eq!(registry.error, Some(RegistryFailure::Disconnected));
    }
}
