pub fn scan(source: &str) -> Vec<usize> {
    let bytes = source.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        i = match bytes[i] {
            b'#' => {
                hits.push(i);
                line_end(bytes, i)
            }
            b'"' if bytes[i..].starts_with(b"\"\"\"") => multi_line(bytes, i + 3, b'"'),
            b'\'' if bytes[i..].starts_with(b"'''") => multi_line(bytes, i + 3, b'\''),
            quote @ (b'"' | b'\'') => single_line(bytes, i + 1, quote),
            _ => i + 1,
        };
    }
    hits
}

fn line_end(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |n| from + n)
}

fn single_line(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quote == b'"' => i += 2,
            b'\n' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

fn multi_line(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    let close = [quote; 3];
    while i < bytes.len() {
        if quote == b'"' && bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i..].starts_with(&close) {
            let mut end = i + 3;
            while end < bytes.len() && end < i + 5 && bytes[end] == quote {
                end += 1;
            }
            return end;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_comments() {
        let source = "# top\n[a]\nkey = 1 # tail\n  # indented\n";
        assert_eq!(scan(source), [0, 18, 27]);
    }

    #[test]
    fn ignores_hash_in_strings() {
        let source = concat!(
            "a = \"# not\"\n",
            "b = 'C:\\# not'\n",
            "c = \"\"\"\n# not\n\\\"\"\" # not\n\"\"\"\n",
            "d = '''\n# not\n'''\n",
            "e = \"\"\"x\"\"\"\"\"\n",
            "\"# key\" = 1\n",
            "f = \"esc \\\" # not\"\n",
            "g = '''a''''' \n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn resumes_after_multi_line_strings() {
        let source = "a = \"\"\"x\"\"\"\"\" # c\nb = '''y''' # d\n";
        assert_eq!(scan(source), [14, 30]);
    }
}
