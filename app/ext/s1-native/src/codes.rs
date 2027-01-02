use nsh_core::prelude::*;
use s1_client_core::{git_actions, git_history as history_layout, pull_requests};
use s1_protocol::git_history;
use s1_protocol::workstream::{
    event as told, feed, folder, routine, task as project_task, watch, weight,
};
use s1_protocol::{
    acp_registry, asset, attachment, checkpoint, context, git_action, host, item, message, model,
    permission, project_clone, pull_request, settings, source_control, task, workbench, workstream,
    worktree,
};
use s1_protocol::{forge_list, issue, pull_request::panel};

use crate::bridge::Bridge;

use s1_client_core::onboarding as first_run;
use s1_client_core::updates;
use s1_protocol::{handoff, onboarding, peer, remote, update};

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
    HandoffProblem = handoff::Problem {
        Busy,
        Children,
        ReadOnly,
        CloudWorkspace,
        Fenced,
        Invalid,
        Changed,
        Project,
        Unavailable,
        Incompatible,
        Access,
        Git,
        NotRepository,
        Conflict,
        Diverged,
        MissingBase,
        Submodule,
        Lfs,
        TrackedFolders,
        UnsafeFolder,
        TooLarge,
        Storage,
        Agent,
        Interrupted,
        Workstream
    }
);
mirror!(
    HandoffPhase = handoff::Phase {
        Waiting,
        Preparing,
        Sending,
        Checking,
        Moved,
        Failed,
        Received
    }
);
mirror!(
    WorkstreamColor = workstream::WorkstreamColor {
        Red,
        Orange,
        Yellow,
        Green,
        Cyan,
        Blue,
        Purple,
        Pink
    }
);
mirror!(
    WorkRow = weight::WorkRow {
        Light,
        Standard,
        Heavy,
        Review,
        Stronger
    }
);
mirror!(
    WorkReason = weight::WorkReason {
        Named,
        ProjectRow,
        ProjectModel,
        MachineRow,
        MainModel,
        OtherVendor,
        Quota,
        Raised
    }
);
mirror!(PostKind = feed::PostKind { Update, Ask, Idea });
mirror!(PostVote = feed::Vote { Up, Down });
mirror!(MemoryBy = folder::MemoryBy { You, Votes, Chat });
mirror!(
    WatchKind = watch::WatchKind {
        Findings,
        Daily,
        Repository,
        Upstream,
        Peer,
        Packages,
        Newcomers,
        Discussions,
        Feed,
        Online
    }
);
mirror!(
    PullPhase = told::PullPhase {
        Draft,
        Open,
        Failing,
        Merged,
        Closed
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum EventKind {
    Pull,
    Checks,
    Stuck,
    Fixed,
    Packages,
}
mirror!(
    WatchOrigin = watch::WatchOrigin {
        Project,
        Named,
        Found,
        Added
    }
);
mirror!(
    WatchBlock = watch::WatchBlock {
        NoModel,
        SignIn,
        Unavailable
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum BasisKind {
    Chat,
    Memory,
    Brief,
    Place,
    Repository,
    Topic,
    LookAround,
    Day,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum StepKind {
    Tell,
    Open,
    Follow,
}
mirror!(
    TaskStage = project_task::TaskStage {
        Idea,
        Queue,
        Work,
        Review,
        Ready,
        Done
    }
);
mirror!(
    TaskGroup = project_task::TaskGroup {
        You,
        Working,
        Queued,
        Idea,
        Done
    }
);
mirror!(
    CheckState = project_task::CheckState {
        Open,
        Claimed,
        Met,
        Unmet
    }
);
mirror!(
    TaskEventKind = project_task::TaskEventKind {
        Said,
        Noted,
        Found,
        Edited,
        Joined,
        Started,
        Shelved,
        Working,
        Reviewing,
        SentBack,
        Passed,
        Answered,
        Stuck,
        Merged,
        Accepted,
        Finished
    }
);
mirror!(
    TaskTrouble = project_task::TaskTrouble {
        Needs,
        Silent,
        Failed,
        SentBack,
        Closed,
        NotStarted
    }
);
mirror!(
    RoutineRunStatus = routine::RoutineRunStatus {
        Running,
        Done,
        Failed,
        Skipped
    }
);
mirror!(
    PreviewKind = asset::PreviewKind {
        Image,
        Video,
        Audio,
        Pdf,
        Html,
        Mermaid,
        Model,
        Text,
        File
    }
);
mirror!(
    PeerAccess = peer::Access {
        ReadOnly,
        ApprovalRequired,
        AutoAcceptEdits,
        Auto,
        FullAccess
    }
);
mirror!(AgentPolicy = remote::AgentPolicy { Ask, Allow, Never });
mirror!(
    PeerStatus = peer::Status {
        Reachable,
        Unreachable,
        Expired
    }
);
mirror!(
    AssetPurpose = asset::AssetPurpose {
        View,
        Download,
        Cover,
        DarkCover,
        Logo
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum CardKind {
    Page,
    Release,
    Repository,
    Discussion,
    Failure,
    Number,
    Idea,
    Day,
}

mirror!(
    PairingScope = remote::Scope {
        Read,
        Operate,
        Settings,
        Providers,
        RelayRead,
        RelayWrite,
        RelayConfigure,
        AccessRead,
        AccessWrite,
        Maintain,
        Diagnostics,
        TerminalRead,
        TerminalOperate,
        PreviewForward,
        SourceControl,
        FilesRead,
        FilesWrite
    }
);

mirror!(
    AccessLevel = remote::AccessLevel {
        ReadOnly,
        Standard,
        Custom
    }
);

use s1_client_core::net::remote as routes;
mirror!(
    RouteNetwork = routes::RouteNetwork {
        Vpn,
        Loopback,
        Public,
        Lan,
        Tailnet,
        Ssh
    }
);

use s1_client_core::outbox;
mirror!(
    Delivery = outbox::Delivery {
        Waiting,
        Uploading,
        UploadFailed,
        Sending,
        Accepted,
        Unconfirmed,
        Rejected
    }
);
use s1_client_core::forge_list as listing;
mirror!(
    ForgeGroup = listing::ForgeGroup {
        NeedsMe,
        Mine,
        Others
    }
);
mirror!(
    ForgeAttention = listing::ForgeAttention {
        ReviewRequested,
        Conflicts,
        ChangesRequested,
        ChecksFailed,
        ReadyToMerge
    }
);

mirror!(
    ForgeFilterKind = forge_list::ForgeFilterKind {
        Authors,
        Labels,
        Assignees
    }
);
mirror!(
    ForgeListKind = forge_list::ForgeListKind {
        PullRequests,
        Issues
    }
);
mirror!(
    ForgeListState = forge_list::ForgeListState {
        Open,
        Closed,
        Merged,
        All
    }
);
mirror!(
    ForgeListInvolvement = forge_list::ForgeListInvolvement {
        All,
        Authored,
        Reviewing,
        Assigned,
        Mentioned
    }
);
mirror!(
    ForgeListSort = forge_list::ForgeListSort {
        Ready,
        Blocked,
        Updated,
        Newest,
        Oldest,
        Largest,
        Smallest
    }
);
mirror!(
    ForgeListFailureReason = source_control::SourceControlFailureReason {
        MissingTool,
        Unauthenticated,
        Forbidden,
        RateLimited,
        NotFound,
        Unreachable,
        Invalid
    }
);

mirror!(
    SourceControlAuthStatus = source_control::SourceControlProviderAuthStatus {
        Authenticated,
        Unauthenticated,
        Unknown,
    }
);

mirror!(
    AppAccessStatus = source_control::SourceControlAppAccessStatus {
        Covered,
        NotCovered,
        SignedOut
    }
);

mirror!(
    AppSignInFailure = source_control::SourceControlSignInFailure {
        Unsupported,
        NotStarted,
        Cancelled,
        Denied,
        Expired,
        Failed,
    }
);

mirror!(
    RepositoryVisibility = source_control::SourceControlRepositoryVisibility { Private, Public }
);
mirror!(
    RepositoryPublishStatus = source_control::SourceControlPublishStatus {
        Pushed,
        RemoteAdded
    }
);
mirror!(CloneProtocol = project_clone::ProjectCloneProtocol { Auto, Ssh, Https });

mirror!(
    PullRequestState = pull_request::PullRequestState {
        Open,
        Closed,
        Merged
    }
);

mirror!(
    GitHistoryRefKind = git_history::GitHistoryRefKind {
        Branch,
        Remote,
        Tag
    }
);
mirror!(GitHistorySync = git_history::GitHistorySync { Incoming, Outgoing });
mirror!(
    HistoryEdgeKind = history_layout::HistoryEdgeKind {
        Incoming,
        Outgoing,
        Through
    }
);

mirror!(
    PullRequestReviewDecision = pull_request::PullRequestReviewDecision {
        Approved,
        ChangesRequested,
        ReviewRequired
    }
);
mirror!(
    PullRequestLinkSource = pull_request::ThreadPullRequestLinkSource {
        Manual,
        Created,
        Agent,
        Stack,
        StackDismissed
    }
);
mirror!(
    PullRequestMergeStop = pull_request::PullRequestMergeStop {
        HeadChanged,
        ChecksFailed,
        Conflicts,
        ChangesRequested,
        Draft,
        Behind,
        Rejected
    }
);
mirror!(PullRequestUpdateMethod = pull_request::PullRequestUpdateMethod { Merge, Rebase });
mirror!(PullRequestPanelStackKind = panel::PullRequestPanelStackKind { Native, Derived });
mirror!(
    PullRequestFocus = pull_requests::PullRequestFocus {
        Merged,
        Closed,
        Queued,
        Conflicts,
        ActionRequired,
        Failing,
        Cancelled,
        ChangesRequested,
        Draft,
        Pending,
        Incomplete,
        ReviewRequired,
        Behind,
        NoChecks,
        UnverifiedChecks,
        NoReview,
        VerifyMerge,
        NoMethod,
        Ready
    }
);

mirror!(IssueLinkSource = issue::ThreadIssueLinkSource { Manual, Agent });
mirror!(IssueStateCategory = issue::IssueStateCategory { Open, Closed });
mirror!(
    HostPressureLevel = host::HostPressureLevel {
        None,
        Elevated,
        Severe
    }
);

mirror!(
    HostPressureKind = host::HostPressureKind {
        Memory,
        Disk,
        Cpu,
        Io
    }
);

mirror!(
    DefaultPullRequestMergeMethod = settings::DefaultPullRequestMergeMethod {
        LastSelected,
        Merge,
        Squash,
        Rebase
    }
);

mirror!(
    PullRequestMergeMethod = pull_request::PullRequestMergeMethod {
        Merge,
        Squash,
        Rebase,
        FastForward
    }
);
mirror!(
    PullRequestMergeability = pull_request::PullRequestMergeability {
        Mergeable,
        Conflicting,
        Unknown
    }
);
mirror!(
    PullRequestChecksState = pull_request::PullRequestChecksState {
        Passing,
        Failing,
        Pending
    }
);
mirror!(
    PullRequestCheckStatus = pull_request::PullRequestCheckStatus {
        Pending,
        ActionRequired,
        Success,
        Failure,
        Skipped,
        Neutral,
        Cancelled
    }
);
mirror!(
    PullRequestPanelTab = panel::PullRequestPanelTab {
        Description,
        Changes,
        Commits,
        Checks,
        Reviews
    }
);

mirror!(
    AttachmentReason = attachment::AttachmentRejection {
        UnsupportedType,
        Folder,
        TooLarge,
        Unreadable,
        Limit,
        Backlog,
        UnsupportedByAgent,
        Unavailable,
        PersistFailed,
        DiskFull,
        Quota
    }
);

mirror!(
    FailureCode = s1_protocol::ErrorCode {
        ProtocolMismatch,
        HandshakeRequired,
        UnknownOp,
        InvalidParams,
        NotFound,
        AlreadyExists,
        ServerBusy,
        ThreadBusy,
        ThreadChanged,
        CheckoutBusy,
        GitCommitHookFailed,
        GitInitFailed,
        WorktreeUnavailable,
        WorktreeFetchFailed,
        WorktreeCreateFailed,
        WorktreeSparsePatternsUnavailable,
        WorktreeNoCommits,
        ScratchInsideCheckout,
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
        ResultContextUnsupported,
        BrowserUnavailable,
        BrowserInstallFailed,
        BrowserClosed,
        BrowserStale,
        BrowserTimeout,
        BrowserFailed,
        BrowserBlocked,
        BrowserProfileInUse,
        AttachmentRejected,
        HasRunningChildren,
        WorkstreamRefused,
        DoneBlocked,
        ChildStopFailed,
        InsufficientScope,
        TailnetUnavailable,
        TunnelLimit,
        LocalOwnerRequired,
        StopUnsupported,
        RestartUnsupported,
        UpdateUnsupported,
        UpdateFailed,
        AgentStopped,
        RequestTimeout,
        Internal,
    } + {
        Unsupported,
        EmptyMessage,
        HomeUnknown,
        LiveUnavailable,
        PermissionNotPending,
        SessionStartFailed,
        TerminalStartFailed,
        InvalidPairingLink,
        PairingExpired,
        LearnedEnvironmentRoute,
        LastEnvironmentRoute,
        RemoteAuthentication,
        ConnectSignedOut,
        RelayChanged,
        RemoteClockSkew,
        RemoteDns,
        RemoteTls,
        RemoteRefused,
        RemoteTimeout,
        RemoteInvalidResponse,
        RemoteEndpointUnavailable,
        RelayError, ApprovalPending, RequestDenied, DeviceRemoved, SharingOff, TunnelDown, OriginUnreachable, NotLinked, TunnelPending,TunnelNotEnabled,
        SshTarget,
        SshMissing,
        SshAuthentication,
        SshHostUnknown,
        SshHostChanged,
        SshPlatform,
        SshDownload,
        SshSetup,
        SshReleaseUnconfirmed,
        EnvironmentMismatch,
        EnvironmentStorage,
        UnknownEnvironment,
        UnknownThread,
        DraftOccupied,
        DaemonUpdateRequired,
        ClientUpdateRequired,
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
    BranchFailure = workbench::VcsRefFailure {
        BranchAlreadyExists,
        BranchCheckedOutInWorktree,
        CheckoutWouldOverwriteChanges,
        CommandFailed,
        ConfigLocked,
        InvalidRefName,
        RefNameConflict,
        RefNotFound,
    }
);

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
    ProjectClonePhase = project_clone::ProjectClonePhase {
        Running,
        Done,
        Failed,
        Cancelled
    }
);
mirror!(
    ProjectCloneStage = project_clone::ProjectCloneStage {
        Connecting,
        Counting,
        Receiving,
        Resolving,
        Checkout
    }
);
mirror!(
    BranchNamingMode = settings::BranchNamingMode {
        Static,
        Semantic,
        Custom,
    }
);

use s1_protocol::browser as browsing;
mirror!(
    BrowserViewport = browsing::Viewport {
        Fill,
        Phone,
        Tablet,
        Desktop
    }
);
mirror!(
    BrowserAppearance = browsing::Appearance {
        System,
        Light,
        Dark
    }
);
mirror!(
    BrowserSource = browsing::BrowserSource {
        Automatic,
        Managed,
        Executable,
        Connected,
        Disabled
    }
);
mirror!(
    BrowserIssue = browsing::BrowserIssue {
        NotInstalled,
        InvalidPath,
        MissingLibraries,
        ConnectionFailed,
        Disabled,
        LaunchFailed
    }
);
mirror!(
    BrowserSearch = browsing::SearchEngine {
        Google,
        DuckDuckGo,
        Bing,
        Brave,
        Kagi,
        Ecosia,
        Custom
    }
);
mirror!(BrowserLinkTarget = browsing::LinkTarget { App, System });

mirror!(DiffLayout = settings::DiffLayout { Stacked, Split });

mirror!(
    DiffColorScheme = settings::DiffColorScheme {
        RedGreen,
        BlueOrange
    }
);

mirror!(
    SourceControlWritingStyleMode = settings::SourceControlWritingStyleMode {
        RepoConventions,
        ConventionalCommits,
        Custom,
    }
);

mirror!(
    AgentStatus = model::AgentStatus {
        Checking,
        Disabled,
        NotInstalled,
        Unauthenticated,
        Ready,
    }
);

mirror!(
    LimitWindowKind = model::LimitWindowKind {
        Session,
        FiveHour,
        Weekly,
        Monthly,
        Budget
    }
);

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
        Grok,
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
    BackgroundKind = task::BackgroundKind {
        Subagent,
        Command,
        Monitor,
        BackgroundTask,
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

use s1_protocol::{event, ops};

mirror!(
    QueueAction = ops::QueueAction {
        Edit,
        Remove,
        Restore,
        Send,
        Steer
    }
);

mirror!(
    StopReason = event::StopReason {
        EndTurn,
        MaxTokens,
        MaxTurnRequests,
        Refusal,
        Cancelled,
        Failed,
    }
);

mirror!(MessagePhase = message::MessagePhase { Commentary, Answer });

mirror!(
    ContextResetReason = item::ContextResetReason {
        UserRequested,
        ResumeFailed,
    }
);

mirror!(
    SystemCode = item::SystemCode {
        Interrupted,
        RestartContinuation,
        AgentExited,
        AgentError,
        AgentDisabled,
        AgentNotFound,
        AgentNotInstalled,
        AgentAuthRequired,
        CloudAgentNotStarted,
        SideChatContext,
        BranchNotRenamed,
        WorktreeSubmodulesFailed,
    } + { DispatchInvalidated }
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
    ProjectItemKind = context::ProjectItemKind {
        Post,
        Memory,
        Watch,
        Routine,
        File,
        Task,
    }
);

mirror!(
    ResultFormat = context::ResultFormat {
        Code,
        Table,
        Mermaid,
        Command,
        Output,
        Diff,
        Text,
        Html,
    }
);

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
    SecretStatus = item::SecretStatus {
        Pending,
        Saved,
        Declined,
        Cancelled,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum ToolPartKind {
    Text,
    Markdown,
    Json,
    Fields,
    Link,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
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
    SecretRequest,
    HandoffRequest,
    LinkRequest,
    HtmlRender,
    SentMessage,
    Ask,
    ProjectFile,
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
            SecretRequest { .. } => Self::SecretRequest,
            HandoffRequest { .. } => Self::HandoffRequest,
            LinkRequest { .. } => Self::LinkRequest,
            HtmlRender { .. } => Self::HtmlRender,
            SentMessage { .. } => Self::SentMessage,
            Ask { .. } => Self::Ask,
            ProjectFile { .. } => Self::ProjectFile,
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
    DaemonBusy,
    DaemonMissing,
    DaemonStartFailed,
    DaemonStartTimeout,
    Disconnected,
    Rejected,
}

mirror!(
    GitQuickAction = git_actions::GitQuickAction {
        Unavailable,
        Initialize,
        Detached,
        Conflicts,
        Commit,
        CommitPush,
        CommitPushPr,
        PushCreatePr,
        CreatePr,
        Push,
        Pull,
        Diverged,
        NoRemote,
        NoCommitsToPush,
        Merged,
        UpToDate,
    }
);

mirror!(
    GitPullStatus = workbench::GitPullStatus {
        Pulled,
        SkippedUpToDate,
    }
);

mirror!(
    GitActionProgressLabel = git_action::GitActionProgressLabel {
        PreparingFeatureBranch,
        GeneratingCommitMessage,
        Committing,
        Pushing,
        GeneratingPrContent,
        CreatingPr,
    }
);

mirror!(
    GitStackedAction = git_action::GitStackedAction {
        Commit,
        Push,
        CreatePr,
        CommitPush,
        CommitPushPr,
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
    WorktreeSubmodules = settings::WorktreeSubmodules {
        Recursive,
        TopLevel,
        None,
    }
);
mirror!(
    WorktreeSetup = worktree::WorktreeSetup {
        FetchingBase,
        Creating,
        Submodules,
        Naming,
        Cancelling,
        Cancelled,
        Failed,
        SparsePatternsUnavailable,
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
        Submodules,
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
        Done,
        Merged,
        Unchanged
    }
);
mirror!(WorktreeCleanupTrigger = worktree::WorktreeCleanupTrigger { Automatic, Manual });

mirror!(
    UpdateSkip = updates::Skip {
        TurnedOff,
        ConnectionError,
        NotConnected,
        Loading,
        NoPermission,
        AlreadyUpdating,
        ManualUpdate,
        UpdateOnThatMachine,
        DesktopUpdatesDisabled,
        OtherChannel,
        ClientUpdateRequired
    }
);
mirror!(
    UpdateProgress = updates::Progress {
        Waiting,
        Ready,
        Downloading,
        Restarting,
        Done,
        Failed
    }
);
mirror!(
    UpdateRunPhase = updates::RunPhase {
        Updating,
        Ready,
        Installing,
        Finished
    }
);
mirror!(
    UpdateDaemonAction = updates::DaemonAction {
        Update,
        RestartBundled,
        UpdateDesktop
    }
);
mirror!(UpdateChannel = update::ReleaseChannel { Stable, Nightly });
mirror!(AppUpdateKind = updates::AppUpdateKind { App, Package });
mirror!(
    AgentMaintenanceStatus = update::AgentUpdateStatus {
        Idle,
        Queued,
        Running,
        Succeeded,
        Failed,
        Unchanged
    }
);

use s1_protocol::{pull_request::tools as review_tools, review, review_guide};
mirror!(
    GuideStatus = review_guide::GuideStatus {
        Running,
        Ready,
        Failed
    }
);
mirror!(
    GuideFailure = review_guide::GuideFailure {
        ReadChange,
        HeadChanged,
        Generation,
        InvalidGuide,
        Save
    }
);
mirror!(
    GuideAttentionKind = review_guide::GuideAttentionKind {
        Tradeoff,
        Contract,
        Product,
        Risk,
        Accessibility
    }
);
mirror!(
    ReviewAction = review::ReviewAction {
        Merge,
        EnableAutoMerge,
        DisableAutoMerge,
        Ready,
        Draft,
        Close,
        Reopen,
        DeleteBranch
    }
);
mirror!(
    ReactionContent = review::ReactionContent {
        ThumbsUp,
        ThumbsDown,
        Laugh,
        Hooray,
        Confused,
        Heart,
        Rocket,
        Eyes
    }
);
mirror!(
    FileViewedState = review::FileViewedState {
        Unviewed,
        Viewed,
        Dismissed
    }
);
mirror!(
    IssueEventKind = review::IssueEventKind {
        Closed,
        Reopened,
        Labeled,
        Unlabeled,
        Assigned,
        Unassigned,
        Renamed,
        Referenced
    }
);
mirror!(ReviewSide = review::ReviewSide { Left, Right });
mirror!(
    ReviewCommentKind = review::ReviewCommentKind {
        IssueComment,
        Review,
        ReviewComment
    }
);
mirror!(
    PullRequestReviewVerdict = review_tools::PullRequestReviewVerdict {
        Comment,
        Approve,
        RequestChanges
    }
);
mirror!(PullRequestUpdateState = review_tools::PullRequestUpdateState { Open, Closed });
mirror!(ReviewLineSide = review_tools::ReviewLineSide { New, Old });
