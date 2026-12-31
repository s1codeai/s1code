use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::string_enum;

pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_UPLOAD_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const MAX_ATTACHMENTS: usize = 100;
pub const MAX_TOTAL_IMAGE_BYTES: u64 = 80 * 1024 * 1024;
pub const NATIVE_IMAGE_MIME_TYPES: [&str; 4] =
    ["image/gif", "image/jpeg", "image/png", "image/webp"];

string_enum! {
    pub enum AttachmentKind {
        Image => "image",
        File => "file",
    }
}

string_enum! {
    pub enum AttachmentRejection {
        UnsupportedType => "unsupported_type",
        Folder => "folder",
        TooLarge => "too_large",
        Unreadable => "unreadable",
        Limit => "limit",
        Backlog => "backlog",
        UnsupportedByAgent => "unsupported_by_agent",
        Unavailable => "unavailable",
        PersistFailed => "persist_failed",
        DiskFull => "disk_full",
        Quota => "quota",
    }
}

pub fn check_upload(
    mime_type: &str,
    size_bytes: u64,
) -> Result<AttachmentKind, AttachmentRejection> {
    if size_bytes == 0 {
        return Err(AttachmentRejection::Unreadable);
    }
    if size_bytes > MAX_UPLOAD_BYTES {
        return Err(AttachmentRejection::TooLarge);
    }
    if is_native_image_mime(mime_type) && size_bytes <= MAX_IMAGE_BYTES {
        Ok(AttachmentKind::Image)
    } else {
        Ok(AttachmentKind::File)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "_tag")]
pub enum AttachmentSource {
    #[serde(rename = "pasted-text")]
    PastedText,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    #[serde(rename = "type")]
    pub kind: AttachmentKind,
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadGrant {
    pub attachment: Attachment,
    pub token: String,
    pub expires_at: crate::model::Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadReceipt {
    pub received: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage(Vec<Range<u64>>);

impl Coverage {
    pub fn add(&mut self, added: Range<u64>) {
        let mut whole = added;
        self.0.retain(|held| {
            let apart = held.end < whole.start || held.start > whole.end;
            if !apart {
                whole = whole.start.min(held.start)..whole.end.max(held.end);
            }
            apart
        });
        let at = self.0.partition_point(|held| held.start < whole.start);
        self.0.insert(at, whole);
    }

    pub fn received(&self) -> u64 {
        self.0.iter().map(|held| held.end - held.start).sum()
    }

    pub fn gap(&self, size: u64) -> Option<Range<u64>> {
        let (start, end) = match self.0.as_slice() {
            [first, ..] if first.start > 0 => (0, first.start),
            [first, next, ..] => (first.end, next.start),
            [first] => (first.end, size),
            [] => (0, size),
        };
        (start < size).then(|| start..end.min(size))
    }
}

pub fn workspace_image_mime(path: &str) -> Option<&'static str> {
    if path.len() > 4096 || path.contains(['\r', '\n']) {
        return None;
    }
    match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "avif" => Some("image/avif"),
        "bmp" => Some("image/bmp"),
        "gif" => Some("image/gif"),
        "ico" => Some("image/x-icon"),
        "heic" => Some("image/heic"),
        "heif" => Some("image/heif"),
        "jpeg" | "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        "tif" | "tiff" => Some("image/tiff"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub const MAX_TOOL_OUTPUT_IMAGES: usize = 8;

pub const MAX_TOOL_OUTPUT_IMAGE_BASE64_LENGTH: usize = (MAX_IMAGE_BYTES as usize).div_ceil(3) * 4;

pub fn tool_output_images(
    result: &serde_json::Value,
) -> impl Iterator<Item = (&str, Option<&str>)> {
    let mut result = result;
    while let Some(inner) = result
        .get("result")
        .filter(|_| result["error"].is_string() && !result["content"].is_array())
    {
        result = inner;
    }
    result["content"]
        .as_array()
        .or_else(|| result.as_array())
        .map_or_else(|| std::slice::from_ref(result), Vec::as_slice)
        .iter()
        .filter_map(tool_output_image)
        .take(MAX_TOOL_OUTPUT_IMAGES)
}

pub fn tool_output_image(block: &serde_json::Value) -> Option<(&str, Option<&str>)> {
    let block = match block["type"].as_str()? {
        "content" => &block["content"],
        _ => block,
    };
    if block["type"] == "inputImage" {
        let (scheme, rest) = block["imageUrl"].as_str()?.split_once(':')?;
        let (format, data) = rest.split_once(',')?;
        let (mime, encoding) = format.split_once(';')?;
        return (scheme.eq_ignore_ascii_case("data")
            && encoding.eq_ignore_ascii_case("base64")
            && is_native_image_mime(mime))
        .then_some((mime, Some(data)));
    }
    if block["type"] != "image" {
        return None;
    }
    let (mime, data) = if let Some(source) = block["source"].as_object() {
        if source.get("type")?.as_str()? != "base64" {
            return None;
        }
        (source.get("media_type")?.as_str()?, source.get("data"))
    } else {
        (block["mimeType"].as_str()?, block.get("data"))
    };
    is_native_image_mime(mime).then_some((mime, data.and_then(serde_json::Value::as_str)))
}

pub fn is_native_image_mime(mime_type: &str) -> bool {
    NATIVE_IMAGE_MIME_TYPES
        .iter()
        .any(|native| native.eq_ignore_ascii_case(mime_type))
}

impl Attachment {
    pub fn is_native_image(&self) -> bool {
        self.kind == AttachmentKind::Image && is_native_image_mime(&self.mime_type)
    }

    pub fn counts_as_image(&self) -> bool {
        self.kind == AttachmentKind::Image
            || (is_native_image_mime(&self.mime_type) && self.size_bytes <= MAX_IMAGE_BYTES)
    }

    pub fn is_pdf(&self) -> bool {
        self.kind == AttachmentKind::File
            && self.source.is_none()
            && self
                .mime_type
                .split(';')
                .next()
                .is_some_and(|base| base.trim().eq_ignore_ascii_case("application/pdf"))
    }
}

pub fn limit_error(attachments: &[Attachment]) -> Option<&'static str> {
    if attachments.len() > MAX_ATTACHMENTS {
        return Some("You can attach up to 100 files per message or question response.");
    }
    let image_bytes: u64 = attachments
        .iter()
        .filter(|attachment| attachment.counts_as_image())
        .map(|attachment| attachment.size_bytes)
        .sum();
    (image_bytes > MAX_TOTAL_IMAGE_BYTES).then_some(
        "Images can total up to 80 MiB per message or question response. Use smaller images or send fewer at once.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(mime_type: &str, source: Option<AttachmentSource>) -> Attachment {
        Attachment {
            kind: AttachmentKind::File,
            id: "thr_1-0000".into(),
            name: "a".into(),
            mime_type: mime_type.into(),
            size_bytes: 1,
            source,
        }
    }

    #[test]
    fn coverage_merges_pieces_in_any_order_and_names_the_first_gap() {
        let mut coverage = Coverage::default();
        assert_eq!(coverage.gap(10), Some(0..10));
        coverage.add(6..8);
        assert_eq!(coverage.gap(10), Some(0..6));
        coverage.add(0..2);
        assert_eq!(coverage.gap(10), Some(2..6));
        coverage.add(1..6);
        assert_eq!((coverage.received(), coverage.gap(10)), (8, Some(8..10)));
        coverage.add(0..4);
        assert_eq!(coverage.received(), 8);
        coverage.add(8..10);
        assert_eq!((coverage.received(), coverage.gap(10)), (10, None));
    }

    #[test]
    fn serializes_as_a_tagged_attachment() {
        let value =
            serde_json::to_value(file("text/plain", Some(AttachmentSource::PastedText))).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"type": "file", "id": "thr_1-0000", "name": "a", "mimeType": "text/plain", "sizeBytes": 1, "source": {"_tag": "pasted-text"}})
        );
    }

    #[test]
    fn pasted_text_is_never_a_pdf_document() {
        assert!(file("application/pdf; charset=binary", None).is_pdf());
        assert!(!file("application/pdf", Some(AttachmentSource::PastedText)).is_pdf());
    }

    #[test]
    fn limits_count_images_and_files() {
        let mut image = file("image/png", None);
        image.size_bytes = MAX_IMAGE_BYTES;
        assert_eq!(limit_error(&vec![image.clone(); 8]), None);
        assert_eq!(
            limit_error(&vec![image.clone(); 9]),
            Some(
                "Images can total up to 80 MiB per message or question response. Use smaller images or send fewer at once."
            )
        );
        assert_eq!(
            limit_error(&vec![file("text/plain", None); 101]),
            Some("You can attach up to 100 files per message or question response.")
        );
        image.size_bytes = MAX_TOTAL_IMAGE_BYTES + 1;
        assert_eq!(limit_error(&[image]), None);
    }

    #[test]
    fn every_type_is_accepted_and_only_small_native_images_are_images() {
        use AttachmentKind::{File, Image};
        assert_eq!(check_upload("image/PNG", MAX_IMAGE_BYTES), Ok(Image));
        assert_eq!(check_upload("image/png", MAX_IMAGE_BYTES + 1), Ok(File));
        for mime in [
            "image/svg+xml",
            "image/heic",
            "video/mp4",
            "application/zip",
            "",
        ] {
            assert_eq!(check_upload(mime, MAX_UPLOAD_BYTES), Ok(File), "{mime}");
        }
        assert_eq!(
            check_upload("video/mp4", MAX_UPLOAD_BYTES + 1),
            Err(AttachmentRejection::TooLarge)
        );
        assert_eq!(
            check_upload("text/plain", 0),
            Err(AttachmentRejection::Unreadable)
        );
    }
}
