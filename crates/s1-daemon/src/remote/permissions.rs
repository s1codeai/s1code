use s1_protocol::{
    ErrorCode, Op, Request, RpcError,
    ops::*,
    remote::{Grants, Scope},
    settings::Settings,
};

enum Access {
    Session,
    Owner,
    Scope(Scope),
    Settings,
    Browser,
    Connect,
}

fn access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        Hello::NAME | EnvironmentDescribe::NAME | RemoteEcho::NAME | DeviceLeave::NAME => {
            Access::Session
        }
        EnvSync::NAME
        | EnvSubscribe::NAME
        | AgentList::NAME
        | AgentWorkspaceCatalog::NAME
        | SettingsGet::NAME
        | ThreadSubscribe::NAME
        | ThreadUnsubscribe::NAME
        | ThreadHistory::NAME
        | ThreadTurn::NAME
        | CommandOutputRead::NAME
        | HtmlRenderRead::NAME
        | ThreadContextGet::NAME
        | GitSummaryGet::NAME
        | GitStatusRefresh::NAME
        | GitRefsList::NAME
        | ProjectWorktreeRefsGet::NAME
        | WorktreeList::NAME
        | WorktreeRefresh::NAME
        | EditorList::NAME
        | HostLoadGet::NAME => Access::Scope(Read),
        ProjectCreate::NAME
        | ProjectAddCheckout::NAME
        | AgentSessionImport::NAME
        | ProjectUpdate::NAME
        | ProjectRemove::NAME
        | ProjectEnsureScratch::NAME
        | ThreadCreate::NAME
        | SideDiscard::NAME
        | SideLaunch::NAME
        | ThreadLaunch::NAME
        | ThreadProvision::NAME
        | ThreadFork::NAME
        | ThreadUpdate::NAME
        | ThreadDelete::NAME
        | ThreadMoveToWorktree::NAME
        | MessageSend::NAME
        | MessageDispatch::NAME
        | QueueUpdate::NAME
        | AttachmentUpload::NAME
        | AttachmentPrepare::NAME
        | AttachmentDiscard::NAME
        | RunCancel::NAME
        | CancelTurn::NAME
        | PermissionResolve::NAME
        | QuestionAnswer::NAME
        | QuestionDismiss::NAME
        | SecretAnswer::NAME
        | EditorOpen::NAME
        | WorktreeSetupCancel::NAME
        | WorktreeSetupRetry::NAME
        | WorktreeSetupLocal::NAME => Access::Scope(Operate),
        AgentUpdate::NAME
        | AgentRefresh::NAME
        | ProviderInstallStart::NAME
        | ProviderInstallState::NAME
        | ProviderInstallCancel::NAME
        | ProviderAuthStart::NAME
        | ProviderAuthState::NAME
        | ProviderAuthRespond::NAME
        | ProviderAuthComplete::NAME
        | ProviderAuthCancel::NAME
        | ProviderRefresh::NAME
        | ProviderLogin::NAME
        | AcpRegistryList::NAME
        | AcpRegistryPrepare::NAME => Access::Scope(Providers),
        SettingsUpdate::NAME => Access::Settings,
        BrowserRuntime::NAME => Access::Browser,
        FilesystemBrowse::NAME
        | WorkspaceEntriesList::NAME
        | WorkspaceSearchQuery::NAME
        | AssetUrl::NAME
        | AssetCover::NAME
        | WorkspaceFileRead::NAME
        | WorkspaceImageRead::NAME
        | ViewedImageRead::NAME
        | ToolOutputImageRead::NAME
        | AttachmentImageRead::NAME
        | WorktreeBulkPreview::NAME => Access::Scope(FilesRead),
        _unknown => {
            return machine_access(op)
                .or_else(|| workstream_access(op))
                .or_else(|| terminal_access(op))
                .or_else(|| maintenance_access(op))
                .or_else(|| source_control_access(op));
        }
    })
}

fn workstream_access(op: &str) -> Option<Access> {
    use Scope::*;
    match op {
        WorkstreamContentsGet::NAME
        | WorkstreamMemoryRead::NAME
        | WorkstreamFeedGet::NAME
        | WorkstreamRoutinesGet::NAME
        | WorkstreamTasksGet::NAME
        | WorkstreamWatchesGet::NAME => Some(Access::Scope(Read)),
        WorkstreamCreate::NAME
        | WorkstreamUpdate::NAME
        | WorkstreamChat::NAME
        | WorkstreamBriefWrite::NAME
        | WorkstreamMemoryEdit::NAME
        | WorkstreamFileAdd::NAME
        | WorkstreamFileEdit::NAME
        | WorkstreamFeedSeen::NAME
        | WorkstreamPostEdit::NAME
        | WorkstreamRoutineEdit::NAME
        | WorkstreamTaskEdit::NAME
        | WorkstreamWatchEdit::NAME => Some(Access::Scope(Operate)),
        _unknown => None,
    }
}

fn machine_access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        AccessGet::NAME | DevicesList::NAME | PeerList::NAME | PeerHandoffOptions::NAME => {
            Access::Scope(AccessRead)
        }
        PeerNames::NAME | PeerRead::NAME | PeerClose::NAME => Access::Scope(Read),
        name if super::peer::handles_rpc(name) => Access::Scope(AccessWrite),
        ComputerClaim::NAME
        | ComputerRespond::NAME
        | PairIssue::NAME
        | PairRevoke::NAME
        | SessionRevoke::NAME
        | DeviceRevoke::NAME
        | DeviceAccessSet::NAME
        | SharingConfigure::NAME
        | OtherSessionsRevoke::NAME => Access::Scope(AccessWrite),
        ConnectInstall::NAME | ConnectProof::NAME | TailnetAccessConfigure::NAME => {
            Access::Scope(RelayConfigure)
        }
        ConnectWait::NAME => Access::Scope(RelayRead),
        ConnectHost::NAME => Access::Connect,
        ComputerInvite::NAME
        | ComputerWait::NAME
        | ComputerFinish::NAME
        | NetworkAccessConfigure::NAME
        | ServeConfigure::NAME
        | DaemonRestart::NAME
        | DaemonStop::NAME
        | AttachmentStore::NAME
        | DesktopUpdateRegister::NAME
        | DesktopUpdateReport::NAME => Access::Owner,
        _unknown => return None,
    })
}

fn terminal_access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        PreviewSubscribe::NAME | PreviewUnsubscribe::NAME => Access::Scope(Operate),
        ForwardSubscribe::NAME
        | ForwardUnsubscribe::NAME
        | ForwardOpen::NAME
        | ForwardRead::NAME
        | ForwardWrite::NAME
        | ForwardClose::NAME => Access::Scope(PreviewForward),
        ProviderSetupTerminal::NAME
        | TerminalOpen::NAME
        | TerminalWrite::NAME
        | TerminalResize::NAME
        | TerminalClose::NAME => Access::Scope(TerminalOperate),
        TerminalList::NAME | TerminalAttach::NAME | TerminalDetach::NAME => {
            Access::Scope(TerminalRead)
        }
        _unknown => return None,
    })
}

fn maintenance_access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        DaemonInfoGet::NAME | DaemonReleaseGet::NAME | UsageSummaryGet::NAME => {
            Access::Scope(Diagnostics)
        }
        DaemonUpdate::NAME
        | DesktopUpdatePrepare::NAME
        | DesktopUpdateCommit::NAME
        | WorktreeClearCaches::NAME
        | WorktreeCleanup::NAME => Access::Scope(Maintain),
        _unknown => return None,
    })
}

fn source_control_access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        GitCommitMessageGenerate::NAME
        | GitPull::NAME
        | CheckpointRollback::NAME
        | WorktreeRemove::NAME
        | WorktreeRestore::NAME
        | WorktreeBulkRemove::NAME => Access::Scope(SourceControl),
        GitHistoryGet::NAME
        | VcsListRefs::NAME
        | GitResolvePullRequest::NAME
        | PullRequestStackGet::NAME
        | PullRequestPanelGet::NAME
        | PullRequestPanelStackGet::NAME
        | ThreadIssueGet::NAME
        | IssueCommentsGet::NAME
        | ForgePullRequestReviewerCandidates::NAME
        | ForgePullRequestLabelCandidates::NAME
        | ForgePullRequestFilesViewed::NAME
        | ForgePullRequestReviewGuide::NAME
        | ForgePullRequestCheckLogs::NAME
        | ForgePullRequestActivity::NAME
        | ForgePullRequestDiff::NAME
        | ForgePullRequestLinkedThreads::NAME
        | ForgeIssueCandidates::NAME
        | ForgeIssueLinkedThreads::NAME
        | ForgeIssueTimeline::NAME
        | ForgeFilterCandidates::NAME
        | ForgeList::NAME
        | ForgePullRequestGet::NAME
        | ForgeIssueGet::NAME
        | SourceControlDiscover::NAME
        | SourceControlAppAccessGet::NAME
        | SourceControlLookupRepository::NAME
        | SourceControlSearchRepositories::NAME
        | SourceControlPublishPreviewGet::NAME => Access::Scope(Read),
        GitDiffGet::NAME | GitCommitsList::NAME | GitActionInfoGet::NAME => {
            Access::Scope(FilesRead)
        }
        ProjectCreateNew::NAME
        | ForgePullRequestGenerateReviewGuide::NAME
        | ThreadLinkPullRequest::NAME
        | ThreadUnlinkPullRequest::NAME
        | ThreadWatchPullRequest::NAME
        | ThreadLinkIssue::NAME
        | ThreadUnlinkIssue::NAME => Access::Scope(Operate),
        SourceControlSignInStart::NAME
        | SourceControlSignInWait::NAME
        | SourceControlSignInCancel::NAME
        | SourceControlSignOut::NAME => Access::Scope(Settings),
        GitRunStackedAction::NAME
        | GitPreparePullRequestThread::NAME
        | VcsCreateRef::NAME
        | VcsSwitchRef::NAME
        | VcsInit::NAME
        | ThreadSelectBranch::NAME
        | ProjectCloneStart::NAME
        | ProjectCloneCancel::NAME
        | ProjectCloneRetry::NAME
        | SourceControlPublishRepository::NAME
        | ForgePullRequestRunAction::NAME
        | ForgePullRequestUpdate::NAME
        | ForgePullRequestComment::NAME
        | ForgePullRequestSubmitReview::NAME
        | ForgePullRequestReplyToThread::NAME
        | ForgePullRequestSetThreadResolution::NAME
        | ForgePullRequestSetReaction::NAME
        | ForgePullRequestRequestReviewers::NAME
        | ForgePullRequestSetLabels::NAME
        | ForgePullRequestSetFilesViewed::NAME
        | ForgeIssueComment::NAME
        | ForgeIssueUpdate::NAME
        | ForgeIssueSetState::NAME
        | ForgeIssueSetReaction::NAME
        | PullRequestPanelAct::NAME
        | PullRequestStackRebase::NAME
        | ThreadIssueSetState::NAME => Access::Scope(SourceControl),
        _unknown => return None,
    })
}

pub(crate) fn authorize(grants: &Grants, request: &Request) -> Result<(), RpcError> {
    let need = |scope: Scope| {
        if grants.contains(scope) {
            Ok(())
        } else {
            Err(RpcError::new(ErrorCode::InsufficientScope).with("required_scope", scope.as_str()))
        }
    };
    match access(&request.op) {
        None => Err(RpcError::new(ErrorCode::UnknownOp)),
        Some(Access::Owner) => Err(RpcError::new(ErrorCode::LocalOwnerRequired)),
        Some(Access::Session) => Ok(()),
        Some(Access::Scope(scope)) => need(scope),
        Some(Access::Connect) => {
            use s1_protocol::connect::HostAction as A;
            match request.params::<ConnectHost>()? {
                A::Status => need(Scope::RelayRead),
                A::Link { .. } | A::Unlink { account: Some(_) } => {
                    Err(ErrorCode::LocalOwnerRequired.into())
                }
                A::Unlink { account: None } | A::ConfirmUnlink { .. } | A::Policy { .. } => {
                    need(Scope::RelayWrite)
                }
                A::Approve { .. } | A::Deny { .. } | A::Revoke { .. } => need(Scope::AccessWrite),
            }
        }
        Some(Access::Browser) => {
            need(Scope::Settings)?;
            need(Scope::Providers)
        }
        Some(Access::Settings) => {
            let patch = request.params::<SettingsUpdate>()?;
            if patch.browser.is_some() {
                need(Scope::Providers)?;
            }
            let provider = !patch.agents.is_empty()
                || patch.agent_model_patch.is_some()
                || patch.provider_instance_mutation.is_some();
            if provider {
                need(Scope::Providers)?
            }
            let settings = s1_protocol::settings::SettingsUpdateParams {
                agents: Vec::new(),
                agent_model_patch: None,
                provider_instance_mutation: None,
                ..patch
            };
            if !provider || settings != Default::default() {
                need(Scope::Settings)?
            }
            Ok(())
        }
    }
}

pub(crate) fn redact(settings: &mut Settings) {
    settings.browser.executable.clear();
    settings.browser.endpoint.clear();
    settings.browser.source = s1_protocol::browser::BrowserSource::Disabled;
    settings.agents.clear();
    settings.provider_instances.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_update_authority_separates_the_host_from_the_initiator() {
        for op in [DesktopUpdateRegister::NAME, DesktopUpdateReport::NAME] {
            assert!(matches!(access(op), Some(Access::Owner)));
        }
        for op in [DesktopUpdatePrepare::NAME, DesktopUpdateCommit::NAME] {
            assert!(matches!(access(op), Some(Access::Scope(Scope::Maintain))));
        }
    }

    #[test]
    fn shell_reads_file_reads_terminal_observation_and_mutations_have_distinct_authority() {
        for (op, expected) in [
            (GitSummaryGet::NAME, Scope::Read),
            (IssueCommentsGet::NAME, Scope::Read),
            (ForgePullRequestReviewGuide::NAME, Scope::Read),
            (ForgePullRequestGenerateReviewGuide::NAME, Scope::Operate),
            (ThreadWatchPullRequest::NAME, Scope::Operate),
            (ProjectAddCheckout::NAME, Scope::Operate),
            (AgentUpdate::NAME, Scope::Providers),
            (DaemonReleaseGet::NAME, Scope::Diagnostics),
            (DaemonUpdate::NAME, Scope::Maintain),
            (GitRefsList::NAME, Scope::Read),
            (GitDiffGet::NAME, Scope::FilesRead),
            (FilesystemBrowse::NAME, Scope::FilesRead),
            (ViewedImageRead::NAME, Scope::FilesRead),
            (AssetUrl::NAME, Scope::FilesRead),
            (AssetCover::NAME, Scope::FilesRead),
            (SourceControlSearchRepositories::NAME, Scope::Read),
            (EditorOpen::NAME, Scope::Operate),
            (WorktreeSetupCancel::NAME, Scope::Operate),
            (ForwardSubscribe::NAME, Scope::PreviewForward),
            (ForwardOpen::NAME, Scope::PreviewForward),
            (ForwardRead::NAME, Scope::PreviewForward),
            (ForwardWrite::NAME, Scope::PreviewForward),
            (ForwardClose::NAME, Scope::PreviewForward),
            (PreviewSubscribe::NAME, Scope::Operate),
            (TerminalAttach::NAME, Scope::TerminalRead),
            (TerminalWrite::NAME, Scope::TerminalOperate),
            (AccessGet::NAME, Scope::AccessRead),
            (PairIssue::NAME, Scope::AccessWrite),
            (SessionRevoke::NAME, Scope::AccessWrite),
            (DeviceRevoke::NAME, Scope::AccessWrite),
            (DeviceAccessSet::NAME, Scope::AccessWrite),
            (SharingConfigure::NAME, Scope::AccessWrite),
            (ConnectInstall::NAME, Scope::RelayConfigure),
            (TailnetAccessConfigure::NAME, Scope::RelayConfigure),
        ] {
            assert!(
                matches!(access(op),Some(Access::Scope(s)) if s==expected),
                "{op}"
            );
        }
    }
    #[test]
    fn old_pairings_and_read_only_observers_cannot_change_browser_access() {
        use s1_protocol::browser::BrowserPatch;
        use s1_protocol::settings::SettingsUpdateParams;
        let patch = Request::new::<SettingsUpdate>(
            "settings",
            &SettingsUpdateParams {
                browser: Some(BrowserPatch::AgentAccess { enabled: true }),
                ..Default::default()
            },
        )
        .unwrap();
        for grants in [
            Grants::parse(
                "orchestration:read orchestration:operate terminal:operate settings:write",
            )
            .unwrap(),
            Grants::parse("settings:write preview:forward").unwrap(),
            Grants::parse("preview:forward providers:manage").unwrap(),
        ] {
            assert_eq!(
                authorize(&grants, &patch).unwrap_err().code,
                ErrorCode::InsufficientScope
            );
        }
        assert!(authorize(&Grants::standard(), &patch).is_ok());
    }

    #[test]
    fn every_operation_has_a_remote_policy() {
        for op in NAMES {
            assert!(access(op).is_some(), "{op}");
        }
        let grants = Grants::parse("orchestration:read").unwrap();
        assert!(
            authorize(
                &grants,
                &Request::new::<EnvSubscribe>("1", &Empty {}).unwrap()
            )
            .is_ok()
        );
        assert_eq!(
            authorize(
                &grants,
                &Request::new::<WorktreeCleanup>("2", &Empty {}).unwrap()
            )
            .unwrap_err()
            .code,
            ErrorCode::InsufficientScope
        );
        for request in [
            Request::new::<DaemonRestart>("3", &Empty {}).unwrap(),
            Request::new::<DaemonStop>("4", &Empty {}).unwrap(),
        ] {
            assert_eq!(
                authorize(&Grants::standard(), &request).unwrap_err().code,
                ErrorCode::LocalOwnerRequired
            );
        }
    }
}
