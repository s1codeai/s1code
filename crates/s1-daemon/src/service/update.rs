mod ipc;
mod launcher;
mod prune;
mod release;
mod state;

pub use ipc::{LAUNCHER_CONTEXT_ENV, ServiceChild};
pub(super) use launcher::{install_launcher, launcher_path};
pub use launcher::{launch, preflight, serve_lock};
pub use prune::RuntimeStatus;
pub(super) use prune::runtime_status;
pub(crate) use release::{GitHub, ReleaseIndex, channel, signing_key, stage, target_version};

pub use s1_protocol::update::VERSION;

const STAGING_PREFIX: &str = ".staging-";
