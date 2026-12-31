use futures::{FutureExt, future::LocalBoxFuture};
use nsh_core::prelude::*;
use nsh_core::{
    platform::{HttpBody, HttpCache, HttpRequest},
    storage::Storage,
    websocket::{WebSocketData, WebSocketEvent, WebSocketRequest, WebSocketTask},
};
use s1_client_core::net::remote::{
    self, Failure, Saved,
    web::{Connection, Host, SOCKET_CHUNK, SOCKET_MESSAGE_LIMIT},
};
use std::{
    io,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::{mpsc, oneshot},
};

const PREFIX: &str = "remote-environment/";
const BUFFERED_LIMIT: usize = 256 * 1024;
const DRAIN_CHECK: Duration = Duration::from_millis(20);
struct Browser(System);

use super::browser_host::{self, BrowserOperation};

pub fn initialize(system: System) {
    remote::web::initialize(Rc::new(Browser(system)));
}

impl Host for Browser {
    fn relay_override(&self) -> Result<Option<String>, Failure> {
        #[derive(serde::Deserialize)]
        struct Override {
            relay: String,
        }
        let Some(raw) = Storage::get_item("connect-config") else {
            return Ok(None);
        };
        serde_json::from_str::<Option<Override>>(&raw)
            .map(|config| config.map(|value| value.relay))
            .map_err(|_| Failure::Storage)
    }

    fn http(
        &self,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> LocalBoxFuture<'static, Result<(u16, Vec<u8>), Failure>> {
        if !self.0.access.allows_http(method, url) {
            return async { Err(Failure::EndpointUnavailable) }.boxed_local();
        }
        let request = HttpRequest {
            method: method.into(),
            url: url.into(),
            headers,
            body: if body.is_empty() {
                HttpBody::Empty
            } else {
                HttpBody::Bytes(body)
            },
            follow_redirects: false,
            cache: HttpCache::NoStore,
        };
        async move {
            let response = nsh_core::element::fetch(request)
                .await
                .map_err(|_| Failure::EndpointUnavailable)?;
            if response.body.len() > 1024 * 1024 {
                return Err(Failure::Unsupported);
            }
            Ok((response.status(), response.body))
        }
        .boxed_local()
    }
    fn account(&self) -> LocalBoxFuture<'static, Result<Option<String>, Failure>> {
        async {
            let value = browser_host::call(
                BrowserOperation::ReadAccount,
                String::new(),
                String::new(),
                None,
            )
            .await?;
            serde_json::from_str(&value).map_err(|_| Failure::Storage)
        }
        .boxed_local()
    }
    fn replace_account(
        &self,
        old: Option<String>,
        new: Option<String>,
        cleanup: Option<remote::CatalogCleanup>,
    ) -> LocalBoxFuture<'static, Result<bool, Failure>> {
        async move {
            let pair = serde_json::to_string(&(old, new, cleanup)).map_err(|_| Failure::Storage)?;
            let value =
                browser_host::call(BrowserOperation::ReplaceAccount, String::new(), pair, None)
                    .await?;
            serde_json::from_str::<Option<bool>>(&value)
                .map_err(|_| Failure::Storage)?
                .ok_or(Failure::Authentication)
        }
        .boxed_local()
    }
    fn take_renewal(&self, owner: &str) -> LocalBoxFuture<'static, Result<bool, Failure>> {
        let owner = owner.to_owned();
        async move {
            let taken =
                browser_host::call(BrowserOperation::TakeRenewal, owner, String::new(), None)
                    .await?;
            serde_json::from_str(&taken).map_err(|_| Failure::Storage)
        }
        .boxed_local()
    }
    fn leave_renewal(&self, owner: String) -> LocalBoxFuture<'static, ()> {
        async move {
            let _ = browser_host::call(BrowserOperation::LeaveRenewal, owner, String::new(), None)
                .await;
        }
        .boxed_local()
    }
    fn read_environment(
        &self,
        id: &str,
    ) -> LocalBoxFuture<'static, Result<Option<String>, Failure>> {
        let id = id.to_owned();
        async move {
            let stored =
                browser_host::call(BrowserOperation::ReadEnvironment, id, String::new(), None)
                    .await?;
            serde_json::from_str(&stored).map_err(|_| Failure::Storage)
        }
        .boxed_local()
    }
    fn proof_material(
        &self,
    ) -> LocalBoxFuture<'static, Result<(s1_protocol::remote::ProofJwk, String), Failure>> {
        async {
            let json = browser_host::call(
                BrowserOperation::ProofMaterial,
                String::new(),
                String::new(),
                None,
            )
            .await?;
            serde_json::from_str(&json).map_err(|_| Failure::Storage)
        }
        .boxed_local()
    }
    fn sign(&self, input: String) -> LocalBoxFuture<'static, Result<Vec<u8>, Failure>> {
        async move {
            let json =
                browser_host::call(BrowserOperation::Sign, String::new(), input, None).await?;
            serde_json::from_str(&json).map_err(|_| Failure::Storage)
        }
        .boxed_local()
    }
    fn socket(&self, url: &str) -> LocalBoxFuture<'static, Result<Connection, Failure>> {
        let sys = self.0.clone();
        let url = url.to_owned();
        async move {
            if !sys.access.allows_websocket(&url) || sys.check_connection(&url).is_err() {
                return Err(Failure::EndpointUnavailable);
            }
            let slot = sys
                .quotas
                .take(
                    nsh_core::runtime::WEBSOCKETS,
                    nsh_core::runtime::MAX_WEBSOCKETS,
                )
                .ok_or(Failure::EndpointUnavailable)?;
            let transport = sys.websocket.ok_or(Failure::EndpointUnavailable)?;
            let (opened, ready) = oneshot::channel();
            let mut opened = Some(opened);
            let (data, rx) = mpsc::unbounded_channel();
            let mut data = Some(data);
            let queued = Rc::new(std::cell::Cell::new(0usize));
            let received = queued.clone();
            let events = Box::new(move |event| match event {
                WebSocketEvent::Open { .. } => {
                    if let Some(opened) = opened.take() {
                        let _ = opened.send(());
                    }
                }
                WebSocketEvent::Message(WebSocketData::Bytes(bytes)) => {
                    let total = received.get().saturating_add(bytes.len());
                    if total > SOCKET_MESSAGE_LIMIT
                        || data.as_ref().is_some_and(|tx| tx.send(bytes).is_err())
                    {
                        data.take();
                    } else {
                        received.set(total)
                    }
                }
                WebSocketEvent::Error(_)
                | WebSocketEvent::Close { .. }
                | WebSocketEvent::Message(WebSocketData::Text(_)) => {
                    data.take();
                    opened.take();
                }
            });
            let task = transport
                .connect(
                    WebSocketRequest {
                        url,
                        headers: Vec::new(),
                        protocols: Vec::new(),
                    },
                    events,
                )
                .map_err(|_| Failure::EndpointUnavailable)?;
            ready.await.map_err(|_| Failure::EndpointUnavailable)?;
            Ok(Connection::new(Socket {
                _slot: slot,
                queued,
                task,
                rx,
                chunk: Vec::new(),
                offset: 0,
                draining: None,
            }))
        }
        .boxed_local()
    }
    fn delay(&self, time: Duration) -> LocalBoxFuture<'static, ()> {
        nsh_core::element::timer(time).boxed_local()
    }
    fn spawn(&self, task: LocalBoxFuture<'static, ()>) {
        crate::background::run(task);
    }
    fn now(&self) -> i64 {
        nsh_core::time::unix_ms() as i64
    }
    fn elapsed(&self) -> Duration {
        crate::clock::elapsed()
    }
    fn https(&self) -> bool {
        self.0
            .app_url
            .get()
            .or_else(|| self.0.base_url.as_deref().map(str::to_owned))
            .is_some_and(|url| url.starts_with("https:"))
    }
    fn load(&self) -> LocalBoxFuture<'static, Result<remote::Catalog, Failure>> {
        async {
            let mut catalog = remote::Catalog::default();
            for key in Storage::get_all_keys()
                .into_iter()
                .filter(|k| k.starts_with(PREFIX))
            {
                let value = Storage::get_item(&key).ok_or(Failure::Storage)?;
                let Ok(saved) = serde_json::from_str::<Saved>(&value) else {
                    catalog.invalid = true;
                    continue;
                };
                if key.strip_prefix(PREFIX) != Some(saved.id.as_str()) {
                    catalog.invalid = true;
                    continue;
                }
                browser_host::call(BrowserOperation::MigrateCatalog, saved.id, value, None).await?;
                Storage::remove_item(&key);
            }
            let rows = browser_host::call(
                BrowserOperation::ReadCatalog,
                String::new(),
                String::new(),
                None,
            )
            .await?;
            for raw in serde_json::from_str::<Vec<String>>(&rows).map_err(|_| Failure::Storage)? {
                match serde_json::from_str::<remote::CatalogRow>(&raw) {
                    Ok(row) => catalog.push(row),
                    Err(_) => catalog.invalid = true,
                }
            }
            Ok(catalog)
        }
        .boxed_local()
    }
    fn change(
        &self,
        id: &str,
        expected: Option<u64>,
        next: Option<&remote::CatalogRow>,
        generation: Option<&str>,
    ) -> LocalBoxFuture<'static, Result<bool, Failure>> {
        let value = serde_json::to_string(&(next, generation));
        let key = id.to_owned();
        async move {
            let changed = browser_host::call(
                BrowserOperation::WriteCatalog,
                key,
                value.map_err(|_| Failure::Storage)?,
                expected.map(|rev| rev as f64),
            )
            .await?;
            let result: Option<bool> =
                serde_json::from_str(&changed).map_err(|_| Failure::Storage)?;
            result.ok_or(Failure::Authentication)
        }
        .boxed_local()
    }
}

struct Socket {
    _slot: nsh_core::element::Held,
    queued: Rc<std::cell::Cell<usize>>,
    task: Box<dyn WebSocketTask>,
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    chunk: Vec<u8>,
    offset: usize,
    draining: Option<LocalBoxFuture<'static, ()>>,
}
impl Socket {
    fn poll_drained(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        while self.task.buffered_amount() >= BUFFERED_LIMIT {
            let draining = self
                .draining
                .get_or_insert_with(|| nsh_core::element::timer(DRAIN_CHECK).boxed_local());
            std::task::ready!(draining.poll_unpin(cx));
            self.draining = None;
        }
        self.draining = None;
        Poll::Ready(())
    }
}
impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        while self.offset == self.chunk.len() {
            match std::task::ready!(self.rx.poll_recv(cx)) {
                Some(chunk) => {
                    self.chunk = chunk;
                    self.offset = 0;
                }
                None => return Poll::Ready(Ok(())),
            }
        }
        let n = buf.remaining().min(self.chunk.len() - self.offset);
        buf.put_slice(&self.chunk[self.offset..self.offset + n]);
        self.offset += n;
        self.queued.set(self.queued.get() - n);
        Poll::Ready(Ok(()))
    }
}
impl AsyncWrite for Socket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        std::task::ready!(self.poll_drained(cx));
        let n = buf.len().min(SOCKET_CHUNK);
        Poll::Ready(
            self.task
                .send(WebSocketData::Bytes(buf[..n].to_vec()))
                .map(|()| n)
                .map_err(io::Error::other),
        )
    }
    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(self.task.close(1000, "").map_err(io::Error::other))
    }
}
