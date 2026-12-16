use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_protocol::attachment::{
    AttachmentKind, AttachmentRejection, MAX_IMAGE_BYTES, check_upload, workspace_image_mime,
};
use s1_protocol::ops::AttachmentUploadParams;

pub fn check_single_message(size_bytes: u64) -> Result<(), AttachmentRejection> {
    if size_bytes > MAX_IMAGE_BYTES {
        return Err(AttachmentRejection::TooLarge);
    }
    Ok(())
}

pub fn upload_params(
    name: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<(AttachmentKind, AttachmentUploadParams), AttachmentRejection> {
    check_single_message(bytes.len() as u64)?;
    let kind = check_upload(mime_type, bytes.len() as u64)?;
    Ok((
        kind,
        AttachmentUploadParams {
            name: name.to_owned(),
            mime_type: mime_type.to_ascii_lowercase(),
            data_base64: STANDARD.encode(bytes),
        },
    ))
}

pub fn attachment_mime(name: &str, reported: &str) -> String {
    if reported.is_empty() || reported == "application/octet-stream" {
        let mime = workspace_image_mime(name).unwrap_or_else(|| {
            if name.to_ascii_lowercase().ends_with(".pdf") {
                "application/pdf"
            } else {
                "application/octet-stream"
            }
        });
        mime.to_owned()
    } else {
        reported.to_ascii_lowercase()
    }
}

pub fn data_url(mime_type: &str, bytes: &[u8]) -> String {
    format!("data:{mime_type};base64,{}", STANDARD.encode(bytes))
}

pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn path_from_uri(uri: &str) -> Option<std::path::PathBuf> {
    url::Url::parse(uri)
        .ok()
        .filter(|url| url.scheme() == "file")?
        .to_file_path()
        .ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn uri_of_path(path: &std::path::Path) -> Option<String> {
    Some(url::Url::from_file_path(path).ok()?.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_message_carries_any_type_of_file_within_its_size_limit() {
        let (kind, file) = upload_params("notes.md", "text/markdown", b"notes").unwrap();
        assert_eq!(kind, AttachmentKind::File);
        assert_eq!(file.mime_type, "text/markdown");
        let (kind, params) = upload_params("shot.png", "image/PNG", b"png").unwrap();
        assert_eq!(kind, AttachmentKind::Image);
        assert_eq!(params.mime_type, "image/png");
        assert_eq!(params.data_base64, "cG5n");
        let (kind, _) = upload_params("a.svg", "image/svg+xml", b"<svg/>").unwrap();
        assert_eq!(kind, AttachmentKind::File);
        let big = vec![0; MAX_IMAGE_BYTES as usize + 1];
        assert_eq!(
            upload_params("big.png", "image/png", &big),
            Err(AttachmentRejection::TooLarge)
        );
    }

    #[test]
    fn names_without_a_type_are_typed_by_extension() {
        assert_eq!(attachment_mime("a.JPG", ""), "image/jpeg");
        assert_eq!(
            attachment_mime("a.png", "application/octet-stream"),
            "image/png"
        );
        assert_eq!(attachment_mime("a.bin", ""), "application/octet-stream");
        assert_eq!(file_name("/Users/me/Shot 1.png"), "Shot 1.png");
    }

    #[test]
    fn dropped_file_urls_become_paths() {
        let path = std::env::temp_dir().join("Shot 1.png");
        let uri = url::Url::from_file_path(&path).unwrap().to_string();
        assert!(uri.contains("Shot%201.png"), "{uri}");
        assert_eq!(uri_of_path(&path), Some(uri.clone()));
        assert_eq!(path_from_uri(&uri), Some(path));
        assert_eq!(path_from_uri("https://example.com/a.png"), None);
    }
}
