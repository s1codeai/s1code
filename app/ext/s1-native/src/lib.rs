mod access;
mod acp_registry;
mod actions;
mod assets;
mod attachments;
mod background;
mod branches;
mod bridge;
mod browser;
mod client;
mod clock;
mod codes;
mod computers;
mod connect;
mod drafts;
mod forge_list;
mod git_history;
mod host;
mod issues;
mod live;
mod onboarding;
mod peers;
#[cfg(target_os = "macos")]
mod popup;
mod pr_panel;
mod pr_thread;
mod reads;
mod review;
mod review_guide;
mod rpc;
mod source_control;
mod state;
mod terminal;
mod thread_cache;
mod topics;
mod updates;
mod uploads;
mod view;
mod workbench;
mod workspace;
mod worktree;

use nsh_core::prelude::*;

use client::Client;

#[native_module("s1-native")]
fn native(registry: &mut Registry) {
    #[cfg(target_os = "macos")]
    popup::keep_focus();
    registry.module::<Client>();
}
