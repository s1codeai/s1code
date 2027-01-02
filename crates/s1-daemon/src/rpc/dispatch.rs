use s1_protocol::ops::{
    BrowserRuntime, CancelTurn, CommandOutputRead, MessageDispatch, SideDiscard, SideLaunch,
    ThreadLaunch, ThreadTurn,
};
use std::future::{Future, ready};
use std::path::Path;
use std::sync::Arc;

use s1_protocol::conditional;
use s1_protocol::ops::{
    AcpRegistryList, AcpRegistryPrepare, AgentCatalog, AgentList, AgentRefresh, AgentSessionImport,
    AssetCover, AssetUrl, AttachmentDiscard, AttachmentImageRead, AttachmentPrepare,
    AttachmentStore, AttachmentUpload, CheckpointRollback, DaemonInfoGet, DaemonRestart,
    EditorList, EditorOpen, Empty, FilesystemBrowse, GitActionInfoGet, GitCommitMessageGenerate,
    GitCommitsList, GitDiffGet, GitHistoryGet, GitPull, GitRefsList, GitRunStackedAction,
    GitStatusRefresh, GitSummaryGet, Hello, HostLoadGet, HtmlRenderRead, MessageSend,
    PermissionResolve, ProjectAddCheckout, ProjectCloneCancel, ProjectCloneRetry,
    ProjectCloneStart, ProjectCreate, ProjectCreateNew, ProjectEnsureScratch, ProjectRemove,
    ProjectUpdate, ProjectWorktreeRefsGet, ProviderAuthCancel, ProviderAuthComplete,
    ProviderAuthRespond, ProviderAuthStart, ProviderAuthState, ProviderInstallCancel,
    ProviderInstallStart, ProviderInstallState, ProviderLogin, ProviderRefresh,
    ProviderSetupTerminal, QuestionAnswer, QuestionDismiss, QueueUpdate, RunCancel, SecretAnswer,
    SettingsGet, SettingsUpdate, TerminalClose, TerminalList, TerminalOpen, TerminalResize,
    TerminalWrite, ThreadContextGet, ThreadCreate, ThreadDelete, ThreadFork, ThreadMoveToWorktree,
    ThreadProvision, ThreadSelectBranch, ThreadUpdate, ToolOutputImageRead, UsageSummaryGet,
    VcsCreateRef, VcsInit, VcsListRefs, VcsSwitchRef, ViewedImageRead, WorkspaceEntriesList,
    WorkspaceFileRead, WorkspaceImageRead, WorkspaceSearchQuery, WorkstreamBriefWrite,
    WorkstreamChat, WorkstreamContentsGet, WorkstreamCreate, WorkstreamFeedGet, WorkstreamFeedSeen,
    WorkstreamFileAdd, WorkstreamFileEdit, WorkstreamMemoryEdit, WorkstreamMemoryRead,
    WorkstreamPostEdit, WorkstreamRoutineEdit, WorkstreamRoutinesGet, WorkstreamTaskEdit,
    WorkstreamTasksGet, WorkstreamUpdate, WorkstreamWatchEdit, WorkstreamWatchesGet,
    WorktreeBulkPreview, WorktreeBulkRemove, WorktreeCleanup, WorktreeClearCaches, WorktreeList,
    WorktreeRefresh, WorktreeRemove, WorktreeRestore, WorktreeSetupCancel, WorktreeSetupLocal,
    WorktreeSetupRetry,
};
use s1_protocol::ops::{AgentUpdate, DaemonReleaseGet, DaemonUpdate};
use s1_protocol::ops::{
    ForgeFilterCandidates, ForgeIssueCandidates, ForgeIssueComment, ForgeIssueGet,
    ForgeIssueLinkedThreads, ForgeIssueSetReaction, ForgeIssueSetState, ForgeIssueTimeline,
    ForgeIssueUpdate, ForgeList, ForgePullRequestActivity, ForgePullRequestCheckLogs,
    ForgePullRequestComment, ForgePullRequestDiff, ForgePullRequestFilesViewed,
    ForgePullRequestGenerateReviewGuide, ForgePullRequestGet, ForgePullRequestLabelCandidates,
    ForgePullRequestLinkedThreads, ForgePullRequestReplyToThread, ForgePullRequestRequestReviewers,
    ForgePullRequestReviewGuide, ForgePullRequestReviewerCandidates, ForgePullRequestRunAction,
    ForgePullRequestSetFilesViewed, ForgePullRequestSetLabels, ForgePullRequestSetReaction,
    ForgePullRequestSetThreadResolution, ForgePullRequestSubmitReview, ForgePullRequestUpdate,
    IssueCommentsGet, ThreadWatchPullRequest,
};
use s1_protocol::ops::{
    GitPreparePullRequestThread, GitResolvePullRequest, PullRequestPanelAct, PullRequestPanelGet,
    PullRequestPanelStackGet, PullRequestStackGet, PullRequestStackRebase,
    SourceControlAppAccessGet, SourceControlDiscover, SourceControlLookupRepository,
    SourceControlPublishPreviewGet, SourceControlPublishRepository,
    SourceControlSearchRepositories, SourceControlSignInCancel, SourceControlSignInStart,
    SourceControlSignInWait, SourceControlSignOut, ThreadIssueGet, ThreadIssueSetState,
    ThreadLinkIssue, ThreadLinkPullRequest, ThreadUnlinkIssue, ThreadUnlinkPullRequest,
};
use s1_protocol::rpc::{Op, Request};
use s1_protocol::{ClientMsgId, ErrorCode, RpcError};
use serde_json::Value;

use crate::engine::Engine;
use crate::forge::review::{Candidates, IssueChange, PullChange};
use crate::worktree::{MoveOrigin, SetupResume};
use s1_protocol::forge_list::ForgeListKind;
async fn run<'a, O, F, Fut>(
    engine: &'a Arc<Engine>,
    request: &Request,
    handler: F,
) -> Result<Value, RpcError>
where
    O: Op,
    O::Output: Send + 'static,
    F: FnOnce(&'a Arc<Engine>, O::Params) -> Fut,
    Fut: Future<Output = Result<O::Output, RpcError>>,
{
    let (params, previous) = conditional::params::<O>(request)?;
    let output = Box::pin(handler(engine, params)).await?;
    if let Some(tag) = previous {
        let output = Box::new(output);
        return Box::pin(crate::engine::blocking(move || checked(*output, tag))).await?;
    }
    respond::<O>(Ok(output))
}

async fn run_blocking<O, F>(
    engine: &Arc<Engine>,
    request: &Request,
    handler: F,
) -> Result<Value, RpcError>
where
    O: Op,
    O::Params: Send + 'static,
    O::Output: 'static,
    F: FnOnce(&Engine, O::Params) -> Result<O::Output, RpcError> + Send + 'static,
{
    let (params, previous) = conditional::params::<O>(request)?;
    let engine = engine.clone();
    crate::engine::blocking(move || {
        let output = handler(&engine, params)?;
        match previous {
            Some(tag) => checked(output, tag),
            None => respond::<O>(Ok(output)),
        }
    })
    .await?
}

fn checked<T: serde::Serialize>(output: T, tag: conditional::Check<T>) -> Result<Value, RpcError> {
    let reply = tag.apply(output)?;
    serde_json::to_value(reply).map_err(RpcError::internal)
}

fn respond<O: Op>(result: Result<O::Output, RpcError>) -> Result<Value, RpcError> {
    result.and_then(|output| serde_json::to_value(output).map_err(RpcError::internal))
}

fn done(result: Result<(), RpcError>) -> Result<Empty, RpcError> {
    result.map(|()| Empty {})
}

macro_rules! routes {
    (
        without_params { $($bare:ident => $bare_handler:expr,)+ }
        inline { $($inline:ident => $inline_handler:expr,)+ }
        blocking { $($blocking:ident => $blocking_handler:expr,)+ }
        detached { $($detached:ident => $detached_handler:expr,)+ }
    ) => {
        #[cfg(test)]
        const ROUTED: &[&str] = &[
            $($bare::NAME,)+ $($inline::NAME,)+ $($blocking::NAME,)+ $($detached::NAME,)+
        ];

        const DETACHED: &[&str] = &[$($detached::NAME,)+];

        const BLOCKING: &[&str] = &[$($blocking::NAME,)+];

        pub(crate) async fn handle(
            engine: &Arc<Engine>,
            request: &Request,
        ) -> Result<Value, RpcError> {
            match request.op.as_str() {
                $($bare::NAME => respond::<$bare>(Ok(($bare_handler)(engine))),)+
                $($inline::NAME => run::<$inline, _, _>(engine, request, $inline_handler).await,)+
                $($blocking::NAME => {
                    run_blocking::<$blocking, _>(engine, request, $blocking_handler).await
                })+
                $($detached::NAME => {
                    run::<$detached, _, _>(engine, request, $detached_handler).await
                })+
                other => Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
            }
        }
    };
}

routes! {
    without_params {
        AgentList => |e: &Arc<Engine>| e.agents(),
        SettingsGet => |e: &Arc<Engine>| e.settings(),
        DaemonInfoGet => |e: &Arc<Engine>| e.daemon_info(),
    }
    inline {
        Hello => |e, p| ready(e.hello(p)),
        DaemonRestart => |e, _| ready(done(e.request_restart())),
        SettingsUpdate => |e, p| e.update_settings(p),
        SourceControlSignInCancel => |e, p| {
            e.forge().cancel_app_sign_in(&p.host, false);
            ready(Ok(Empty {}))
        },
        SourceControlSignOut => |e, p| {
            e.forge().cancel_app_sign_in(&p.host, true);
            ready(Ok(Empty {}))
        },
        ThreadLinkPullRequest => |e, p| ready(done(crate::pull_requests::parse_link(&p.url)
            .and_then(|identity| e.link_pull_requests(&p.thread_id, &[identity], s1_protocol::pull_request::ThreadPullRequestLinkSource::Manual))
            .map(|_| ()))),
        ThreadUnlinkPullRequest => |e, p| ready(done(e.unlink_pull_request(&p.thread_id, &p.key).map(|_| ()))),
        UsageSummaryGet => |e, p| e.usage_summary(p),
        ProjectUpdate => |e, p| ready(e.update_project(p).map(|(project, _)| project)),
        ProjectRemove => |e, p| async move { done(e.remove_project(p).await) },
        ProjectEnsureScratch => |e, _| e.ensure_scratch_project(),
        ProjectWorktreeRefsGet => |e, p| e.project_worktree_refs(p),
        ProjectCloneStart => |e, p| e.start_project_clone(p),
        ProjectCloneCancel => |e, p| e.cancel_project_clone(p),
        ProjectCloneRetry => |e, p| e.retry_project_clone(p),
        ThreadContextGet => |e, p| ready(e.thread_context(&p.thread_id)),
        CancelTurn => |e,p| ready(done(e.cancel_turn(&p))),
        RunCancel => |e, p| ready(done(e.cancel_run(&p.thread_id))),
        QuestionAnswer => |e, p| async move { done(e.answer_client_question(p).await) },
        QuestionDismiss => |e, p| async move { done(e.dismiss_client_question(p).await) },
        SecretAnswer => |e, p| async move { done(e.answer_secret(p).await) },
        PermissionResolve => |e, p| async move {
            done(e.resolve_permission(p.request_id, p.decision, None).await)
        },
        AssetUrl => |e, p| e.asset_url(p),
        AssetCover => |e, p| e.asset_cover(p),
        WorkspaceEntriesList => |e, p| e.workspace_entries(p),
        WorkspaceSearchQuery => |e, p| e.search_workspace(p),
        EditorList => |e, _| ready(Ok(e.editors())),
        EditorOpen => |e, p| ready(done(e.open_editor(&p))),
        GitSummaryGet => |e, p| async move { e.thread_git(&p.thread_id)?.summary().await },
        GitDiffGet => |e, p| async move { e.git_diff(&p).await },
        GitHistoryGet => |e, p| async move { e.git_history(&p).await },
        GitRefsList => |e, p| async move { e.thread_git(&p.thread_id)?.refs().await },
        VcsListRefs => |e, p| e.vcs_list_refs(p),
        GitCommitsList => |e, p| async move {
            e.thread_git(&p.thread_id)?.commits(p.base.as_deref()).await
        },
        WorktreeSetupCancel => |e, p| ready(done(e.cancel_setup(&p.thread_id))),
        TerminalClose => |e, p| ready(done(e.terminals().close(&p.terminal_id))),
    }
    blocking {
        CommandOutputRead => |e:&Engine,p| e.command_output(&p),
        ThreadTurn => |e: &Engine, p| e.turn_items(&p),
        WorkspaceFileRead => |e: &Engine, p| e.read_workspace_file(&p),
        WorkspaceImageRead => |e: &Engine, p| e.read_workspace_image(&p),
        ViewedImageRead => |e: &Engine, p| e.read_viewed_image(&p),
        ToolOutputImageRead => |e: &Engine, p| e.read_tool_output_image(&p),
        AttachmentImageRead => |e: &Engine, p| e.read_attachment_image(&p),
        HtmlRenderRead => |e: &Engine, p| e.read_html_render(&p),
    }
    detached {
        FilesystemBrowse => |_e, p| crate::workbench::browse::browse(p),
        SourceControlSearchRepositories => |e, p| async move {
            match p.provider {
                s1_protocol::source_control::SourceControlProviderKind::GitHub => e.forge()
                    .search_repositories(&p.query).await.map_err(|error| error.rpc("source_control_repository")),
            }
        },
        AgentCatalog => |e, p| e.agent_catalog(p),
        AgentSessionImport => |e, p| e.import_sessions(p),
        AgentUpdate => |e, p| e.update_agent(p),
        DaemonReleaseGet => |e, p| e.daemon_release(p),
        DaemonUpdate => |e, p| e.update_daemon(p),
        ProviderInstallStart => |e, p| ready(e.start_install(&p.instance_id)),
        ProviderInstallState => |e, p| e.install_state(p),
        ProviderInstallCancel => |e, p| e.cancel_install(p),
        ProviderSetupTerminal => |e, p| e.welcome_terminal(p),
        ProviderAuthStart => |e, p| ready(e.start_auth(p)),
        ProviderAuthState => |e, p| e.auth_state(p),
        ProviderAuthRespond => |e, p| ready(e.respond_auth(p)),
        ProviderAuthComplete => |e, p| ready(e.complete_auth(p)),
        ProviderAuthCancel => |e, p| e.cancel_auth(p),
        ThreadLinkIssue => |e, p| async move { done(e.link_thread_issue(p).await.map_err(RpcError::from)) },
        ThreadUnlinkIssue => |e, p| async move { done(e.unlink_issue(&p.thread_id, &p.key).map(|_| ()).map_err(RpcError::from)) },
        IssueCommentsGet => |e, p| e.issue_comments(p),
        ThreadWatchPullRequest => |e, p| async move { done(e.watch_linked_pull_request(p).await) },
        ThreadIssueGet => |e, p| async move { e.thread_issue_detail(p).await.map_err(RpcError::from) },
        ThreadIssueSetState => |e, p| async move { done(e.set_thread_issue_state(p).await.map_err(RpcError::from)) },
        GitResolvePullRequest => |e, p| e.resolve_pull_request(p),
        GitPreparePullRequestThread => |e, p| e.prepare_pull_request_thread(p),
        ProjectCreate => |e, p| e.create_project(p, None),
        ProjectAddCheckout => |e, p| e.create_project(p.project, Some(p.repository_key)),
        ProjectCreateNew => |e, p| e.create_named_project(p),
        SourceControlLookupRepository => |e, p| e.lookup_source_repository(p),
        SourceControlPublishPreviewGet => |e, p| async move {
            e.forge().publish_preview(&p.repository).await.map_err(|error| error.rpc("source_control_repository"))
        },
        SourceControlPublishRepository => |e, p| e.publish_repository(p),
        ForgePullRequestRunAction => |e,p| async move { done(e.write_pull(p, PullChange::RunAction).await) },
        ForgePullRequestUpdate => |e,p| async move { done(e.write_pull(p, PullChange::Update).await) },
        ForgePullRequestComment => |e,p| async move { done(e.write_pull(p, PullChange::Comment).await) },
        ForgePullRequestSubmitReview => |e,p| async move { done(e.write_pull(p, PullChange::SubmitReview).await) },
        ForgePullRequestReplyToThread => |e,p| async move { done(e.write_pull(p, PullChange::ReplyToThread).await) },
        ForgePullRequestSetThreadResolution => |e,p| async move { done(e.write_pull(p, PullChange::SetThreadResolution).await) },
        ForgePullRequestSetReaction => |e,p| async move { done(e.write_pull(p, PullChange::SetReaction).await) },
        ForgePullRequestRequestReviewers => |e,p| async move { done(e.write_pull(p, PullChange::RequestReviewers).await) },
        ForgePullRequestSetLabels => |e,p| async move { done(e.write_pull(p, PullChange::SetLabels).await) },
        ForgePullRequestSetFilesViewed => |e,p| async move { done(e.write_pull(p, PullChange::SetFilesViewed).await) },
        ForgeIssueComment => |e,p| async move { done(e.write_issue(p, IssueChange::Comment).await) },
        ForgeIssueUpdate => |e,p| async move { done(e.write_issue(p, IssueChange::Update).await) },
        ForgeIssueSetState => |e,p| async move { done(e.write_issue(p, IssueChange::SetState).await) },
        ForgeIssueSetReaction => |e,p| async move { done(e.write_issue(p, IssueChange::SetReaction).await) },
        ForgePullRequestReviewerCandidates => |e,p| e.review_candidates(p, Candidates::Reviewers),
        ForgePullRequestLabelCandidates => |e,p| e.review_candidates(p, Candidates::Labels),
        ForgePullRequestFilesViewed => |e,p| e.pull_request_files_viewed(p),
        ForgePullRequestReviewGuide => |e,p| e.review_guide(p),
        ForgePullRequestGenerateReviewGuide => |e,p| e.generate_review_guide(p),
        ForgePullRequestCheckLogs => |e,p| e.pull_request_check_logs(p),
        ForgePullRequestActivity => |e,p| e.pull_request_activity(p),
        ForgePullRequestDiff => |e,p| e.pull_request_diff(p),
        ForgePullRequestLinkedThreads => |e,p| e.review_threads(p, ForgeListKind::PullRequests),
        ForgeIssueCandidates => |e,p| e.review_candidates(p, Candidates::Issue),
        ForgeIssueLinkedThreads => |e,p| e.review_threads(p, ForgeListKind::Issues),
        ForgeIssueTimeline => |e,p| e.issue_timeline(p),
        ForgeFilterCandidates => |e,p| e.filter_candidates(p),
        ForgeList => |e, p| e.forge_list(p),
        ForgePullRequestGet => |e, p| e.forge_pull_request(p),
        ForgeIssueGet => |e, p| e.forge_issue(p),
        SourceControlDiscover => |e, _| async move { Ok(e.forge().discover().await) },
        SourceControlSignInStart => |e, p| async move { e.forge().start_app_sign_in(&p.host).await },
        SourceControlSignInWait => |e, p| async move {
            e.forge().wait_app_sign_in(&p.host).await.map(|account| {
                s1_protocol::source_control::SourceControlSignInResult { account }
            })
        },
        SourceControlAppAccessGet => |e, p| async move { Ok(e.forge().check_app_access(p).await) },
        AcpRegistryList => |e, _| e.acp_registry_list(),
        AcpRegistryPrepare => |e, p| e.acp_registry_prepare(p),
        AgentRefresh => |e, p| e.refresh_all_agents(p),
        ProviderRefresh => |e, p| e.refresh_provider(p),
        ProviderLogin => |e, p| e.provider_login(p),
        ThreadCreate => |e, p| e.create_thread(p),
        ThreadUpdate => |e, p| async move { e.update_thread_and_remember(&p).await },
        WorkstreamCreate => |e, p| e.create_workstream(p),
        WorkstreamUpdate => |e, p| ready(e.update_workstream(&p, crate::store::Writer::USER)),
        WorkstreamChat => |e, p| e.open_workstream_chat(p),
        WorkstreamContentsGet => |e, p| ready(e.workstream_contents(&p.thread_id)),
        WorkstreamBriefWrite => |e, p| ready(e.write_workstream_brief(&p)),
        WorkstreamMemoryRead => |e, p| ready(e.read_workstream_memory(&p)),
        WorkstreamMemoryEdit => |e, p| ready(e.edit_workstream_memory(&p)),
        WorkstreamFileAdd => |e, p| e.add_workstream_file(p),
        WorkstreamFileEdit => |e, p| ready(e.edit_workstream_file(&p)),
        WorkstreamFeedGet => |e, p| ready(e.workstream_feed(&p)),
        WorkstreamFeedSeen => |e, p| ready(done(e.see_workstream_feed(&p.thread_id, p.at))),
        WorkstreamPostEdit => |e, p| e.edit_workstream_post(p),
        WorkstreamRoutinesGet => |e, p| ready(e.workstream_routines(&p.thread_id)),
        WorkstreamRoutineEdit => |e, p| e.edit_workstream_routine(p),
        WorkstreamTasksGet => |e, p| ready(e.project_tasks(&p.thread_id).map(|list| list.without(&p.known))),
        WorkstreamTaskEdit => |e, p| e.edit_project_task(p),
        WorkstreamWatchesGet => |e, p| ready(e.workstream_watches(&p.thread_id)),
        WorkstreamWatchEdit => |e, p| e.edit_workstream_watch(p),
        SideLaunch => |e,p| e.launch_side(p),
        SideDiscard => |e, p| async move { done(e.discard_unused_side(&p.thread_id).await) },
        ThreadLaunch => |e, p| e.launch_thread(p),
        MessageDispatch => |e, p| async move {
            named_by_a_client(&p.message.client_msg_id)?;
            e.dispatch_message(p).await
        },
        QueueUpdate => |e, p| async move { done(e.update_queued(p).await) },
        ThreadProvision => |e, p| e.provision_thread(p),
        ThreadFork => |e, p| async move { e.fork_thread(&p).await },
        ThreadDelete => |e, p| async move { e.delete_thread(&p.thread_id).await },
        ThreadMoveToWorktree => |e, p| e.move_to_worktree(p, MoveOrigin::Client),
        MessageSend => |e, p| async move {
            named_by_a_client(&p.client_msg_id)?;
            e.accept_message(p).await
        },
        AttachmentUpload => |e, p| e.upload_attachment(p),
        AttachmentPrepare => |e, p| e.prepare_attachment(p),
        AttachmentStore => |e, p| e.store_attachment(p),
        AttachmentDiscard => |e, p| async move { done(e.discard_attachments(p).await) },
        GitStatusRefresh => |e, p| e.refresh_git_status(p.thread_id),
        HostLoadGet => |e, _| async move { Ok(e.host_load().await) },
        GitActionInfoGet => |e, p| async move { e.git_action_info(&p.thread_id).await },
        PullRequestPanelGet => |e, p| e.pull_request_panel(p),
        PullRequestPanelAct => |e, p| e.act_on_pull_request(p),
        PullRequestStackGet => |e, p| e.native_pull_request_stack(p),
        PullRequestPanelStackGet => |e, p| e.panel_stack(p),
        PullRequestStackRebase => |e, p| e.rebase_pull_request_stack(p),
        GitRunStackedAction => |e, p| e.run_stacked_action(p),
        GitCommitMessageGenerate => |e, p| e.generate_commit_message(p),
        GitPull => |e, p| async move { e.pull_checkout(&p.thread_id).await },
        VcsInit => |e, p| async move { done(e.vcs_init(p).await) },
        VcsSwitchRef => |e, p| e.vcs_switch_ref(p),
        VcsCreateRef => |e, p| e.vcs_create_ref(p),
        ThreadSelectBranch => |e, p| e.select_thread_branch(p),
        BrowserRuntime => |e, p| e.browser_runtime(p),
        TerminalOpen => |e, p| e.open_terminal(p),
        TerminalList => |e, p| e.list_terminals(p),
        TerminalWrite => |e, p| async move { done(e.write_terminal(p).await) },
        TerminalResize => |e, p| {
            ready(done(e.terminals().resize(&p.terminal_id, p.cols, p.rows)))
        },
        CheckpointRollback => |e, p| e.roll_back(p),
        WorktreeList => |e, _| e.managed_worktrees(),
        WorktreeRefresh => |e, _| async move {
            e.worktree_sizes.clear();
            e.managed_worktrees().await
        },
        WorktreeRemove => |e, p| async move {
            e.remove_managed_worktree(Path::new(&p.path), p.close_sessions).await
        },
        WorktreeRestore => |e, p| async move { done(e.restore_worktree(&p.thread_id).await) },
        WorktreeSetupRetry => |e, p| async move { done(e.resume_setup(&p.thread_id, SetupResume::Retry).await) },
        WorktreeSetupLocal => |e, p| async move { done(e.resume_setup(&p.thread_id, SetupResume::Local).await) },
        WorktreeBulkPreview => |e, p| async move {
            e.preview_bulk_worktree_removal(&p.project_id).await
        },
        WorktreeBulkRemove => |e, p| e.remove_previewed_worktrees(p),
        WorktreeClearCaches => |e, p| e.clear_worktree_caches(p),
        WorktreeCleanup => |e, _| e.run_manual_worktree_cleanup(),
    }
}

fn named_by_a_client(id: &ClientMsgId) -> Result<(), RpcError> {
    if id.is_wake() {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "client_msg_id"));
    }
    Ok(())
}

pub(crate) fn slow_read(op: &str) -> bool {
    BLOCKING.contains(&op)
        || matches!(
            op,
            GitSummaryGet::NAME
                | GitDiffGet::NAME
                | GitHistoryGet::NAME
                | GitRefsList::NAME
                | VcsListRefs::NAME
                | GitCommitsList::NAME
                | AssetUrl::NAME
                | WorkspaceEntriesList::NAME
                | WorkspaceSearchQuery::NAME
                | ProjectWorktreeRefsGet::NAME
                | UsageSummaryGet::NAME
        )
}

pub(crate) fn interactive(op: &str) -> bool {
    matches!(
        op,
        MessageSend::NAME
            | MessageDispatch::NAME
            | QueueUpdate::NAME
            | AttachmentUpload::NAME
            | AttachmentPrepare::NAME
            | AttachmentStore::NAME
            | AttachmentDiscard::NAME
            | ThreadUpdate::NAME
            | ThreadDelete::NAME
            | TerminalList::NAME
            | TerminalOpen::NAME
            | TerminalWrite::NAME
            | TerminalResize::NAME
            | SideLaunch::NAME
            | ThreadLaunch::NAME
            | ThreadProvision::NAME
            | ThreadCreate::NAME
    )
}

pub(crate) fn is_detached(op: &str) -> bool {
    DETACHED.contains(&op) || slow_read(op) || op == AssetCover::NAME
}

#[cfg(test)]
mod tests {
    use s1_protocol::ops::{
        AttachmentImageRead, HtmlRenderRead, ToolOutputImageRead, ViewedImageRead,
        WorkspaceFileRead, WorkspaceImageRead,
    };
    use s1_protocol::rpc::Op;

    use super::{BLOCKING, DETACHED, ROUTED};
    use crate::rpc::server::{DESKTOP_OPS, SESSION_OPS};

    #[test]
    fn every_declared_op_is_routed_exactly_once() {
        for name in s1_protocol::ops::NAMES {
            let routes = ROUTED
                .iter()
                .chain(SESSION_OPS)
                .chain(DESKTOP_OPS)
                .filter(|op| *op == name);
            assert_eq!(routes.count(), 1, "{name} must be routed exactly once");
        }
        assert_eq!(
            ROUTED.len() + SESSION_OPS.len() + DESKTOP_OPS.len(),
            s1_protocol::ops::NAMES.len()
        );
    }

    #[test]
    fn detached_ops_are_engine_routes() {
        assert!(DETACHED.iter().all(|op| ROUTED.contains(op)));
        assert!(DETACHED.contains(&s1_protocol::ops::SourceControlDiscover::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::SourceControlSignInWait::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::GitRunStackedAction::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::ThreadSelectBranch::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::VcsInit::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::PullRequestPanelGet::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::PullRequestPanelAct::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::PullRequestPanelStackGet::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::PullRequestStackRebase::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::GitResolvePullRequest::NAME));
        assert!(DETACHED.contains(&s1_protocol::ops::GitPreparePullRequestThread::NAME));
    }

    #[test]
    fn dispatch_future_stays_small_for_windows_stacks() {
        fn size<F, Fut>(_: F) -> usize
        where
            F: Fn(
                &'static std::sync::Arc<crate::engine::Engine>,
                &'static s1_protocol::rpc::Request,
            ) -> Fut,
        {
            std::mem::size_of::<Fut>()
        }
        let bytes = size(super::handle);
        assert!(bytes <= 1024, "dispatch future grew to {bytes} bytes");
    }

    #[test]
    fn file_and_image_reads_encode_off_the_async_workers() {
        assert_eq!(
            BLOCKING,
            [
                s1_protocol::ops::CommandOutputRead::NAME,
                s1_protocol::ops::ThreadTurn::NAME,
                WorkspaceFileRead::NAME,
                WorkspaceImageRead::NAME,
                ViewedImageRead::NAME,
                ToolOutputImageRead::NAME,
                AttachmentImageRead::NAME,
                HtmlRenderRead::NAME
            ]
        );
    }
}
