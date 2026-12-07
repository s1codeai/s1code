use futures::future::LocalBoxFuture;
use std::{cell::RefCell, rc::Rc, time::Duration};

use super::{Failure, Saved};

pub use s1_transport::{Connection, SOCKET_CHUNK, SOCKET_MESSAGE_LIMIT};

pub trait Host {
    fn http(
        &self,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> LocalBoxFuture<'static, Result<(u16, Vec<u8>), Failure>>;
    fn socket(&self, url: &str) -> LocalBoxFuture<'static, Result<Connection, Failure>>;
    fn delay(&self, time: Duration) -> LocalBoxFuture<'static, ()>;
    fn spawn(&self, task: LocalBoxFuture<'static, ()>);
    fn now(&self) -> i64;
    fn https(&self) -> bool;
    fn load(&self) -> Result<Vec<Saved>, Failure>;
    fn save(&self, saved: &Saved) -> Result<(), Failure>;
    fn remove(&self, id: &str) -> Result<(), Failure>;
}

thread_local! {static HOST:RefCell<Option<Rc<dyn Host>>>=RefCell::new(None);}
pub fn initialize(host: Rc<dyn Host>) {
    HOST.with_borrow_mut(|slot| *slot = Some(host));
}
pub(super) fn host() -> Result<Rc<dyn Host>, Failure> {
    HOST.with_borrow(Clone::clone)
        .ok_or(Failure::EndpointUnavailable)
}
pub(crate) fn spawn(task: LocalBoxFuture<'static, ()>) {
    if let Ok(host) = host() {
        host.spawn(task)
    }
}
