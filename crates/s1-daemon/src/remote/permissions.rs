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
}

fn access(op: &str) -> Option<Access> {
    use Scope::*;
    Some(match op {
        Hello::NAME => Access::Session,
        PairIssue::NAME | DevicesList::NAME | DeviceRevoke::NAME | DaemonRestart::NAME => {
            Access::Owner
        }
        EnvSubscribe::NAME
        | AgentList::NAME
        | AgentWorkspaceCatalog::NAME
        | SettingsGet::NAME
        | ThreadSubscribe::NAME
        | ThreadUnsubscribe::NAME
        | ThreadHistory::NAME
        | ThreadContextGet::NAME => Access::Scope(Read),
        ProjectCreate::NAME
        | ProjectUpdate::NAME
        | ProjectRemove::NAME
        | ProjectEnsureScratch::NAME
        | ThreadCreate::NAME
        | ThreadProvision::NAME
        | ThreadFork::NAME
        | ThreadUpdate::NAME
        | ThreadDelete::NAME
        | ThreadMoveToWorktree::NAME
        | MessageSend::NAME
        | RunCancel::NAME
        | PermissionResolve::NAME
        | QuestionAnswer::NAME => Access::Scope(Operate),
        DaemonInfoGet::NAME | UsageSummaryGet::NAME => Access::Scope(Diagnostics),
        AgentRefresh::NAME
        | ProviderRefresh::NAME
        | ProviderLogin::NAME
        | AcpRegistryList::NAME
        | AcpRegistryPrepare::NAME => Access::Scope(Providers),
        SettingsUpdate::NAME => Access::Settings,
        WorkspaceEntriesList::NAME
        | WorkspaceSearchQuery::NAME
        | WorkspaceFileRead::NAME
        | WorkspaceImageRead::NAME
        | ToolOutputImageRead::NAME
        | EditorList::NAME
        | ProjectWorktreeRefsGet::NAME
        | GitSummaryGet::NAME
        | GitStatusRefresh::NAME
        | GitDiffGet::NAME
        | GitRefsList::NAME
        | GitCommitsList::NAME
        | GitActionInfoGet::NAME
        | WorktreeList::NAME
        | WorktreeRefresh::NAME
        | WorktreeBulkPreview::NAME => Access::Scope(FilesRead),
        EditorOpen::NAME => Access::Scope(FilesWrite),
        GitCommitCreate::NAME
        | GitCommitMessageGenerate::NAME
        | GitPull::NAME
        | GitPush::NAME
        | CheckpointRollback::NAME
        | WorktreeRemove::NAME
        | WorktreeRestore::NAME
        | WorktreeSetupCancel::NAME
        | WorktreeSetupRetry::NAME
        | WorktreeSetupLocal::NAME
        | WorktreeBulkRemove::NAME => Access::Scope(SourceControl),
        WorktreeClearCaches::NAME | WorktreeCleanup::NAME => Access::Scope(Maintain),
        TerminalOpen::NAME | TerminalWrite::NAME | TerminalResize::NAME | TerminalClose::NAME => {
            Access::Scope(TerminalOperate)
        }
        TerminalList::NAME | TerminalAttach::NAME | TerminalDetach::NAME => {
            Access::Scope(TerminalRead)
        }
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
        Some(Access::Settings) => {
            let patch = request.params::<SettingsUpdate>()?;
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
    settings.agents.clear();
    settings.provider_instances.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(
            authorize(
                &Grants::standard(),
                &Request::new::<DaemonRestart>("3", &Empty {}).unwrap()
            )
            .is_err()
        );
    }
}
