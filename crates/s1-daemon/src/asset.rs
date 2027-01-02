mod cover;
mod pictures;
mod sources;

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bytes::Bytes;
use futures_util::TryStreamExt;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt, Empty, StreamBody, combinators::BoxBody};
use hyper::{body::Frame, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use s1_protocol::asset::{
    AssetLocation, AssetPurpose, AssetSubject, AssetUrlParams, PreviewKind, preview_type,
};
use s1_protocol::ops::AttachmentImageParams;
use s1_protocol::platform::canonicalize;
use s1_protocol::{ErrorCode, RpcError, Timestamp};
use s1_provider::attachment::image_mime_from_bytes;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::TcpListener;
use tokio::sync::OnceCell;
use tokio_util::io::ReaderStream;

use crate::engine::{Engine, blocking};
use crate::workbench::files;

const PREFIX: &str = "/api/assets/";
const SIGNING_DOMAIN: &[u8] = b"s1-asset-v1\0";
const TTL_MS: Timestamp = 3_600_000;
const HTML_POLICY: &str = "sandbox allow-scripts; default-src 'none'; base-uri 'none'; form-action 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval' https: blob:; style-src 'self' 'unsafe-inline' https:; img-src 'self' https: data: blob:; font-src 'self' https: data:; media-src 'self' https: data: blob:; connect-src https: wss: data: blob:; frame-src https:; worker-src blob:";
type Body = BoxBody<Bytes, io::Error>;

pub(crate) struct Assets {
    port: OnceCell<u16>,
    covers: pictures::Pictures,
    sources: pictures::Pictures,
    internet: sources::Internet,
}

impl Default for Assets {
    fn default() -> Self {
        Self {
            port: OnceCell::default(),
            covers: pictures::Pictures::new("covers", cover::LIMIT_BYTES),
            sources: pictures::Pictures::new("sources", sources::LIMIT_BYTES),
            internet: sources::Internet::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Grant {
    path: PathBuf,
    identity: String,
    expires_at: Timestamp,
    name: String,
    mime: String,
    download: bool,
    dependencies: bool,
}

struct Granted {
    grant: Grant,
    kind: PreviewKind,
    size_bytes: u64,
    revision: String,
}

struct Opened {
    file: File,
    metadata: Metadata,
    identity: String,
}

impl Opened {
    fn revision(&self) -> io::Result<String> {
        let modified = self
            .metadata
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Ok(format!(
            "{}-{}-{}",
            self.identity,
            self.metadata.len(),
            modified.as_nanos()
        ))
    }

    fn image_mime(&mut self) -> Option<&'static str> {
        let mut head = [0; 12];
        self.file.read_exact(&mut head).ok()?;
        image_mime_from_bytes(&head)
    }
}

fn open(path: &Path) -> io::Result<Opened> {
    if !path.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || canonicalize(path)? != path {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        let current = path.metadata()?;
        if (metadata.dev(), metadata.ino()) != (current.dev(), current.ino()) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        format!("{}-{}", metadata.dev(), metadata.ino())
    };
    #[cfg(windows)]
    let identity = format!("{:?}", file_id::get_file_id(path)?);
    Ok(Opened {
        file,
        metadata,
        identity,
    })
}

impl Engine {
    pub(crate) async fn asset_url(
        self: &Arc<Self>,
        params: AssetUrlParams,
    ) -> Result<AssetLocation, RpcError> {
        if matches!(
            params.purpose,
            AssetPurpose::Cover | AssetPurpose::DarkCover | AssetPurpose::Logo
        ) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let granted = self.granted(params).await?;
        self.asset_location(granted).await
    }

    async fn granted(self: &Arc<Self>, params: AssetUrlParams) -> Result<Granted, RpcError> {
        let session = self.caller()?.session;
        let engine = self.clone();
        blocking(move || engine.asset_grant(params, session.as_deref())).await?
    }

    async fn asset_location(self: &Arc<Self>, granted: Granted) -> Result<AssetLocation, RpcError> {
        let Granted {
            grant,
            kind,
            size_bytes,
            revision,
        } = granted;
        let local = self.caller()?.session.is_none();
        let payload =
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&grant).map_err(RpcError::internal)?);
        let signature = self.mcp().attachments.sign(SIGNING_DOMAIN, &payload);
        let port = self
            .assets
            .port
            .get_or_try_init(|| async {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
                let port = listener.local_addr()?.port();
                tokio::spawn(serve(Arc::downgrade(self), listener, self.closing()));
                Ok::<_, io::Error>(port)
            })
            .await
            .map_err(RpcError::internal)?;
        let name = encoded(&grant.name);
        Ok(AssetLocation {
            url: format!("http://127.0.0.1:{port}{PREFIX}{payload}.{signature}/{name}"),
            kind,
            mime_type: grant.mime,
            size_bytes,
            expires_at: grant.expires_at,
            revision: Some(revision),
            local_path: (local && grant.download)
                .then(|| grant.path.to_string_lossy().into_owned()),
        })
    }

    fn asset_grant(
        &self,
        params: AssetUrlParams,
        session: Option<&str>,
    ) -> Result<Granted, RpcError> {
        let workspace = matches!(params.subject, AssetSubject::Workspace { .. });
        let (path, name, hint) = match params.subject {
            AssetSubject::Workspace { thread_id, path } => {
                (self.thread_file(&thread_id, &path)?, path, String::new())
            }
            AssetSubject::Attachment {
                thread_id,
                attachment_id,
                name,
                mime_type,
            } => {
                if !self.store().may_claim(&attachment_id, session)? {
                    return Err(ErrorCode::InsufficientScope.into());
                }
                let path = self.attachment_path(&AttachmentImageParams {
                    thread_id,
                    attachment_id,
                })?;
                let parent =
                    canonicalize(self.mcp().attachments.dir()).map_err(|_| ErrorCode::NotFound)?;
                let path = parent.join(path.file_name().ok_or(ErrorCode::NotFound)?);
                (path, name, mime_type)
            }
            AssetSubject::Source { .. } => return Err(ErrorCode::InvalidParams.into()),
        };
        let original = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ErrorCode::InvalidParams)?;
        let name = name
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .unwrap_or(original);
        if name.len() > 1024 || name.chars().any(char::is_control) || hint.len() > 256 {
            return Err(ErrorCode::InvalidParams.into());
        }
        let mut file = open(&path).map_err(|_| RpcError::not_found("file", name))?;
        let (kind, mut mime) = if workspace {
            s1_protocol::asset::workspace_preview(original)
        } else {
            preview_type(original, &hint)
        };
        if kind == PreviewKind::Image
            && let Some(actual) = file.image_mime()
        {
            actual.clone_into(&mut mime);
        }
        let revision = file.revision().map_err(RpcError::internal)?;
        let download = params.purpose == AssetPurpose::Download;
        let grant = Grant {
            name: name.to_owned(),
            path,
            identity: file.identity,
            expires_at: self.clock().now_ms() + TTL_MS,
            mime,
            download,
            dependencies: workspace && kind == PreviewKind::Html && !download,
        };
        Ok(Granted {
            grant,
            kind,
            size_bytes: file.metadata.len(),
            revision,
        })
    }

    fn open_asset(&self, target: &str) -> Option<(Grant, Opened)> {
        let (token, suffix) = target.strip_prefix(PREFIX)?.split_once('/')?;
        let payload = self
            .mcp()
            .attachments
            .verified_payload(SIGNING_DOMAIN, token)?;
        let mut grant: Grant = serde_json::from_slice(&payload).ok()?;
        if grant.expires_at <= self.clock().now_ms() {
            return None;
        }
        let relative = percent_decode_str(suffix).decode_utf8().ok()?;
        let file = open(&grant.path).ok()?;
        if file.identity != grant.identity {
            return None;
        }
        if relative == grant.name {
            return Some((grant, file));
        }
        if !grant.dependencies {
            return None;
        }
        grant.mime = dependency_mime(&relative)?;
        let parent = grant.path.parent()?;
        let path = files::resolve(parent, &relative).ok()?;
        if path != parent.join(relative.as_ref())
            || self.host_access(&self.home()).refuses(parent, &path)
        {
            return None;
        }
        let dependency = open(&path).ok()?;
        Some((grant, dependency))
    }
}

fn encoded(name: &str) -> String {
    const ENCODE: &percent_encoding::AsciiSet =
        &NON_ALPHANUMERIC.remove(b'.').remove(b'-').remove(b'_');
    utf8_percent_encode(name, ENCODE).to_string()
}

fn dependency_mime(path: &str) -> Option<String> {
    if path.contains(['\\', '\0', ':'])
        || path.split('/').any(|s| s.is_empty() || s.starts_with('.'))
    {
        return None;
    }
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "woff" | "woff2" | "otf" | "ttf" => Some(format!("font/{ext}")),
        "avif" | "gif" | "ico" | "jpeg" | "jpg" | "png" | "svg" | "webp" | "m4v" | "mp4"
        | "ogv" | "webm" | "aac" | "flac" | "m4a" | "mp3" | "oga" | "ogg" | "opus" | "wav"
        | "css" | "js" | "mjs" | "htm" | "html" | "pdf" => Some(preview_type(path, "").1),
        _extension => None,
    }
}

async fn serve(
    engine: Weak<Engine>,
    listener: TcpListener,
    mut closing: tokio::sync::watch::Receiver<bool>,
) {
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            _ = closing.changed() => return,
            Some(result) = tasks.join_next() => {
                if let Err(error) = result {
                    tracing::warn!("asset request task failed: {error}");
                }
                continue;
            }
            accepted = listener.accept() => accepted,
        };
        let (stream, _) = match accepted {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!("asset listener failed: {error}");
                continue;
            }
        };
        let engine = engine.clone();
        tasks.spawn(async move {
            let handler = service_fn(move |request| respond(engine.clone(), request));
            if let Err(error) = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), handler)
                .await
            {
                tracing::debug!("asset connection ended: {error}");
            }
        });
    }
}

fn empty() -> Body {
    Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed()
}

async fn respond(
    engine: Weak<Engine>,
    request: Request<hyper::body::Incoming>,
) -> io::Result<Response<Body>> {
    let mut response = Response::builder()
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return response
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body(empty())
            .map_err(io::Error::other);
    }
    let path = request.uri().path().to_owned();
    let opened = tokio::task::spawn_blocking(move || engine.upgrade()?.open_asset(&path))
        .await
        .map_err(io::Error::other)?;
    let Some((grant, file)) = opened else {
        return response
            .status(StatusCode::NOT_FOUND)
            .body(empty())
            .map_err(io::Error::other);
    };
    let size = file.metadata.len();
    let modified = file.metadata.modified()?;
    let stamp = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let etag = format!("\"{}\"", file.revision()?);
    let date = httpdate::fmt_http_date(std::time::UNIX_EPOCH + stamp);
    response = response
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, &etag)
        .header(header::LAST_MODIFIED, &date)
        .header(header::CONTENT_TYPE, &grant.mime);
    if grant.download {
        let value = format!("attachment; filename*=UTF-8''{}", encoded(&grant.name));
        response = response.header(header::CONTENT_DISPOSITION, value);
    }
    if grant.mime == "text/html" {
        response = response.header(header::CONTENT_SECURITY_POLICY, HTML_POLICY);
    } else if grant.mime != "application/pdf" {
        response = response.header(
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        );
    }
    let headers = request.headers();
    let mut range = 0..size;
    if headers
        .get(header::IF_RANGE)
        .is_none_or(|value| value == &etag || value == &date)
        && let Some(value) = headers.get(header::RANGE)
    {
        let Some(selected) = value.to_str().ok().and_then(|s| byte_range(s, size)) else {
            return response
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(empty())
                .map_err(io::Error::other);
        };
        range = selected;
        response = response.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{size}", range.start, range.end - 1),
        );
    }
    let len = range.end - range.start;
    let body = if request.method() == Method::HEAD || len == 0 {
        empty()
    } else {
        let mut file = tokio::fs::File::from_std(file.file);
        file.seek(io::SeekFrom::Start(range.start)).await?;
        StreamBody::new(ReaderStream::with_capacity(file.take(len), 64 * 1024).map_ok(Frame::data))
            .boxed()
    };
    response
        .header(header::CONTENT_LENGTH, len)
        .body(body)
        .map_err(io::Error::other)
}

fn byte_range(header: &str, size: u64) -> Option<std::ops::Range<u64>> {
    let (from, through) = header.strip_prefix("bytes=")?.split_once('-')?;
    let range = if from.is_empty() {
        size.saturating_sub(through.parse().ok()?)..size
    } else {
        let end = if through.is_empty() {
            size
        } else {
            through.parse::<u64>().ok()?.saturating_add(1).min(size)
        };
        from.parse().ok()?..end
    };
    (!range.is_empty()).then_some(range)
}
