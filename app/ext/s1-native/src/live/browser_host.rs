use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum BrowserOperation {
    ReadAccount,
    ReplaceAccount,
    TakeRenewal,
    LeaveRenewal,
    ReadEnvironment,
    WriteEnvironment,
    ReadPage,
    WritePage,
    ForgetPages,
    ProofMaterial,
    Sign,
    ReadCatalog,
    WriteCatalog,
    MigrateCatalog,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct BrowserRequest {
    pub id: u32,
    pub operation: BrowserOperation,
    pub key: String,
    pub value: String,
    pub expected: Option<f64>,
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use s1_client_core::net::remote::Failure;
    use std::{cell::RefCell, collections::HashMap};
    use tokio::sync::oneshot;

    #[derive(Default)]
    struct Host {
        callback: Option<Callback<BrowserRequest>>,
        serial: u32,
        pending: HashMap<u32, oneshot::Sender<Option<String>>>,
    }
    thread_local! {static HOST:RefCell<Host>=RefCell::new(Host::default());}

    pub fn install(callback: Callback<BrowserRequest>) {
        HOST.with_borrow_mut(|h| {
            h.pending.clear();
            h.callback = Some(callback)
        });
    }
    pub fn result(id: u32, value: Option<String>) {
        if let Some(tx) = HOST.with_borrow_mut(|h| h.pending.remove(&id)) {
            let _ = tx.send(value);
        }
    }
    struct Pending(u32);
    impl Drop for Pending {
        fn drop(&mut self) {
            HOST.with_borrow_mut(|h| h.pending.remove(&self.0));
        }
    }
    pub async fn call(
        operation: BrowserOperation,
        key: String,
        value: String,
        expected: Option<f64>,
    ) -> Result<String, Failure> {
        let (id, callback, rx) = HOST
            .with_borrow_mut(|h| {
                let callback = h.callback.clone()?;
                h.serial = h.serial.wrapping_add(1);
                let (tx, rx) = oneshot::channel();
                h.pending.insert(h.serial, tx);
                Some((h.serial, callback, rx))
            })
            .ok_or(Failure::Storage)?;
        let _pending = Pending(id);
        callback.post(BrowserRequest {
            id,
            operation,
            key,
            value,
            expected,
        });
        rx.await.ok().flatten().ok_or(Failure::Storage)
    }
}
#[cfg(target_arch = "wasm32")]
pub use wasm::{call, install, result};
