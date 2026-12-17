mod access;
mod acp_registry;
mod actions;
mod attachments;
mod background;
mod branches;
mod bridge;
mod browser;
mod client;
mod clock;
mod codes;
mod connect;
mod drafts;
mod forge_list;
mod git_history;
mod host;
mod issues;
mod live;
mod onboarding;
#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "NSH 0.9.0 popup panels take key and grey the main window; AppKit's _sharesParentKeyState keeps it active until NSH ships the fix"
)]
mod popup_key;
mod pr_panel;
mod pr_thread;
mod reads;
mod review;
mod review_guide;
mod rpc;
mod source_control;
mod state;
mod terminal;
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
    popup_key::install();
    registry.module::<Client>();
}
