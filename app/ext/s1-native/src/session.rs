#[cfg(target_arch = "wasm32")]
use s1_protocol::Op;
#[cfg(target_arch = "wasm32")]
use s1_protocol::RpcError;
use s1_protocol::ids::ClientMsgId;

#[cfg(not(target_arch = "wasm32"))]
pub use s1_client_core::net::SessionHandle as Session;

#[cfg(target_arch = "wasm32")]
pub enum Session {}

#[cfg(target_arch = "wasm32")]
impl Session {
    pub async fn request<O: Op>(&self, _params: &O::Params) -> Result<O::Output, RpcError> {
        match *self {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn client_msg_id(_session: &Session) -> ClientMsgId {
    ClientMsgId::new()
}

#[cfg(target_arch = "wasm32")]
pub fn client_msg_id(session: &Session) -> ClientMsgId {
    match *session {}
}

pub fn current() -> Option<Session> {
    #[cfg(not(target_arch = "wasm32"))]
    return crate::live::session();
    #[cfg(target_arch = "wasm32")]
    None
}
