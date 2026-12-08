mod access;
mod acp_registry;
mod actions;
mod bridge;
mod client;
mod codes;
mod connect;
mod drafts;
mod live;
mod onboarding;
mod rpc;
mod state;
mod terminal;
mod topics;
mod view;
mod workbench;
mod workspace;
mod worktree;

use nsh_core::prelude::*;

use client::Client;

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    registry.module::<Client>();
}
