pub mod asset;
#[cfg(not(target_arch = "wasm32"))]
mod client;
mod clock;
#[cfg(not(target_arch = "wasm32"))]
pub mod forward;
#[cfg(not(target_arch = "wasm32"))]
mod launch;
pub mod peers;
mod pipe;
pub mod remote;
mod session;

pub use crate::link::{Link, OfflineReason};
#[cfg(not(target_arch = "wasm32"))]
pub use client::DaemonClient;
#[cfg(not(target_arch = "wasm32"))]
pub use launch::{
    DaemonLaunch, application_home, default_home, find_program, spawn_daemon, with_application_home,
};
#[cfg(not(target_arch = "wasm32"))]
pub use s1_transport::default_socket_path;
pub use session::{SessionHandle, SessionInbox, Update, channel, remote_channel};

#[cfg(not(target_arch = "wasm32"))]
pub use session::{SessionConfig, run, run_until, stop_local_daemon, stop_local_for_quit};
