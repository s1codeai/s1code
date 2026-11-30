use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, strip_shebang, tokenize};

pub fn scan(source: &str) -> Vec<usize> {
    let start = strip_shebang(source).unwrap_or(0);
    let mut offset = start;
    let mut hits = Vec::new();
    for token in tokenize(&source[start..], FrontmatterAllowed::Yes) {
        if matches!(
            token.kind,
            TokenKind::LineComment { .. } | TokenKind::BlockComment { .. }
        ) {
            hits.push(offset);
        }
        offset += token.len as usize;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_line_block_and_doc_comments() {
        let source = "/// doc\nfn a() {} // tail\n/* block /* nested */ */\n//! inner\n";
        assert_eq!(scan(source), [0, 18, 26, 51]);
    }

    #[test]
    fn ignores_comment_markers_in_literals() {
        let source = concat!(
            "let a = \"// not /* a */ comment\";\n",
            "let b = r#\"// raw \" /* */\"#;\n",
            "let c = '/';\n",
            "let d = b\"//\";\n",
            "let e = br##\"/* \"# */\"##;\n",
            "let f = c\"// c\";\n",
            "let g = 'a';\n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn allows_shebang() {
        assert!(scan("#!/usr/bin/env run-cargo-script\nfn main() {}\n").is_empty());
        assert_eq!(scan("#!/usr/bin/env x\n// c\n"), [17]);
    }
}
