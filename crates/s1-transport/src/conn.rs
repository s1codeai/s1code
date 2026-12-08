use bytes::Bytes;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use s1_wire::{Frame, FrameCodec, FrameKind, WireError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::Framed;

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error(transparent)]
    Wire(#[from] WireError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid json payload: {0}")]
    Json(#[from] serde_json::Error),
    #[error("connection closed")]
    Closed,
}

#[cfg(target_arch = "wasm32")]
pub trait Io: AsyncRead + AsyncWrite + Unpin + 'static {}
#[cfg(target_arch = "wasm32")]
impl<T: AsyncRead + AsyncWrite + Unpin + 'static> Io for T {}

#[cfg(not(target_arch = "wasm32"))]
pub trait Io: AsyncRead + AsyncWrite + Send + Unpin + 'static {}

#[cfg(not(target_arch = "wasm32"))]
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Io for T {}

type BoxedIo = Box<dyn Io>;

pub struct Connection {
    framed: Framed<BoxedIo, FrameCodec>,
}

pub struct ConnectionWriter {
    sink: SplitSink<Framed<BoxedIo, FrameCodec>, Frame>,
}

pub struct ConnectionReader {
    stream: SplitStream<Framed<BoxedIo, FrameCodec>>,
}

const SESSION: u64 = 0;

impl Connection {
    pub fn new(io: impl Io) -> Self {
        Self {
            framed: Framed::new(Box::new(io), FrameCodec),
        }
    }

    pub fn split(self) -> (ConnectionWriter, ConnectionReader) {
        let (sink, stream) = self.framed.split();
        (ConnectionWriter { sink }, ConnectionReader { stream })
    }

    pub async fn send_json<T: Serialize>(&mut self, value: &T) -> Result<(), TransportError> {
        let payload = serde_json::to_vec(value)?;
        self.framed.send(Frame::data(SESSION, payload)).await?;
        Ok(())
    }

    pub async fn recv_json<T: DeserializeOwned>(&mut self) -> Result<Option<T>, TransportError> {
        recv_json_from(&mut self.framed).await
    }
}

impl ConnectionWriter {
    pub async fn send_json<T: Serialize>(&mut self, value: &T) -> Result<(), TransportError> {
        let payload = serde_json::to_vec(value)?;
        self.send_bytes(Bytes::from(payload)).await
    }

    pub async fn send_bytes(&mut self, payload: Bytes) -> Result<(), TransportError> {
        self.sink.send(Frame::data(SESSION, payload)).await?;
        Ok(())
    }

    pub async fn close(&mut self) -> Result<(), TransportError> {
        self.sink.send(Frame::close(SESSION)).await?;
        self.sink.close().await?;
        Ok(())
    }
}

impl ConnectionReader {
    pub async fn recv_json<T: DeserializeOwned>(&mut self) -> Result<Option<T>, TransportError> {
        recv_json_from(&mut self.stream).await
    }
}

async fn recv_json_from<S, T>(stream: &mut S) -> Result<Option<T>, TransportError>
where
    S: futures::Stream<Item = Result<Frame, WireError>> + Unpin,
    T: DeserializeOwned,
{
    loop {
        let Some(frame) = stream.next().await.transpose()? else {
            return Ok(None);
        };
        match frame.kind {
            FrameKind::Data => return Ok(Some(serde_json::from_slice(&frame.payload)?)),
            FrameKind::Close => return Ok(None),
            FrameKind::Ping | FrameKind::Pong | FrameKind::Open => continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[tokio::test]
    async fn json_roundtrip_over_duplex() {
        let (a, b) = tokio::io::duplex(1024);
        let (mut aw, _ar) = Connection::new(a).split();
        let (_bw, mut br) = Connection::new(b).split();
        aw.send_json(&json!({ "op": "hello" })).await.unwrap();
        aw.send_json(&json!({ "op": "bye" })).await.unwrap();
        let first: Value = br.recv_json().await.unwrap().unwrap();
        let second: Value = br.recv_json().await.unwrap().unwrap();
        assert_eq!(first["op"], "hello");
        assert_eq!(second["op"], "bye");
    }

    #[tokio::test]
    async fn close_frame_ends_stream() {
        let (a, b) = tokio::io::duplex(1024);
        let (mut aw, _ar) = Connection::new(a).split();
        let mut b = Connection::new(b);
        aw.close().await.unwrap();
        let next: Option<Value> = b.recv_json().await.unwrap();
        assert!(next.is_none());
    }
}
