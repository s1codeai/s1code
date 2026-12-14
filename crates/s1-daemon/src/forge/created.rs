use s1_protocol::pull_request::PullRequestIdentity;
use s1_protocol::shell::{effective_words, program, shell_script};

use super::pull_requests::parse_identity;

const COMMAND_STARTS: &[u8] = b";&|\n(){}`";
const KEYWORDS: [&str; 3] = ["do", "then", "else"];
const NUMBER_BEFORE: &[u8] = b"#/=(\"'";
const NUMBER_AFTER: &[u8] = b");&|/\"'";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Carried {
    Escape,
    Text,
    Heredoc,
}

struct Piece {
    start: usize,
    end: usize,
    kind: Carried,
    opener: usize,
}

pub fn created_pull_requests(command: &str, output: &str) -> Vec<PullRequestIdentity> {
    let script = script_of(command);
    let script = script.as_str();
    let code = shell_code(script);
    let creates = create_count(&code);
    if creates == 0 {
        return Vec::new();
    }
    let lists = split_at_separators(&code)
        .into_iter()
        .filter(|part| create_count(part) == 0)
        .any(lists_pull_requests);
    if lists {
        return Vec::new();
    }
    let other_script = shell_segments(script)
        .into_iter()
        .filter(|segment| create_count(&shell_code(segment)) == 0)
        .collect::<Vec<_>>()
        .join("\n");
    let mut created: Vec<PullRequestIdentity> = Vec::new();
    for line in output.lines() {
        let url = line.trim_matches([' ', '\t']);
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || url.contains(char::is_whitespace)
        {
            continue;
        }
        let Some(identity) = parse_identity(url) else {
            continue;
        };
        if names(&other_script, identity.key.number.get()) {
            continue;
        }
        if !created
            .iter()
            .any(|existing| existing.key.matches(&identity.key))
        {
            created.push(identity);
        }
    }
    if created.len() > creates {
        Vec::new()
    } else {
        created
    }
}

fn script_of(command: &str) -> String {
    effective_words(command)
        .as_deref()
        .and_then(shell_script)
        .unwrap_or(command)
        .to_owned()
}

fn create_count(code: &str) -> usize {
    commands(code)
        .filter(|words| {
            program(words) == Some("gh")
                && words.get(1).is_some_and(|word| word == "pr")
                && words
                    .get(2)
                    .is_some_and(|word| matches!(word.as_str(), "create" | "new"))
        })
        .count()
}

fn lists_pull_requests(code: &str) -> bool {
    commands(code).any(|words| {
        words.iter().enumerate().any(|(at, word)| {
            let rest = &words[at + 1..];
            program(std::slice::from_ref(word)) == Some("gh")
                && match rest.first().map(String::as_str) {
                    Some("pr") => rest
                        .get(1)
                        .is_some_and(|word| matches!(word.as_str(), "list" | "status")),
                    Some("search") => rest.get(1).is_some_and(|word| word == "prs"),
                    Some("api") => true,
                    _ => false,
                }
        })
    })
}

fn commands(code: &str) -> impl Iterator<Item = Vec<String>> {
    let code = code.replace("\\\n", " ");
    code.split(|c: char| c.is_ascii() && COMMAND_STARTS.contains(&(c as u8)))
        .filter_map(|piece| {
            let mut piece = piece.trim().trim_end_matches('\\');
            while let Some(rest) = KEYWORDS.iter().find_map(|keyword| {
                piece
                    .strip_prefix(keyword)
                    .filter(|rest| rest.starts_with(char::is_whitespace))
            }) {
                piece = rest.trim_start();
            }
            effective_words(piece)
        })
        .collect::<Vec<_>>()
        .into_iter()
}

fn names(script: &str, number: u32) -> bool {
    let number = number.to_string();
    let bytes = script.as_bytes();
    script.match_indices(&number).any(|(at, _)| {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(at + number.len()).copied();
        before.is_none_or(|byte| byte.is_ascii_whitespace() || NUMBER_BEFORE.contains(&byte))
            && after.is_none_or(|byte| byte.is_ascii_whitespace() || NUMBER_AFTER.contains(&byte))
    })
}

fn separators(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let width = match &bytes[index..] {
            [b'&', b'&', ..] | [b'|', b'|', ..] => 2,
            [b';' | b'|' | b'\n', ..] => 1,
            _ => 0,
        };
        if width == 0 {
            index += 1;
        } else {
            found.push((index, width));
            index += width;
        }
    }
    found
}

fn split_at_separators(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (at, width) in separators(text) {
        parts.push(&text[start..at]);
        start = at + width;
    }
    parts.push(&text[start..]);
    parts
}

fn char_end(script: &str, at: usize) -> usize {
    script
        .get(at..)
        .and_then(|rest| rest.chars().next())
        .map_or(at + 1, |c| at + c.len_utf8())
}

fn heredoc_opener(script: &str, at: usize) -> Option<(usize, String)> {
    let bytes = script.as_bytes();
    let mut index = at + 2;
    if !bytes.get(at..)?.starts_with(b"<<") {
        return None;
    }
    if bytes.get(index) == Some(&b'-') {
        index += 1;
    }
    while matches!(bytes.get(index), Some(b' ' | b'\t')) {
        index += 1;
    }
    let quote = bytes
        .get(index)
        .copied()
        .filter(|byte| matches!(byte, b'\'' | b'"'));
    if quote.is_some() {
        index += 1;
    }
    let tag_start = index;
    while bytes
        .get(index)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        index += 1;
    }
    if index == tag_start {
        return None;
    }
    let tag = script[tag_start..index].to_owned();
    if let Some(quote) = quote {
        if bytes.get(index) != Some(&quote) {
            return None;
        }
        index += 1;
    }
    Some((index, tag))
}

fn heredoc_body_end(script: &str, mut line_start: usize, tag: &str) -> usize {
    loop {
        let line_end = script[line_start + 1..]
            .find('\n')
            .map(|offset| line_start + 1 + offset);
        let end = line_end.unwrap_or(script.len());
        if script[line_start + 1..end].trim() == tag {
            return end;
        }
        match line_end {
            Some(next) => line_start = next,
            None => return script.len(),
        }
    }
}

fn heredoc_end(script: &str, at: usize) -> Option<usize> {
    let (end, tag) = heredoc_opener(script, at)?;
    let line_start = script[end..].find('\n').map(|offset| end + offset)?;
    Some(heredoc_body_end(script, line_start, &tag))
}

fn double_quote_end(script: &str, at: usize) -> usize {
    let bytes = script.as_bytes();
    let mut index = at + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => return index + 1,
            b'\\' => index += 2,
            b'$' if bytes.get(index + 1) == Some(&b'(') => {
                let mut opener = index + 2;
                while opener < bytes.len() && !b"\"()".contains(&bytes[opener]) {
                    if bytes[opener..].starts_with(b"<<") {
                        break;
                    }
                    opener += 1;
                }
                index = heredoc_end(script, opener).unwrap_or(index + 2);
            }
            _ => index += 1,
        }
    }
    script.len()
}

fn carried_text(script: &str) -> Vec<Piece> {
    let bytes = script.as_bytes();
    let len = bytes.len();
    let mut pieces = Vec::new();
    let mut pending: Vec<(usize, String)> = Vec::new();
    let mut word_start = true;
    let mut index = 0;
    while index < len {
        let byte = bytes[index];
        let carry = move |end: usize, kind: Carried| Piece {
            start: index,
            end: end.min(len),
            kind,
            opener: index,
        };
        let piece = if byte == b'\n' && !pending.is_empty() {
            for (opener, tag) in pending.drain(..) {
                if index >= len {
                    break;
                }
                let end = heredoc_body_end(script, index, &tag);
                pieces.push(Piece {
                    start: index,
                    end,
                    kind: Carried::Heredoc,
                    opener,
                });
                index = end;
            }
            None
        } else if byte == b'\\' {
            Some(carry(char_end(script, index + 1), Carried::Escape))
        } else if bytes[index..].starts_with(b"$'") {
            let mut end = index + 2;
            while end < len && bytes[end] != b'\'' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            Some(carry(end + 1, Carried::Text))
        } else if byte == b'\'' {
            let close = script[index + 1..]
                .find('\'')
                .map_or(len, |offset| index + 1 + offset + 1);
            Some(carry(close, Carried::Text))
        } else if byte == b'"' {
            Some(carry(double_quote_end(script, index), Carried::Text))
        } else if byte == b'#' && word_start {
            let line_end = script[index..]
                .find('\n')
                .map_or(len, |offset| index + offset);
            Some(carry(line_end, Carried::Text))
        } else if bytes[index..].starts_with(b"<<<") {
            index += 3;
            word_start = false;
            None
        } else if let Some((end, tag)) = (byte == b'<')
            .then(|| heredoc_opener(script, index))
            .flatten()
        {
            pending.push((index, tag));
            index = end;
            word_start = false;
            None
        } else {
            word_start = byte.is_ascii_whitespace() || b";&|(".contains(&byte);
            index += 1;
            None
        };
        if let Some(piece) = piece {
            index = piece.end.max(index + 1);
            word_start = false;
            pieces.push(piece);
        }
    }
    pieces
}

fn replace_carried(script: &str, pieces: &[Piece], replace: impl Fn(&Piece) -> String) -> String {
    let mut result = String::new();
    let mut index = 0;
    for piece in pieces {
        result.push_str(&script[index..piece.start]);
        result.push_str(&replace(piece));
        index = piece.end;
    }
    result.push_str(&script[index..]);
    result
}

fn shell_code(script: &str) -> String {
    replace_carried(script, &carried_text(script), |piece| match piece.kind {
        Carried::Escape => script[piece.start..piece.end].to_owned(),
        Carried::Text => "''".to_owned(),
        Carried::Heredoc => String::new(),
    })
}

fn shell_segments(script: &str) -> Vec<String> {
    let pieces = carried_text(script);
    let masked = replace_carried(script, &pieces, |piece| "_".repeat(piece.end - piece.start));
    let heredocs: Vec<&Piece> = pieces
        .iter()
        .filter(|piece| piece.kind == Carried::Heredoc)
        .collect();
    let mut body = 0;
    let mut owner = 0;
    let mut slice = |from: usize, to: usize| {
        let mut text = String::new();
        let mut at = from;
        while let Some(heredoc) = heredocs.get(body).filter(|heredoc| heredoc.start < to) {
            text.push_str(&script[at..heredoc.start]);
            at = heredoc.end;
            body += 1;
        }
        text.push_str(&script[at.min(to)..to]);
        while let Some(heredoc) = heredocs.get(owner).filter(|heredoc| heredoc.opener < to) {
            text.push_str(&script[heredoc.start..heredoc.end]);
            owner += 1;
        }
        text
    };
    let mut segments = Vec::new();
    let mut start = 0;
    for (at, width) in separators(&masked) {
        segments.push(slice(start, at));
        start = at + width;
    }
    segments.push(slice(start, script.len()));
    segments
}

#[cfg(test)]
mod tests;
