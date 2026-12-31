mod ports;

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Weak};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use s1_protocol::browser::{FORWARD_CHUNK, FORWARD_LIMIT, FORWARD_WINDOW, ForwardPort};
use s1_protocol::ops::{
    ForwardClose, ForwardOpen, ForwardRead, ForwardSubscribe, ForwardUnsubscribe, ForwardWrite,
    PreviewSubscribe, PreviewUnsubscribe,
};
use s1_protocol::{ErrorCode, EventFrame, Op, Request, RpcError, StreamId};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast::error::RecvError, mpsc, watch};

use super::{Bulk, Client, StreamPacket, response};

#[derive(Default)]
pub(super) struct Forwards(HashMap<u64, Pipe>);

struct Pipe {
    reads: mpsc::Sender<String>,
    writes: mpsc::Sender<(String, Vec<u8>)>,
    _lifetime: watch::Sender<()>,
}

impl Client {
    pub(super) async fn preview_request(&mut self, request: Request) {
        if let Err(error) = self.start_preview_request(&request) {
            self.reply(&request.id, Err(error)).await;
        }
    }

    fn start_preview_request(&mut self, request: &Request) -> Result<(), RpcError> {
        let id = &request.id;
        let ok = || response(id, Ok(json!({})));
        match request.op.as_str() {
            PreviewSubscribe::NAME => {
                let thread = request.params::<PreviewSubscribe>()?.thread_id;
                let mut events = self.engine.browsers.subscribe(&thread);
                let stream = StreamId::Preview(thread);
                let out = self.out.clone();
                self.stream(stream.clone(), ok(), async move {
                    let mut seq = 0;
                    loop {
                        let notice = match events.recv().await {
                            Ok(notice) => notice,
                            Err(RecvError::Lagged(_)) => continue,
                            Err(RecvError::Closed) => break,
                        };
                        seq += 1;
                        let frame = EventFrame {
                            stream: stream.clone(),
                            seq,
                            event: json!(notice),
                        };
                        if out.send(StreamPacket::Event(frame)).await.is_err() {
                            break;
                        }
                    }
                });
            }
            PreviewUnsubscribe::NAME => {
                let thread = request.params::<PreviewUnsubscribe>()?.thread_id;
                self.untrack(&StreamId::Preview(thread));
                self.enqueue(&self.control, ok());
            }
            ForwardSubscribe::NAME => {
                request.params::<ForwardSubscribe>()?;
                self.stream(StreamId::ForwardPorts, ok(), ports::watch(self.out.clone()));
            }
            ForwardUnsubscribe::NAME => {
                request.params::<ForwardUnsubscribe>()?;
                self.untrack(&StreamId::ForwardPorts);
                self.enqueue(&self.control, ok());
            }
            ForwardOpen::NAME => {
                let port = request.params::<ForwardOpen>()?;
                self.forwards
                    .open(port, id.clone(), Arc::downgrade(&self.bulk))?;
            }
            ForwardRead::NAME => {
                let key = request.params::<ForwardRead>()?.stream;
                self.forwards
                    .pipe(&key)?
                    .reads
                    .try_send(id.clone())
                    .map_err(refused)?;
            }
            ForwardWrite::NAME => {
                let write = request.params::<ForwardWrite>()?;
                if write.data.len() > FORWARD_CHUNK.div_ceil(3) * 4 {
                    return Err(ErrorCode::InvalidParams.into());
                }
                let data = STANDARD
                    .decode(write.data)
                    .map_err(|_| ErrorCode::InvalidParams)?;
                self.forwards
                    .pipe(&write.stream)?
                    .writes
                    .try_send((id.clone(), data))
                    .map_err(refused)?;
            }
            ForwardClose::NAME => {
                self.forwards
                    .0
                    .remove(&request.params::<ForwardClose>()?.stream);
                self.enqueue(&self.control, ok());
            }
            _unknown => return Err(ErrorCode::UnknownOp.into()),
        }
        Ok(())
    }
}

fn refused<T>(err: mpsc::error::TrySendError<T>) -> RpcError {
    match err {
        mpsc::error::TrySendError::Full(_) => ErrorCode::ServerBusy.into(),
        mpsc::error::TrySendError::Closed(_) => ErrorCode::BrowserClosed.into(),
    }
}

impl Forwards {
    fn pipe(&self, key: &u64) -> Result<&Pipe, RpcError> {
        self.0
            .get(key)
            .ok_or_else(|| ErrorCode::BrowserClosed.into())
    }

    fn open(&mut self, open: ForwardPort, id: String, out: Weak<Bulk>) -> Result<(), RpcError> {
        let ForwardPort { stream, port } = open;
        if port == 0 || self.0.contains_key(&stream) {
            return Err(ErrorCode::InvalidParams.into());
        }
        self.0
            .retain(|_, pipe| !pipe.reads.is_closed() || !pipe.writes.is_closed());
        if self.0.len() >= FORWARD_LIMIT {
            return Err(ErrorCode::ServerBusy.into());
        }
        let (reads, mut incoming) = mpsc::channel(FORWARD_WINDOW);
        let (writes, mut outgoing) = mpsc::channel(1);
        let (lifetime, mut closed) = watch::channel(());
        self.0.insert(
            stream,
            Pipe {
                reads,
                writes,
                _lifetime: lifetime,
            },
        );
        tokio::spawn(async move {
            let addresses = [
                SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
                SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
            ];
            let socket = tokio::select! {
                _ = closed.changed() => return reply(&out, &id, Err(ErrorCode::BrowserClosed.into())).await,
                result = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addresses[..])) => result,
            };
            let Ok(Ok(socket)) = socket else {
                reply(&out, &id, Err(ErrorCode::BrowserFailed.into())).await;
                return;
            };
            reply(&out, &id, Ok(json!({}))).await;
            let (mut reader, mut writer) = socket.into_split();
            let mut end = closed.clone();
            let read = async {
                let mut bytes = vec![0; FORWARD_CHUNK];
                while let Some(request) = incoming.recv().await {
                    let result = tokio::select! {
                        _ = closed.changed() => Err(ErrorCode::BrowserClosed.into()),
                        result = reader.read(&mut bytes) => result.map_err(RpcError::internal),
                    };
                    let done = !matches!(result, Ok(n) if n > 0);
                    let result = result.map(|n| Value::String(STANDARD.encode(&bytes[..n])));
                    if done {
                        incoming.close();
                        while let Some(queued) = incoming.recv().await {
                            reply(&out, &queued, result.clone()).await;
                        }
                    }
                    reply(&out, &request, result).await;
                }
            };
            let write = async {
                while let Some((request, bytes)) = outgoing.recv().await {
                    let result = tokio::select! {
                        _ = end.changed() => Err(ErrorCode::BrowserClosed.into()),
                        result = async {
                            if bytes.is_empty() { writer.shutdown().await } else { writer.write_all(&bytes).await }
                        } => result.map_err(RpcError::internal),
                    };
                    let done = result.is_err() || bytes.is_empty();
                    reply(&out, &request, result.map(|()| json!({}))).await;
                    if done {
                        break;
                    }
                }
            };
            tokio::join!(read, write);
        });
        Ok(())
    }
}

async fn reply(out: &Weak<Bulk>, id: &str, result: Result<Value, RpcError>) {
    if let Some(bulk) = out.upgrade() {
        bulk.send(response(id, result), false).await;
    }
}
