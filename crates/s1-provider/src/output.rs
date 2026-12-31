use std::collections::VecDeque;
use std::iter::Peekable;
use std::str::Chars;

use s1_protocol::item::CommandOutput;

pub const DEFAULT_HEAD: usize = 8 * 1024;
pub const DEFAULT_TAIL: usize = 24 * 1024;

#[derive(Clone, Debug)]
pub struct HeadTail {
    head_limit: usize,
    tail_limit: usize,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    omitted: u64,
}

impl Default for HeadTail {
    fn default() -> Self {
        Self::new(DEFAULT_HEAD, DEFAULT_TAIL)
    }
}

impl HeadTail {
    pub fn new(head_limit: usize, tail_limit: usize) -> Self {
        Self {
            head_limit,
            tail_limit,
            head: Vec::new(),
            tail: VecDeque::new(),
            omitted: 0,
        }
    }

    pub fn push(&mut self, mut bytes: &[u8]) {
        if self.head.len() < self.head_limit {
            let take = (self.head_limit - self.head.len()).min(bytes.len());
            self.head.extend_from_slice(&bytes[..take]);
            bytes = &bytes[take..];
        }
        self.tail.extend(bytes);
        self.trim_tail(self.tail_limit);
    }

    pub fn total_bytes(&self) -> u64 {
        self.omitted + (self.head.len() + self.tail.len()) as u64
    }

    pub fn tail_len(&self) -> usize {
        self.tail.len()
    }

    pub fn trim_tail(&mut self, limit: usize) {
        if self.tail.len() > limit {
            let excess = self.tail.len() - limit;
            self.tail.drain(..excess);
            self.omitted += excess as u64;
        }
    }

    pub fn push_str(&mut self, text: &str) {
        self.push(text.as_bytes());
    }

    pub fn to_output(&self) -> CommandOutput {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        let tail_start = if self.omitted > 0 {
            skip_continuation(&tail)
        } else {
            0
        };
        let head_end = if tail.is_empty() {
            self.head.len()
        } else {
            complete_prefix(&self.head)
        };
        let mut head_bytes = self.head[..head_end].to_vec();
        let mut tail_bytes = tail[tail_start..].to_vec();
        if self.omitted == 0 {
            head_bytes.extend_from_slice(&self.head[head_end..]);
            head_bytes.append(&mut tail_bytes);
        }
        CommandOutput {
            head: String::from_utf8_lossy(&head_bytes).into_owned(),
            tail: String::from_utf8_lossy(&tail_bytes).into_owned(),
            omitted_bytes: self.omitted,
            deferred: false,
            artifact_path: None,
        }
    }
}

pub fn from_text(text: &str) -> CommandOutput {
    let mut buf = HeadTail::default();
    buf.push_str(text);
    buf.to_output()
}

#[derive(Debug, Default)]
pub struct Utf8Carry(Vec<u8>);

impl Utf8Carry {
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let complete = match std::str::from_utf8(&self.0) {
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            _ => self.0.len(),
        };
        let text = String::from_utf8_lossy(&self.0[..complete]).into_owned();
        self.0.drain(..complete);
        text
    }

    pub fn flush(&mut self) -> String {
        let text = String::from_utf8_lossy(&self.0).into_owned();
        self.0.clear();
        text
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum C1Controls {
    Keep,
    Strip,
}

pub fn strip_vt(text: &str, c1: C1Controls) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\u{9b}' if c1 == C1Controls::Strip => skip_control_sequence(&mut chars),
            other => out.push(other),
        }
    }
    out
}

fn skip_escape(chars: &mut Peekable<Chars<'_>>) {
    match chars.next() {
        Some('[') => skip_control_sequence(chars),
        Some(']') => skip_operating_system_command(chars),
        _ => {}
    }
}

fn skip_control_sequence(chars: &mut Peekable<Chars<'_>>) {
    for next in chars.by_ref() {
        if ('\u{40}'..='\u{7e}').contains(&next) {
            break;
        }
    }
}

fn skip_operating_system_command(chars: &mut Peekable<Chars<'_>>) {
    while let Some(next) = chars.next() {
        if next == '\u{7}' {
            break;
        }
        if next == '\u{1b}' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
        }
    }
}

fn skip_continuation(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .take(3)
        .take_while(|b| (**b & 0xC0) == 0x80)
        .count()
}

fn complete_prefix(bytes: &[u8]) -> usize {
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => bytes.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carry_holds_a_split_character_until_it_completes() {
        let mut carry = Utf8Carry::default();
        let bytes = "aé".as_bytes();
        assert_eq!(carry.push(&bytes[..2]), "a");
        assert_eq!(carry.push(&bytes[2..]), "é");
        assert_eq!(carry.push(b"b\xffc"), "b\u{fffd}c");
        assert_eq!(carry.push(&bytes[1..2]), "");
        assert_eq!(carry.flush(), "\u{fffd}");
        assert_eq!(carry.flush(), "");
    }

    #[test]
    fn short_output_is_kept_whole() {
        let mut buf = HeadTail::new(4, 4);
        buf.push_str("abcdef");
        let out = buf.to_output();
        assert_eq!(out.head, "abcdef");
        assert_eq!(out.tail, "");
        assert!(!out.is_truncated());
    }

    #[test]
    fn long_output_keeps_head_and_tail() {
        let mut buf = HeadTail::new(3, 3);
        for chunk in ["abc", "defg", "hij"] {
            buf.push_str(chunk);
        }
        let out = buf.to_output();
        assert_eq!(out.head, "abc");
        assert_eq!(out.tail, "hij");
        assert_eq!(out.omitted_bytes, 4);
    }

    #[test]
    fn strips_terminal_escapes() {
        let text = "\u{1b}[31mDangerous rm\u{1b}[0m -rf \u{1b}]8;;x\u{7}y\u{9b}1mz";
        assert_eq!(strip_vt(text, C1Controls::Strip), "Dangerous rm -rf yz");
        assert_eq!(
            strip_vt(text, C1Controls::Keep),
            "Dangerous rm -rf y\u{9b}1mz"
        );
        assert_eq!(strip_vt("a\u{1b}", C1Controls::Keep), "a");
    }

    #[test]
    fn truncation_respects_utf8_boundaries() {
        let mut buf = HeadTail::new(4, 4);
        buf.push_str("中文中文中文");
        let out = buf.to_output();
        assert_eq!(out.head, "中");
        assert!(out.tail.chars().all(|c| c == '中' || c == '文'));
        assert!(!out.tail.contains('\u{FFFD}'));
    }
}
