use serde::{Deserialize, Serialize};

use super::WorkstreamSource;
use super::feed::Vote;
use crate::attachment::Attachment;
use crate::ids::{PostId, ThreadId};
use crate::model::Timestamp;
use crate::string_enum;

pub const BRIEF_FILE: &str = "AGENTS.md";
pub const MEMORY_INDEX: &str = "MEMORY.md";
pub const MEMORY_ARCHIVE: &str = "archive.md";
pub const BRIEF_CHARS: usize = 16_000;
pub const INDEX_BYTES: usize = 12_000;
pub const INDEX_LINES: usize = 200;
pub const NOTE_CHARS: usize = 400;
pub const TOPIC_BYTES: usize = 64 * 1024;
pub const NAME_BYTES: usize = 120;
pub const PATH_DEPTH: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFile {
    pub name: String,
    pub lines: u32,
    pub size_bytes: u64,
    pub modified_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryChange {
    pub id: u64,
    pub text: String,
    #[serde(flatten)]
    pub source: WorkstreamSource,
    pub at: Timestamp,
}

string_enum! {
    pub enum MemoryBy {
        You => "you",
        Votes => "votes",
        Chat => "chat",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEvidence {
    pub post_id: PostId,
    pub title: String,
    pub vote: Vote,
    pub at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub text: String,
    pub by: MemoryBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<MemoryEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mime_type: String,
    pub size_bytes: u64,
    pub modified_at: Timestamp,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<WorkstreamSource>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkstreamContents {
    pub revision: u64,
    pub root: String,
    pub brief: String,
    pub memory: Vec<MemoryFile>,
    pub entries: Vec<MemoryEntry>,
    pub changes: Vec<MemoryChange>,
    pub files: Vec<FolderEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefWriteParams {
    pub thread_id: ThreadId,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFileParams {
    pub thread_id: ThreadId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryText {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum MemoryEdit {
    Remember {
        text: String,
    },
    Correct {
        old: String,
        text: String,
    },
    Forget {
        text: String,
    },
    Write {
        name: String,
        before: String,
        text: String,
    },
    Remove {
        name: String,
    },
    Undo {
        id: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEditParams {
    pub thread_id: ThreadId,
    pub edit: MemoryEdit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAddParams {
    pub thread_id: ThreadId,
    pub attachment: Attachment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FileEdit {
    Folder { path: String },
    Move { path: String, to: String },
    Pin { path: String, pinned: bool },
    Remove { path: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEditParams {
    pub thread_id: ThreadId,
    pub edit: FileEdit,
}

pub fn note(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text
        .trim_start_matches(['-', '*', ' '])
        .trim_end()
        .to_owned();
    (!text.is_empty() && text.chars().count() <= NOTE_CHARS).then_some(text)
}

pub fn topic_name(name: &str) -> Option<String> {
    let stem = name.trim().trim_end_matches(".md");
    let name = file_name(&format!("{stem}.md"))?;
    (name.len() > ".md".len()).then_some(name)
}

pub fn file_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let name = name.trim().trim_matches('.').trim();
    let mut end = name.len().min(NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let (name, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if end < name.len() && extension.len() < 12 => {
            let mut cut = NAME_BYTES - extension.len() - 1;
            while !stem.is_char_boundary(cut.min(stem.len())) {
                cut -= 1;
            }
            (&stem[..cut.min(stem.len())], format!(".{extension}"))
        }
        _ => (&name[..end], String::new()),
    };
    let name = format!("{}{extension}", name.trim());
    (!name.is_empty()).then_some(name)
}

pub fn file_path(path: &str) -> Option<String> {
    let parts: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|part| !part.trim().is_empty() && part.trim() != ".")
        .collect();
    if parts.is_empty() || parts.len() > PATH_DEPTH || parts.contains(&"..") {
        return None;
    }
    let parts: Option<Vec<String>> = parts.into_iter().map(file_name).collect();
    parts.map(|parts| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_bounded_line_without_its_bullet() {
        assert_eq!(
            note(" - Ship on\n Fridays ").as_deref(),
            Some("Ship on Fridays")
        );
        assert_eq!(note(" \n "), None);
        assert!(note(&"周".repeat(NOTE_CHARS)).is_some());
        assert_eq!(note(&"周".repeat(NOTE_CHARS + 1)), None);
    }

    #[test]
    fn topics_are_markdown_files() {
        for (raw, name) in [
            ("icon cache", Some("icon cache.md")),
            ("icon cache.md", Some("icon cache.md")),
            ("../MEMORY", Some("-MEMORY.md")),
            ("  ", None),
        ] {
            assert_eq!(topic_name(raw).as_deref(), name, "{raw:?}");
        }
    }

    #[test]
    fn file_names_never_leave_their_folder() {
        for (raw, name) in [
            ("report.html", Some("report.html")),
            ("../../etc/passwd", Some("-..-etc-passwd")),
            ("a:b?.md", Some("a-b-.md")),
            (" .env ", Some("env")),
            ("..", None),
            (" \n ", None),
        ] {
            assert_eq!(file_name(raw).as_deref(), name, "{raw:?}");
        }
        for long in ["启".repeat(80) + ".html", "x".repeat(300) + ".html"] {
            let cut = file_name(&long).unwrap();
            assert!(cut.len() <= NAME_BYTES, "{}", cut.len());
            assert!(cut.ends_with(".html"));
        }
    }

    #[test]
    fn paths_stay_below_the_files_folder() {
        for (raw, path) in [
            ("launch/report.html", Some("launch/report.html")),
            ("/launch//./report.html", Some("launch/report.html")),
            ("launch\\report.html", Some("launch/report.html")),
            ("../report.html", None),
            ("launch/../../report.html", None),
            ("a/b/c/d/e/f/g", None),
            ("", None),
        ] {
            assert_eq!(file_path(raw).as_deref(), path, "{raw:?}");
        }
    }
}
