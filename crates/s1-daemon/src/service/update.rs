mod ipc;
mod launcher;
mod release;
mod state;

pub use ipc::{LAUNCHER_CONTEXT_ENV, ServiceChild};
pub(super) use launcher::{install_launcher, launcher_path};
pub use launcher::{launch, preflight, serve_lock};
pub(crate) use release::{GitHub, ReleaseIndex, channel, signing_key, stage, target_version};

pub const VERSION: &str = match option_env!("S1_DAEMON_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
