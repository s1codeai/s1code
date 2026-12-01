mod action;
mod client;
mod failure;
mod listeners;
#[cfg(not(target_arch = "wasm32"))]
mod live;
mod publish;
mod scene;
mod session;
mod state;
mod views;

use nsh_core::prelude::*;

pub use client::Client;
pub use failure::{ActionResult, FailureCode};
pub use views::{
    AgentSettingsView, AgentView, ApprovalView, DaemonInfoView, EnvVarView, EnvironmentView,
    HunkView, ItemUpdate, ItemView, LocationView, ModelView, PlanEntryView, ProjectView,
    SettingsView, ThreadView, TierView, TurnView,
};

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
