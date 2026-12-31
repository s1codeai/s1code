use std::collections::HashMap;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::ops::Range;

use bytes::{BufMut, Bytes, BytesMut};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

const LAST: u8 = 1;
const DEFLATED: u8 = 2;
const WORTH_DEFLATING: usize = 1024;
const LEVEL: u32 = 3;
const LARGEST_MESSAGE: usize = 64 * 1024 * 1024;
const OPEN_MESSAGES: usize = 2048;

#[derive(Clone, Debug)]
pub struct Packed {
    bytes: Bytes,
    deflated: bool,
}

impl Packed {
    pub fn plain(message: Vec<u8>) -> Self {
        Self {
            bytes: message.into(),
            deflated: false,
        }
    }

    pub fn smallest(message: Vec<u8>) -> Self {
        if message.len() < WORTH_DEFLATING {
            return Self::plain(message);
        }
        match deflate(&message) {
            Ok(small) if small.len() < message.len() / 10 * 9 => Self {
                bytes: small.into(),
                deflated: true,
            },
            Ok(_) | Err(_) => Self::plain(message),
        }
    }

    pub fn is_plain(&self) -> bool {
        !self.deflated
    }

    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn into_bytes(self) -> Bytes {
        self.bytes
    }

    pub(crate) fn part(&self, range: Range<usize>) -> Bytes {
        let mut flags = if self.deflated { DEFLATED } else { 0 };
        if range.end == self.bytes.len() {
            flags |= LAST;
        }
        let mut part = BytesMut::with_capacity(1 + range.len());
        part.put_u8(flags);
        part.put_slice(&self.bytes[range]);
        part.freeze()
    }
}

pub fn deflate(message: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(LEVEL));
    encoder.write_all(message)?;
    encoder.finish()
}

fn inflate(message: &[u8]) -> Result<Vec<u8>> {
    let mut whole = Vec::with_capacity((message.len() * 4).min(LARGEST_MESSAGE));
    let limit = LARGEST_MESSAGE as u64 + 1;
    DeflateDecoder::new(message)
        .take(limit)
        .read_to_end(&mut whole)?;
    if whole.len() > LARGEST_MESSAGE {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(whole)
}

#[derive(Default)]
pub(crate) struct Assembly {
    open: HashMap<u64, Vec<u8>>,
    held: usize,
}

impl Assembly {
    pub(crate) fn add(&mut self, message: u64, part: &Bytes) -> Result<Option<Bytes>> {
        let (flags, bytes) = part
            .split_first()
            .filter(|(flags, bytes)| **flags & !(LAST | DEFLATED) == 0 && !bytes.is_empty())
            .ok_or(Error::from(ErrorKind::InvalidData))?;
        let crowded = self.open.len() == OPEN_MESSAGES && !self.open.contains_key(&message);
        if bytes.len() > LARGEST_MESSAGE - self.held || crowded {
            return Err(ErrorKind::InvalidData.into());
        }
        if flags & LAST == 0 {
            self.open
                .entry(message)
                .or_default()
                .extend_from_slice(bytes);
            self.held += bytes.len();
            return Ok(None);
        }
        let whole = if let Some(mut buffer) = self.open.remove(&message) {
            self.held -= buffer.len();
            buffer.extend_from_slice(bytes);
            Bytes::from(buffer)
        } else {
            part.slice(1..)
        };
        if flags & DEFLATED == 0 {
            Ok(Some(whole))
        } else {
            inflate(&whole).map(|data| Some(data.into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: usize) -> Vec<u8> {
        (0u64..)
            .flat_map(|line| {
                format!("{{\"line\":{line},\"text\":\"let value = {line};\"}}\n").into_bytes()
            })
            .take(bytes)
            .collect()
    }

    #[test]
    fn a_complete_frame_uses_its_payload_without_allocating_a_reassembly_buffer() {
        let mut assembly = Assembly::default();
        let part = Packed::plain(text(16_384)).part(0..16_384);
        let whole = assembly.add(1, &part).unwrap().unwrap();
        assert_eq!(whole.as_ptr(), part[1..].as_ptr());
        assert_eq!(assembly.open.capacity(), 0);
        assert_eq!(assembly.held, 0);
    }

    #[test]
    fn text_shrinks_and_comes_back_unchanged() {
        let message = text(200_000);
        let packed = Packed::smallest(message.clone());
        assert!(packed.size() * 4 < message.len());
        let mut assembly = Assembly::default();
        let whole = assembly.add(1, &packed.part(0..packed.size())).unwrap();
        assert_eq!(whole.unwrap(), message);
        assert_eq!(assembly.open.capacity(), 0);
    }

    #[test]
    fn short_and_dense_messages_stay_as_they_are() {
        assert!(Packed::smallest(text(WORTH_DEFLATING - 1)).is_plain());
        let mut seed = 1u64;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 40) as u8
        })
        .take(50_000)
        .collect();
        assert!(Packed::smallest(noise).is_plain());
    }

    #[test]
    fn parts_of_several_messages_may_be_mixed() {
        let (long, short) = (text(90_000), text(20_000));
        let packed = [Packed::smallest(long.clone()), Packed::plain(short.clone())];
        let mut assembly = Assembly::default();
        let half = packed[0].size() / 2;
        assert!(assembly.add(7, &packed[0].part(0..half)).unwrap().is_none());
        assert!(
            assembly
                .add(8, &packed[1].part(0..9_000))
                .unwrap()
                .is_none()
        );
        let end = packed[0].size();
        let first = assembly.add(7, &packed[0].part(half..end)).unwrap();
        assert_eq!(first.unwrap(), long);
        let second = assembly.add(8, &packed[1].part(9_000..20_000)).unwrap();
        assert_eq!(second.unwrap(), short);
        assert!(assembly.open.is_empty() && assembly.held == 0);
    }

    #[test]
    fn a_broken_or_endless_message_is_refused() {
        let mut assembly = Assembly::default();
        assert!(assembly.add(1, &Bytes::new()).is_err());
        assert!(assembly.add(1, &Bytes::from_static(&[8, 0])).is_err());
        assert!(
            assembly
                .add(1, &Bytes::from_static(&[LAST | DEFLATED, 255, 255]))
                .is_err()
        );
        let part = Bytes::from(vec![0; 16 * 1024 * 1024]);
        let taken = (0..5).map(|_| assembly.add(2, &part).is_ok());
        assert_eq!(taken.filter(|taken| *taken).count(), 4);
    }

    #[test]
    fn messages_that_never_grow_or_never_end_are_refused() {
        let mut assembly = Assembly::default();
        assert!(assembly.add(1, &Bytes::from_static(&[0])).is_err());
        assert!(assembly.add(1, &Bytes::from_static(&[LAST])).is_err());
        let opened =
            (0..10_000).take_while(|id| assembly.add(*id, &Bytes::from_static(&[0, 7])).is_ok());
        assert_eq!(opened.count(), OPEN_MESSAGES);
        assert_eq!(assembly.held, OPEN_MESSAGES);
        assert!(
            assembly
                .add(0, &Bytes::from_static(&[LAST, 8]))
                .unwrap()
                .is_some()
        );
        assert!(assembly.add(20_000, &Bytes::from_static(&[0, 7])).is_ok());
    }
}
