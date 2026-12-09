#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{LocalListener, connect_local, default_socket_path};
#[cfg(windows)]
pub use windows::{LocalListener, connect_local, default_socket_path};
