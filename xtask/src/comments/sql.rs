pub fn scan(source: &str) -> Vec<usize> {
    let bytes = source.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        i = match bytes[i] {
            b'-' if rest.starts_with(b"--") => {
                hits.push(i);
                find(bytes, i, b"\n").unwrap_or(bytes.len())
            }
            b'/' if rest.starts_with(b"/*") => {
                hits.push(i);
                block_end(bytes, i + 2)
            }
            quote @ (b'\'' | b'"' | b'`') => quoted(bytes, i + 1, quote),
            b'[' => bytes[i..]
                .iter()
                .position(|&b| b == b']' || b == b'\n')
                .filter(|&n| bytes[i + n] == b']')
                .map_or(i + 1, |n| i + n + 1),
            b'$' => dollar(bytes, i).unwrap_or(i + 1),
            _ => i + 1,
        };
    }
    hits
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|n| from + n)
}

fn block_end(bytes: &[u8], mut i: usize) -> usize {
    let mut depth = 1;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn quoted(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
            } else {
                return i + 1;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn dollar(bytes: &[u8], start: usize) -> Option<usize> {
    let ident = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'$';
    if start > 0 && ident(&bytes[start - 1]) {
        return None;
    }
    let tag_len = bytes[start + 1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
        .count();
    let close = start + 1 + tag_len;
    if bytes.get(close) != Some(&b'$') || bytes.get(start + 1).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let tag = &bytes[start..=close];
    let end = find(bytes, close + 1, tag).map_or(bytes.len(), |n| n + tag.len());
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_line_and_block_comments() {
        let source = "-- top\nSELECT 1; -- tail\n/* block\n */ SELECT 2 /* a /* b */ c */;\n";
        assert_eq!(scan(source), [0, 17, 25, 47]);
    }

    #[test]
    fn ignores_markers_in_strings_and_identifiers() {
        let source = concat!(
            "SELECT '-- not', 'it''s /* not */', \"col--x\", `a--b`, [x -- y]\n",
            "FROM t WHERE a = 'multi\n-- not\n' AND b = $$ -- not $$;\n",
            "SELECT $fn$ /* not */ $fn$, $1, x$y;\n",
            "SELECT 10 - -1;\n",
        );
        assert!(scan(source).is_empty());
    }
}
