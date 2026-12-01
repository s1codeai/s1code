mod client;
mod listeners;
#[cfg(not(target_arch = "wasm32"))]
mod live;
mod publish;
mod scene;
mod state;
mod views;

use nsh_core::prelude::*;

pub use client::Client;
pub use views::{
    ActionResult, AgentSettingsView, AgentView, ApprovalView, DaemonInfoView, EnvVarView,
    EnvironmentView, FailureCode, HunkView, ItemUpdate, ItemView, LocationView, ModelView,
    PlanEntryView, ProjectView, SceneView, SettingsView, ThreadView, TierView, TurnView,
};

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
