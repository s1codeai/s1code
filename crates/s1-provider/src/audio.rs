use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

use crate::attachment::SavedAttachment;

pub const MAX_WAV_BYTES: u64 = 10 * 1024 * 1024;

const HEAD: usize = 2048;
const WEBM_HEAD: usize = 64 * 1024;
const MAX_BOXES: usize = 48;

pub fn audio_bytes(saved: &SavedAttachment) -> Option<u64> {
    let path = saved.path.as_deref()?;
    let extension = extension(saved)?;
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let sound = match extension.as_str() {
        "wav" => is_wav_header(&head(&mut file, 0, HEAD)?, size),
        "mp3" => is_mp3(&mut file, size)?,
        "m4a" => is_audio_mp4(&mut file, size)?,
        "ogg" => is_ogg_audio(&head(&mut file, 0, HEAD)?),
        "webm" => is_audio_webm(&head(&mut file, 0, WEBM_HEAD)?).unwrap_or(false),
        _other => false,
    };
    sound.then_some(size)
}

pub fn wav_bytes(saved: &SavedAttachment, limit: u64) -> Option<Vec<u8>> {
    let path = saved.path.as_deref()?;
    if extension(saved)? != "wav" || saved.attachment.source.is_some() {
        return None;
    }
    let size = std::fs::metadata(path).ok()?.len();
    if size > limit.min(MAX_WAV_BYTES) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    (is_wav_header(&bytes, size) && has_samples(&bytes).unwrap_or(false)).then_some(bytes)
}

fn extension(saved: &SavedAttachment) -> Option<String> {
    let extension = Path::new(&saved.attachment.name).extension()?;
    Some(extension.to_str()?.to_ascii_lowercase())
}

fn head(file: &mut File, at: u64, limit: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = Vec::new();
    file.take(limit as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn is_wav_header(bytes: &[u8], size: u64) -> bool {
    size > 44
        && bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(b"WAVE")
        && le32(bytes, 4).is_some_and(|riff| riff == u32::MAX || u64::from(riff) + 8 <= size)
}

fn has_samples(bytes: &[u8]) -> Option<bool> {
    let streamed = le32(bytes, 4)? == u32::MAX;
    let end = if streamed {
        bytes.len()
    } else {
        le32(bytes, 4)? as usize + 8
    };
    let (mut at, mut frame) = (12, 0);
    while at + 8 <= end {
        let tag = bytes.get(at..at + 4)?;
        let length = le32(bytes, at + 4)?;
        at += 8;
        if tag == b"data" {
            let length = if streamed && length == u32::MAX {
                end - at
            } else {
                length as usize
            };
            return Some(frame > 0 && length >= frame && at + length <= end);
        }
        let length = length as usize;
        if at + length > end {
            return None;
        }
        if tag == b"fmt " {
            if length < 16 || le16(bytes, at + 2)? == 0 || le32(bytes, at + 4)? == 0 {
                return None;
            }
            frame = le16(bytes, at + 12)? as usize;
        }
        at += length + (length & 1);
    }
    None
}

fn is_mp3(file: &mut File, size: u64) -> Option<bool> {
    let bytes = head(file, 0, HEAD)?;
    if !bytes.starts_with(b"ID3") {
        return Some(is_mp3_frame(&bytes));
    }
    let tag = bytes
        .get(6..10)?
        .iter()
        .fold(0u64, |size, byte| (size << 7) | u64::from(*byte & 0x7f));
    let footer = if bytes[3] == 4 && bytes[5] & 0x10 != 0 {
        10
    } else {
        0
    };
    let start = 10 + tag + footer;
    Some(start < size && is_mp3_frame(&head(file, start, HEAD)?))
}

fn is_mp3_frame(bytes: &[u8]) -> bool {
    let &[sync, version, rates, ..] = bytes else {
        return false;
    };
    sync == 0xff
        && version & 0xe0 == 0xe0
        && version & 0x18 != 0x08
        && version & 0x06 == 0x02
        && !matches!(rates >> 4, 0 | 15)
        && rates & 0x0c != 0x0c
}

fn is_ogg_audio(bytes: &[u8]) -> bool {
    if bytes.len() < 28 || !bytes.starts_with(b"OggS\x00\x02") {
        return false;
    }
    let packet = 27 + bytes[26] as usize;
    let Some(segments) = bytes.get(27..packet).filter(|all| all.first() >= Some(&8)) else {
        return false;
    };
    let end = packet
        + segments
            .iter()
            .map(|length| *length as usize)
            .sum::<usize>();
    let second = bytes.get(end..end + 27);
    if !second.is_some_and(|page| page.starts_with(b"OggS") && page[5] & 2 == 0) {
        return false;
    }
    let codec = &bytes[packet..end];
    [
        b"OpusHead".as_slice(),
        b"\x01vorbis",
        b"\x7fFLAC",
        b"Speex   ",
    ]
    .iter()
    .any(|name| codec.starts_with(name))
}

fn is_audio_mp4(file: &mut File, size: u64) -> Option<bool> {
    let (mut at, mut sound, mut movie) = (0u64, false, None);
    for _ in 0..MAX_BOXES {
        let end = movie.unwrap_or(size);
        if at >= end {
            break;
        }
        let bytes = head(file, at, 20)?;
        let length = u64::from(u32::from_be_bytes(bytes.get(0..4)?.try_into().ok()?));
        let kind = bytes.get(4..8)?;
        if length < 8 || at + length > end || (at == 0 && kind != b"ftyp") {
            return None;
        }
        if kind == b"moov" && movie.replace(at + length).is_some() {
            return None;
        }
        if movie.is_some() && kind == b"hdlr" {
            match bytes.get(16..20)? {
                b"vide" => return Some(false),
                b"soun" => sound = true,
                _other => {}
            }
        }
        let opens = matches!(kind, b"moov" | b"trak" | b"mdia");
        at += if opens { 8 } else { length };
    }
    Some(sound && movie == Some(at))
}

struct Element {
    id: u64,
    start: usize,
    end: usize,
}

fn element(bytes: &[u8], at: usize) -> Option<Element> {
    let id_length = bytes.get(at)?.leading_zeros() as usize + 1;
    let size_at = at + id_length;
    let size_length = bytes.get(size_at)?.leading_zeros() as usize + 1;
    let start = size_at + size_length;
    if id_length > 4 || size_length > 8 || start > bytes.len() {
        return None;
    }
    let number = |range: &[u8]| {
        range
            .iter()
            .fold(0u64, |total, byte| (total << 8) | u64::from(*byte))
    };
    let mask = (1u64 << (7 * size_length)) - 1;
    let size = number(&bytes[size_at..start]) & mask;
    let end = if size == mask {
        usize::MAX
    } else {
        start.saturating_add(usize::try_from(size).ok()?)
    };
    Some(Element {
        id: number(&bytes[at..size_at]),
        start,
        end,
    })
}

fn is_audio_webm(bytes: &[u8]) -> Option<bool> {
    let header = element(bytes, 0).filter(|header| header.id == 0x1a45_dfa3)?;
    let kind = bytes.get(header.start..header.end)?;
    if !kind.windows(4).any(|name| name == b"webm") {
        return None;
    }
    let segment = element(bytes, header.end).filter(|segment| segment.id == 0x1853_8067)?;
    let mut at = segment.start;
    while at < segment.end {
        let tracks = element(bytes, at)?;
        if tracks.end > bytes.len() || tracks.end > segment.end {
            return None;
        }
        at = tracks.end;
        if tracks.id == 0x1654_ae6b {
            return only_audio_tracks(bytes, &tracks);
        }
    }
    None
}

fn only_audio_tracks(bytes: &[u8], tracks: &Element) -> Option<bool> {
    let (mut sound, mut at) = (false, tracks.start);
    while at < tracks.end {
        let field = element(bytes, at).filter(|field| field.end <= tracks.end)?;
        at = if field.id == 0xae {
            field.start
        } else {
            field.end
        };
        if field.id == 0x83 {
            match &bytes[field.start..field.end] {
                [zeros @ .., 2] if zeros.iter().all(|byte| *byte == 0) => sound = true,
                _other => return Some(false),
            }
        }
    }
    Some(sound)
}

#[cfg(test)]
mod tests {
    use s1_protocol::attachment::{Attachment, AttachmentKind};

    use super::*;

    fn saved(dir: &Path, name: &str, bytes: &[u8]) -> SavedAttachment {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        SavedAttachment {
            attachment: Attachment {
                kind: AttachmentKind::File,
                id: "thr_1".into(),
                name: name.into(),
                mime_type: "application/octet-stream".into(),
                size_bytes: bytes.len() as u64,
                source: None,
            },
            path: Some(path),
            text: None,
        }
    }

    fn wav(samples: usize) -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(16_000u32.to_le_bytes());
        bytes.extend(32_000u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples as u32).to_le_bytes());
        bytes.extend(vec![0; samples]);
        bytes
    }

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut bytes = (body.len() as u32 + 8).to_be_bytes().to_vec();
        bytes.extend(kind);
        bytes.extend(body);
        bytes
    }

    fn movie(handler: &[u8; 4]) -> Vec<u8> {
        let mut about = vec![0; 8];
        about.extend(handler);
        let track = boxed(b"trak", &boxed(b"mdia", &boxed(b"hdlr", &about)));
        [boxed(b"ftyp", b"M4A "), boxed(b"moov", &track)].concat()
    }

    fn webm(track: u8) -> Vec<u8> {
        let mut bytes = vec![0x1a, 0x45, 0xdf, 0xa3, 0x84];
        bytes.extend(b"webm");
        bytes.extend([0x18, 0x53, 0x80, 0x67, 0xff]);
        bytes.extend([0x16, 0x54, 0xae, 0x6b, 0x85, 0xae, 0x83, 0x83, 0x81, track]);
        bytes
    }

    #[test]
    fn only_files_that_really_hold_audio_are_sent_as_audio() {
        let dir = tempfile::tempdir().unwrap();
        let is_audio =
            |name: &str, bytes: &[u8]| audio_bytes(&saved(dir.path(), name, bytes)).is_some();
        assert!(is_audio("a.WAV", &wav(8)));
        assert!(!is_audio(
            "a.wav",
            b"RIFF but not really a wave file at all, sorry"
        ));
        assert!(is_audio("a.mp3", &[0xff, 0xfb, 0x90, 0]));
        assert!(is_audio(
            "tagged.mp3",
            &[
                b"ID3\x03\0\0\0\0\0\x02".as_slice(),
                &[0, 0, 0xff, 0xfb, 0x90, 0]
            ]
            .concat()
        ));
        assert!(!is_audio("b.mp3", b"plain text"));
        assert!(is_audio("a.m4a", &movie(b"soun")));
        assert!(!is_audio("b.m4a", &movie(b"vide")));
        assert!(is_audio("a.webm", &webm(2)));
        assert!(!is_audio("b.webm", &webm(1)));
        assert!(!is_audio("a.txt", &wav(8)));
    }

    #[test]
    fn inline_waves_need_samples_and_fit_the_budget() {
        let dir = tempfile::tempdir().unwrap();
        let whole = saved(dir.path(), "a.wav", &wav(8));
        assert_eq!(wav_bytes(&whole, 1024), Some(wav(8)));
        assert_eq!(wav_bytes(&whole, 10), None);
        let mut silent = wav(0);
        silent.extend([0; 8]);
        assert_eq!(wav_bytes(&saved(dir.path(), "b.wav", &silent), 1024), None);
    }
}
