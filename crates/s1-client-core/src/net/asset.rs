use s1_protocol::asset::{AssetLocation, AssetUrlParams};
use s1_protocol::{ErrorCode, Timestamp};
use url::Url;

const RENEW_MS: Timestamp = 60_000;

pub fn cache_key(env: &str, params: &AssetUrlParams) -> Result<String, ErrorCode> {
    s1_protocol::conditional::digest(&(env, params)).map_err(|error| error.code)
}

pub fn refresh_at(location: &AssetLocation) -> Timestamp {
    location.expires_at.saturating_sub(RENEW_MS)
}

pub fn address(location: &AssetLocation) -> Result<Url, ErrorCode> {
    checked_url(&location.url)
}

pub fn same_port(a: &str, b: &str) -> bool {
    let port = |url: &str| Url::parse(url).ok()?.port();
    port(a).is_some_and(|a| port(b) == Some(a))
}

fn checked_url(address: &str) -> Result<Url, ErrorCode> {
    let url = Url::parse(address).map_err(|_| ErrorCode::InvalidParams)?;
    if url.scheme() != "http"
        || url.host_str() != Some("127.0.0.1")
        || url.port().is_none_or(|port| port == 0)
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().starts_with("/api/assets/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ErrorCode::InvalidParams);
    }
    Ok(url)
}

pub use super::pipe::Pipe as AssetStream;

pub async fn request_stream(
    session: &super::SessionHandle,
    address: &str,
    range: Option<&str>,
    if_range: Option<&str>,
    head: bool,
) -> Result<AssetStream, ErrorCode> {
    let url = checked_url(address)?;
    let port = url.port().ok_or(ErrorCode::InvalidParams)?;
    let method = if head { "HEAD" } else { "GET" };
    let mut request = format!(
        "{method} {} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n",
        url.path()
    );
    for (name, value) in [("Range", range), ("If-Range", if_range)] {
        if let Some(value) = value {
            if value.len() > 256 || value.chars().any(char::is_control) {
                return Err(ErrorCode::InvalidParams);
            }
            request.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    request.push_str("\r\n");
    let stream = AssetStream::open(session, port)
        .await
        .map_err(|_| ErrorCode::Disconnected)?;
    stream
        .write(request.as_bytes())
        .await
        .map_err(|_| ErrorCode::Disconnected)?;
    Ok(stream)
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn forwarded(
    location: &AssetLocation,
    forwarding: std::sync::Arc<tokio::sync::Mutex<super::forward::Forwarding>>,
) -> Result<String, ErrorCode> {
    let mut url = address(location)?;
    let port = url.port().ok_or(ErrorCode::InvalidParams)?;
    let ports = forwarding
        .lock()
        .await
        .sync(&[port].into(), &[])
        .await
        .map_err(|_| ErrorCode::Disconnected)?;
    url.set_port(Some(*ports.get(&port).ok_or(ErrorCode::Disconnected)?))
        .map_err(|()| ErrorCode::InvalidParams)?;
    Ok(url.into())
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn save(
    location: &AssetLocation,
    destination: &std::path::Path,
) -> Result<(), ErrorCode> {
    use tokio::io::AsyncWriteExt;

    let url = address(location)?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ErrorCode::Internal)?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| ErrorCode::Disconnected)?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length() != Some(location.size_bytes)
    {
        return Err(ErrorCode::NotFound);
    }
    let directory = destination.parent().ok_or(ErrorCode::InvalidParams)?;
    let temp = tempfile::NamedTempFile::new_in(directory).map_err(|_| ErrorCode::Internal)?;
    let (file, path) = temp.into_parts();
    let mut out = tokio::fs::File::from_std(file);
    let mut left = location.size_bytes;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ErrorCode::Disconnected)?
    {
        left = left
            .checked_sub(chunk.len() as u64)
            .ok_or(ErrorCode::InvalidParams)?;
        out.write_all(&chunk)
            .await
            .map_err(|_| ErrorCode::Internal)?;
    }
    if left != 0 {
        return Err(ErrorCode::Disconnected);
    }
    out.sync_all().await.map_err(|_| ErrorCode::Internal)?;
    drop(out);
    path.persist(destination).map_err(|_| ErrorCode::Internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::asset::{AssetPurpose, AssetSubject, PreviewKind};

    #[test]
    fn capabilities_are_specific_to_env_and_purpose_and_renew_before_expiry() {
        let mut params = AssetUrlParams {
            subject: AssetSubject::Workspace {
                thread_id: s1_protocol::ThreadId::from_raw("thread"),
                path: "recording.mp4".into(),
            },
            purpose: AssetPurpose::View,
        };
        let view = cache_key("local", &params).unwrap();
        assert_ne!(view, cache_key("remote", &params).unwrap());
        params.purpose = AssetPurpose::Download;
        assert_ne!(view, cache_key("local", &params).unwrap());
        let mut asset = AssetLocation {
            url: "http://127.0.0.1:12345/api/assets/token/name".into(),
            kind: PreviewKind::Video,
            mime_type: "video/mp4".into(),
            size_bytes: 2,
            expires_at: 120_000,
            revision: None,
            local_path: None,
        };
        assert_eq!(refresh_at(&asset), 60_000);
        assert!(address(&asset).is_ok());
        for invalid in [
            "file:///tmp/name",
            "http://other.example/api/assets/token/name",
            "http://127.0.0.1:12345/mcp",
        ] {
            asset.url = invalid.into();
            assert!(address(&asset).is_err());
        }
    }
}
