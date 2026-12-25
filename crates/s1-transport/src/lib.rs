mod conn;
mod connect;
pub use connect::ConnectTransport;
#[cfg(not(target_arch = "wasm32"))]
mod local;
pub mod pace;
mod parts;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod traffic;
#[cfg(not(target_arch = "wasm32"))]
pub mod websocket;

pub use conn::{Connection, ConnectionReader, ConnectionWriter, Mark, TransportError};
#[cfg(not(target_arch = "wasm32"))]
pub use local::{LocalListener, connect_local, default_socket_path};
pub use parts::{Packed, deflate};
pub use traffic::Traffic;

pub const SOCKET_CHUNK: usize = 64 * 1024;
pub const SOCKET_MESSAGE_LIMIT: usize = s1_wire::MAX_FRAME_LEN + size_of::<u32>();
