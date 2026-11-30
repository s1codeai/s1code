pub fn scan(source: &str) -> Vec<usize> {
    let bytes = source.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        i = match bytes[i] {
            b'/' if bytes[i..].starts_with(b"/*") => {
                hits.push(i);
                bytes[i + 2..]
                    .windows(2)
                    .position(|window| window == b"*/")
                    .map_or(bytes.len(), |n| i + 2 + n + 2)
            }
            quote @ (b'"' | b'\'') => string_end(bytes, i + 1, quote),
            b'u' | b'U' if is_url(bytes, i) => url_end(bytes, i + 4),
            _ => i + 1,
        };
    }
    hits
}

fn string_end(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\n' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

fn is_url(bytes: &[u8], i: usize) -> bool {
    let before = i.checked_sub(1).map(|j| bytes[j]);
    !before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && bytes
            .get(i..i + 4)
            .is_some_and(|word| word.eq_ignore_ascii_case(b"url("))
}

fn url_end(bytes: &[u8], start: usize) -> usize {
    let first = bytes[start..]
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map_or(bytes.len(), |n| start + n);
    if matches!(bytes.get(first), Some(b'"' | b'\'')) {
        return first;
    }
    let mut i = first;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b')' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_block_comments() {
        let source = "/* top */\na { color: red; /* tail */ }\n";
        assert_eq!(scan(source), [0, 26]);
    }

    #[test]
    fn ignores_markers_in_strings_and_urls() {
        let source = concat!(
            "a::before { content: \"/* not */\"; }\n",
            "b { content: '\\' /* not */'; }\n",
            "c { background: url(http://x/*y*/z.png); }\n",
            "d { background: url( \"/* q */\" ); }\n",
            "e { width: calc(100% / 2); }\n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn resumes_after_quoted_url() {
        assert_eq!(scan("a { b: url('x'); } /* c */"), [19]);
    }
}
