use std::path::PathBuf;

use s1_protocol::attachment::Attachment;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedAttachment {
    pub attachment: Attachment,
    pub path: Option<PathBuf>,
}

pub fn prompt_text(text: &str, attachments: &[SavedAttachment]) -> String {
    let mut out = text.to_owned();
    for saved in attachments {
        let attachment = &saved.attachment;
        let context = match &saved.path {
            Some(path) => format!(
                "[Attached {} \"{}\" is saved at: {}]",
                attachment.kind,
                attachment.name,
                path.display()
            ),
            None => format!(
                "[Attached {} \"{}\" is unavailable: could not resolve a saved path for attachment '{}'.]",
                attachment.kind, attachment.name, attachment.id
            ),
        };
        if out.is_empty() {
            out = context;
        } else {
            out.push_str("\n\n");
            out.push_str(&context);
        }
    }
    out
}

pub fn image_mime_from_bytes(bytes: &[u8]) -> Option<&'static str> {
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.starts_with(PNG) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::attachment::AttachmentKind;

    use super::*;

    fn saved(path: Option<&str>) -> SavedAttachment {
        SavedAttachment {
            attachment: Attachment {
                kind: AttachmentKind::File,
                id: "thr_1-abc-md".into(),
                name: "notes.md".into(),
                mime_type: "text/markdown".into(),
                size_bytes: 3,
                source: None,
            },
            path: path.map(PathBuf::from),
        }
    }

    #[test]
    fn lists_every_attachment_after_the_text_like_t3() {
        assert_eq!(
            prompt_text("Read this", &[saved(Some("/a/notes.md")), saved(None)]),
            "Read this\n\n[Attached file \"notes.md\" is saved at: /a/notes.md]\n\n[Attached file \"notes.md\" is unavailable: could not resolve a saved path for attachment 'thr_1-abc-md'.]"
        );
        assert_eq!(
            prompt_text("", &[saved(Some("/a/notes.md"))]),
            "[Attached file \"notes.md\" is saved at: /a/notes.md]"
        );
    }

    #[test]
    fn sniffs_image_signatures() {
        assert_eq!(image_mime_from_bytes(b"GIF89a..."), Some("image/gif"));
        assert_eq!(
            image_mime_from_bytes(b"RIFF\0\0\0\0WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(
            image_mime_from_bytes(&[0xff, 0xd8, 0xff, 0xe0]),
            Some("image/jpeg")
        );
        assert_eq!(image_mime_from_bytes(b"plain"), None);
    }
}
