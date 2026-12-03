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
mod workspace;

use nsh_core::prelude::*;

pub use client::Client;
pub use codes::{
    ActionCode, AgentKind, AgentStatus, Connection, ContextResetReason, Decision, DelegationStatus,
    EnvironmentKind, FollowUp, InteractionMode, ItemKind, ItemStatus, ItemUpdateKind,
    OfflineReason, PermissionMode, PlanEntryStatus, SystemCode, TerminalChunkKind, ThreadStatus,
    Transport,
};
pub use failure::{ActionResult, FailureCode};
pub use views::{
    AgentSettingsView, AgentView, ApprovalView, CapabilityView, DaemonInfoView, EnvVarView,
    EnvironmentView, FileEntryView, FileListView, FileTextView, HunkView, ImageView, ItemUpdate,
    ItemView, LocationView, ModelView, PlanEntryView, ProjectView, SettingsView, TerminalChunk,
    TerminalListView, TerminalView, ThreadOptions, ThreadView, TierView, TurnView,
};

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
