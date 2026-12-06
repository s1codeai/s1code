mod acp_registry;
mod action;
mod client;
mod codes;
mod failure;
mod listeners;
#[cfg(not(target_arch = "wasm32"))]
mod live;
#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod live;
mod publish;
mod session;
mod state;
mod terminal;
mod views;
mod workbench;
mod workspace;
mod worktree;

use nsh_core::prelude::*;

pub use acp_registry::{
    RegistryAgentView, RegistryAvailability, RegistryCatalogView, RegistryDistribution,
    RegistryFailure,
};
pub use client::Client;
pub use codes::{
    ActionCode, AgentKind, AgentStatus, Connection, ContextKind, ContextResetReason,
    CreationSource, Decision, DelegationStatus, DiffScope, EditorKind, EntryKind, EnvironmentKind,
    FollowUp, GitFileStatus, InteractionMode, ItemKind, ItemStatus, ItemUpdateKind,
    LimitWindowKind, OfflineReason, PermissionMode, PlanEntryStatus, ProviderAuthStatus,
    ProviderState, ProviderStatusMessage, RollbackReason, SystemCode, TerminalChunkKind,
    ThreadStatus, Transport,
};
pub use codes::{
    GitQuickAction, WorktreeCleanupCause, WorktreeCleanupTrigger, WorktreeKeepWhen,
    WorktreeProtection, WorktreeRemovalOutcome,
};
pub use failure::{ActionResult, FailureCode};
pub use views::{
    AgentSettingsView, AgentView, ApprovalView, CapabilityView, ContextFileView, ContextReportView,
    ContextSliceView, ContextToolView, CustomModelNameView, DaemonInfoView, DiffStatView,
    EditorView, EditorsView, EnvVarView, EnvironmentView, FileTextView, GitCommitView,
    GitCommitsView, GitDiffFileView, GitDiffOptions, GitDiffView, GitRefView, GitRefsView,
    GitSummaryView, HunkView, ImageView, ItemUpdate, ItemView, LimitWindowView, LimitsView,
    LocationView, ModelView, PlanEntryView, ProjectView, ProviderHealthView, RollbackView,
    SearchHitView, SelectionContextView, SettingsView, TerminalChunk, TerminalListView,
    TerminalView, ThreadOptions, ThreadView, TierView, TurnView, UsageBucketView, UsageDayView,
    UsagePriceView, UsageSessionsView, UsageSummaryView, WorkspaceEntriesView, WorkspaceEntryView,
    WorkspaceMode, WorkspaceRequest, WorkspaceSearchView, WorktreeOptionsView,
};
pub use views::{GitActionInfoView, GitActionView, GitCommitOptions};
pub use worktree::{
    ManagedWorktreeView, WorktreeCleanupReportView, WorktreeCleanupRulesView, WorktreeGroupView,
    WorktreeListView, WorktreeMemberView, WorktreeRemovalView,
};

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
