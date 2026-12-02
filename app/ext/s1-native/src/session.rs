use s1_protocol::ids::ClientMsgId;

#[cfg(not(target_arch = "wasm32"))]
pub use s1_client_core::net::SessionHandle as Session;

#[cfg(target_arch = "wasm32")]
pub use crate::live::Session;

#[cfg(not(target_arch = "wasm32"))]
pub fn client_msg_id(_session: &Session) -> ClientMsgId {
    ClientMsgId::new()
}

#[cfg(target_arch = "wasm32")]
pub fn client_msg_id(session: &Session) -> ClientMsgId {
    session.message_id()
}

pub fn current() -> Option<Session> {
    crate::live::session()
}
