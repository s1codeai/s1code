use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base64::Engine as _;
use regex::Regex;
use s1_protocol::ids::ThreadId;

use crate::mcp::error::FailureCode;

pub const MIN_HEIGHT: u32 = 80;
pub const MAX_HEIGHT: u32 = 2_000;
pub const MAX_TITLE_LENGTH: usize = 200;
pub const MAX_HTML_LENGTH: usize = 512_000;
pub const EXTENSION: &str = "html";

const MIB: u64 = 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 10 * MIB;
const MAX_PAGE_BYTES: u64 = 25 * MIB;
const PAGE_CHUNK_BYTES: u64 = 2 * MIB;
const MAX_REFERENCE_CHARS: usize = 2_048 + 6;
const RAW_TEXT: [&str; 9] = [
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript",
];
const PLAIN_TEXT_ATTRIBUTES: [&str; 5] = [
    "title",
    "alt",
    "placeholder",
    "aria-label",
    "aria-description",
];
const IMAGE_MIME_TYPES: [(&str, &str); 10] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("tiff", "image/tiff"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    File(String),
    FileTooLarge(String, u64),
    ImagesNotFound(Vec<String>),
    LocalImagesDenied(Vec<String>),
    ImageTooLarge(String, u64),
    PageTooLarge(u64),
    ViewportHeight(String),
    Store,
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / MIB as f64)
}

impl RenderError {
    pub fn code(&self) -> FailureCode {
        match self {
            Self::LocalImagesDenied(_) => FailureCode::CapabilityDenied,
            Self::Store => FailureCode::OrchestrationError,
            Self::File(_)
            | Self::FileTooLarge(..)
            | Self::ImagesNotFound(_)
            | Self::ImageTooLarge(..)
            | Self::PageTooLarge(_)
            | Self::ViewportHeight(_) => FailureCode::InvalidRequest,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::File(path) => format!(
                "{path} is not a readable HTML document. Pass an absolute path to a regular .html file that starts with <!doctype html> or <html>, or pass html instead."
            ),
            Self::FileTooLarge(path, size) => format!(
                "{path} is {}; a page must be at most {}.",
                mib(*size),
                mib(MAX_PAGE_BYTES)
            ),
            Self::ImagesNotFound(paths) => format!(
                "These local images could not be read: {}. Use absolute paths to existing image files, or remove them.",
                paths.join(", ")
            ),
            Self::LocalImagesDenied(paths) => format!(
                "Embed these images as data: URIs instead of local paths: {}. Only full-access threads may pass a local image path.",
                paths.join(", ")
            ),
            Self::ImageTooLarge(path, size) => format!(
                "{path} is {}; each local image must be at most {}.",
                mib(*size),
                mib(MAX_IMAGE_BYTES)
            ),
            Self::PageTooLarge(size) => format!(
                "With its images inlined the page is {}; the limit is {}. Use smaller images.",
                mib(*size),
                mib(MAX_PAGE_BYTES)
            ),
            Self::ViewportHeight(found) => format!(
                "The page uses a viewport height unit ({found}). The frame grows to fit the page, so a size that follows the viewport makes it grow again and again. Let content set the height, or use fixed pixel heights."
            ),
            Self::Store => "The HTML render could not be saved.".to_owned(),
        }
    }
}

pub fn clamp_height(height: i64) -> u32 {
    height.clamp(i64::from(MIN_HEIGHT), i64::from(MAX_HEIGHT)) as u32
}

pub fn title(title: &str) -> String {
    let mut units = 0;
    let cut: String = title
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_TITLE_LENGTH
        })
        .collect();
    if cut.is_empty() {
        "HTML".to_owned()
    } else {
        cut
    }
}

fn is_network_path(path: &str) -> bool {
    let mut chars = path.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

pub fn read_page_file(path: &str, internal: &[PathBuf]) -> Result<String, RenderError> {
    let unreadable = || RenderError::File(path.to_owned());
    if !Path::new(path).is_absolute() || is_network_path(path) {
        return Err(unreadable());
    }
    let real = s1_protocol::platform::canonicalize(path).map_err(|_| unreadable())?;
    let html_extension = real
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "html" | "htm"));
    let inside = internal.iter().any(|dir| {
        s1_protocol::platform::canonicalize(dir).is_ok_and(|dir| real.starts_with(dir))
            || real.starts_with(dir)
    });
    if !html_extension || inside {
        return Err(unreadable());
    }
    let listed = std::fs::symlink_metadata(&real).map_err(|_| unreadable())?;
    if !listed.is_file() || links(&listed) != 1 {
        return Err(unreadable());
    }
    let mut file = std::fs::File::open(&real).map_err(|_| unreadable())?;
    let opened = file.metadata().map_err(|_| unreadable())?;
    if !same_file(&listed, &opened) {
        return Err(unreadable());
    }
    if opened.len() > MAX_PAGE_BYTES {
        return Err(RenderError::FileTooLarge(path.to_owned(), opened.len()));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(opened.len())
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    let html = String::from_utf8_lossy(&bytes).into_owned();
    if DOCUMENT_START.is_match(&html) {
        Ok(html)
    } else {
        Err(unreadable())
    }
}

#[cfg(unix)]
fn links(metadata: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(metadata)
}

#[cfg(not(unix))]
fn links(_metadata: &std::fs::Metadata) -> u64 {
    1
}

#[cfg(unix)]
fn same_file(listed: &std::fs::Metadata, opened: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    opened.is_file() && listed.dev() == opened.dev() && listed.ino() == opened.ino()
}

#[cfg(not(unix))]
fn same_file(_listed: &std::fs::Metadata, opened: &std::fs::Metadata) -> bool {
    opened.is_file()
}

static DOCUMENT_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*<(?:!doctype\s+html|html)[\s>]").expect("document start pattern")
});

static VIEWPORT_LENGTH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[+-]?(?:\d+(?:\.\d+)?|\.\d+)(?:e[+-]?\d+)?[sld]?v(?:h|b|max)")
        .expect("viewport length pattern")
});

const CSS_BLOCKED: [char; 4] = ['.', '+', '\\', '-'];
const TEXT_BLOCKED: [char; 5] = ['.', '+', '/', '\\', '-'];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn length_at(text: &str, at: usize, blocked: &[char]) -> Option<String> {
    let before = text[..at].chars().next_back();
    if before.is_some_and(|c| is_word(c) || blocked.contains(&c)) {
        return None;
    }
    let found = VIEWPORT_LENGTH.find(&text[at..])?;
    let after = text[at + found.end()..].chars().next();
    if after.is_some_and(|c| is_word(c) || c == '-') {
        return None;
    }
    Some(found.as_str().to_owned())
}

fn find_length(text: &str) -> Option<String> {
    text.char_indices()
        .find_map(|(at, _)| length_at(text, at, &TEXT_BLOCKED))
}

fn find_in_css(css: &str) -> Option<String> {
    let mut at = 0;
    while let Some(c) = css[at..].chars().next() {
        let rest = &css[at..];
        let skipped = if c == '\\' {
            let escaped = at + 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            Some(
                escaped
                    + css[escaped..]
                        .find(|c: char| !is_word(c) && c != '-')
                        .unwrap_or(css.len() - escaped),
            )
        } else if starts_with_ignore_case(rest, "url(")
            && !rest[4..].trim_start().starts_with(['"', '\''])
        {
            Some(at + rest.find(')').map_or(rest.len(), |close| close + 1))
        } else if let Some(comment) = rest.strip_prefix("/*") {
            Some(at + 2 + comment.find("*/").map_or(comment.len(), |close| close + 2))
        } else if c == '"' || c == '\'' {
            Some(at + css_string_end(rest))
        } else {
            None
        };
        if let Some(end) = skipped {
            at = end;
            continue;
        }
        if let Some(found) = length_at(css, at, &CSS_BLOCKED) {
            return Some(found);
        }
        at += c.len_utf8();
    }
    None
}

fn css_string_end(rest: &str) -> usize {
    let quote = rest.as_bytes()[0];
    let bytes = rest.as_bytes();
    let mut index = 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if rest[index + 1..].starts_with("\r\n") => index += 3,
            b'\\' => index += 1 + rest[index + 1..].chars().next().map_or(0, char::len_utf8),
            b'\r' | b'\n' | 0x0c => return index,
            c if c == quote => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

static TAG_STYLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\sstyle\s*=\s*(?:"([^"]*)(?:"|$)|'([^']*)(?:'|$)|([^\s>]+))|=\s*(?:"[^"]*(?:"|$)|'[^']*(?:'|$)|[^\s>]*)"#)
        .expect("style attribute pattern")
});

static SCRIPT_STYLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<!--[\s\S]*?(?:-->|$)|<style(?:[\s/][^>]*)?(?:>|$)([\s\S]*?)(?:</style\s*>|$)|\sstyle\s*=\s*(?:"([^"]*)(?:"|$)|'([^']*)(?:'|$)|([^\s>]+))"#)
        .expect("script style pattern")
});

static SCRIPT_CLOSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</script\s*>").expect("script close pattern"));

static STYLE_CLOSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</style\s*>").expect("style close pattern"));

fn find_in_style_attributes(tag: &str) -> Option<String> {
    TAG_STYLE.captures_iter(tag).find_map(|captures| {
        (1..=3)
            .filter_map(|group| captures.get(group))
            .find_map(|css| find_in_css(&decode_attribute(css.as_str())))
    })
}

fn find_in_script(script: &str) -> Option<String> {
    SCRIPT_STYLE.captures_iter(script).find_map(|captures| {
        (1..=4)
            .filter_map(|group| captures.get(group))
            .find_map(|css| find_length(css.as_str()))
    })
}

fn tag_body_end(html: &str, from: usize) -> usize {
    let bytes = html.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'>' => return at,
            b'=' => {
                at += 1;
                while at < bytes.len() && matches!(bytes[at], b'\t' | b'\n' | 0x0c | b'\r' | b' ') {
                    at += 1;
                }
                at = match bytes.get(at) {
                    Some(quote @ (b'"' | b'\'')) => html[at + 1..]
                        .find(*quote as char)
                        .map_or(bytes.len(), |close| at + 1 + close + 1),
                    Some(_) => html[at..]
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .map_or(bytes.len(), |end| at + end),
                    None => bytes.len(),
                };
            }
            _ => at += 1,
        }
    }
    bytes.len()
}

fn raw_body(html: &str, from: usize, close: &Regex) -> (usize, usize) {
    close
        .find_at(html, from)
        .map_or((html.len(), html.len()), |found| {
            (found.start(), found.end())
        })
}

pub fn reject_viewport_height(html: &str) -> Result<(), RenderError> {
    let mut at = 0;
    while let Some(offset) = html[at..].find('<') {
        let start = at + offset;
        let rest = &html[start..];
        let raw = ["script", "style"].into_iter().find(|name| {
            starts_with_ignore_case(&rest[1..], name) && name_ends(html, start + 1 + name.len())
        });
        let (found, next) = if rest.starts_with("<!--") {
            (None, comment_end(html, start))
        } else if let Some(name) = raw {
            let tag_end = tag_body_end(html, start + 1 + name.len());
            let open_end = (tag_end + 1).min(html.len());
            let close = if name == "script" {
                &*SCRIPT_CLOSE
            } else {
                &*STYLE_CLOSE
            };
            let (content_end, end) = raw_body(html, open_end, close);
            let content = &html[open_end..content_end];
            let found = if name == "script" {
                find_in_style_attributes(&html[start..tag_end]).or_else(|| find_in_script(content))
            } else {
                find_in_css(content)
            };
            (found, end)
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            let end = tag_body_end(html, start + 2);
            (find_in_style_attributes(&html[start..end]), end)
        } else {
            (None, start + 1)
        };
        if let Some(found) = found {
            return Err(RenderError::ViewportHeight(found));
        }
        at = next.max(start + 1);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Comment,
    Raw { name: &'static str, open_end: usize },
    Plaintext,
    Tag,
}

#[derive(Clone, Copy, Debug)]
struct Context {
    start: usize,
    end: usize,
    kind: Kind,
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn name_ends(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_whitespace() || c == '/' || c == '>')
}

fn tag_end(html: &str, from: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'>' => return Some(at + 1),
            b'<' => return None,
            quote @ (b'"' | b'\'') => {
                at = html[at + 1..]
                    .find(quote as char)
                    .map_or(bytes.len(), |close| at + 1 + close + 1);
            }
            _ => at += 1,
        }
    }
    Some(bytes.len())
}

fn comment_end(html: &str, start: usize) -> usize {
    let body = start + 4;
    for short in ["->", ">"] {
        if html[body..].starts_with(short) {
            return body + short.len();
        }
    }
    let rest = &html[body..];
    let close = [
        rest.find("-->").map(|at| at + 3),
        rest.find("--!>").map(|at| at + 4),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|end| *end);
    close.map_or(html.len(), |end| body + end)
}

fn raw_close(html: &str, name: &str, from: usize) -> usize {
    let mut at = from;
    while let Some(offset) = html[at..].find("</") {
        let after = at + offset + 2;
        if starts_with_ignore_case(&html[after..], name)
            && name_ends(html, after + name.len())
            && let Some(end) = tag_end(html, after + name.len())
        {
            return end;
        }
        at = after;
    }
    html.len()
}

fn context_at(html: &str, start: usize) -> Option<Context> {
    let rest = &html[start..];
    if rest.starts_with("<!--") {
        let end = comment_end(html, start);
        return Some(Context {
            start,
            end,
            kind: Kind::Comment,
        });
    }
    for name in RAW_TEXT {
        let after = start + 1 + name.len();
        if starts_with_ignore_case(&rest[1..], name)
            && name_ends(html, after)
            && let Some(open_end) = tag_end(html, after)
        {
            let end = raw_close(html, name, open_end);
            return Some(Context {
                start,
                end,
                kind: Kind::Raw { name, open_end },
            });
        }
    }
    if starts_with_ignore_case(&rest[1..], "plaintext") && name_ends(html, start + 10) {
        return Some(Context {
            start,
            end: html.len(),
            kind: Kind::Plaintext,
        });
    }
    let opener = rest[1..].chars().next()?;
    if !(opener.is_ascii_alphabetic() || opener == '!' || opener == '/') {
        return None;
    }
    tag_end(html, start + 2).map(|end| Context {
        start,
        end,
        kind: Kind::Tag,
    })
}

fn contexts(html: &str) -> Vec<Context> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = html[at..].find('<') {
        let start = at + offset;
        match context_at(html, start) {
            Some(context) => {
                at = context.end.max(start + 1);
                found.push(context);
            }
            None => at = start + 1,
        }
    }
    found
}

static TAG_ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([^\s"'<>/=]+)(?:\s*=\s*("[^"]*(?:"|$)|'[^']*(?:'|$)|[^\s>]*))?"#)
        .expect("tag attribute pattern")
});

fn blank(bytes: &mut [u8], range: std::ops::Range<usize>) {
    for byte in &mut bytes[range] {
        if *byte != b'\r' && *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn blank_plain_text_attributes(bytes: &mut [u8], tag: &str, offset: usize) {
    for captures in TAG_ATTRIBUTE.captures_iter(tag) {
        let (Some(name), Some(value)) = (captures.get(1), captures.get(2)) else {
            continue;
        };
        let plain = PLAIN_TEXT_ATTRIBUTES
            .iter()
            .any(|attribute| name.as_str().eq_ignore_ascii_case(attribute));
        if plain && !value.is_empty() {
            blank(bytes, offset + value.start()..offset + value.end());
        }
    }
}

static LOCAL_IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    let extensions = IMAGE_MIME_TYPES
        .iter()
        .map(|(extension, _)| *extension)
        .collect::<Vec<_>>()
        .join("|");
    let path = |stop: &str| {
        format!(r"((?:/|[a-z]:[\\/])[^{stop}\r\n]*?\.(?:{extensions}))(#[^{stop}\r\n]*)?")
    };
    let quoted = |quote: &str| format!("{quote}{}{quote}", path(quote));
    Regex::new(&format!(
        r#"(?i){}|{}|{}|url\(\s*((?:/|[a-z]:[\\/])[^\s"'`()]*?\.(?:{extensions}))(#[^\s"'`()]*)?\s*\)"#,
        quoted("\""),
        quoted("'"),
        quoted("`"),
    ))
    .expect("local image pattern")
});

#[derive(Debug, Clone, PartialEq, Eq)]
struct Reference {
    start: usize,
    end: usize,
    path: String,
}

fn find_local_images(html: &str) -> Vec<Reference> {
    let found = contexts(html);
    let mut scan = html.as_bytes().to_vec();
    for context in &found {
        match context.kind {
            Kind::Comment => blank(&mut scan, context.start..context.end),
            Kind::Raw { open_end, .. } => blank_plain_text_attributes(
                &mut scan,
                &html[context.start..open_end],
                context.start,
            ),
            Kind::Tag if is_start_tag(&html[context.start..]) => blank_plain_text_attributes(
                &mut scan,
                &html[context.start..context.end],
                context.start,
            ),
            Kind::Tag | Kind::Plaintext => {}
        }
    }
    let scan = String::from_utf8(scan).unwrap_or_default();
    let mut references = Vec::new();
    let mut cursor = 0;
    let mut at = 0;
    while let Some(captures) = LOCAL_IMAGE.captures_at(&scan, at) {
        let whole = captures.get(0).map_or(at..at + 1, |m| m.range());
        let pair = [(1, 2), (3, 4), (5, 6), (7, 8)]
            .into_iter()
            .find_map(|(path, fragment)| {
                captures
                    .get(path)
                    .map(|path| (path, captures.get(fragment)))
            });
        let Some((path, fragment)) = pair else {
            at = whole.end.max(at + 1);
            continue;
        };
        let rejected = path.as_str().starts_with("//")
            || path.as_str().chars().count() > MAX_REFERENCE_CHARS
            || fragment.is_some_and(|fragment| {
                fragment.as_str().chars().count() > MAX_REFERENCE_CHARS + 1
                    || !path.as_str().to_ascii_lowercase().ends_with(".svg")
            });
        if rejected {
            at = whole.start + 1;
            continue;
        }
        at = whole.end;
        let (start, end) = (path.start(), path.end());
        while cursor < found.len() && found[cursor].end <= start {
            cursor += 1;
        }
        let Some(context) = found.get(cursor).filter(|context| context.start <= start) else {
            continue;
        };
        let raw = &html[start..end];
        let in_start_tag =
            context.kind == Kind::Tag && is_start_tag(&html[context.start..]) && end <= context.end;
        let path = if in_start_tag {
            decode_attribute(raw)
        } else {
            raw.to_owned()
        };
        if path != raw && is_network_path(&path) {
            continue;
        }
        references.push(Reference { start, end, path });
    }
    references
}

fn is_start_tag(source: &str) -> bool {
    source[1..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && !starts_with_ignore_case(&source[1..], "plaintext")
}

static CHARACTER_REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)&(?:([a-z][a-z\d]*)([;=]?)|#(?:(\d+)|x([a-f\d]+));?)")
        .expect("character reference pattern")
});

const ENTITIES: [(&str, &str); 14] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("sol", "/"),
    ("bsol", "\\"),
    ("colon", ":"),
    ("period", "."),
    ("num", "#"),
    ("percnt", "%"),
    ("lpar", "("),
    ("rpar", ")"),
];
const LEGACY_ENTITIES: [&str; 5] = ["amp", "lt", "gt", "quot", "nbsp"];

fn decode_attribute(value: &str) -> String {
    CHARACTER_REFERENCE
        .replace_all(value, |captures: &regex::Captures<'_>| {
            let whole = captures.get(0).map_or("", |m| m.as_str()).to_owned();
            if let Some(name) = captures.get(1) {
                let name = name.as_str();
                let terminator = captures.get(2).map_or("", |m| m.as_str());
                let entity = ENTITIES.iter().find(|(entity, _)| *entity == name);
                let decoded = match terminator {
                    ";" => entity,
                    "" if LEGACY_ENTITIES.contains(&name) => entity,
                    _ => None,
                };
                return decoded.map_or(whole, |(_, text)| (*text).to_owned());
            }
            let code = match (captures.get(3), captures.get(4)) {
                (Some(decimal), _) => decimal.as_str().parse::<u32>().ok(),
                (None, Some(hex)) => u32::from_str_radix(hex.as_str(), 16).ok(),
                (None, None) => None,
            };
            code.filter(|code| *code != 0)
                .and_then(char::from_u32)
                .unwrap_or('\u{fffd}')
                .to_string()
        })
        .into_owned()
}

fn mime_type(path: &str) -> &'static str {
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    IMAGE_MIME_TYPES
        .iter()
        .find(|(known, _)| *known == extension)
        .map_or("application/octet-stream", |(_, mime)| mime)
}

fn data_uri_prefix(path: &str) -> String {
    format!("data:{};base64,", mime_type(path))
}

fn path_candidates(reference: &str) -> Vec<String> {
    let literal = if reference.len() > 1 && reference.as_bytes()[1] == b':' {
        reference.replace("\\\\", "\\")
    } else {
        reference.to_owned()
    };
    let decoded = percent_encoding::percent_decode_str(&literal)
        .decode_utf8()
        .map(|decoded| decoded.into_owned())
        .ok();
    match decoded {
        Some(decoded)
            if decoded != literal && !decoded.contains('\0') && !is_network_path(&decoded) =>
        {
            vec![literal, decoded]
        }
        _ => vec![literal],
    }
}

fn is_image_bytes(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(12)];
    let starts = |prefix: &[u8]| head.starts_with(prefix);
    let raster = starts(b"\x89PNG")
        || starts(b"\xff\xd8\xff")
        || starts(b"GIF8")
        || starts(b"\0\0\x01\0")
        || (starts(b"BM") && head.get(6..10) == Some(b"\0\0\0\0"))
        || (starts(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
        || matches!(
            head.get(4..12),
            Some(b"ftypavif" | b"ftypavis" | b"ftypmif1")
        );
    raster || has_svg_root(&String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]))
}

fn has_svg_root(text: &str) -> bool {
    let mut at = 0;
    loop {
        at += text[at..].len() - text[at..].trim_start().len();
        let rest = &text[at..];
        let next = if rest.starts_with("<?") {
            rest.find("?>").map(|end| end + 2)
        } else if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if starts_with_ignore_case(rest, "<!doctype") {
            doctype_end(rest)
        } else {
            return rest.starts_with("<svg")
                && rest[4..]
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '/' | '>'));
        };
        match next {
            Some(end) => at += end,
            None => return false,
        }
    }
}

fn doctype_end(text: &str) -> Option<usize> {
    let mut subset = false;
    let mut at = 9;
    while at < text.len() {
        let rest = &text[at..];
        let c = rest.chars().next()?;
        if c == '"' || c == '\'' {
            at += 1 + rest[1..].find(c)? + 1;
        } else if subset && rest.starts_with("<!--") {
            at += rest.find("-->")? + 3;
        } else if subset && rest.starts_with("<?") {
            at += rest.find("?>")? + 2;
        } else if c == '>' && !subset {
            return Some(at + 1);
        } else {
            subset = match c {
                '[' => true,
                ']' => false,
                _ => subset,
            };
            at += c.len_utf8();
        }
    }
    None
}

struct Located {
    path: String,
    file: Option<PathBuf>,
    size: Option<u64>,
}

fn locate(path: &str) -> Located {
    for candidate in path_candidates(path) {
        if let Ok(metadata) = std::fs::metadata(&candidate)
            && metadata.is_file()
        {
            return Located {
                path: path.to_owned(),
                file: Some(PathBuf::from(candidate)),
                size: Some(metadata.len()),
            };
        }
    }
    Located {
        path: path.to_owned(),
        file: None,
        size: None,
    }
}

fn read_image(file: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .ok()?
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn encoded_len(size: u64) -> u64 {
    size.div_ceil(3) * 4
}

pub fn inline_local_images(html: &str, local_images: bool) -> Result<String, RenderError> {
    let references = find_local_images(html);
    let unique: Vec<String> = references
        .iter()
        .map(|reference| reference.path.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !local_images && !unique.is_empty() {
        return Err(RenderError::LocalImagesDenied(unique));
    }
    let files: Vec<Located> = unique.iter().map(|path| locate(path)).collect();
    if let Some(file) = files
        .iter()
        .find(|file| file.size.is_some_and(|size| size > MAX_IMAGE_BYTES))
    {
        return Err(RenderError::ImageTooLarge(
            file.path.clone(),
            file.size.unwrap_or_default(),
        ));
    }
    let size_of = |path: &str| {
        files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| file.size)
    };
    let page_bytes = references
        .iter()
        .fold(html.len() as u64, |total, reference| {
            size_of(&reference.path).map_or(total, |size| {
                (total + data_uri_prefix(&reference.path).len() as u64 + encoded_len(size))
                    .saturating_sub((reference.end - reference.start) as u64)
            })
        });
    if page_bytes > MAX_PAGE_BYTES {
        return Err(RenderError::PageTooLarge(page_bytes));
    }
    let mut read_bytes = 0;
    let mut data_uris = Vec::new();
    for located in &files {
        let Some(bytes) = located.file.as_deref().and_then(read_image) else {
            continue;
        };
        if !is_image_bytes(&bytes) {
            continue;
        }
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(RenderError::ImageTooLarge(
                located.path.clone(),
                bytes.len() as u64,
            ));
        }
        read_bytes += encoded_len(bytes.len() as u64);
        if read_bytes > MAX_PAGE_BYTES {
            return Err(RenderError::PageTooLarge(read_bytes));
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        data_uris.push((
            located.path.clone(),
            format!("{}{encoded}", data_uri_prefix(&located.path)),
        ));
    }
    let missing: Vec<String> = files
        .iter()
        .filter(|file| !data_uris.iter().any(|(path, _)| *path == file.path))
        .map(|file| file.path.clone())
        .collect();
    if !missing.is_empty() {
        return Err(RenderError::ImagesNotFound(missing));
    }
    let mut inlined = String::with_capacity(html.len());
    let mut cursor = 0;
    for reference in &references {
        let Some((_, uri)) = data_uris.iter().find(|(path, _)| *path == reference.path) else {
            continue;
        };
        inlined.push_str(&html[cursor..reference.start]);
        inlined.push_str(uri);
        cursor = reference.end;
    }
    inlined.push_str(&html[cursor..]);
    if inlined.len() as u64 > MAX_PAGE_BYTES {
        return Err(RenderError::PageTooLarge(inlined.len() as u64));
    }
    Ok(inlined)
}

pub fn prepare(html: &str, local_images: bool) -> Result<String, RenderError> {
    reject_viewport_height(html)?;
    inline_local_images(html, local_images)
}

pub fn store(dir: &Path, thread: &ThreadId, html: &str) -> Result<String, RenderError> {
    let id = crate::attachments::thread_file_id(thread, EXTENSION).ok_or(RenderError::Store)?;
    let path = dir.join(format!("{id}.{EXTENSION}"));
    std::fs::create_dir_all(dir).map_err(|_| RenderError::Store)?;
    crate::atomic_file::write_atomic_new(&path, |file| {
        std::io::Write::write_all(file, html.as_bytes())
    })
    .map_err(|_| RenderError::Store)?;
    Ok(id)
}

pub fn remove(dir: &Path, id: &str) {
    if let Some(path) = crate::attachments::path_by_id(dir, id) {
        let _ = std::fs::remove_file(path);
    }
}

pub struct PageChunk {
    pub html: String,
    pub next_offset: Option<u64>,
}

pub fn read(dir: &Path, thread: &ThreadId, id: &str, offset: u64) -> Option<PageChunk> {
    use std::io::{Read, Seek, SeekFrom};
    let html_id = id.to_ascii_lowercase().ends_with(&format!("-{EXTENSION}"));
    if !html_id || !crate::attachments::readable_by(id, Some(thread)) {
        return None;
    }
    let path = crate::attachments::path_by_id(dir, id)?;
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if offset > length {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    file.take(PAGE_CHUNK_BYTES).read_to_end(&mut bytes).ok()?;
    let end = offset + bytes.len() as u64;
    if let Err(error) = std::str::from_utf8(&bytes) {
        if end == length || error.error_len().is_some() {
            return None;
        }
        bytes.truncate(error.valid_up_to());
    }
    let html = String::from_utf8(bytes).ok()?;
    let next = offset + html.len() as u64;
    Some(PageChunk {
        html,
        next_offset: (next < length).then_some(next),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_heights_are_found_in_sheets_attributes_and_scripts_like_t3() {
        for (html, found) in [
            ("<style>main{height:100vh}</style>", "100vh"),
            ("<div style=\"min-height: 50dvh\"></div>", "50dvh"),
            ("<div style=\"height:1&#48;0vh\"></div>", "100vh"),
            (
                "<script>el.innerHTML='<div style=\"height:20svh\">'</script>",
                "20svh",
            ),
            ("<style>a{height:calc(1px + 3vmax)}</style>", "3vmax"),
            ("<style>a{font:14px/3vh serif}</style>", "3vh"),
        ] {
            assert_eq!(
                reject_viewport_height(html),
                Err(RenderError::ViewportHeight(found.into())),
                "{html}"
            );
        }
        for html in [
            "<p>Use 100vh carefully.</p>",
            "<style>/* 100vh */ .h-100vh{width:10vmin} a::after{content:\"100vh\"}</style>",
            "<!-- <div style=\"height:100vh\"> -->",
            "<div title=\"height:100vh\"></div>",
            "<img src=\"data:image/png;base64,AA1vhAA\">",
            "<style>a{background:url(/img/100vh.png)}</style>",
        ] {
            assert_eq!(reject_viewport_height(html), Ok(()), "{html}");
        }
    }

    #[test]
    fn local_images_are_found_only_in_markup_and_scripts() {
        let html = "<!-- <img src=\"/c.png\"> --><p>/text.png</p><img alt=\"/alt.png\" src=\"/a.png\"><div style=\"background:url( /b.svg#x )\"></div><script>const i = `/d.jpg`;</script><img src=\"//cdn/e.png\"><img src=\"&#47;&#47;cdn/f.png\">";
        let paths: Vec<String> = find_local_images(html)
            .into_iter()
            .map(|r| r.path)
            .collect();
        assert_eq!(paths, ["/a.png", "/b.svg", "/d.jpg"]);
    }

    #[test]
    fn svg_roots_and_raster_magic_are_images_but_other_text_is_not() {
        assert!(is_image_bytes(b"\x89PNG\r\n\x1a\n"));
        assert!(is_image_bytes(
            b"<?xml version=\"1.0\"?>\n<!-- x --><svg xmlns=\"x\"/>"
        ));
        assert!(!is_image_bytes(b"SECRET=1\n"));
        assert!(!is_image_bytes(b"<svgx>"));
    }

    #[test]
    fn titles_are_trimmed_and_fall_back_like_t3() {
        assert_eq!(title("  Report "), "Report");
        assert_eq!(title("   "), "HTML");
        assert_eq!(title(&"é".repeat(300)).chars().count(), MAX_TITLE_LENGTH);
        assert_eq!(clamp_height(5), MIN_HEIGHT);
        assert_eq!(clamp_height(50_000), MAX_HEIGHT);
    }

    #[test]
    fn large_pages_are_read_in_chunks_that_keep_characters_whole() {
        let dir = tempfile::tempdir().unwrap();
        let thread = ThreadId::new();
        let filler = "a".repeat(PAGE_CHUNK_BYTES as usize - 1);
        let page = format!("{filler}é{}", "b".repeat(PAGE_CHUNK_BYTES as usize));
        let id = store(dir.path(), &thread, &page).unwrap();
        let first = read(dir.path(), &thread, &id, 0).unwrap();
        assert_eq!(first.html, filler);
        let second = read(dir.path(), &thread, &id, first.next_offset.unwrap()).unwrap();
        let third = read(dir.path(), &thread, &id, second.next_offset.unwrap()).unwrap();
        assert_eq!(third.next_offset, None);
        assert_eq!(format!("{}{}{}", first.html, second.html, third.html), page);
        assert!(read(dir.path(), &thread, &id, page.len() as u64 + 1).is_none());
        assert!(read(dir.path(), &thread, &id, first.html.len() as u64 + 1).is_none());
        assert!(read(dir.path(), &ThreadId::new(), &id, 0).is_none());
    }
}
