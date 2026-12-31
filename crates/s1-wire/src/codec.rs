use bytes::BytesMut;
use tokio_util::codec::{Decoder, Encoder};

use crate::frame::{Frame, WireError};

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCodec;

impl Decoder for FrameCodec {
    type Item = Frame;
    type Error = WireError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Frame>, WireError> {
        Frame::decode(src)
    }
}

impl Encoder<Frame> for FrameCodec {
    type Error = WireError;

    fn encode(&mut self, item: Frame, dst: &mut BytesMut) -> Result<(), WireError> {
        item.encode(dst)
    }
}

#[cfg(test)]
mod tests {
    use futures::{SinkExt, StreamExt};
    use tokio_util::codec::{FramedRead, FramedWrite};

    use super::*;

    #[tokio::test]
    async fn framed_stream_roundtrip() {
        let (client, server) = tokio::io::duplex(64);
        let mut writer = FramedWrite::new(client, FrameCodec);
        let mut reader = FramedRead::new(server, FrameCodec);
        let big = vec![7u8; 10_000];
        let sent = vec![
            Frame::data(1, &b"one"[..]),
            Frame::data(2, big),
            Frame::close(2),
        ];
        let expected = sent.clone();
        let send = tokio::spawn(async move {
            for frame in sent {
                writer.send(frame).await.unwrap();
            }
        });
        for want in expected {
            let got = reader.next().await.unwrap().unwrap();
            assert_eq!(got, want);
        }
        send.await.unwrap();
    }
}
