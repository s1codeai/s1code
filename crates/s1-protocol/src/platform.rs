pub use dunce::canonicalize;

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
