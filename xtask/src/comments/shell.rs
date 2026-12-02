pub fn scan(source: &str) -> Vec<usize> {
    analyze(source).hits
}

pub fn commands(source: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    analyze(source).commands
}

fn analyze(source: &str) -> Shell<'_> {
    let mut shell = Shell {
        commands: Vec::new(),
        bytes: source.as_bytes(),
        i: 0,
        hits: Vec::new(),
        heredocs: Vec::new(),
    };
    if source.starts_with("#!") {
        shell.i = shell.line_end();
    }
    shell.code(Until::Eof);
    shell
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    Eof,
    Paren,
    Backtick,
}

struct Heredoc {
    delimiter: Vec<u8>,
    strip_tabs: bool,
}

struct Shell<'a> {
    bytes: &'a [u8],
    i: usize,
    hits: Vec<usize>,
    commands: Vec<(std::ops::Range<usize>, bool)>,
    heredocs: Vec<Heredoc>,
}

impl Shell<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.i + ahead).copied()
    }

    fn line_end(&self) -> usize {
        self.bytes[self.i..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(self.bytes.len(), |n| self.i + n)
    }

    fn code(&mut self, until: Until) {
        let mut start = self.i;
        let mut word_start = true;
        let mut depth = 0usize;
        while let Some(b) = self.peek(0) {
            let mut next_word_start = false;
            match b {
                b';' | b'|' | b'&' if until == Until::Eof => {
                    let pipe = b == b'|' && self.peek(1) != Some(b'|');
                    self.commands.push((start..self.i, pipe));
                    self.i += if self.peek(1) == Some(b) { 2 } else { 1 };
                    start = self.i;
                    next_word_start = true;
                }
                b'\n' => {
                    if until == Until::Eof {
                        self.commands.push((start..self.i, false));
                    }
                    self.i += 1;
                    self.heredoc_bodies();
                    start = self.i;
                    next_word_start = true;
                }
                b'<' if self.bytes[self.i..].starts_with(b"<<<") => {
                    self.i += 3;
                    next_word_start = true;
                }
                b'<' if self.peek(1) == Some(b'<') => {
                    self.i += 2;
                    self.heredoc_operator();
                    next_word_start = true;
                }
                b' ' | b'\t' | b'\r' | b';' | b'&' | b'|' | b'<' | b'>' => {
                    self.i += 1;
                    next_word_start = true;
                }
                b'#' if word_start => {
                    if until == Until::Eof {
                        self.commands.push((start..self.i, false));
                    }
                    self.hits.push(self.i);
                    while let Some(c) = self.peek(0) {
                        if c == b'\n' || (until == Until::Backtick && c == b'`') {
                            break;
                        }
                        self.i += 1;
                    }
                    next_word_start = true;
                    start = self.i;
                }
                b'\\' => self.i += 2,
                b'\'' => {
                    self.i += 1;
                    self.single_quoted();
                }
                b'"' => {
                    self.i += 1;
                    self.double_quoted();
                }
                b'`' if until == Until::Backtick => {
                    self.i += 1;
                    return;
                }
                b'`' => {
                    self.i += 1;
                    self.code(Until::Backtick);
                }
                b'$' => self.dollar(),
                b'(' => {
                    depth += 1;
                    self.i += 1;
                    next_word_start = true;
                }
                b')' => {
                    self.i += 1;
                    if until == Until::Paren && depth == 0 {
                        return;
                    }
                    depth = depth.saturating_sub(1);
                    next_word_start = true;
                }
                _ => self.i += 1,
            }
            word_start = next_word_start;
        }
        if until == Until::Eof {
            self.commands.push((start..self.bytes.len(), false));
        }
    }

    fn single_quoted(&mut self) {
        match self.bytes[self.i..].iter().position(|&b| b == b'\'') {
            Some(n) => self.i += n + 1,
            None => self.i = self.bytes.len(),
        }
    }

    fn escaped_quoted(&mut self) {
        while let Some(b) = self.peek(0) {
            self.i += if b == b'\\' { 2 } else { 1 };
            if b == b'\'' {
                return;
            }
        }
    }

    fn double_quoted(&mut self) {
        while let Some(b) = self.peek(0) {
            match b {
                b'"' => {
                    self.i += 1;
                    return;
                }
                b'\\' => self.i += 2,
                b'$' => self.dollar(),
                b'`' => {
                    self.i += 1;
                    self.code(Until::Backtick);
                }
                _ => self.i += 1,
            }
        }
    }

    fn dollar(&mut self) {
        match (self.peek(1), self.peek(2)) {
            (Some(b'('), Some(b'(')) => {
                self.i += 3;
                self.arithmetic();
            }
            (Some(b'('), _) => {
                self.i += 2;
                self.code(Until::Paren);
            }
            (Some(b'{'), _) => {
                self.i += 2;
                self.parameter();
            }
            (Some(b'\''), _) => {
                self.i += 2;
                self.escaped_quoted();
            }
            (Some(b'"'), _) => {
                self.i += 2;
                self.double_quoted();
            }
            _ => self.i += 1,
        }
    }

    fn arithmetic(&mut self) {
        let mut depth = 0usize;
        while let Some(b) = self.peek(0) {
            match b {
                b'(' => {
                    depth += 1;
                    self.i += 1;
                }
                b')' if depth == 0 && self.peek(1) == Some(b')') => {
                    self.i += 2;
                    return;
                }
                b')' => {
                    depth = depth.saturating_sub(1);
                    self.i += 1;
                }
                b'$' => self.dollar(),
                _ => self.i += 1,
            }
        }
    }

    fn parameter(&mut self) {
        let mut depth = 0usize;
        while let Some(b) = self.peek(0) {
            match b {
                b'}' if depth == 0 => {
                    self.i += 1;
                    return;
                }
                b'}' => {
                    depth -= 1;
                    self.i += 1;
                }
                b'{' => {
                    depth += 1;
                    self.i += 1;
                }
                b'\\' => self.i += 2,
                b'\'' => {
                    self.i += 1;
                    self.single_quoted();
                }
                b'"' => {
                    self.i += 1;
                    self.double_quoted();
                }
                b'`' => {
                    self.i += 1;
                    self.code(Until::Backtick);
                }
                b'$' => self.dollar(),
                _ => self.i += 1,
            }
        }
    }

    fn heredoc_operator(&mut self) {
        let strip_tabs = self.peek(0) == Some(b'-');
        if strip_tabs {
            self.i += 1;
        }
        while matches!(self.peek(0), Some(b' ' | b'\t')) {
            self.i += 1;
        }
        let mut delimiter = Vec::new();
        while let Some(b) = self.peek(0) {
            match b {
                b'\'' | b'"' => {
                    let close = self.bytes[self.i + 1..]
                        .iter()
                        .position(|&c| c == b || c == b'\n')
                        .map_or(self.bytes.len(), |n| self.i + 1 + n);
                    delimiter.extend_from_slice(&self.bytes[self.i + 1..close]);
                    self.i = (close + 1).min(self.bytes.len());
                }
                b'\\' => {
                    if let Some(c) = self.peek(1) {
                        delimiter.push(c);
                    }
                    self.i += 2;
                }
                b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'<' | b'>' | b'(' | b')' => {
                    break;
                }
                _ => {
                    delimiter.push(b);
                    self.i += 1;
                }
            }
        }
        if !delimiter.is_empty() {
            self.heredocs.push(Heredoc {
                delimiter,
                strip_tabs,
            });
        }
    }

    fn heredoc_bodies(&mut self) {
        for heredoc in std::mem::take(&mut self.heredocs) {
            while self.i < self.bytes.len() {
                let end = self.line_end();
                let mut line = &self.bytes[self.i..end];
                self.i = (end + 1).min(self.bytes.len());
                if heredoc.strip_tabs {
                    let tabs = line.iter().take_while(|&&b| b == b'\t').count();
                    line = &line[tabs..];
                }
                if line.strip_suffix(b"\r").unwrap_or(line) == heredoc.delimiter.as_slice() {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_comments() {
        let source = "# top\necho a # tail\nx=1;# semi\n  # indented\n$(# sub\n)\n";
        assert_eq!(scan(source), [0, 13, 24, 33, 46]);
    }

    #[test]
    fn allows_shebang_on_first_line_only() {
        assert!(scan("#!/usr/bin/env bash\necho ok\n").is_empty());
        assert_eq!(scan("echo\n#!/bin/sh\n"), [5]);
    }

    #[test]
    fn ignores_hash_in_words_strings_and_expansions() {
        let source = concat!(
            "echo a#b '# not' \"# not\" $'# \\' not' \\# not\n",
            "echo $# ${#arr[@]} ${x#prefix} ${y:-\"# }\"} $((16#ff))\n",
            "echo \"$(echo \"# not\")\" `echo \\`#\\``\n",
            "[[ $a == *#* ]] && echo \"multi\n# not\n\"\n",
        );
        assert!(scan(source).is_empty());
    }

    #[test]
    fn ignores_hash_in_heredocs() {
        let source = concat!(
            "cat <<EOF\n# not\nEOF\n",
            "cat <<-'END' | grep x\n\t# not\n\tEND\n",
            "cat << \"A\" <<B\n# not\nA\n# not\nB\n",
            "cat <<<\"# not\"\n",
            "echo done # c\n",
        );
        assert_eq!(scan(source), [source.find("# c").unwrap()]);
    }
}
