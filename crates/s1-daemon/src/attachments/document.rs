mod markup;
mod notebook;
mod office;
mod opendocument;
mod rtf;
mod sheet;

use std::collections::HashMap;
use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use roxmltree::{Document, Node};
use zip::ZipArchive;

const MAX_INPUT: u64 = 16 * 1024 * 1024;
const MAX_EXPANDED: u64 = 32 * 1024 * 1024;
const MAX_CHARS: usize = 1_000_000;
const MAX_DEPTH: usize = 200;
const TRUNCATED: &str = "\n\n[Extracted text truncated at document extraction limits.]\n";

pub(super) fn extract(path: &Path) -> Option<String> {
    let read: fn(&Path, &mut Text) -> Option<()> = match path.extension()?.to_str()? {
        "docx" => office::word,
        "pptx" => office::slides,
        "xlsx" => sheet::workbook,
        "odt" | "ods" | "odp" => opendocument::content,
        "epub" => markup::book,
        "ipynb" => notebook::cells,
        "rtf" => rtf::document,
        _other => return None,
    };
    let mut text = Text::default();
    let found = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_INPUT)
        && read(path, &mut text).is_some();
    if !found && text.is_empty() {
        tracing::info!("an attached document has no text that could be extracted");
    }
    text.finish()
}

#[derive(Default)]
struct Text {
    out: String,
    chars: usize,
    cut: bool,
}

impl Text {
    fn push(&mut self, text: &str) {
        for ch in text.chars().filter(|ch| *ch != '\0' && *ch != '\r') {
            if self.chars >= MAX_CHARS {
                self.cut = true;
                return;
            }
            self.out.push(ch);
            self.chars += 1;
        }
    }

    fn line(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.push("\n");
        }
    }

    fn heading(&mut self, title: &str) {
        if !self.out.is_empty() {
            while !self.cut && !self.out.ends_with("\n\n") {
                self.push("\n");
            }
        }
        self.push("## ");
        self.push(title);
        self.push("\n");
    }

    fn row(&mut self, cells: &[String]) {
        let used = cells
            .iter()
            .rposition(|cell| !cell.is_empty())
            .map_or(0, |last| last + 1);
        if used > 0 {
            self.push(&cells[..used].join("\t"));
            self.push("\n");
        }
    }

    fn is_empty(&self) -> bool {
        self.out.trim().is_empty()
    }

    fn cell(self) -> String {
        self.out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn finish(self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut out = self.out.trim().to_owned();
        out.push_str(if self.cut { TRUNCATED } else { "\n" });
        Some(out)
    }
}

struct Package {
    zip: ZipArchive<File>,
    room: u64,
}

impl Package {
    fn open(path: &Path) -> Option<Self> {
        Some(Self {
            zip: ZipArchive::new(File::open(path).ok()?).ok()?,
            room: MAX_EXPANDED,
        })
    }

    fn part(&mut self, name: &str) -> Option<String> {
        let entry = self.zip.by_name(name.trim_start_matches('/')).ok()?;
        let mut bytes = Vec::new();
        entry.take(self.room + 1).read_to_end(&mut bytes).ok()?;
        self.room = self.room.checked_sub(bytes.len() as u64)?;
        let text = String::from_utf8_lossy(&bytes);
        Some(text.trim_start_matches('\u{feff}').to_owned())
    }

    fn relations(&mut self, part: &str) -> HashMap<String, Relation> {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let source = self.part(&format!("{folder}/_rels/{name}.rels"));
        let read = source.and_then(|source| {
            with_xml(&source, |root| {
                root.children()
                    .filter_map(|node| {
                        let relation = Relation {
                            kind: node.attribute("Type")?.rsplit('/').next()?.to_owned(),
                            part: resolve(folder, node.attribute("Target")?),
                        };
                        Some((node.attribute("Id")?.to_owned(), relation))
                    })
                    .collect()
            })
        });
        read.unwrap_or_default()
    }
}

struct Relation {
    kind: String,
    part: String,
}

fn resolve(folder: &str, target: &str) -> String {
    let mut parts: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => folder.split('/').filter(|part| !part.is_empty()).collect(),
    };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn with_xml<T>(source: &str, read: impl FnOnce(Node<'_, '_>) -> T) -> Option<T> {
    if !is_shallow(source) {
        return None;
    }
    let document = Document::parse(source).ok()?;
    Some(read(document.root_element()))
}

fn is_shallow(source: &str) -> bool {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    for at in memchr::memchr_iter(b'<', bytes) {
        match bytes.get(at + 1) {
            Some(b'/') => depth = depth.saturating_sub(1),
            Some(b'!' | b'?') | None => {}
            Some(_) => {
                let closed = memchr::memchr(b'>', &bytes[at..])
                    .is_some_and(|end| bytes[at + end - 1] == b'/');
                depth += usize::from(!closed);
            }
        }
        if depth > MAX_DEPTH {
            return false;
        }
    }
    true
}

fn relation_id(node: Node<'_, '_>) -> Option<String> {
    node.attributes()
        .find(|attribute| attribute.name() == "id" && attribute.namespace().is_some())
        .map(|attribute| attribute.value().to_owned())
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.name() == name)
        .map(|attribute| attribute.value())
}

#[cfg(test)]
mod tests;
