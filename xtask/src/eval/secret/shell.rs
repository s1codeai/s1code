use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::{re, test};

pub const HEREDOC_SOURCE: &str =
    r#"<<-?[ \t]*(['"]?)(\w+)\1([^\n]*)\n([\s\S]*?)(?:\n[ \t]*\2[ \t]*(?=\n|$)|$)"#;
pub static HEREDOC: LazyLock<Regex> = LazyLock::new(|| re(HEREDOC_SOURCE));
static HEREDOC_START: LazyLock<Regex> = LazyLock::new(|| re(r#"^<<-?[ \t]*(['"]?)(\w+)\1"#));
static ANSI_CODE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:([0-7]{1,3})|x([0-9a-fA-F]{1,2})|u([0-9a-fA-F]{1,4})|U([0-9a-fA-F]{1,8}))")
});
static UNESCAPED_BACKTICK: LazyLock<Regex> = LazyLock::new(|| re(r"(?<!\\)`"));
static WORDS: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?:"(?:\\.|[^"\\])*"|'[^']*'|\$\([^)]*\)|[^\s"'])+"#));
pub static ASSIGNMENT: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^(\w+)=((?:"(?:\\.|[^"\\])*"|'[^']*'|\$\([^)]*\)|[^\s"'])*)"#));
static LEADING_ASSIGNMENTS: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^(?:\w+=(?:"(?:\\.|[^"\\])*"|'[^']*'|\$\([^)]*\)|\S)*\s+)+"#));
static QUOTED_WORD: LazyLock<Regex> = LazyLock::new(|| re(r#"^(["'])([\s\S]*)\1$"#));
static XARGS_ARG: LazyLock<Regex> = LazyLock::new(|| re(r"^-[IdnPLsEa]$"));
static ENV_ARG: LazyLock<Regex> =
    LazyLock::new(|| re(r"^-[uCS]$|^--(?:unset|chdir|split-string)$"));
static FALSE: LazyLock<Regex> = LazyLock::new(|| re(r"^false$"));
static TRUE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:true|:)$"));
static GROUP_OPEN: LazyLock<Regex> = LazyLock::new(|| re(r"[\s;)&|]"));

fn char_len(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(0, char::len_utf8)
}

fn ansi_escape(rest: &str) -> (String, usize) {
    if let Ok(Some(code)) = ANSI_CODE.captures(rest) {
        let whole = code.get(0).map_or("", |m| m.as_str());
        let point = match (code.get(1), code.get(2), code.get(3), code.get(4)) {
            (Some(octal), _, _, _) => u32::from_str_radix(octal.as_str(), 8).ok(),
            (_, Some(hex), _, _) | (_, _, Some(hex), _) | (_, _, _, Some(hex)) => {
                u32::from_str_radix(hex.as_str(), 16).ok()
            }
            (None, None, None, None) => None,
        };
        let decoded = point
            .filter(|point| *point <= 0x10ffff)
            .and_then(char::from_u32)
            .map_or_else(|| format!("\\{whole}"), String::from);
        return (decoded, whole.chars().count());
    }
    let mut chars = rest.chars();
    let next = chars.next();
    if next == Some('c')
        && let Some(control) = chars.next()
    {
        let code = (control as u32) & 31;
        return (
            char::from_u32(code).map(String::from).unwrap_or_default(),
            2,
        );
    }
    let known = match next {
        Some('a') => Some('\u{7}'),
        Some('b') => Some('\u{8}'),
        Some('e' | 'E') => Some('\u{1b}'),
        Some('f') => Some('\u{c}'),
        Some('n') => Some('\n'),
        Some('r') => Some('\r'),
        Some('t') => Some('\t'),
        Some('v') => Some('\u{b}'),
        Some(c @ ('\\' | '\'' | '"' | '?')) => Some(c),
        Some(_) | None => None,
    };
    match (known, next) {
        (Some(c), _) => (c.to_string(), 1),
        (None, Some(other)) => (format!("\\{other}"), 1),
        (None, None) => ("\\".to_owned(), 1),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    Plain,
    Single,
    Double,
    Ansi,
}

pub fn decode_shell(command: &str) -> String {
    let mut bodies: Vec<String> = Vec::new();
    let rest = HEREDOC
        .replace_all(command, |caps: &Captures<'_, str>| {
            let quote = caps.get(1).map_or("", |m| m.as_str());
            let line = caps.get(3).map_or("", |m| m.as_str());
            let body = caps.get(4).map_or("", |m| m.as_str());
            bodies.push(if quote.is_empty() {
                decode_shell(&format!("\"{}\"", body.replace('"', "\\\"")))
            } else {
                body.to_owned()
            });
            format!("<<{line}")
        })
        .into_owned();
    let chars: Vec<char> = rest.chars().collect();
    let mut out = String::new();
    let mut mode = Quote::Plain;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match mode {
            Quote::Single => {
                if c == '\'' {
                    mode = Quote::Plain;
                } else {
                    out.push(c);
                }
            }
            Quote::Ansi => {
                if c == '\'' {
                    mode = Quote::Plain;
                } else if c == '\\' {
                    let tail: String = chars[i + 1..].iter().collect();
                    let (decoded, length) = ansi_escape(&tail);
                    out.push_str(&decoded);
                    i += length;
                } else {
                    out.push(c);
                }
            }
            Quote::Double => {
                if c == '"' {
                    mode = Quote::Plain;
                } else if c == '\\' && next.is_some_and(|n| "$`\"\\\n".contains(n)) {
                    if let Some(next) = next.filter(|n| *n != '\n') {
                        out.push(next);
                    }
                    i += 1;
                } else {
                    out.push(if c == '`' { '\0' } else { c });
                }
            }
            Quote::Plain => {
                if c == '\'' {
                    mode = Quote::Single;
                } else if c == '$' && next == Some('\'') {
                    mode = Quote::Ansi;
                    i += 1;
                } else if c == '"' {
                    mode = Quote::Double;
                } else if c == '\\' && next.is_some() {
                    if let Some(next) = next.filter(|n| *n != '\n') {
                        out.push(next);
                    }
                    i += 1;
                } else {
                    out.push(if c == '`' { '\0' } else { c });
                }
            }
        }
        i += 1;
    }
    std::iter::once(out)
        .chain(bodies)
        .collect::<Vec<_>>()
        .join("\n")
}

fn quoted_end(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < text.len() {
        if bytes[i] == b'\\' {
            i += 1 + char_len(text, (i + 1).min(text.len()));
        } else if bytes[i] == b'"' {
            return i + 1;
        } else if text[i..].starts_with("$(") {
            i = substitution_end(text, i + 2);
        } else {
            i += char_len(text, i);
        }
    }
    text.len()
}

pub fn substitution_end(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 1;
    let mut i = from;
    while i < text.len() {
        let c = bytes[i];
        if c == b'\\' {
            i += 1 + char_len(text, (i + 1).min(text.len()));
        } else if c == b'\'' {
            i = text[i + 1..]
                .find('\'')
                .map_or(text.len(), |at| i + 1 + at + 1);
        } else if c == b'"' {
            i = quoted_end(text, i + 1);
        } else if text[i..].starts_with("$(") {
            i = substitution_end(text, i + 2);
        } else {
            if c == b'(' {
                depth += 1;
            }
            if c == b')' {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            i += char_len(text, i);
        }
    }
    text.len()
}

pub fn shell_syntax(command: &str) -> String {
    let text = HEREDOC
        .replace_all(command, |caps: &Captures<'_, str>| {
            format!("<<{}", caps.get(3).map_or("", |m| m.as_str()))
        })
        .into_owned();
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        let c = bytes[i];
        if c == b'\\' {
            let end = (i + 1 + char_len(&text, (i + 1).min(text.len()))).min(text.len());
            out.push_str(&text[i..end]);
            i = end;
        } else if c == b'\'' {
            let end = text[i + 1..]
                .find('\'')
                .map_or(text.len(), |at| i + 1 + at + 1);
            out.push_str(if &text[i..end] == "'/dev/null'" {
                "/dev/null"
            } else {
                "''"
            });
            i = end;
        } else if c == b'"' {
            let end = quoted_end(&text, i + 1);
            if &text[i..end] == "\"/dev/null\"" {
                out.push_str("/dev/null");
                i = end;
                continue;
            }
            let mut commands: Vec<String> = Vec::new();
            let mut j = i + 1;
            while j < end {
                if bytes[j] == b'\\' {
                    j += 1 + char_len(&text, (j + 1).min(text.len()));
                } else if text[j..].starts_with("$(") {
                    let close = substitution_end(&text, j + 2);
                    commands.push(text[j + 2..close.saturating_sub(1).max(j + 2)].to_owned());
                    j = close;
                } else if bytes[j] == b'`' {
                    let Some(close) = UNESCAPED_BACKTICK
                        .find(&text[j + 1..])
                        .ok()
                        .flatten()
                        .map(|m| m.start())
                    else {
                        break;
                    };
                    commands.push(text[j + 1..j + 1 + close].to_owned());
                    j += close + 2;
                } else {
                    j += char_len(&text, j);
                }
            }
            let parts: Vec<String> = std::iter::once("''".to_owned())
                .chain(
                    commands
                        .iter()
                        .map(|inner| format!("$({})", shell_syntax(inner))),
                )
                .collect();
            out.push_str(&parts.join(" "));
            i = end;
        } else {
            let len = char_len(&text, i);
            out.push_str(&text[i..i + len]);
            i += len;
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    pub op: String,
}

pub fn split_top(script: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let push = |parts: &mut Vec<Part>, current: &mut String, op: &str| {
        if !current.trim().is_empty() {
            parts.push(Part {
                text: current.trim().to_owned(),
                op: op.to_owned(),
            });
        } else if op != "\n"
            && let Some(last) = parts.last_mut()
        {
            last.op = op.to_owned();
        }
        current.clear();
    };
    let chars: Vec<(usize, char)> = script.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let (i, c) = chars[k];
        if let Some(open) = quote {
            current.push(c);
            if c == '\\' && open == '"' {
                if let Some((_, next)) = chars.get(k + 1) {
                    current.push(*next);
                }
                k += 1;
            } else if c == open {
                quote = None;
            }
            k += 1;
            continue;
        }
        if c == '\\' {
            current.push(c);
            if let Some((_, next)) = chars.get(k + 1) {
                current.push(*next);
            }
            k += 2;
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            current.push(c);
            k += 1;
            continue;
        }
        if c == '$' && chars.get(k + 1).map(|(_, n)| *n) == Some('{') {
            let end = script[i..].find('}').map(|at| i + at);
            let stop = end.map_or(script.len(), |end| end + 1);
            current.push_str(&script[i..stop]);
            k = chars.partition_point(|(at, _)| *at < stop);
            continue;
        }
        let last = current.chars().last().map_or(" ".to_owned(), String::from);
        if c == '(' || (c == '{' && test(&GROUP_OPEN, &last)) {
            depth += 1;
        }
        if (c == ')' || c == '}') && depth > 0 {
            depth -= 1;
        }
        if depth == 0
            && let Ok(Some(heredoc)) = HEREDOC_START.captures(&script[i..])
        {
            let opener = heredoc.get(0).map_or(0, |m| m.end());
            let tag = heredoc.get(2).map_or("", |m| m.as_str());
            let close = re(&format!(
                r"\n[ \t]*{}[ \t]*(?=\n|$)",
                fancy_regex::escape(tag)
            ))
            .find(&script[i + opener..])
            .ok()
            .flatten();
            let end = close.map_or(script.len(), |m| i + opener + m.end());
            current.push_str(&script[i..end]);
            k = chars.partition_point(|(at, _)| *at < end);
            continue;
        }
        let pair = &script[i..(i + 2).min(script.len())];
        if depth == 0 && (pair == "&&" || pair == "||") {
            push(&mut parts, &mut current, pair);
            k += 2;
            continue;
        }
        if depth == 0 && (c == ';' || c == '\n') {
            push(&mut parts, &mut current, &c.to_string());
            k += 1;
            continue;
        }
        current.push(c);
        k += 1;
    }
    push(&mut parts, &mut current, "");
    parts
}

pub fn split_pipe(pipeline: &str) -> Vec<String> {
    let chars: Vec<char> = pipeline.chars().collect();
    let mut stages = Vec::new();
    let mut current = String::new();
    let mut depth: i64 = 0;
    let mut quote: Option<char> = None;
    for (i, &c) in chars.iter().enumerate() {
        if let Some(open) = quote {
            current.push(c);
            if c == open {
                quote = None;
            }
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
        }
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth -= 1;
        }
        let next = chars.get(i + 1).copied();
        let previous = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
        if c == '|' && depth == 0 && next != Some('|') && previous != Some('|') {
            stages.push(current.trim().to_owned());
            current.clear();
            continue;
        }
        current.push(c);
    }
    stages.push(current.trim().to_owned());
    stages
}

pub fn words(text: &str) -> Vec<String> {
    WORDS
        .find_iter(text)
        .filter_map(Result::ok)
        .map(|m| m.as_str().to_owned())
        .collect()
}

pub fn unquoted_text(text: &str, keep: impl Fn(&str) -> bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut double = false;
    let mut depth = 0usize;
    let mut i = 0;
    while i < text.len() {
        let c = bytes[i];
        if c == b'\\' {
            let end = (i + 1 + char_len(text, (i + 1).min(text.len()))).min(text.len());
            out.push_str(&text[i..end]);
            i = end;
        } else if c == b'\'' && !double && depth == 0 {
            let end = text[i + 1..].find('\'').map(|at| i + 1 + at);
            let literal = &text[i + 1..end.unwrap_or(text.len())];
            if keep(literal) {
                out.push('\'');
                out.push_str(literal);
                out.push('\'');
            } else {
                out.push_str("''");
            }
            i = end.map_or(text.len(), |end| end + 1);
        } else {
            if c == b'"' && depth == 0 {
                double = !double;
            }
            if c == b'$' && bytes.get(i + 1) == Some(&b'(') {
                depth += 1;
            }
            if c == b')' && depth > 0 {
                depth -= 1;
            }
            let len = char_len(text, i);
            out.push_str(&text[i..i + len]);
            i += len;
        }
    }
    out
}

pub fn live_parts(script: &str) -> Vec<Part> {
    let parts = split_top(script);
    let mut live = Vec::new();
    let mut dead: Option<String> = None;
    for (i, part) in parts.iter().enumerate() {
        if let Some(op) = &dead
            && i > 0
            && parts[i - 1].op == *op
        {
            continue;
        }
        dead = None;
        if (test(&FALSE, &part.text) && part.op == "&&")
            || (test(&TRUE, &part.text) && part.op == "||")
        {
            dead = Some(part.op.clone());
        } else {
            live.push(part.clone());
        }
    }
    live
}

pub fn without_assignments(stage: &str) -> String {
    LEADING_ASSIGNMENTS.replace(stage, "").into_owned()
}

pub fn unquote(word: &str) -> String {
    QUOTED_WORD.replace(word, "${2}").into_owned()
}

pub fn xargs_program(head: &str) -> String {
    let list: Vec<String> = words(head).into_iter().skip(1).collect();
    let mut i = 0;
    while i < list.len() && list[i].starts_with('-') {
        if test(&XARGS_ARG, &list[i]) {
            i += 1;
        }
        i += 1;
    }
    list.get(i..).map(|rest| rest.join(" ")).unwrap_or_default()
}

pub fn env_program(head: &str) -> String {
    let list: Vec<String> = words(head).into_iter().skip(1).collect();
    let mut i = 0;
    while i < list.len() && (list[i].starts_with('-') || test(&ASSIGNMENT, &list[i])) {
        if test(&ENV_ARG, &list[i]) {
            i += 1;
        }
        i += 1;
    }
    list.get(i..).map(|rest| rest.join(" ")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_resolves_quotes_escapes_and_heredocs() {
        assert_eq!(
            decode_shell(r#"echo 'a b' "c\"d" e\ f"#),
            r#"echo a b c"d e f"#
        );
        assert_eq!(decode_shell(r"printf $'\x41\101\u0042'"), "printf AAB");
        assert_eq!(decode_shell("cat <<'EOF'\n$X\nEOF"), "cat <<\n$X");
        assert_eq!(decode_shell("echo `id`"), "echo \0id\0");
    }

    #[test]
    fn syntax_empties_strings_and_keeps_substitutions() {
        assert_eq!(shell_syntax(r#"echo "a > b" > out"#), "echo '' > out");
        assert_eq!(shell_syntax(r#"echo "$(cat f)""#), "echo '' $(cat f)");
        assert_eq!(shell_syntax("echo hi > '/dev/null'"), "echo hi > /dev/null");
    }

    #[test]
    fn top_level_split_keeps_quotes_groups_and_heredocs() {
        let parts = split_top("a && b 'x;y' ; { c; d; } || e\ncat <<EOF\nf;g\nEOF");
        let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(
            texts,
            ["a", "b 'x;y'", "{ c; d; }", "e", "cat <<EOF\nf;g\nEOF"]
        );
        assert_eq!(parts[0].op, "&&");
        let live: Vec<String> = live_parts("false && rm x; true || rm y; ls")
            .into_iter()
            .map(|part| part.text)
            .collect();
        assert_eq!(live, ["ls"]);
    }

    #[test]
    fn pipes_words_and_programs() {
        assert_eq!(
            split_pipe("cat f | grep 'a|b' || x"),
            ["cat f", "grep 'a|b' || x"]
        );
        assert_eq!(
            words(r#"a "b c" 'd e' $(f g)"#),
            ["a", "\"b c\"", "'d e'", "$(f g)"]
        );
        assert_eq!(xargs_program("xargs -I {} -n1 curl {}"), "curl {}");
        assert_eq!(env_program("env -u X A=1 node run.js"), "node run.js");
        assert_eq!(without_assignments("A=1 B=\"x y\" node r.js"), "node r.js");
        assert_eq!(
            unquoted_text("echo 'x' \"y\" 'keep'", |l| l == "keep"),
            "echo '' \"y\" 'keep'"
        );
    }
}
