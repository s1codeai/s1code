use std::collections::HashMap;
use std::path::Path;

use super::{Package, Text, resolve, with_xml};

const CONTAINER: &str = "META-INF/container.xml";

pub(super) fn book(path: &Path, text: &mut Text) -> Option<()> {
    let mut package = Package::open(path)?;
    let container = package.part(CONTAINER)?;
    let index = with_xml(&container, |root| {
        root.descendants()
            .find_map(|node| node.attribute("full-path").map(str::to_owned))
    })??;
    let folder = index.rsplit_once('/').map_or("", |(folder, _)| folder);
    let source = package.part(&index)?;
    let chapters: Vec<String> = with_xml(&source, |root| {
        let named = |name: &'static str| {
            root.descendants()
                .filter(move |node| node.tag_name().name() == name)
        };
        let files: HashMap<&str, &str> = named("item")
            .filter_map(|item| Some((item.attribute("id")?, item.attribute("href")?)))
            .collect();
        named("itemref")
            .filter_map(|item| files.get(item.attribute("idref")?))
            .map(|href| {
                let href = percent_encoding::percent_decode_str(href).decode_utf8_lossy();
                resolve(folder, &href)
            })
            .collect()
    })?;
    for chapter in chapters {
        if let Some(source) = package.part(&chapter) {
            page(&source, text);
            text.line();
            text.line();
        }
    }
    Some(())
}

fn page(source: &str, text: &mut Text) {
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        words(&rest[..start], text);
        rest = &rest[start..];
        if rest.starts_with("<!--") {
            rest = after(rest, "-->");
            continue;
        }
        let Some(end) = rest.find('>') else {
            return;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        match name.as_str() {
            "head" | "script" | "style" | "svg" if !tag.starts_with('/') && !tag.ends_with('/') => {
                rest = after(rest, &format!("</{name}>"));
            }
            "td" | "th" if tag.starts_with('/') => text.push("\t"),
            "p" | "div" | "br" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            | "blockquote" | "pre" | "section" | "table" | "ul" | "ol" => text.line(),
            _inline => {}
        }
    }
    words(rest, text);
}

fn after<'a>(source: &'a str, marker: &str) -> &'a str {
    source
        .find(marker)
        .map_or("", |at| &source[at + marker.len()..])
}

fn words(source: &str, text: &mut Text) {
    if source.trim().is_empty() {
        if !source.is_empty() && !text.out.ends_with(char::is_whitespace) && !text.out.is_empty() {
            text.push(" ");
        }
        return;
    }
    let mut spaced = text.out.ends_with(char::is_whitespace) || text.out.is_empty();
    let mut plain = String::new();
    for ch in unescape(source).chars() {
        let space = ch.is_whitespace();
        if !(space && spaced) {
            plain.push(if space { ' ' } else { ch });
        }
        spaced = space;
    }
    text.push(&plain);
}

fn unescape(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| Some((character(&rest[1..end])?, end)));
        match entity {
            Some((ch, end)) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn character(entity: &str) -> Option<char> {
    Some(match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "copy" => '©',
        _numeric => {
            let digits = entity.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => digits.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    })
}
