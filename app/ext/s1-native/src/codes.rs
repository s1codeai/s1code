use nsh_core::prelude::*;
use s1_client_core::git_actions;
use s1_protocol::{
    acp_registry, checkpoint, context, item, model, permission, settings, task, workbench, worktree,
};

use crate::bridge::Bridge;

use s1_client_core::onboarding as first_run;
use s1_protocol::onboarding;

macro_rules! mirror {
    ($(#[$meta:meta])* $name:ident = $module:ident::$source:ident { $($(#[$attr:meta])* $variant:ident),+ $(,)? }) => {
        mirror!($(#[$meta])* $name = $module::$source { $($(#[$attr])* $variant),+ } + {});

        impl From<$name> for $module::$source {
            fn from(value: $name) -> Self {
                match value {
                    $($name::$variant => Self::$variant),+
                }
            }
        }
    };
    ($(#[$meta:meta])* $name:ident = $module:ident::$source:ident { $($(#[$attr:meta])* $variant:ident),+ $(,)? } + { $($local:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
        pub enum $name {
            $($(#[$attr])* $variant,)+
            $($local,)*
        }

        impl From<$module::$source> for $name {
            fn from(value: $module::$source) -> Self {
                match value {
                    $($module::$source::$variant => Self::$variant),+
                }
            }
        }

        impl Bridge<$name> for $module::$source {
            fn bridge(self) -> $name {
                self.into()
            }
        }
    };
}

mirror!(
    FailureCode = s1_protocol::ErrorCode {
        ProtocolMismatch,
        HandshakeRequired,
        UnknownOp,
        InvalidParams,
        NotFound,
        AlreadyExists,
        ThreadBusy,
        CheckoutBusy,
        WorktreeUnavailable,
        WorktreeFetchFailed,
        WorktreeCreateFailed,
        WorktreeNoCommits,
        AlreadyResolved,
        PermissionExpired,
        AgentNotFound,
        AgentDisabled,
        AgentStartFailed,
        AgentAuthRequired,
        NotARepository,
        Disconnected,
        RollbackFailed,
        ContextTransferPending,
        HasRunningChildren,
        ChildStopFailed,
        InsufficientScope,
        TailnetUnavailable,
        LocalOwnerRequired,
        RestartUnsupported,
        Internal,
    } + {
        EmptyMessage,
        HomeUnknown,
        LiveUnavailable,
        PermissionNotPending,
        SessionStartFailed,
        InvalidPairingLink,
        PairingExpired,
        LearnedEnvironmentRoute,
        LastEnvironmentRoute,
        RemoteAuthentication,
        RemoteClockSkew,
        RemoteDns,
        RemoteTls,
        RemoteRefused,
        RemoteTimeout,
        RemoteInvalidResponse,
        RemoteEndpointUnavailable,
        RelayError, ApprovalPending, TunnelDown, OriginUnreachable, NotLinked, TunnelPending,TunnelNotEnabled,
        EnvironmentMismatch,
        EnvironmentStorage,
        UnknownEnvironment,
        UnknownThread,
    }
);

mirror!(
    FirstRunDecision = first_run::FirstRunDecision {
        Pending,
        App,
        Wizard
    }
);
mirror!(
    AuthPhase = onboarding::AuthPhase {
        Idle,
        Starting,
        Waiting,
        Verifying,
        Succeeded,
        Failed,
        Cancelled
    }
);
mirror!(
    InstallPhase = onboarding::InstallPhase {
        Idle,
        Downloading,
        Extracting,
        Verifying,
        Succeeded,
        Failed,
        Cancelled
    }
);
mirror!(
    SetupFailure = onboarding::SetupFailure {
        InstallFailed,
        SignInFailed,
        VerificationFailed,
        DeviceCodeDisabled,
        TimedOut
    }
);
mirror!(
    TerminalStep = onboarding::TerminalStep {
        TerminalInstall,
        TerminalSignIn
    }
);
mirror!(CallbackMode = onboarding::CallbackMode { Server, Client });

mirror!(RegistryDistribution = acp_registry::AcpRegistryDistribution { Binary, Npx, Uvx });

mirror!(
    RegistryAvailability = acp_registry::AcpRegistryAvailability {
        Installed,
        NeedsInstall,
        RunnerUnavailable,
    }
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum RegistryFailure {
    Disconnected,
    RegistryUnavailable,
    CatalogChanged,
    ConfirmationRequired,
    RunnerUnavailable,
    DownloadFailed,
    ChecksumMismatch,
    ArchiveInvalid,
    InstallFailed,
}

impl From<acp_registry::AcpRegistryFailure> for RegistryFailure {
    fn from(failure: acp_registry::AcpRegistryFailure) -> Self {
        use acp_registry::AcpRegistryFailure as Source;
        match failure {
            Source::RegistryUnavailable => Self::RegistryUnavailable,
            Source::CatalogChanged => Self::CatalogChanged,
            Source::ConfirmationRequired => Self::ConfirmationRequired,
            Source::RunnerUnavailable => Self::RunnerUnavailable,
            Source::DownloadFailed => Self::DownloadFailed,
            Source::ChecksumMismatch => Self::ChecksumMismatch,
            Source::ArchiveInvalid => Self::ArchiveInvalid,
            Source::InstallFailed => Self::InstallFailed,
        }
    }
}

mirror!(
    RollbackReason = checkpoint::RollbackFailure {
        RollbackTargetInvalid,
        ActiveProviderChanged,
        ProviderTurnUnavailable,
        SharedWorkspace,
        UnexpectedFailure,
    }
);

mirror!(
    SkillScope = model::SkillScope {
        User,
        Project,
        Plugin,
        System,
    }
);

mirror!(
    ThreadStatus = model::ThreadStatus {
        Idle,
        Running,
        WaitingApproval,
        Completed,
        Failed,
        Cancelled,
        Interrupted,
    }
);

mirror!(
    PermissionMode = permission::PermissionMode {
        ApprovalRequired,
        AutoAcceptEdits,
        Auto,
        FullAccess,
    }
);

mirror!(
    Decision = permission::Decision {
        Deny,
        AllowOnce,
        AllowSession,
    }
);

mirror!(InteractionMode = task::InteractionMode { Plan, Default });

mirror!(FollowUp = settings::FollowUp { Queue, Steer });

mirror!(
    AgentStatus = model::AgentStatus {
        Checking,
        Disabled,
        NotInstalled,
        Unauthenticated,
        Ready,
    }
);

mirror!(LimitWindowKind = model::LimitWindowKind { FiveHour, Weekly });

mirror!(
    ProviderState = model::ProviderState {
        Ready,
        Warning,
        Error,
        Disabled
    }
);
mirror!(
    ProviderAuthStatus = model::ProviderAuthStatus {
        Authenticated,
        Unauthenticated,
        Unknown
    }
);
mirror!(
    ProviderStatusMessage = model::ProviderStatusMessage {
        CliMissing,
        SignInRequired,
        SignInUnchecked,
        CheckIncomplete,
        ShadowHomeInvalid,
        VersionUnsupported,
    }
);

mirror!(
    AgentKind = model::AgentKind {
        Acp,
        Agy,
        Claude,
        Codex,
        Dsh,
        Fake,
        Opencode,
        Pi,
    }
);

mirror!(
    ActionCode = item::ActionCode {
        Read,
        Search,
        List,
        Edit,
        Create,
        Delete,
        Move,
        Execute,
        Delegate,
        Fetch,
        Call,
    }
);

mirror!(
    #[derive(Default)]
    ItemStatus = item::ItemStatus {
        #[default]
        Pending,
        Running,
        Completed,
        Failed,
        Cancelled,
    }
);

mirror!(
    PlanEntryStatus = item::PlanEntryStatus {
        Pending,
        InProgress,
        Completed,
    }
);

mirror!(
    DelegationStatus = item::DelegationStatus {
        Queued,
        Starting,
        Waiting,
        Interrupted,
        Running,
        Completed,
        Failed,
        Cancelled,
    }
);

mirror!(
    ContextResetReason = item::ContextResetReason {
        UserRequested,
        ResumeFailed,
    }
);

mirror!(
    SystemCode = item::SystemCode {
        Interrupted,
        AgentExited,
        AgentError,
        AgentDisabled,
        AgentNotFound,
        AgentNotInstalled,
        AgentAuthRequired,
        SideChatContext,
        BranchNotRenamed,
    }
);

mirror!(ProjectKind = model::ProjectKind { Workspace, Scratch });

mirror!(PendingRequestKind = model::PendingRequestKind { Approval, Question });

mirror!(
    CreationSource = model::CreationSource {
        Web,
        Mobile,
        Mcp,
        Provider,
        Server,
        SideChat,
    }
);

mirror!(
    DiffScope = workbench::DiffScope {
        Base,
        Uncommitted,
        Commit,
        Turn,
        Thread
    }
);

mirror!(
    GitFileStatus = workbench::GitFileStatus {
        Added,
        Modified,
        Deleted,
        Renamed,
        Untracked,
        Conflicted,
    }
);

mirror!(EntryKind = workbench::EntryKind { File, Dir });

mirror!(
    ContextKind = context::ContextKind {
        Messages,
        SystemPrompt,
        SystemTools,
        McpTools,
        McpInstructions,
        CustomAgents,
        MemoryFiles,
        Skills,
        CachedInput,
        NewInput,
        Output,
        Reasoning,
        Other,
        AutocompactBuffer,
        FreeSpace,
        McpToolsDeferred,
        SystemToolsDeferred,
    }
);

mirror!(
    EditorKind = workbench::EditorKind {
        Cursor,
        Vscode,
        Zed,
        Windsurf,
        Xcode,
        Sublime,
        Intellij,
        Finder,
        Terminal,
    }
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PropEnum)]
pub enum ItemKind {
    UserMsg,
    Question,
    ProposedPlan,
    AgentMsg,
    Thought,
    Plan,
    ReadSearch,
    EditDiff,
    ExecCommand,
    Delegation,
    #[default]
    Generic,
    ContextReset,
    System,
}

impl From<&item::ItemBody> for ItemKind {
    fn from(body: &item::ItemBody) -> Self {
        use item::ItemBody::*;
        match body {
            Question { .. } => Self::Question,
            ProposedPlan { .. } => Self::ProposedPlan,
            UserMsg { .. } => Self::UserMsg,
            AgentMsg { .. } => Self::AgentMsg,
            Thought { .. } => Self::Thought,
            Plan { .. } => Self::Plan,
            ReadSearch { .. } => Self::ReadSearch,
            EditDiff { .. } => Self::EditDiff,
            ExecCommand { .. } => Self::ExecCommand,
            Delegation { .. } => Self::Delegation,
            Generic { .. } => Self::Generic,
            ContextReset { .. } => Self::ContextReset,
            System { .. } => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum TerminalChunkKind {
    Reset,
    Output,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum ItemUpdateKind {
    Full,
    Append,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum EnvironmentKind {
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum Transport {
    Connect,
    Local,
    WebSocket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum Connection {
    Available,
    Reconnecting,
    Blocked,
    Connecting,
    Online,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum OfflineReason {
    DaemonUnreachable,
    DaemonMissing,
    DaemonStartFailed,
    DaemonStartTimeout,
    Disconnected,
    Rejected,
}

mirror!(
    GitQuickAction = git_actions::GitQuickAction {
        Unavailable,
        Busy,
        Detached,
        Commit,
        CommitPush,
        Push,
        Pull,
        Diverged,
        NoRemote,
        NoCommitsToPush,
        UpToDate,
    }
);

mirror!(
    WorktreeKeepWhen = worktree::WorktreeKeepWhen {
        AnyLocalFiles,
        UncommittedChanges,
        TrackedChanges
    }
);
mirror!(
    WorktreeSetup = worktree::WorktreeSetup {
        FetchingBase,
        Creating,
        Naming,
        Cancelling,
        Cancelled,
        Failed
    }
);
mirror!(
    WorktreeRecovery = worktree::WorktreeRecovery {
        Missing,
        Restorable,
        Restoring,
        BranchInUse,
        Failed
    }
);
mirror!(
    WorktreeProtection = worktree::WorktreeProtection {
        Symlink,
        OutsideManaged,
        NotLinked,
        External,
        NestedRepository,
        Dirty,
        IgnoredFiles,
        Running,
        SessionOpen,
        TerminalOpen,
        Shared,
        Unmerged,
        DefaultBranchUnknown,
        OperationInProgress,
        Locked,
        Orphan,
        ContainsProject,
        InspectionFailed,
        NoRule,
        ChangedSinceCheck,
        CreationInterrupted,
        RemovalIncomplete,
    }
);
mirror!(
    WorktreeRemovalOutcome = worktree::WorktreeRemovalOutcome {
        Removed,
        Kept,
        Failed
    }
);
mirror!(
    WorktreeCleanupCause = worktree::WorktreeCleanupCause {
        Manual,
        ThreadDeleted,
        Inactive,
        Budget,
        Settled,
        Merged,
        Unchanged
    }
);
mirror!(WorktreeCleanupTrigger = worktree::WorktreeCleanupTrigger { Automatic, Manual });
