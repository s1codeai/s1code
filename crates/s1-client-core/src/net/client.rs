use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use s1_protocol::ops::{Hello, HelloParams, HelloResult};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage};
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
use s1_transport::{Connection, ConnectionWriter, TransportError, connect_local};
use tokio::sync::{mpsc, oneshot};

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Response>>>>;

pub struct DaemonClient {
    writer: tokio::sync::Mutex<ConnectionWriter>,
    pending: Pending,
    next: AtomicU64,
}

impl DaemonClient {
    pub async fn connect(
        socket: &Path,
    ) -> Result<(Self, mpsc::UnboundedReceiver<EventFrame>), TransportError> {
        Ok(Self::over(connect_local(socket).await?))
    }

    pub fn over(conn: Connection) -> (Self, mpsc::UnboundedReceiver<EventFrame>) {
        let (writer, mut reader) = conn.split();
        let pending: Pending = Arc::default();
        let (events_tx, events) = mpsc::unbounded_channel();
        let routes = pending.clone();
        tokio::spawn(async move {
            while let Ok(Some(message)) = reader.recv_json::<ServerMessage>().await {
                match message {
                    ServerMessage::Response(response) => {
                        let sender = routes
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&response.id);
                        if let Some(sender) = sender {
                            let _ = sender.send(response);
                        }
                    }
                    ServerMessage::Event(frame) => {
                        if events_tx.send(frame).is_err() {
                            break;
                        }
                    }
                }
            }
            routes.lock().unwrap_or_else(|e| e.into_inner()).clear();
        });
        let client = Self {
            writer: tokio::sync::Mutex::new(writer),
            pending,
            next: AtomicU64::new(1),
        };
        (client, events)
    }

    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let id = format!("r_{}", self.next.fetch_add(1, Ordering::Relaxed));
        let request = Request::new::<O>(id.clone(), params).map_err(RpcError::internal)?;
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), tx);
        let sent = self.writer.lock().await.send_json(&request).await;
        if sent.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(RpcError::new(ErrorCode::Disconnected));
        }
        let response = rx
            .await
            .map_err(|_| RpcError::new(ErrorCode::Disconnected))?;
        response.decode::<O>()
    }

    pub async fn hello(&self, client_name: &str) -> Result<HelloResult, RpcError> {
        self.request::<Hello>(&HelloParams {
            version: PROTOCOL_VERSION,
            client_name: client_name.to_owned(),
            client_version: s1_protocol::update::VERSION.to_owned(),
            joins_parts: false,
        })
        .await
    }
}
