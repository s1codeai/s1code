use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_protocol::attachment::{AttachmentKind, MAX_FILE_BYTES, is_native_image_mime};
use s1_provider::SavedAttachment;
use s1_provider::attachment::{image_mime_from_bytes, prompt_text};
use serde::Serialize;

const MAX_SESSION_BYTES: u64 = 28 * 1024 * 1024;
const MAX_SESSION_PAGES: u32 = 100;
const MAX_PDF_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

impl Default for Content {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Text { text: String },
    Image { source: Base64 },
    Document { source: Base64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Base64 {
    #[serde(rename = "type")]
    kind: &'static str,
    media_type: String,
    data: String,
}

impl Base64 {
    fn of(media_type: impl Into<String>, bytes: &[u8]) -> Self {
        Self {
            kind: "base64",
            media_type: media_type.into(),
            data: STANDARD.encode(bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    pub pages: u32,
    pub bytes: u64,
}

impl Budget {
    fn remaining_pages(&self) -> u32 {
        MAX_SESSION_PAGES.saturating_sub(self.pages)
    }

    fn remaining_bytes(&self) -> u64 {
        MAX_SESSION_BYTES.saturating_sub(self.bytes)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AttachmentError {
    #[error("Unsupported Claude image attachment type '{0}'")]
    UnsupportedImage(String),
    #[error("Invalid attachment id '{0}'")]
    Unresolved(String),
    #[error("Failed to read attachment '{0}'")]
    Unreadable(String),
}

fn retained(len: usize) -> u64 {
    4 * (len as u64).div_ceil(3) + 128
}

fn json_len<T: Serialize>(value: &T) -> u64 {
    serde_json::to_vec(value).map_or(0, |encoded| encoded.len() as u64)
}

pub fn content(
    text: &str,
    attachments: &[SavedAttachment],
    budget: &mut Budget,
) -> Result<Content, AttachmentError> {
    if attachments.is_empty() {
        budget.bytes += json_len(&text);
        return Ok(Content::Text(text.to_owned()));
    }
    let text = prompt_text(text, attachments);
    let text_block = Block::Text { text: text.clone() };
    budget.bytes += json_len(&[&text_block]);
    let mut images = Vec::with_capacity(attachments.len());
    for saved in attachments {
        images.push(image_block(saved, budget)?);
    }
    let mut blocks = Vec::new();
    for (saved, image) in attachments.iter().zip(images) {
        if saved.attachment.kind == AttachmentKind::File {
            if let Some(document) = pdf_block(saved, budget) {
                blocks.push(document);
            }
        } else if let Some(image) = image {
            blocks.push(image);
        }
    }
    if !text.is_empty() {
        blocks.push(text_block);
    }
    Ok(Content::Blocks(blocks))
}

fn image_block(
    saved: &SavedAttachment,
    budget: &mut Budget,
) -> Result<Option<Block>, AttachmentError> {
    let attachment = &saved.attachment;
    if attachment.kind != AttachmentKind::Image {
        return Ok(None);
    }
    if !is_native_image_mime(&attachment.mime_type) {
        return Err(AttachmentError::UnsupportedImage(
            attachment.mime_type.clone(),
        ));
    }
    let path = saved
        .path
        .as_deref()
        .ok_or_else(|| AttachmentError::Unresolved(attachment.id.clone()))?;
    let bytes =
        std::fs::read(path).map_err(|_| AttachmentError::Unreadable(attachment.id.clone()))?;
    let cost = retained(bytes.len());
    if cost > budget.remaining_bytes() {
        return Ok(None);
    }
    budget.bytes += cost;
    let media_type = image_mime_from_bytes(&bytes).unwrap_or(&attachment.mime_type);
    Ok(Some(Block::Image {
        source: Base64::of(media_type, &bytes),
    }))
}

fn pdf_block(saved: &SavedAttachment, budget: &mut Budget) -> Option<Block> {
    if budget.remaining_pages() == 0 || !saved.attachment.is_pdf() {
        return None;
    }
    let path = saved.path.as_deref()?;
    let limit = MAX_FILE_BYTES
        .min(MAX_PDF_BYTES)
        .min(budget.remaining_bytes().saturating_sub(1024) * 3 / 4);
    let bytes = read_capped(path, limit)?;
    let pages = pdf_page_count(&bytes)?;
    let cost = retained(bytes.len());
    if pages > budget.remaining_pages() || cost > budget.remaining_bytes() {
        return None;
    }
    budget.pages += pages;
    budget.bytes += cost;
    Some(Block::Document {
        source: Base64::of("application/pdf", &bytes),
    })
}

fn read_capped(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if limit == 0 || !meta.is_file() || meta.len() > limit {
        return None;
    }
    std::fs::read(path)
        .ok()
        .filter(|bytes| bytes.len() as u64 <= limit)
}

fn is_delimiter(byte: u8) -> bool {
    byte <= b' ' || b"()<>[]{}/%".contains(&byte)
}

fn skip_comment(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
        i += 1;
    }
    i
}

fn find(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}

pub fn pdf_page_count(bytes: &[u8]) -> Option<u32> {
    if bytes.len() as u64 > MAX_PDF_BYTES || !bytes.starts_with(b"%PDF-") {
        return None;
    }
    find(bytes, b"%%EOF", bytes.len().saturating_sub(1024))?;
    let mut pages = 0u32;
    let mut count = 0u32;
    let mut catalog = false;
    let mut page_tree = false;
    let mut previous: &[u8] = b"";
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'%' {
            i = skip_comment(bytes, i);
            continue;
        }
        if byte <= b' ' {
            i += 1;
            continue;
        }
        if previous == b"/Type" && byte != b'/' {
            return None;
        }
        if previous == b"/Kids" {
            if byte != b'[' {
                return None;
            }
            previous = b"";
        }
        if byte == b'(' {
            let mut depth = 1;
            i += 1;
            while i < bytes.len() && depth > 0 {
                match bytes[i] {
                    b'\\' => i += 1,
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                i += 1;
            }
            if depth != 0 {
                return None;
            }
            previous = b"";
            continue;
        }
        if byte == b'<' {
            if bytes.get(i + 1) == Some(&b'<') {
                i += 2;
            } else {
                i = find(bytes, b">", i + 1)? + 1;
            }
            previous = b"";
            continue;
        }
        if is_delimiter(byte) && byte != b'/' {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < bytes.len() && !is_delimiter(bytes[i]) {
            i += 1;
        }
        if i - start > 64 {
            return None;
        }
        let token = &bytes[start..i];
        if token.contains(&b'#') || matches!(token, b"/ObjStm" | b"/XRef" | b"/Encrypt" | b"/Prev")
        {
            return None;
        }
        if token == b"stream" {
            i = find(bytes, b"endstream", i)? + 9;
            previous = b"";
            continue;
        }
        if previous == b"/Type" {
            match token {
                b"/Page" => pages += 1,
                b"/Catalog" => catalog = true,
                b"/Pages" => page_tree = true,
                _ => {}
            }
        }
        if previous == b"/Count" {
            let digits = std::str::from_utf8(token).ok()?;
            let valid = digits.len() <= 9
                && digits.bytes().all(|b| b.is_ascii_digit())
                && !digits.starts_with('0');
            if !valid {
                return None;
            }
            let mut next = i;
            while next < bytes.len() {
                if bytes[next] <= b' ' {
                    next += 1;
                } else if bytes[next] == b'%' {
                    next = skip_comment(bytes, next);
                } else {
                    break;
                }
            }
            if next < bytes.len() && !is_delimiter(bytes[next]) {
                return None;
            }
            count = count.max(digits.parse().ok()?);
        }
        previous = token;
    }
    (catalog && page_tree && pages > 0 && count == pages).then_some(pages)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use s1_protocol::attachment::Attachment;

    use super::*;

    const PDF: &[u8] = b"%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R >> endobj\n4 0 obj << /Type /Page /Parent 2 0 R /Contents 5 0 R >> endobj\n5 0 obj << /Length 4 >> stream\n(x)\nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n";

    fn saved(kind: AttachmentKind, mime_type: &str, path: &Path) -> SavedAttachment {
        SavedAttachment {
            attachment: Attachment {
                kind,
                id: "thr-1".into(),
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
                mime_type: mime_type.into(),
                size_bytes: 1,
                source: None,
            },
            path: Some(path.to_path_buf()),
        }
    }

    #[test]
    fn counts_pages_like_t3() {
        assert_eq!(pdf_page_count(PDF), Some(2));
        let indirect = String::from_utf8_lossy(PDF).replace("/Count 2", "/Count 2 0 R");
        assert_eq!(pdf_page_count(indirect.as_bytes()), None);
        assert_eq!(pdf_page_count(b"%PDF-1.4 no eof"), None);
    }

    #[test]
    fn images_and_pdfs_precede_the_text_block() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("shot.png");
        std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1]).unwrap();
        let pdf = dir.path().join("spec.pdf");
        std::fs::write(&pdf, PDF).unwrap();
        let mut budget = Budget::default();
        let content = content(
            "Look",
            &[
                saved(AttachmentKind::File, "application/pdf", &pdf),
                saved(AttachmentKind::Image, "image/jpeg", &png),
            ],
            &mut budget,
        )
        .unwrap();
        let value = serde_json::to_value(&content).unwrap();
        assert_eq!(value[0]["type"], "document");
        assert_eq!(value[0]["source"]["media_type"], "application/pdf");
        assert_eq!(value[1]["type"], "image");
        assert_eq!(value[1]["source"]["media_type"], "image/png");
        assert_eq!(value[2]["type"], "text");
        assert!(
            value[2]["text"]
                .as_str()
                .unwrap()
                .starts_with("Look\n\n[Attached file \"spec.pdf\" is saved at: ")
        );
        assert_eq!(budget.pages, 2);
    }

    #[test]
    fn plain_prompts_stay_strings() {
        let mut budget = Budget::default();
        assert_eq!(
            content("hi", &[], &mut budget).unwrap(),
            Content::Text("hi".into())
        );
        let missing = SavedAttachment {
            path: None,
            ..saved(AttachmentKind::Image, "image/png", &PathBuf::from("/x.png"))
        };
        assert_eq!(
            content("hi", &[missing], &mut budget),
            Err(AttachmentError::Unresolved("thr-1".into()))
        );
    }
}
