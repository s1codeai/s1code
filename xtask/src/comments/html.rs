use oxc_span::SourceType;

use super::{Hit, Lang, css, script};

const RAW_TEXT: [&str; 4] = ["script", "style", "textarea", "title"];

pub fn scan(source: &str) -> Vec<Hit> {
    let bytes = source.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"<!--") {
            hits.push(Hit::comment(i, Lang::Html));
            i = find(bytes, i + 2, b"-->").map_or(bytes.len(), |n| n + 3);
        } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") || rest.starts_with(b"</") {
            i = find(bytes, i, b">").map_or(bytes.len(), |n| n + 1);
        } else if rest.len() > 1 && rest[0] == b'<' && rest[1].is_ascii_alphabetic() {
            i = element(source, i + 1, &mut hits);
        } else {
            i += 1;
        }
    }
    hits
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|n| from + n)
}

fn element(source: &str, start: usize, hits: &mut Vec<Hit>) -> usize {
    let bytes = source.as_bytes();
    let name_len = bytes[start..]
        .iter()
        .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'/' | b'>'))
        .count();
    let name = source[start..start + name_len].to_ascii_lowercase();
    let mut i = start + name_len;
    let mut kind = None;
    let mut self_closing = false;
    while i < bytes.len() {
        match bytes[i] {
            b'>' => {
                i += 1;
                break;
            }
            b'/' if bytes.get(i + 1) == Some(&b'>') => {
                self_closing = true;
                i += 2;
                break;
            }
            b if b.is_ascii_whitespace() || b == b'/' => i += 1,
            _ => {
                let (attribute, value, next) = attribute(source, i);
                if attribute == "type" {
                    kind = value;
                }
                i = next;
            }
        }
    }
    if self_closing || !RAW_TEXT.contains(&name.as_str()) {
        return i;
    }
    let content_end = closing_tag(bytes, i, &name).unwrap_or(bytes.len());
    let content = &source[i..content_end];
    let nested = match name.as_str() {
        "script" => script_type(kind.as_deref()).map(|kind| script::scan(content, kind)),
        "style" => Some(Hit::comments(css::scan(content), Lang::Css)),
        _ => None,
    };
    for hit in nested.into_iter().flatten() {
        hits.push(Hit {
            offset: hit.offset + i,
            ..hit
        });
    }
    content_end
}

fn attribute(source: &str, start: usize) -> (String, Option<String>, usize) {
    let bytes = source.as_bytes();
    let name_len = bytes[start..]
        .iter()
        .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'>' | b'/'))
        .count()
        .max(1);
    let name = source[start..start + name_len].to_ascii_lowercase();
    let mut i = start + name_len;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    if bytes.get(i) != Some(&b'=') {
        return (name, None, start + name_len);
    }
    i += 1;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    let (value_start, value_end, next) = match bytes.get(i) {
        Some(&quote @ (b'"' | b'\'')) => {
            let end = find(bytes, i + 1, &[quote]).unwrap_or(bytes.len());
            (i + 1, end, (end + 1).min(bytes.len()))
        }
        _ => {
            let len = bytes[i..]
                .iter()
                .take_while(|b| !b.is_ascii_whitespace() && **b != b'>')
                .count();
            (i, i + len, i + len)
        }
    };
    let value = source[value_start..value_end].trim().to_ascii_lowercase();
    (name, Some(value), next)
}

fn closing_tag(bytes: &[u8], from: usize, name: &str) -> Option<usize> {
    let mut i = from;
    while let Some(at) = find(bytes, i, b"</") {
        let after = at + 2 + name.len();
        let matches_name = bytes
            .get(at + 2..after)
            .is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes()));
        let terminated = bytes
            .get(after)
            .is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'));
        if matches_name && terminated {
            return Some(at);
        }
        i = at + 2;
    }
    None
}

fn script_type(kind: Option<&str>) -> Option<SourceType> {
    match kind.unwrap_or("") {
        "module" => Some(SourceType::mjs()),
        ""
        | "text/javascript"
        | "application/javascript"
        | "text/ecmascript"
        | "application/ecmascript" => Some(SourceType::unambiguous()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::scan;
    use crate::comments::{Lang, Problem};

    fn found(source: &str) -> Vec<(usize, &'static str)> {
        scan(source)
            .into_iter()
            .map(|hit| {
                assert_eq!(hit.problem, Problem::Comment);
                let lang = match hit.lang {
                    Lang::Html => "html",
                    Lang::Css => "css",
                    Lang::Script(_) => "script",
                    _ => "other",
                };
                (hit.offset, lang)
            })
            .collect()
    }

    #[test]
    fn finds_comments_in_markup_scripts_and_styles() {
        let source = concat!(
            "<!-- top -->\n",
            "<style>a { b: c; } /* s */</style>\n",
            "<script>let a = 1; // j\n</script>\n",
            "<script type=\"module\">/* m */ export {};</script>\n",
        );
        assert_eq!(
            found(source),
            [(0, "html"), (32, "css"), (67, "script"), (104, "script")]
        );
    }

    #[test]
    fn ignores_markers_in_attributes_text_and_literals() {
        let source = concat!(
            "<!doctype html>\n",
            "<a href=\"//x\" title='<!-- not -->' data-x=a//b>// text /* text */</a>\n",
            "<style>a::after { content: \"/* not */\"; }</style>\n",
            "<script>const s = \"// not </div>\"; const t = `<!-- ${'/*'} -->`;</script>\n",
            "<script type=\"application/json\">{\"a\": \"// not\"}</script>\n",
            "<textarea><!-- not --></textarea>\n",
            "<p>a -- b</p>\n",
        );
        assert!(found(source).is_empty());
    }
}
