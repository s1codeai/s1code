mod client;
mod listeners;
mod views;

use nsh_core::prelude::*;

pub use client::Client;
pub use views::{
    ActionResult, ApprovalView, EnvironmentView, HunkView, ItemUpdate, ItemView, LocationView,
    PlanEntryView, ProjectView, SceneView, ThreadView, TurnView,
};

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
