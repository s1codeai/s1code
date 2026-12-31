use std::fmt;

use bytes::{Buf, BufMut, Bytes, BytesMut};

pub const WIRE_VERSION: u8 = 1;
pub const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;
pub const HEADER_LEN: usize = 1 + 1 + 8;
const LEN_PREFIX: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error("frame of {0} bytes exceeds the {MAX_FRAME_LEN} byte limit")]
    TooLarge(usize),
    #[error("frame shorter than header: {0} bytes")]
    Truncated(usize),
    #[error("unsupported wire version {0}")]
    UnsupportedVersion(u8),
    #[error("unknown frame kind {0}")]
    UnknownKind(u8),
    #[error("invalid daemon id")]
    InvalidDaemonId,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameKind {
    Open = 1,
    Data = 2,
    Close = 3,
    Ping = 4,
    Pong = 5,
    Part = 6,
}

impl TryFrom<u8> for FrameKind {
    type Error = WireError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Open),
            2 => Ok(Self::Data),
            3 => Ok(Self::Close),
            4 => Ok(Self::Ping),
            5 => Ok(Self::Pong),
            6 => Ok(Self::Part),
            other => Err(WireError::UnknownKind(other)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DaemonId(String);

impl DaemonId {
    pub const MAX_LEN: usize = 64;

    pub fn parse(value: &str) -> Result<Self, WireError> {
        let valid = !value.is_empty()
            && value.len() <= Self::MAX_LEN
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(WireError::InvalidDaemonId)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DaemonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameKind,
    pub session: u64,
    pub payload: Bytes,
}

impl Frame {
    pub fn data(session: u64, payload: impl Into<Bytes>) -> Self {
        Self {
            kind: FrameKind::Data,
            session,
            payload: payload.into(),
        }
    }

    pub fn part(message: u64, payload: impl Into<Bytes>) -> Self {
        Self {
            kind: FrameKind::Part,
            session: message,
            payload: payload.into(),
        }
    }

    pub fn open(session: u64, daemon: &DaemonId) -> Self {
        Self {
            kind: FrameKind::Open,
            session,
            payload: Bytes::copy_from_slice(daemon.as_str().as_bytes()),
        }
    }

    pub fn close(session: u64) -> Self {
        Self::control(FrameKind::Close, session)
    }

    pub fn ping(session: u64) -> Self {
        Self::control(FrameKind::Ping, session)
    }

    pub fn pong(session: u64) -> Self {
        Self::control(FrameKind::Pong, session)
    }

    fn control(kind: FrameKind, session: u64) -> Self {
        Self {
            kind,
            session,
            payload: Bytes::new(),
        }
    }

    pub fn daemon_id(&self) -> Result<DaemonId, WireError> {
        if self.kind != FrameKind::Open {
            return Err(WireError::InvalidDaemonId);
        }
        let text = std::str::from_utf8(&self.payload).map_err(|_| WireError::InvalidDaemonId)?;
        DaemonId::parse(text)
    }

    pub fn encoded_len(&self) -> usize {
        LEN_PREFIX + HEADER_LEN + self.payload.len()
    }

    pub fn encode(&self, dst: &mut BytesMut) -> Result<(), WireError> {
        let body = HEADER_LEN + self.payload.len();
        if body > MAX_FRAME_LEN {
            return Err(WireError::TooLarge(body));
        }
        dst.reserve(LEN_PREFIX + body);
        dst.put_u32(body as u32);
        dst.put_u8(WIRE_VERSION);
        dst.put_u8(self.kind as u8);
        dst.put_u64(self.session);
        dst.put_slice(&self.payload);
        Ok(())
    }

    pub fn decode(src: &mut BytesMut) -> Result<Option<Self>, WireError> {
        if src.len() < LEN_PREFIX {
            return Ok(None);
        }
        let body = u32::from_be_bytes([src[0], src[1], src[2], src[3]]) as usize;
        if body > MAX_FRAME_LEN {
            return Err(WireError::TooLarge(body));
        }
        if body < HEADER_LEN {
            return Err(WireError::Truncated(body));
        }
        if src.len() < LEN_PREFIX + body {
            src.reserve(LEN_PREFIX + body - src.len());
            return Ok(None);
        }
        src.advance(LEN_PREFIX);
        let mut frame = src.split_to(body);
        let version = frame.get_u8();
        if version != WIRE_VERSION {
            return Err(WireError::UnsupportedVersion(version));
        }
        let kind = FrameKind::try_from(frame.get_u8())?;
        let session = frame.get_u64();
        Ok(Some(Self {
            kind,
            session,
            payload: frame.freeze(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(frame: &Frame) -> Frame {
        let mut buf = BytesMut::new();
        frame.encode(&mut buf).unwrap();
        assert_eq!(buf.len(), frame.encoded_len());
        let decoded = Frame::decode(&mut buf).unwrap().unwrap();
        assert!(buf.is_empty());
        decoded
    }

    #[test]
    fn data_frame_roundtrips() {
        let frame = Frame::data(42, &b"{\"op\":\"hello\"}"[..]);
        assert_eq!(roundtrip(&frame), frame);
    }

    #[test]
    fn every_other_frame_roundtrips() {
        for frame in [
            Frame::ping(1),
            Frame::pong(1),
            Frame::close(9),
            Frame::part(7, &b"half"[..]),
        ] {
            assert_eq!(roundtrip(&frame), frame);
        }
    }

    #[test]
    fn open_frame_carries_daemon_id() {
        let id = DaemonId::parse("d7k2m9").unwrap();
        let frame = roundtrip(&Frame::open(3, &id));
        assert_eq!(frame.daemon_id().unwrap(), id);
    }

    #[test]
    fn daemon_id_rejects_bad_input() {
        assert!(DaemonId::parse("").is_err());
        assert!(DaemonId::parse("UPPER").is_err());
        assert!(DaemonId::parse("has space").is_err());
        assert!(DaemonId::parse(&"a".repeat(65)).is_err());
        assert!(Frame::data(1, &b"abc"[..]).daemon_id().is_err());
    }

    #[test]
    fn partial_input_waits_for_more() {
        let mut full = BytesMut::new();
        Frame::data(7, &b"hello world"[..])
            .encode(&mut full)
            .unwrap();
        for cut in 0..full.len() {
            let mut partial = BytesMut::from(&full[..cut]);
            assert!(Frame::decode(&mut partial).unwrap().is_none());
        }
    }

    #[test]
    fn decodes_back_to_back_frames() {
        let mut buf = BytesMut::new();
        Frame::data(1, &b"a"[..]).encode(&mut buf).unwrap();
        Frame::data(2, &b"bc"[..]).encode(&mut buf).unwrap();
        let first = Frame::decode(&mut buf).unwrap().unwrap();
        let second = Frame::decode(&mut buf).unwrap().unwrap();
        assert_eq!((first.session, &first.payload[..]), (1, &b"a"[..]));
        assert_eq!((second.session, &second.payload[..]), (2, &b"bc"[..]));
        assert!(Frame::decode(&mut buf).unwrap().is_none());
    }

    #[test]
    fn rejects_oversized_frames() {
        let frame = Frame::data(1, vec![0u8; MAX_FRAME_LEN]);
        let mut buf = BytesMut::new();
        assert!(matches!(
            frame.encode(&mut buf),
            Err(WireError::TooLarge(_))
        ));

        let mut forged = BytesMut::new();
        forged.put_u32((MAX_FRAME_LEN + 1) as u32);
        assert!(matches!(
            Frame::decode(&mut forged),
            Err(WireError::TooLarge(_))
        ));
    }

    #[test]
    fn rejects_unknown_kind_and_version() {
        let mut buf = BytesMut::new();
        Frame::data(1, &b"x"[..]).encode(&mut buf).unwrap();
        let mut bad_kind = buf.clone();
        bad_kind[5] = 99;
        assert!(matches!(
            Frame::decode(&mut bad_kind),
            Err(WireError::UnknownKind(99))
        ));
        let mut bad_version = buf.clone();
        bad_version[4] = 2;
        assert!(matches!(
            Frame::decode(&mut bad_version),
            Err(WireError::UnsupportedVersion(2))
        ));
    }

    #[test]
    fn rejects_body_shorter_than_header() {
        let mut buf = BytesMut::new();
        buf.put_u32(3);
        buf.put_slice(&[1, 2, 0]);
        assert!(matches!(
            Frame::decode(&mut buf),
            Err(WireError::Truncated(3))
        ));
    }
}
