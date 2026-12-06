pub fn scan(source: &str) -> Vec<usize> {
    let bytes = source.as_bytes();
    let mut scanner = Scanner {
        bytes,
        hits: Vec::new(),
        quote: None,
        flow: 0,
        block: None,
    };
    let mut start = 0;
    while start < bytes.len() {
        let end = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |n| start + n);
        scanner.line(start, end);
        start = end + 1;
    }
    scanner.hits
}

struct Block {
    parent: Option<usize>,
    content: Option<usize>,
}

#[derive(Clone, Copy)]
enum Owner {
    Line,
    Indicator(usize),
    Key,
}

struct Scanner<'a> {
    bytes: &'a [u8],
    hits: Vec<usize>,
    quote: Option<u8>,
    flow: usize,
    block: Option<Block>,
}

impl Scanner<'_> {
    fn line(&mut self, start: usize, end: usize) {
        let text = &self.bytes[start..end];
        let indent = text.iter().take_while(|&&b| b == b' ').count();
        if self.continues_block_scalar(text, indent) {
            return;
        }
        let mut i = start;
        let mut node_start = true;
        let mut after_space = true;
        let mut owner = Owner::Line;
        let mut node_col = None;
        let mut pending = None;
        while i < end {
            if let Some(quote) = self.quote {
                i = self.quoted(i, end, quote);
                node_start = false;
                after_space = false;
                continue;
            }
            let b = self.bytes[i];
            let next = self.bytes.get(i + 1).copied();
            let next_blank = next.is_none_or(|n| n.is_ascii_whitespace());
            let col = i - start;
            match b {
                b' ' | b'\t' | b'\r' => {
                    after_space = true;
                    i += 1;
                    continue;
                }
                b'#' if after_space => {
                    self.hits.push(i);
                    break;
                }
                b'"' | b'\'' if node_start => {
                    self.quote = Some(b);
                    node_col = Some(col);
                    node_start = false;
                    i += 1;
                }
                b'|' | b'>'
                    if node_start && self.flow == 0 && is_block_header(&self.bytes[i + 1..end]) =>
                {
                    pending = Some(match owner {
                        Owner::Indicator(col) => Some(col),
                        Owner::Key => node_col.or(Some(indent)),
                        Owner::Line => indent.checked_sub(1),
                    });
                    node_start = false;
                    i += 1;
                }
                b'-' | b'?' if node_start && next_blank => {
                    owner = Owner::Indicator(col);
                    i += 1;
                }
                b':' if next_blank
                    || (self.flow > 0 && matches!(next, Some(b',' | b']' | b'}'))) =>
                {
                    owner = Owner::Key;
                    node_start = true;
                    i += 1;
                }
                b'[' | b'{' if node_start => {
                    self.flow += 1;
                    i += 1;
                }
                b']' | b'}' if self.flow > 0 => {
                    self.flow -= 1;
                    node_start = false;
                    i += 1;
                }
                b',' if self.flow > 0 => {
                    node_start = true;
                    i += 1;
                }
                b'&' | b'!' if node_start => {
                    i += self.property_len(i, end);
                }
                _ => {
                    if node_start {
                        node_col = Some(col);
                    }
                    node_start = false;
                    i += 1;
                }
            }
            after_space = false;
        }
        if let Some(parent) = pending {
            self.block = Some(Block {
                parent,
                content: None,
            });
        }
    }

    fn continues_block_scalar(&mut self, text: &[u8], indent: usize) -> bool {
        let Some(block) = &mut self.block else {
            return false;
        };
        if text.iter().all(u8::is_ascii_whitespace) {
            return true;
        }
        let inside = match block.content {
            Some(content) => indent >= content,
            None => block.parent.is_none_or(|parent| indent > parent),
        };
        if inside {
            block.content.get_or_insert(indent);
            return true;
        }
        self.block = None;
        false
    }

    fn property_len(&self, i: usize, end: usize) -> usize {
        self.bytes[i..end]
            .iter()
            .take_while(|&&b| {
                !b.is_ascii_whitespace() && !(self.flow > 0 && matches!(b, b',' | b']' | b'}'))
            })
            .count()
    }

    fn quoted(&mut self, mut i: usize, end: usize, quote: u8) -> usize {
        while i < end {
            let b = self.bytes[i];
            let escaped = match quote {
                b'"' => b == b'\\',
                _ => b == quote && self.bytes.get(i + 1) == Some(&quote),
            };
            if escaped {
                i += 2;
            } else if b == quote {
                self.quote = None;
                return i + 1;
            } else {
                i += 1;
            }
        }
        i
    }
}

fn is_block_header(rest: &[u8]) -> bool {
    let len = rest
        .iter()
        .take_while(|b| matches!(b, b'0'..=b'9' | b'+' | b'-'))
        .count();
    len <= 2 && rest.get(len).is_none_or(u8::is_ascii_whitespace)
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_comments() {
        let source = concat!(
            "# top\n",
            "key: value # tail\n",
            "list:\n",
            "  - a # item\n",
            "  # indented\n",
            "k: it's here # c\n",
            "m: [a, b] # flow\n",
        );
        assert_eq!(scan(source), [0, 17, 36, 45, 69, 83]);
    }

    #[test]
    fn ignores_hash_in_scalars() {
        let source = concat!(
            "a: \"# not\"\n",
            "b: '# not'\n",
            "c: 'it''s # not'\n",
            "d: x#y\n",
            "e: \"multi\n  # not \\\" # not\n  line\"\n",
            "f: 'multi\n  # not\n  line'\n",
            "url: http://a#b\n",
            "name: ci (${{ matrix.os }})\n",
            "i: [ \"#\", '#' ]\n",
            "j: { k: \"# x\", l: '#' }\n",
            "\"# key\": 1\n",
            "- &anchor \"# a\"\n",
            "- !tag '# t'\n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn ignores_hash_in_block_scalars() {
        let source = concat!(
            "f: |\n",
            "  # not\n",
            "\n",
            "  text # not\n",
            "g: >-\n",
            "    # not\n",
            "steps:\n",
            "  - run: |\n",
            "      echo # not\n",
            "    name: x\n",
            "- |\n",
            "  # not\n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn finds_comments_after_block_scalars() {
        let source = concat!(
            "f: | # header\n",
            "  text\n",
            "# after\n",
            "- run: |\n",
            "    # not\n",
            "  other: 1 # c\n",
        );
        assert_eq!(scan(source), [5, 21, 59]);
    }
}
