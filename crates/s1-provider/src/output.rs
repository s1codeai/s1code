use std::collections::VecDeque;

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
        if self.tail.len() > self.tail_limit {
            let excess = self.tail.len() - self.tail_limit;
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
            artifact_path: None,
        }
    }
}

pub fn from_text(text: &str) -> CommandOutput {
    let mut buf = HeadTail::default();
    buf.push_str(text);
    buf.to_output()
}

#[derive(Clone, Debug, Default)]
pub struct RollingWindow {
    limit: Option<usize>,
    buf: VecDeque<u8>,
    truncated: bool,
}

impl RollingWindow {
    pub fn new(limit: Option<usize>) -> Self {
        Self {
            limit,
            buf: VecDeque::new(),
            truncated: false,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend(bytes);
        if let Some(limit) = self.limit
            && self.buf.len() > limit
        {
            let excess = self.buf.len() - limit;
            self.buf.drain(..excess);
            self.truncated = true;
        }
    }

    pub fn text(&self) -> String {
        let bytes: Vec<u8> = self.buf.iter().copied().collect();
        let start = if self.truncated {
            skip_continuation(&bytes)
        } else {
            0
        };
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }

    pub fn truncated(&self) -> bool {
        self.truncated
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
    fn truncation_respects_utf8_boundaries() {
        let mut buf = HeadTail::new(4, 4);
        buf.push_str("中文中文中文");
        let out = buf.to_output();
        assert_eq!(out.head, "中");
        assert!(out.tail.chars().all(|c| c == '中' || c == '文'));
        assert!(!out.tail.contains('\u{FFFD}'));
    }

    #[test]
    fn rolling_window_keeps_latest_bytes() {
        let mut win = RollingWindow::new(Some(5));
        win.push(b"hello ");
        win.push(b"world");
        assert_eq!(win.text(), "world");
        assert!(win.truncated());
        let mut unlimited = RollingWindow::new(None);
        unlimited.push(b"abc");
        assert_eq!(unlimited.text(), "abc");
        assert!(!unlimited.truncated());
    }
}
