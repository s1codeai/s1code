use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use s1_provider::JsonLines;
use s1_provider::process::AgentChild;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::task::JoinSet;

use crate::mcp::AcpBridge;
use crate::protocol::error_message;

const CALL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    Strict,
    Lenient,
}

#[derive(Clone, Copy)]
pub(crate) enum Retention {
    All,
    Latest(fn(&Value) -> bool),
}

pub(crate) enum Incoming {
    Frame(Value),
    BridgeReply(Option<Value>),
}

pub(crate) struct Peer<W, R> {
    child: Option<AgentChild>,
    io: JsonLines<W, R>,
    framing: Framing,
    serial: u64,
    pub notifications: VecDeque<Value>,
    retention: Retention,
    bridge: Option<AcpBridge>,
    bridge_replies: JoinSet<Option<Value>>,
}

impl<W, R> Peer<W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    pub fn new(io: JsonLines<W, R>, child: Option<AgentChild>, framing: Framing) -> Self {
        Self {
            child,
            io,
            framing,
            serial: 0,
            notifications: VecDeque::new(),
            retention: Retention::All,
            bridge: None,
            bridge_replies: JoinSet::new(),
        }
    }

    pub fn retain(mut self, retention: Retention) -> Self {
        self.retention = retention;
        self
    }

    fn keep(&mut self, notification: Value) {
        match self.retention {
            Retention::All => self.notifications.push_back(notification),
            Retention::Latest(wanted) if wanted(&notification) => {
                self.notifications.clear();
                self.notifications.push_back(notification);
            }
            Retention::Latest(_) => {}
        }
    }

    pub fn mount_bridge(&mut self, bridge: AcpBridge) {
        self.bridge = Some(bridge);
    }

    pub async fn kill_process(&mut self) {
        if let Some(child) = self.child.as_mut() {
            s1_provider::process::kill_child(child).await;
        }
    }

    pub async fn stop_process(&mut self, timeout: Duration) {
        if let Some(child) = self.child.as_mut() {
            s1_provider::process::stop_group(child, timeout).await;
        }
    }

    pub async fn send(&mut self, mut message: Value) -> io::Result<()> {
        message["jsonrpc"] = json!("2.0");
        self.io.send(&message).await
    }

    pub async fn request(&mut self, method: &str, params: Value) -> io::Result<u64> {
        self.serial += 1;
        self.send(json!({"id": self.serial, "method": method, "params": params}))
            .await?;
        Ok(self.serial)
    }

    pub async fn incoming(&mut self) -> io::Result<Incoming> {
        tokio::select! {
            frame = receive(&mut self.io, self.framing) => frame.map(Incoming::Frame),
            reply = self.bridge_replies.join_next(), if !self.bridge_replies.is_empty() => {
                Ok(Incoming::BridgeReply(reply.and_then(Result::ok).flatten()))
            }
        }
    }

    pub async fn unsupported(&mut self, frame: &Value) -> io::Result<()> {
        let Some(id) = frame.get("id") else {
            return Ok(());
        };
        let sent = self
            .send(
                json!({"id": id, "error": {"code": -32601, "message": "Unsupported client method"}}),
            )
            .await;
        match self.framing {
            Framing::Strict => sent,
            Framing::Lenient => Ok(()),
        }
    }

    pub async fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        tokio::time::timeout(CALL_TIMEOUT, self.exchange(method, params))
            .await??
            .map_err(|error| {
                io::Error::other(
                    error_message(&error)
                        .unwrap_or("ACP request failed")
                        .to_owned(),
                )
            })
    }

    pub async fn exchange(
        &mut self,
        method: &str,
        params: Value,
    ) -> io::Result<Result<Value, Value>> {
        let id = self.request(method, params).await?;
        loop {
            let frame = match self.incoming().await? {
                Incoming::Frame(frame) => frame,
                Incoming::BridgeReply(Some(reply)) => {
                    self.send(reply).await?;
                    continue;
                }
                Incoming::BridgeReply(None) => continue,
            };
            if self.dispatch_mcp(&frame) {
                continue;
            }
            if frame.get("method").is_some() {
                if frame.get("id").is_some() {
                    self.unsupported(&frame).await?;
                } else {
                    self.keep(frame);
                }
            } else if frame["id"] == id {
                return Ok(match frame.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(frame["result"].clone()),
                });
            }
        }
    }

    pub fn dispatch_mcp(&mut self, frame: &Value) -> bool {
        self.bridge
            .as_mut()
            .is_some_and(|bridge| bridge.dispatch(frame, &mut self.bridge_replies))
    }
}

async fn receive<W, R>(io: &mut JsonLines<W, R>, framing: Framing) -> io::Result<Value>
where
    W: AsyncWrite + Unpin,
    R: AsyncBufRead + Unpin,
{
    let frame = match framing {
        Framing::Strict => io.next_strict().await?,
        Framing::Lenient => io.next().await?,
    };
    frame.ok_or_else(|| io::Error::other("ACP connection closed"))
}
