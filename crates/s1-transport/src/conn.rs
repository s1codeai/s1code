use std::ops::Range;

use bytes::Bytes;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use s1_wire::{Frame, FrameCodec, FrameKind, WireError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Decoder, Encoder, Framed};

use crate::parts::{Assembly, Packed};
use crate::traffic::{Metered, Traffic};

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

struct SessionCodec {
    progress: Option<Box<dyn FnMut(usize) + Send>>,
    partial: usize,
    traffic: Traffic,
}

impl Decoder for SessionCodec {
    type Item = Frame;
    type Error = WireError;
    fn decode(&mut self, src: &mut bytes::BytesMut) -> Result<Option<Frame>, WireError> {
        let frame = FrameCodec.decode(src)?;
        let pending = if frame.is_none() { src.len() } else { 0 };
        if pending != self.partial {
            self.partial = pending;
            if let Some(progress) = &mut self.progress {
                progress(pending);
            }
        }
        Ok(frame)
    }
}

impl Encoder<Frame> for SessionCodec {
    type Error = WireError;
    fn encode(&mut self, frame: Frame, dst: &mut bytes::BytesMut) -> Result<(), WireError> {
        let length = frame.encoded_len();
        FrameCodec.encode(frame, dst)?;
        self.traffic.record_framed(length);
        Ok(())
    }
}

pub struct Connection {
    framed: Framed<BoxedIo, SessionCodec>,
    parts: Assembly,
}

pub struct ConnectionWriter {
    sink: SplitSink<Framed<BoxedIo, SessionCodec>, Frame>,
}

pub struct ConnectionReader {
    stream: SplitStream<Framed<BoxedIo, SessionCodec>>,
    parts: Assembly,
    marks: Option<Box<dyn FnMut(Mark) + Send>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Ping(u64),
    Pong(u64),
}

enum Incoming {
    Message(Bytes),
    Mark(Mark),
    Incomplete,
    Closed,
}

impl Incoming {
    fn take(frame: Frame, parts: &mut Assembly) -> std::io::Result<Self> {
        Ok(match frame.kind {
            FrameKind::Data => Self::Message(frame.payload),
            FrameKind::Part => match parts.add(frame.session, &frame.payload)? {
                Some(whole) => Self::Message(whole.into()),
                None => Self::Incomplete,
            },
            FrameKind::Ping => Self::Mark(Mark::Ping(frame.session)),
            FrameKind::Pong => Self::Mark(Mark::Pong(frame.session)),
            FrameKind::Open => Self::Incomplete,
            FrameKind::Close => Self::Closed,
        })
    }
}

const SESSION: u64 = 0;

impl Connection {
    pub fn new(io: impl Io) -> Self {
        let traffic = Traffic::default();
        Self::relayed(Metered::new(io, traffic.clone()), traffic)
    }

    pub(crate) fn relayed(io: impl Io, traffic: Traffic) -> Self {
        let codec = SessionCodec {
            progress: None,
            partial: 0,
            traffic,
        };
        Self {
            framed: Framed::new(Box::new(io), codec),
            parts: Assembly::default(),
        }
    }

    pub fn traffic(&self) -> Traffic {
        self.framed.codec().traffic.clone()
    }

    pub fn observe_partial_frames(&mut self, progress: impl FnMut(usize) + Send + 'static) {
        self.framed.codec_mut().progress = Some(Box::new(progress));
    }

    pub fn split(self) -> (ConnectionWriter, ConnectionReader) {
        let (sink, stream) = self.framed.split();
        let reader = ConnectionReader {
            stream,
            parts: self.parts,
            marks: None,
        };
        (ConnectionWriter { sink }, reader)
    }

    pub async fn send_json<T: Serialize>(&mut self, value: &T) -> Result<(), TransportError> {
        let payload = serde_json::to_vec(value)?;
        self.framed.send(Frame::data(SESSION, payload)).await?;
        Ok(())
    }

    pub async fn recv_json<T: DeserializeOwned>(&mut self) -> Result<Option<T>, TransportError> {
        while let Some(frame) = self.framed.next().await.transpose()? {
            match Incoming::take(frame, &mut self.parts)? {
                Incoming::Message(message) => return Ok(Some(serde_json::from_slice(&message)?)),
                Incoming::Mark(Mark::Ping(mark)) => self.framed.send(Frame::pong(mark)).await?,
                Incoming::Mark(Mark::Pong(_)) | Incoming::Incomplete => continue,
                Incoming::Closed => break,
            }
        }
        Ok(None)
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

    pub async fn send_packed(&mut self, id: u64, message: Packed) -> Result<(), TransportError> {
        let frame = if message.is_plain() {
            Frame::data(SESSION, message.into_bytes())
        } else {
            Frame::part(id, message.part(0..message.size()))
        };
        self.sink.send(frame).await?;
        Ok(())
    }

    pub async fn send_part(
        &mut self,
        id: u64,
        message: &Packed,
        range: Range<usize>,
        marks: Range<u64>,
    ) -> Result<(), TransportError> {
        self.sink.feed(Frame::ping(marks.start)).await?;
        self.sink.feed(Frame::part(id, message.part(range))).await?;
        self.sink.send(Frame::ping(marks.end)).await?;
        Ok(())
    }

    pub async fn answer(&mut self, mark: u64) -> Result<(), TransportError> {
        self.sink.send(Frame::pong(mark)).await?;
        Ok(())
    }

    pub async fn close(&mut self) -> Result<(), TransportError> {
        self.sink.send(Frame::close(SESSION)).await?;
        self.sink.close().await?;
        Ok(())
    }
}

impl ConnectionReader {
    pub fn observe_marks(&mut self, observer: impl FnMut(Mark) + Send + 'static) {
        self.marks = Some(Box::new(observer));
    }

    pub async fn recv_json<T: DeserializeOwned>(&mut self) -> Result<Option<T>, TransportError> {
        while let Some(frame) = self.stream.next().await.transpose()? {
            match Incoming::take(frame, &mut self.parts)? {
                Incoming::Message(message) => return Ok(Some(serde_json::from_slice(&message)?)),
                Incoming::Mark(mark) => {
                    if let Some(observer) = &mut self.marks {
                        observer(mark);
                    }
                }
                Incoming::Incomplete => continue,
                Incoming::Closed => break,
            }
        }
        Ok(None)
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
    async fn traffic_tells_when_a_frame_has_left_the_application() {
        use tokio::io::AsyncReadExt;
        let (near, mut far) = tokio::io::duplex(64);
        let conn = Connection::new(near);
        let traffic = conn.traffic();
        let (mut writer, _reader) = conn.split();
        let large = "x".repeat(1000);
        let sending = writer.send_json(&large);
        tokio::pin!(sending);
        assert!(futures::poll!(&mut sending).is_pending());
        let end = traffic.framed();
        assert!(end > 1000 && traffic.sent() == 64);
        let reached = traffic.sent_up_to(end);
        tokio::pin!(reached);
        assert!(futures::poll!(&mut reached).is_pending());
        let mut received = vec![0; end as usize];
        let (sent, read) = tokio::join!(sending, far.read_exact(&mut received));
        sent.unwrap();
        read.unwrap();
        reached.await;
        assert_eq!(traffic.sent(), end);
    }

    #[tokio::test]
    async fn a_short_reply_passes_a_long_one_and_every_mark_is_answered() {
        let (near, far) = tokio::io::duplex(1024);
        let (mut writer, mut answers) = Connection::new(near).split();
        let (seen, mut marks) = tokio::sync::mpsc::unbounded_channel();
        answers.observe_marks(move |mark| seen.send(mark).unwrap());
        let answering = async { answers.recv_json::<Value>().await };
        let long = json!({ "reply": "long", "text": "word ".repeat(40_000) });
        let packed = Packed::smallest(serde_json::to_vec(&long).unwrap());
        let half = packed.size() / 2;
        let sending = async {
            writer.send_part(1, &packed, 0..half, 10..11).await.unwrap();
            writer
                .send_json(&json!({ "reply": "short" }))
                .await
                .unwrap();
            writer
                .send_part(1, &packed, half..packed.size(), 12..13)
                .await
                .unwrap();
            writer
                .send_packed(2, Packed::smallest(serde_json::to_vec(&long).unwrap()))
                .await
                .unwrap();
            writer.close().await.unwrap();
        };
        let mut conn = Connection::new(far);
        let receiving = async {
            let first: Value = conn.recv_json().await.unwrap().unwrap();
            let (_, mut reader) = conn.split();
            let (pings, mut asked) = tokio::sync::mpsc::unbounded_channel();
            reader.observe_marks(move |mark| pings.send(mark).unwrap());
            let second: Value = reader.recv_json().await.unwrap().unwrap();
            let third: Value = reader.recv_json().await.unwrap().unwrap();
            assert!(reader.recv_json::<Value>().await.unwrap().is_none());
            let asked = [asked.recv().await.unwrap(), asked.recv().await.unwrap()];
            (first, second, third, asked)
        };
        let ((), (first, second, third, asked), _) = tokio::join!(sending, receiving, answering);
        assert_eq!(first["reply"], "short");
        assert_eq!((second, third), (long.clone(), long));
        assert_eq!(asked, [Mark::Ping(12), Mark::Ping(13)]);
        assert_eq!(marks.recv().await, Some(Mark::Pong(10)));
        assert_eq!(marks.recv().await, Some(Mark::Pong(11)));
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
