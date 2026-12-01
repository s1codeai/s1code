use std::convert::Infallible;
use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use s1_protocol::model::now_ms;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::attachments::{self, Claims};
use crate::engine::Engine;

type Reply = Response<BoxBody<Bytes, Infallible>>;

const DRAIN_LIMIT: u64 = 1024 * 1024;

fn text(status: StatusCode, body: impl Into<String>) -> Reply {
    let mut response = Response::new(Full::new(Bytes::from(body.into())).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn no_content() -> Reply {
    let mut response = Response::new(Empty::new().boxed());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
}

enum Failure {
    Size(u64, u64),
    Conflict,
    Persist,
}

impl Failure {
    fn reply(self) -> Reply {
        match self {
            Self::Size(got, want) => text(
                StatusCode::BAD_REQUEST,
                format!("Body was {got} bytes, expected {want}."),
            ),
            Self::Conflict => text(StatusCode::CONFLICT, "Attachment already uploaded."),
            Self::Persist => text(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist upload.",
            ),
        }
    }
}

pub async fn receive(engine: &Engine, token: &str, request: Request<Incoming>) -> Reply {
    let (parts, mut body) = request.into_parts();
    match accept(engine, token, &parts) {
        Ok(claims) => persist(engine, &claims, body).await,
        Err(rejection) => {
            drain(&mut body).await;
            rejection.reply()
        }
    }
}

enum Rejection {
    NotFound,
    LengthMismatch,
}

impl Rejection {
    fn reply(self) -> Reply {
        match self {
            Self::NotFound => text(StatusCode::NOT_FOUND, "Not Found"),
            Self::LengthMismatch => text(
                StatusCode::BAD_REQUEST,
                "Content-Length must match the upload size.",
            ),
        }
    }
}

fn accept(engine: &Engine, token: &str, parts: &http::request::Parts) -> Result<Claims, Rejection> {
    if parts.method != Method::POST {
        return Err(Rejection::NotFound);
    }
    let claims = engine
        .mcp()
        .attachments
        .verify(token, now_ms())
        .ok_or(Rejection::NotFound)?;
    if let Some(length) = parts.headers.get(header::CONTENT_LENGTH) {
        let matches = length
            .to_str()
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            == Some(claims.size_bytes);
        if !matches {
            return Err(Rejection::LengthMismatch);
        }
    }
    Ok(claims)
}

async fn persist(engine: &Engine, claims: &Claims, mut body: Incoming) -> Reply {
    let dir = engine.mcp().attachments.dir();
    let target = attachments::final_path(&dir, claims);
    let Some(file_name) = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        drain(&mut body).await;
        return text(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve attachment path.",
        );
    };
    let part = dir.join(format!("{file_name}.{}.part", uuid::Uuid::new_v4()));
    let outcome = store(&dir, &part, &target, claims, body).await;
    let _ = tokio::fs::remove_file(&part).await;
    match outcome {
        Ok(()) => no_content(),
        Err(failure) => failure.reply(),
    }
}

async fn store(
    dir: &Path,
    part: &PathBuf,
    target: &Path,
    claims: &Claims,
    mut body: Incoming,
) -> Result<(), Failure> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|_| Failure::Persist)?;
    let mut file = tokio::fs::File::create(part)
        .await
        .map_err(|_| Failure::Persist)?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            return Err(Failure::Persist);
        };
        let Ok(chunk) = frame.into_data() else {
            continue;
        };
        received += chunk.len() as u64;
        if received > claims.size_bytes {
            drain(&mut body).await;
            return Err(Failure::Size(received, claims.size_bytes));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|_| Failure::Persist)?;
    }
    if received != claims.size_bytes {
        return Err(Failure::Size(received, claims.size_bytes));
    }
    file.flush().await.map_err(|_| Failure::Persist)?;
    drop(file);
    let digest = hasher.finalize();
    publish(part, target, claims.size_bytes, &digest)
}

async fn drain(body: &mut Incoming) {
    let mut drained = 0u64;
    while drained <= DRAIN_LIMIT {
        match body.frame().await {
            Some(Ok(frame)) => {
                drained += frame.data_ref().map_or(0, |data| data.len() as u64);
            }
            _ => return,
        }
    }
}

fn publish(part: &Path, target: &Path, size: u64, digest: &[u8]) -> Result<(), Failure> {
    let existing = || {
        if attachments::same_file(target, size, digest) {
            Ok(())
        } else {
            Err(Failure::Conflict)
        }
    };
    match std::fs::hard_link(part, target) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => existing(),
        Err(_) => {
            let copied = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .and_then(|mut out| std::io::copy(&mut std::fs::File::open(part)?, &mut out));
            match copied {
                Ok(_) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => existing(),
                Err(_) => Err(Failure::Persist),
            }
        }
    }
}
