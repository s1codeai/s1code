use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Outgoing,
    Incoming,
}

pub type Tap = Arc<dyn Fn(Direction, &Value) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("json-rpc error {code}: {message}")]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcError {
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL: i64 = -32603;
    pub const AUTH_REQUIRED: i64 = -32000;

    pub fn method_not_found(method: &str) -> Self {
        Self {
            code: Self::METHOD_NOT_FOUND,
            message: format!("method not found: {method}"),
            data: None,
        }
    }

    pub fn invalid_params(detail: impl std::fmt::Display) -> Self {
        Self {
            code: Self::INVALID_PARAMS,
            message: detail.to_string(),
            data: None,
        }
    }

    pub fn internal(detail: impl std::fmt::Display) -> Self {
        Self {
            code: Self::INTERNAL,
            message: detail.to_string(),
            data: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RpcFailure {
    #[error("connection closed")]
    Closed,
    #[error(transparent)]
    Remote(#[from] JsonRpcError),
    #[error("decode failed: {0}")]
    Decode(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, JsonRpcError>>>>>;

#[derive(Clone)]
pub struct RpcPeer {
    out: mpsc::UnboundedSender<Value>,
    pending: Pending,
    next_id: Arc<AtomicI64>,
    tap: Option<Tap>,
}

impl RpcPeer {
    pub fn start<R, W>(
        reader: R,
        writer: W,
        tap: Option<Tap>,
    ) -> (Self, mpsc::UnboundedReceiver<Incoming>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (in_tx, in_rx) = mpsc::unbounded_channel();
        let pending: Pending = Arc::default();
        tokio::spawn(write_loop(writer, out_rx));
        tokio::spawn(read_loop(reader, in_tx, pending.clone(), tap.clone()));
        let peer = Self {
            out: out_tx,
            pending,
            next_id: Arc::new(AtomicI64::new(0)),
            tap,
        };
        (peer, in_rx)
    }

    pub async fn request_value(&self, method: &str, params: Value) -> Result<Value, RpcFailure> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.lock_pending().insert(id, tx);
        let sent =
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        if let Err(err) = sent {
            self.lock_pending().remove(&id);
            return Err(err);
        }
        match rx.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(err)) => Err(RpcFailure::Remote(err)),
            Err(_) => Err(RpcFailure::Closed),
        }
    }

    pub async fn request<P: Serialize, R: DeserializeOwned>(
        &self,
        method: &str,
        params: &P,
    ) -> Result<R, RpcFailure> {
        let value = self
            .request_value(method, serde_json::to_value(params)?)
            .await?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn notify<P: Serialize>(&self, method: &str, params: &P) -> Result<(), RpcFailure> {
        let params = serde_json::to_value(params)?;
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    pub fn respond(
        &self,
        id: Value,
        result: Result<Value, JsonRpcError>,
    ) -> Result<(), RpcFailure> {
        let message = match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        self.send(message)
    }

    pub fn is_closed(&self) -> bool {
        self.out.is_closed()
    }

    fn send(&self, message: Value) -> Result<(), RpcFailure> {
        if let Some(tap) = &self.tap {
            tap(Direction::Outgoing, &message);
        }
        self.out.send(message).map_err(|_| RpcFailure::Closed)
    }

    fn lock_pending(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<i64, oneshot::Sender<Result<Value, JsonRpcError>>>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
}

async fn write_loop<W: AsyncWrite + Unpin>(mut writer: W, mut rx: mpsc::UnboundedReceiver<Value>) {
    while let Some(message) = rx.recv().await {
        let mut line = match serde_json::to_vec(&message) {
            Ok(line) => line,
            Err(_) => continue,
        };
        line.push(b'\n');
        if writer.write_all(&line).await.is_err() || writer.flush().await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
}

async fn read_loop<R: AsyncRead + Unpin>(
    reader: R,
    incoming: mpsc::UnboundedSender<Incoming>,
    pending: Pending,
    tap: Option<Tap>,
) {
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(trimmed) else {
            tracing::debug!(target: "acp", line = trimmed, "non-json line from agent");
            continue;
        };
        if let Some(tap) = &tap {
            tap(Direction::Incoming, &message);
        }
        route(message, &incoming, &pending);
    }
    pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn route(mut message: Value, incoming: &mpsc::UnboundedSender<Incoming>, pending: &Pending) {
    let id = message.get("id").filter(|v| !v.is_null()).cloned();
    if let Some(method) = message
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned)
    {
        let params = message
            .get_mut("params")
            .map(Value::take)
            .unwrap_or(Value::Null);
        let event = match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        };
        let _ = incoming.send(event);
        return;
    }
    let Some(id) = id.and_then(|v| v.as_i64()) else {
        return;
    };
    let Some(sender) = pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id)
    else {
        return;
    };
    let outcome = match message.get_mut("error").map(Value::take) {
        Some(error) if !error.is_null() => Err(serde_json::from_value(error)
            .unwrap_or_else(|e| JsonRpcError::internal(format!("malformed error: {e}")))),
        _ => Ok(message
            .get_mut("result")
            .map(Value::take)
            .unwrap_or(Value::Null)),
    };
    let _ = sender.send(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (
        (RpcPeer, mpsc::UnboundedReceiver<Incoming>),
        (RpcPeer, mpsc::UnboundedReceiver<Incoming>),
    ) {
        let (a, b) = tokio::io::duplex(4096);
        let (ar, aw) = tokio::io::split(a);
        let (br, bw) = tokio::io::split(b);
        (RpcPeer::start(ar, aw, None), RpcPeer::start(br, bw, None))
    }

    #[tokio::test]
    async fn request_response_roundtrip() {
        let ((client, _cin), (server, mut sin)) = pair();
        let handler = tokio::spawn(async move {
            match sin.recv().await.unwrap() {
                Incoming::Request { id, method, params } => {
                    assert_eq!(method, "echo");
                    server.respond(id, Ok(json!({ "got": params }))).unwrap();
                }
                other => panic!("unexpected {other:?}"),
            }
        });
        let result = client
            .request_value("echo", json!({ "x": 1 }))
            .await
            .unwrap();
        assert_eq!(result, json!({ "got": { "x": 1 } }));
        handler.await.unwrap();
    }

    #[tokio::test]
    async fn remote_errors_are_typed() {
        let ((client, _cin), (server, mut sin)) = pair();
        tokio::spawn(async move {
            if let Some(Incoming::Request { id, method, .. }) = sin.recv().await {
                server
                    .respond(id, Err(JsonRpcError::method_not_found(&method)))
                    .unwrap();
            }
        });
        let err = client.request_value("nope", Value::Null).await.unwrap_err();
        match err {
            RpcFailure::Remote(e) => assert_eq!(e.code, JsonRpcError::METHOD_NOT_FOUND),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn notifications_have_no_id() {
        let ((client, _cin), (_server, mut sin)) = pair();
        client
            .notify("session/cancel", &json!({ "sessionId": "s" }))
            .unwrap();
        assert_eq!(
            sin.recv().await.unwrap(),
            Incoming::Notification {
                method: "session/cancel".into(),
                params: json!({ "sessionId": "s" })
            }
        );
    }

    #[tokio::test]
    async fn pending_requests_fail_when_peer_disappears() {
        let (a, b) = tokio::io::duplex(4096);
        let (ar, aw) = tokio::io::split(a);
        let (client, _cin) = RpcPeer::start(ar, aw, None);
        let call = tokio::spawn({
            let client = client.clone();
            async move { client.request_value("slow", Value::Null).await }
        });
        tokio::task::yield_now().await;
        drop(b);
        let err = call.await.unwrap().unwrap_err();
        assert!(matches!(err, RpcFailure::Closed));
    }

    #[tokio::test]
    async fn tap_sees_both_directions_and_noise_is_skipped() {
        let seen: Arc<Mutex<Vec<(Direction, Value)>>> = Arc::default();
        let tap: Tap = {
            let seen = seen.clone();
            Arc::new(move |dir, msg| seen.lock().unwrap().push((dir, msg.clone())))
        };
        let (a, b) = tokio::io::duplex(4096);
        let (ar, aw) = tokio::io::split(a);
        let (client, mut cin) = RpcPeer::start(ar, aw, Some(tap));
        let (mut br, mut bw) = tokio::io::split(b);
        bw.write_all(b"log line from agent\n{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\n")
            .await
            .unwrap();
        assert!(matches!(
            cin.recv().await.unwrap(),
            Incoming::Notification { .. }
        ));
        client.notify("pong", &Value::Null).unwrap();
        let mut buf = [0u8; 128];
        let n = tokio::io::AsyncReadExt::read(&mut br, &mut buf)
            .await
            .unwrap();
        assert!(std::str::from_utf8(&buf[..n]).unwrap().contains("pong"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, Direction::Incoming);
        assert_eq!(seen[1].0, Direction::Outgoing);
    }
}
