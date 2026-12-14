mod access;
mod acp_registry;
mod actions;
mod attachments;
mod branches;
mod bridge;
mod client;
mod codes;
mod connect;
mod drafts;
mod forge_list;
mod git_history;
mod issues;
mod live;
mod onboarding;
mod pr_panel;
mod pr_thread;
mod review;
mod review_guide;
mod rpc;
mod source_control;
mod state;
mod terminal;
mod topics;
mod updates;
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
