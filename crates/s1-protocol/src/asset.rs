use serde::{Deserialize, Serialize};

use crate::attachment::workspace_image_mime;
use crate::ids::ThreadId;
use crate::model::Timestamp;

crate::string_enum! {
    pub enum PreviewKind {
        Image => "image",
        Video => "video",
        Audio => "audio",
        Pdf => "pdf",
        Html => "html",
        Mermaid => "mermaid",
        Model => "model",
        Text => "text",
        File => "file",
    }
}

pub const BINARY_MIME: &str = "application/octet-stream";

pub fn workspace_preview(name: &str) -> (PreviewKind, String) {
    preview_type(name, "text/plain")
}

pub fn link_target(path: &str) -> String {
    let mut target = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' | '(' | ')' | '<' | '>' | '%' | '?' | '#' | '\\' => {
                target.push_str(&format!("%{:02X}", u32::from(c)));
            }
            c => target.push(c),
        }
    }
    target
}

pub fn embedded(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.replace(['[', ']'], "");
    let mark = match workspace_preview(path).0 {
        PreviewKind::Image => "!",
        PreviewKind::Video
        | PreviewKind::Audio
        | PreviewKind::Pdf
        | PreviewKind::Html
        | PreviewKind::Mermaid
        | PreviewKind::Model
        | PreviewKind::Text
        | PreviewKind::File => "",
    };
    format!("{mark}[{name}]({})", link_target(path))
}

pub struct LinkTarget {
    pub image: bool,
    pub target: String,
}

pub fn link_targets(text: &str) -> Vec<LinkTarget> {
    use pulldown_cmark::{Event, Parser, Tag};
    Parser::new(text)
        .filter_map(|event| {
            let (image, target) = match event {
                Event::Start(Tag::Image { dest_url, .. }) => (true, dest_url),
                Event::Start(Tag::Link { dest_url, .. }) => (false, dest_url),
                _ => return None,
            };
            Some(LinkTarget {
                image,
                target: target.into_string(),
            })
        })
        .collect()
}

pub fn preview_type(name: &str, mime: &str) -> (PreviewKind, String) {
    use PreviewKind::*;
    let mime = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let inferred = match ext {
        "htm" | "html" => Some((Html, "text/html")),
        "pdf" => Some((Pdf, "application/pdf")),
        "mmd" | "mermaid" => Some((Mermaid, "text/vnd.mermaid")),
        "mp4" | "m4v" => Some((Video, "video/mp4")),
        "webm" => Some((Video, "video/webm")),
        "mov" => Some((Video, "video/quicktime")),
        "ogv" => Some((Video, "video/ogg")),
        "mkv" => Some((Video, "video/x-matroska")),
        "avi" => Some((Video, "video/x-msvideo")),
        "m2t" | "m2ts" | "mts" => Some((Video, "video/mp2t")),
        "mp3" => Some((Audio, "audio/mpeg")),
        "wav" => Some((Audio, "audio/wav")),
        "m4a" => Some((Audio, "audio/mp4")),
        "aac" => Some((Audio, "audio/aac")),
        "flac" => Some((Audio, "audio/flac")),
        "oga" | "ogg" => Some((Audio, "audio/ogg")),
        "opus" => Some((Audio, "audio/opus")),
        "glb" => Some((Model, "model/gltf-binary")),
        "gltf" => Some((Model, "model/gltf+json")),
        "obj" => Some((Model, "model/obj")),
        "stl" => Some((Model, "model/stl")),
        "usdz" => Some((Model, "model/vnd.usdz+zip")),
        "3mf" => Some((Model, "model/3mf")),
        "fbx" | "ply" => Some((Model, BINARY_MIME)),
        "doc" => Some((File, "application/msword")),
        "docx" => Some((
            File,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        )),
        "xls" => Some((File, "application/vnd.ms-excel")),
        "xlsx" => Some((
            File,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )),
        "ppt" => Some((File, "application/vnd.ms-powerpoint")),
        "pptx" => Some((
            File,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        )),
        "epub" => Some((File, "application/epub+zip")),
        "ipynb" => Some((File, "application/x-ipynb+json")),
        "sqlite" | "sqlite3" | "db" => Some((File, "application/vnd.sqlite3")),
        "zip" => Some((File, "application/zip")),
        "gz" | "tgz" => Some((File, "application/gzip")),
        "bin" if mime == "text/plain" => Some((File, BINARY_MIME)),
        "tar" | "7z" | "rar" | "jar" | "dmg" | "exe" | "iso" | "odt" | "ods" | "odp" | "rtf"
        | "otf" | "ttf" | "woff" | "woff2" => Some((File, BINARY_MIME)),
        "css" => Some((Text, "text/css")),
        "js" | "mjs" => Some((Text, "text/javascript")),
        "md" | "markdown" | "mdx" => Some((Text, "text/markdown")),
        "json" => Some((Text, "application/json")),
        "csv" => Some((Text, "text/csv")),
        "txt" | "jsonl" | "log" | "tsv" | "toml" | "yaml" | "yml" | "ini" | "xml" | "rs" | "py"
        | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "java" | "go" | "sh" | "sql" | "mod" => {
            Some((Text, "text/plain"))
        }
        _extension => workspace_image_mime(&name).map(|mime| (Image, mime)),
    };
    if let Some((kind, mime)) = inferred {
        return (kind, mime.into());
    }
    let kind = match mime.as_str() {
        "application/pdf" => Pdf,
        "application/json" | "application/xml" | "application/javascript" => Text,
        "text/html" => Html,
        "text/vnd.mermaid" => Mermaid,
        "text/rtf" => File,
        "audio/x-mod" if name == "go.mod" => Text,
        value if value.starts_with("image/") => Image,
        value if value.starts_with("video/") => Video,
        value if value.starts_with("audio/") => Audio,
        value if value.starts_with("model/") => Model,
        value if value.starts_with("text/") => Text,
        _mime => File,
    };
    let valid = mime.split_once('/').is_some_and(|(major, minor)| {
        [major, minor].into_iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"+.-_".contains(&byte))
        })
    });
    (kind, if valid { mime } else { BINARY_MIME.into() })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AssetSubject {
    Attachment {
        thread_id: Option<ThreadId>,
        attachment_id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        mime_type: String,
    },
    Workspace {
        thread_id: ThreadId,
        path: String,
    },
    Source {
        thread_id: ThreadId,
        url: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssetPurpose {
    View,
    Download,
    Cover,
    DarkCover,
    Logo,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetUrlParams {
    pub subject: AssetSubject,
    pub purpose: AssetPurpose,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetLocation {
    pub url: String,
    pub kind: PreviewKind,
    pub mime_type: String,
    pub size_bytes: u64,
    pub expires_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_reported_media_types_share_the_same_preview_kinds() {
        use PreviewKind::*;
        for (name, hint, expected) in [
            ("p.PNG", BINARY_MIME, Image),
            ("rec.MOV", "text/plain", Video),
            ("recording", "AuDio/MpEg; codecs=mp3", Audio),
            ("stored.bin", "video/mp4", Video),
            ("scan", "application/pdf", Pdf),
            ("index.HTM", "", Html),
            ("flow.mmd", "text/plain", Mermaid),
            ("lib.rs", "", Text),
            ("sheet.xlsx", "", File),
            ("draft.ipynb", "application/json", File),
            ("unknown", BINARY_MIME, File),
        ] {
            assert_eq!(preview_type(name, hint).0, expected, "{name}");
        }
        for extension in ["glb", "gltf", "obj", "stl", "fbx", "usdz", "3mf", "ply"] {
            assert_eq!(
                preview_type(&format!("design.{extension}"), "text/plain").0,
                Model
            );
        }
    }
}
