pub use dunce::canonicalize;

pub const WINDOWS_DAEMON_LOCK: &str = "run/serve.lock";
pub const UNIX_DAEMON_LOCK: &str = "daemon.lock";
pub const SERVICE_LAUNCHER_LOCK: &str = "service-launcher.lock";
pub const CLIENT_LAUNCH_LOCK: &str = "client-launch.lock";

#[cfg(unix)]
pub use UNIX_DAEMON_LOCK as DAEMON_LOCK;
#[cfg(windows)]
pub use WINDOWS_DAEMON_LOCK as DAEMON_LOCK;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
pub const BACKGROUND_PROCESS_FLAGS: u32 = 0x0000_0200 | CREATE_NO_WINDOW;

#[cfg(all(test, windows))]
#[test]
fn canonicalize_returns_a_native_drive_path_for_a_regular_directory() {
    use std::path::{Component, Prefix};

    let path = canonicalize(std::env::temp_dir()).unwrap();
    assert!(matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    ));
}
