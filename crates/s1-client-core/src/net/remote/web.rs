use futures::future::LocalBoxFuture;
use std::{cell::RefCell, rc::Rc, time::Duration};

use super::{CatalogRow, Failure};

pub use s1_transport::{Connection, SOCKET_CHUNK, SOCKET_MESSAGE_LIMIT};

pub trait Host {
    fn relay_override(&self) -> Result<Option<String>, Failure>;
    fn http(
        &self,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> LocalBoxFuture<'static, Result<(u16, Vec<u8>), Failure>>;
    fn account(&self) -> LocalBoxFuture<'static, Result<Option<String>, Failure>>;
    fn replace_account(
        &self,
        old: Option<String>,
        new: Option<String>,
        cleanup: Option<super::CatalogCleanup>,
    ) -> LocalBoxFuture<'static, Result<bool, Failure>>;
    fn take_renewal(&self, owner: &str) -> LocalBoxFuture<'static, Result<bool, Failure>>;
    fn leave_renewal(&self, owner: String) -> LocalBoxFuture<'static, ()>;
    fn read_environment(
        &self,
        id: &str,
    ) -> LocalBoxFuture<'static, Result<Option<String>, Failure>>;
    fn proof_material(
        &self,
    ) -> LocalBoxFuture<'static, Result<(s1_protocol::remote::ProofJwk, String), Failure>>;
    fn sign(&self, input: String) -> LocalBoxFuture<'static, Result<Vec<u8>, Failure>>;
    fn socket(&self, url: &str) -> LocalBoxFuture<'static, Result<Connection, Failure>>;
    fn delay(&self, time: Duration) -> LocalBoxFuture<'static, ()>;
    fn spawn(&self, task: LocalBoxFuture<'static, ()>);
    fn now(&self) -> i64;
    fn elapsed(&self) -> Duration;
    fn https(&self) -> bool;
    fn load(&self) -> LocalBoxFuture<'static, Result<super::Catalog, Failure>>;
    fn change(
        &self,
        id: &str,
        expected: Option<u64>,
        next: Option<&CatalogRow>,
        generation: Option<&str>,
    ) -> LocalBoxFuture<'static, Result<bool, Failure>>;
}

pub(super) struct RenewalTurn(pub(super) String);
impl Drop for RenewalTurn {
    fn drop(&mut self) {
        if let Ok(host) = host() {
            host.spawn(host.leave_renewal(std::mem::take(&mut self.0)));
        }
    }
}

thread_local! {static HOST:RefCell<Option<Rc<dyn Host>>>=RefCell::new(None);}
pub fn initialize(host: Rc<dyn Host>) {
    HOST.with_borrow_mut(|slot| *slot = Some(host));
}
pub(super) fn host() -> Result<Rc<dyn Host>, Failure> {
    HOST.with_borrow(Clone::clone)
        .ok_or(Failure::EndpointUnavailable)
}
pub(in crate::net) fn elapsed() -> Duration {
    host().map(|host| host.elapsed()).unwrap_or_default()
}
pub(crate) fn spawn(task: LocalBoxFuture<'static, ()>) {
    if let Ok(host) = host() {
        host.spawn(task)
    }
}
