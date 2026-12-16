use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Seek as _, SeekFrom, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http::{HeaderMap, Request, StatusCode, header};
use hyper::body::Incoming;
use s1_protocol::attachment::{
    Attachment, AttachmentRejection, Coverage, MAX_UPLOAD_BYTES, UploadGrant, UploadReceipt,
};
use s1_protocol::model::Timestamp;
use s1_protocol::ops::AttachmentPrepareParams;
use s1_protocol::remote::{Grants, Scope, UPLOAD_OFFSET};
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::{RwLock, Semaphore};

use super::{AuthError, Origin, Reply, dpop, json, random_token, rejected};
use crate::attachments::receive::{Arriving, Broken, drain};
use crate::attachments::{self, partial_path};
use crate::engine::{Engine, blocking, rejected_attachment};
use crate::store::uploads::{NewUpload, Room, Upload};
use crate::sync::LockExt;

const BASE_TTL_MS: i64 = 600_000;
const LONGEST_TTL_MS: i64 = 24 * 60 * 60 * 1000;
const SLOWEST_BYTES_PER_MS: u64 = 8;
const DEVICE_FILES: u64 = 256;
const DEVICE_BYTES: u64 = 10 * MAX_UPLOAD_BYTES;
const DISK_RESERVE: u64 = 64 * 1024 * 1024;
const MAX_NAME: usize = 1024;
const REQUESTS: usize = 16;

#[derive(Default)]
struct Transfer {
    round: u64,
    opened: bool,
    covered: Coverage,
}

impl Transfer {
    fn start_over(&mut self) {
        *self = Self {
            round: self.round + 1,
            ..Self::default()
        };
    }
}

struct Entry {
    transfer: Arc<RwLock<Transfer>>,
    expires: Timestamp,
}

pub(crate) struct Transfers {
    entries: Mutex<HashMap<String, Entry>>,
    requests: Semaphore,
}

impl Default for Transfers {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            requests: Semaphore::new(REQUESTS),
        }
    }
}

impl Transfers {
    fn open(&self, upload: &Upload, now: Timestamp) -> Arc<RwLock<Transfer>> {
        let mut entries = self.entries.locked();
        entries.retain(|_, entry| entry.expires > now);
        entries
            .entry(upload.attachment.id.clone())
            .or_insert_with(|| Entry {
                transfer: Arc::default(),
                expires: upload.expires,
            })
            .transfer
            .clone()
    }

    fn find(&self, id: &str) -> Option<Arc<RwLock<Transfer>>> {
        self.entries
            .locked()
            .get(id)
            .map(|entry| entry.transfer.clone())
    }
}

enum Refusal {
    Auth(AuthError),
    Attachment(AttachmentRejection),
    Interrupted,
    Busy,
}

impl<E: Into<AuthError>> From<E> for Refusal {
    fn from(error: E) -> Self {
        Self::Auth(error.into())
    }
}

impl From<Broken> for Refusal {
    fn from(broken: Broken) -> Self {
        match broken {
            Broken::Interrupted => Self::Interrupted,
            Broken::Oversized(_) => AuthError::Request.into(),
        }
    }
}

impl Refusal {
    fn disk(error: &std::io::Error) -> Self {
        Self::Attachment(match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => AttachmentRejection::DiskFull,
            kind => {
                tracing::warn!(?kind, "storing an uploaded attachment failed");
                AttachmentRejection::PersistFailed
            }
        })
    }

    fn reply(self) -> Result<Reply, AuthError> {
        match self {
            Self::Auth(error) => Err(error),
            Self::Attachment(reason) => {
                let status = if reason == AttachmentRejection::DiskFull {
                    StatusCode::INSUFFICIENT_STORAGE
                } else {
                    StatusCode::INTERNAL_SERVER_ERROR
                };
                rejected(status, reason.as_str())
            }
            Self::Interrupted => rejected(StatusCode::REQUEST_TIMEOUT, "interrupted"),
            Self::Busy => rejected(
                StatusCode::SERVICE_UNAVAILABLE,
                ErrorCode::ServerBusy.as_str(),
            ),
        }
    }
}

pub(crate) async fn prepare(
    engine: &Arc<Engine>,
    session: &str,
    params: AttachmentPrepareParams,
) -> Result<UploadGrant, RpcError> {
    let attachment =
        attachments::pending_attachment(&params.name, &params.mime_type, params.size_bytes)
            .map_err(rejected_attachment)?;
    let token = random_token().map_err(super::management::rpc_error)?;
    let expires_at = reserve(engine, session, &attachment, Some(&dpop::digest(&token))).await?;
    Ok(UploadGrant {
        attachment,
        token,
        expires_at,
        path: None,
    })
}

pub(crate) async fn hand_over(
    engine: &Arc<Engine>,
    params: AttachmentPrepareParams,
) -> Result<UploadGrant, RpcError> {
    let attachment =
        attachments::pending_attachment(&params.name, &params.mime_type, params.size_bytes)
            .map_err(rejected_attachment)?;
    let now = engine.clock().now_ms();
    if room(engine, &attachment)
        .await?
        .is_some_and(|free| free < attachment.size_bytes)
    {
        return Err(rejected_attachment(AttachmentRejection::DiskFull));
    }
    let path = partial_path(&engine.mcp().attachments.dir(), &attachment.id);
    Ok(UploadGrant {
        expires_at: expiry(now, &attachment),
        token: String::new(),
        path: Some(path.to_string_lossy().into_owned()),
        attachment,
    })
}

async fn room(engine: &Arc<Engine>, attachment: &Attachment) -> Result<Option<u64>, RpcError> {
    if attachment.name.len() > MAX_NAME {
        return Err(ErrorCode::InvalidParams.into());
    }
    let host = engine.clone();
    let free = blocking(move || {
        let files = &host.mcp().attachments;
        let dir = files.dir();
        files.sweep(&dir);
        std::fs::create_dir_all(&dir).map(|()| crate::host::free_space(&dir))
    })
    .await?
    .map_err(|_| rejected_attachment(AttachmentRejection::PersistFailed))?;
    Ok(free.map(|free| free.saturating_sub(DISK_RESERVE)))
}

fn expiry(now: Timestamp, attachment: &Attachment) -> Timestamp {
    now + (BASE_TTL_MS + (attachment.size_bytes / SLOWEST_BYTES_PER_MS) as i64).min(LONGEST_TTL_MS)
}

pub(crate) async fn reserve(
    engine: &Arc<Engine>,
    session: &str,
    attachment: &Attachment,
    token: Option<&str>,
) -> Result<Timestamp, RpcError> {
    let disk = room(engine, attachment).await?;
    let now = engine.clock().now_ms();
    let expires = expiry(now, attachment);
    engine
        .store()
        .begin_upload(
            NewUpload {
                attachment,
                session,
                token,
                now,
                expires,
            },
            &Room {
                files: DEVICE_FILES,
                bytes: DEVICE_BYTES,
                disk,
            },
        )?
        .map_err(rejected_attachment)?;
    Ok(expires)
}

pub(crate) async fn discard(
    engine: &Engine,
    session: Option<&str>,
    ids: &[String],
) -> Result<(), RpcError> {
    let dir = engine.mcp().attachments.dir();
    for id in ids.iter().filter(|id| attachments::is_pending(id)) {
        let transfer = engine
            .remote
            .get()
            .and_then(|origin| origin.uploads.find(id));
        let mut held = match &transfer {
            Some(transfer) => Some(transfer.write().await),
            None => None,
        };
        if engine.store().discard_upload(id, session)? {
            if let Some(transfer) = &mut held {
                transfer.start_over();
            }
            attachments::discard_pending(&dir, id);
            let _ = std::fs::remove_file(partial_path(&dir, id));
        }
        drop(held);
    }
    Ok(())
}

fn authorized(engine: &Engine, token: &str) -> Result<Upload, AuthError> {
    let now = engine.clock().now_ms();
    let upload = engine
        .store()
        .upload(token, now)?
        .ok_or(AuthError::Invalid)?;
    engine
        .store()
        .live_until(
            &upload.session,
            &Grants::from_scopes(&[Scope::Operate]),
            now,
        )?
        .ok_or(AuthError::Invalid)?;
    Ok(upload)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then_some(token)
}

fn offset(headers: &HeaderMap) -> Option<u64> {
    headers.get(UPLOAD_OFFSET)?.to_str().ok()?.parse().ok()
}

pub(super) async fn receive(
    engine: &Engine,
    origin: &Origin,
    request: Request<Incoming>,
) -> Result<Reply, AuthError> {
    let (parts, mut body) = request.into_parts();
    let outcome = accept(engine, &origin.uploads, &parts.headers, &mut body).await;
    drain(&mut body).await;
    match outcome {
        Ok(received) => json(UploadReceipt { received }),
        Err(refusal) => refusal.reply(),
    }
}

async fn accept(
    engine: &Engine,
    transfers: &Transfers,
    headers: &HeaderMap,
    body: &mut Incoming,
) -> Result<u64, Refusal> {
    let _request = transfers
        .requests
        .try_acquire()
        .map_err(|_| Refusal::Busy)?;
    let token = dpop::digest(bearer(headers).ok_or(AuthError::Invalid)?);
    let upload = authorized(engine, &token)?;
    let size = upload.attachment.size_bytes;
    let start = offset(headers)
        .filter(|start| *start < size)
        .ok_or(AuthError::Request)?;
    if upload.stored {
        return Ok(size);
    }
    let dir = engine.mcp().attachments.dir();
    let part = partial_path(&dir, &upload.attachment.id);
    let transfer = transfers.open(&upload, engine.clock().now_ms());
    let piece = Piece::open(&transfer, &part, start)
        .await
        .map_err(|error| Refusal::disk(&error))?;
    let written = piece.fill(body, size - start).await;

    let mut transfer = transfer.write().await;
    let upload = match authorized(engine, &token) {
        Ok(upload) => upload,
        Err(error) => {
            restart(&mut transfer, &part).await;
            return Err(error.into());
        }
    };
    if upload.stored {
        return Ok(size);
    }
    if transfer.round != piece.round {
        return Err(Refusal::Interrupted);
    }
    let written = match written {
        Ok(written) => written,
        Err(refusal) => {
            if matches!(refusal, Refusal::Attachment(_)) {
                restart(&mut transfer, &part).await;
            }
            return Err(refusal);
        }
    };
    transfer.covered.add(start..start + written);
    let received = transfer.covered.received();
    if received == size {
        transfer.start_over();
        let target = dir.join(attachments::relative_path(&upload.attachment));
        tokio::fs::rename(&part, &target)
            .await
            .map_err(|error| Refusal::disk(&error))?;
        let id = &upload.attachment.id;
        if !engine.store().finish_upload(id, engine.clock().now_ms())? {
            attachments::discard_pending(&dir, id);
            return Err(AuthError::Invalid.into());
        }
        tokio::task::spawn_blocking(move || attachments::read_text(&target))
            .await
            .map_err(|_| AuthError::Request)?;
    }
    Ok(received)
}

struct Piece {
    transfer: Arc<RwLock<Transfer>>,
    round: u64,
    file: Arc<File>,
}

impl Piece {
    async fn open(
        transfer: &Arc<RwLock<Transfer>>,
        part: &Path,
        start: u64,
    ) -> std::io::Result<Self> {
        let mut held = transfer.write().await;
        let mut file = open_part(&mut held, part).await?;
        file.seek(SeekFrom::Start(start))?;
        Ok(Self {
            transfer: transfer.clone(),
            round: held.round,
            file: Arc::new(file),
        })
    }

    async fn fill(&self, body: &mut Incoming, limit: u64) -> Result<u64, Refusal> {
        let mut arriving = Arriving::new(body, limit);
        while let Some(chunk) = arriving.next().await? {
            self.write(chunk).await?;
        }
        match arriving.received {
            0 => Err(AuthError::Request.into()),
            written => Ok(written),
        }
    }

    async fn write(&self, chunk: Bytes) -> Result<(), Refusal> {
        let held = self.transfer.clone().read_owned().await;
        if held.round != self.round {
            return Err(Refusal::Interrupted);
        }
        let file = self.file.clone();
        tokio::task::spawn_blocking(move || {
            let written = (&*file).write_all(&chunk);
            drop(held);
            written
        })
        .await
        .map_err(std::io::Error::other)
        .flatten()
        .map_err(|error| Refusal::disk(&error))
    }
}

async fn restart(transfer: &mut Transfer, part: &Path) {
    transfer.start_over();
    if let Err(error) = tokio::fs::remove_file(part).await
        && error.kind() != ErrorKind::NotFound
    {
        tracing::warn!(%error, "an unfinished upload could not be removed");
    }
}

async fn open_part(transfer: &mut Transfer, part: &Path) -> std::io::Result<File> {
    let fresh = !transfer.opened;
    let opened = tokio::fs::OpenOptions::new()
        .write(true)
        .create(fresh)
        .truncate(fresh)
        .open(part)
        .await;
    match opened {
        Ok(file) => {
            transfer.opened = true;
            Ok(file.into_std().await)
        }
        Err(error) => {
            transfer.start_over();
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
