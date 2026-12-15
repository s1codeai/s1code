use serde::{Deserialize, Serialize};

use crate::string_enum;

pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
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
        TooLarge => "too_large",
        Unreadable => "unreadable",
        Limit => "limit",
        UnsupportedByAgent => "unsupported_by_agent",
        Unavailable => "unavailable",
        PersistFailed => "persist_failed",
    }
}

pub fn check_upload(
    mime_type: &str,
    size_bytes: u64,
) -> Result<AttachmentKind, AttachmentRejection> {
    if size_bytes == 0 {
        return Err(AttachmentRejection::Unreadable);
    }
    if size_bytes > MAX_IMAGE_BYTES {
        return Err(AttachmentRejection::TooLarge);
    }
    if is_native_image_mime(mime_type) {
        Ok(AttachmentKind::Image)
    } else if mime_type.to_ascii_lowercase().starts_with("image/") {
        Err(AttachmentRejection::UnsupportedType)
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
        self.kind == AttachmentKind::Image || is_native_image_mime(&self.mime_type)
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
    fn serializes_like_t3_chat_attachments() {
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
    fn limits_match_t3() {
        let mut image = file("image/png", None);
        image.size_bytes = MAX_TOTAL_IMAGE_BYTES + 1;
        assert_eq!(
            limit_error(&[image]),
            Some(
                "Images can total up to 80 MiB per message or question response. Use smaller images or send fewer at once."
            )
        );
        assert_eq!(
            limit_error(&vec![file("text/plain", None); 101]),
            Some("You can attach up to 100 files per message or question response.")
        );
    }
}
