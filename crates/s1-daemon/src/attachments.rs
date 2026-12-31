mod document;
pub(crate) mod receive;

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use tokio::time::Instant;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use s1_protocol::attachment::{Attachment, AttachmentKind, AttachmentRejection};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::clock::Clock;
use crate::engine::configured_home;
use crate::sync::LockExt;

pub const PENDING_SEGMENT: &str = "pending";
pub const UPLOAD_PREFIX: &str = "/api/attachments/upload/";
const UPLOAD_TTL_MS: i64 = 600_000;
const OWNER_TTL_MS: i64 = (24 * 60 + 10) * 60 * 1000;
const PENDING_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const UNOWNED_MAX_AGE: Duration = Duration::from_secs(2 * 24 * 60 * 60);
const SWEEP_EVERY: Duration = Duration::from_secs(15 * 60);
const THREAD_SEGMENT_MAX: usize = 80;
const IMAGE_EXTENSIONS: [&str; 12] = [
    ".avif", ".bmp", ".gif", ".heic", ".heif", ".ico", ".jpeg", ".jpg", ".png", ".svg", ".tiff",
    ".webp",
];

type HmacSha256 = Hmac<Sha256>;

pub fn dir(home: &Path) -> PathBuf {
    configured_home(home).map_or_else(
        || std::env::temp_dir().join("s1code-attachments"),
        |home| home.join("attachments"),
    )
}

fn image_extension_for_mime(mime_type: &str) -> Option<&'static str> {
    Some(match mime_type.to_ascii_lowercase().as_str() {
        "image/avif" => ".avif",
        "image/bmp" => ".bmp",
        "image/gif" => ".gif",
        "image/heic" => ".heic",
        "image/heif" => ".heif",
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/png" => ".png",
        "image/svg+xml" => ".svg",
        "image/tiff" => ".tiff",
        "image/webp" => ".webp",
        _ => return None,
    })
}

fn image_extension(mime_type: &str, name: &str) -> String {
    if let Some(extension) = image_extension_for_mime(mime_type) {
        return extension.to_owned();
    }
    let from_name = name
        .trim()
        .rsplit_once('.')
        .map(|(_, ext)| format!(".{}", ext.to_ascii_lowercase()))
        .filter(|ext| ext.len() <= 9 && ext[1..].bytes().all(|b| b.is_ascii_alphanumeric()));
    match from_name {
        Some(ext) if IMAGE_EXTENSIONS.contains(&ext.as_str()) => ext,
        _ => ".bin".to_owned(),
    }
}

pub fn file_extension(name: &str) -> String {
    let extension = Path::new(name)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_ascii_lowercase()));
    match extension {
        Some(ext)
            if ext != ".part"
                && (2..=11).contains(&ext.len())
                && ext[1..]
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) =>
        {
            ext
        }
        _ => ".bin".to_owned(),
    }
}

fn id_suffix(extension: Option<&str>) -> String {
    match extension {
        None => String::new(),
        Some(ext) => {
            let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
            if (1..=10).contains(&normalized.len())
                && normalized
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            {
                format!("-{normalized}")
            } else {
                "-bin".to_owned()
            }
        }
    }
}

pub fn thread_segment(thread: &ThreadId) -> Option<String> {
    let lowered = thread.as_str().trim().to_lowercase();
    let mut segment = String::new();
    for ch in lowered.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            if ch == '-' && segment.ends_with('-') {
                continue;
            }
            segment.push(ch);
        } else if !segment.ends_with('-') {
            segment.push('-');
        }
    }
    let trimmed: String = segment
        .trim_matches(|c| c == '-' || c == '_')
        .chars()
        .take(THREAD_SEGMENT_MAX)
        .collect();
    let trimmed = trimmed.trim_end_matches(['-', '_']);
    match trimmed {
        "" => None,
        PENDING_SEGMENT => Some("_pending".to_owned()),
        other => Some(other.to_owned()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedId {
    segment: String,
    extension: Option<String>,
}

fn is_segment(text: &str) -> bool {
    !text.is_empty()
        && text.split('-').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(part, len)| part.len() == len && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn parse_id(id: &str) -> Option<ParsedId> {
    if id.is_empty() || id.contains(['/', '.', '\\']) {
        return None;
    }
    let lowered = id.to_ascii_lowercase();
    let parts: Vec<&str> = lowered.split('-').collect();
    for uuid_at in (1..parts.len()).rev() {
        if uuid_at + 5 > parts.len() {
            continue;
        }
        let uuid = parts[uuid_at..uuid_at + 5].join("-");
        let rest = &parts[uuid_at + 5..];
        let extension = match rest {
            [] => None,
            [ext]
                if (1..=10).contains(&ext.len())
                    && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
            {
                Some((*ext).to_owned())
            }
            _ => continue,
        };
        let segment = parts[..uuid_at].join("-");
        if is_uuid(&uuid) && is_segment(&segment) {
            return Some(ParsedId { segment, extension });
        }
    }
    None
}

fn segment_file_id(segment: &str, extension: Option<&str>) -> String {
    format!("{segment}-{}{}", uuid::Uuid::new_v4(), id_suffix(extension))
}

pub fn thread_file_id(thread: &ThreadId, extension: &str) -> Option<String> {
    Some(segment_file_id(&thread_segment(thread)?, Some(extension)))
}

pub fn is_pending(id: &str) -> bool {
    parse_id(id).is_some_and(|parsed| parsed.segment == PENDING_SEGMENT)
}

pub fn relative_path(attachment: &Attachment) -> String {
    match attachment.kind {
        AttachmentKind::Image => format!(
            "{}{}",
            attachment.id,
            image_extension(&attachment.mime_type, &attachment.name)
        ),
        AttachmentKind::File => format!("{}{}", attachment.id, file_extension(&attachment.name)),
    }
}

pub fn path_of(dir: &Path, attachment: &Attachment) -> Option<PathBuf> {
    parse_id(&attachment.id)?;
    Some(dir.join(relative_path(attachment)))
}

pub(crate) fn partial_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.part"))
}

pub(crate) fn discard_pending(dir: &Path, id: &str) {
    if is_pending(id)
        && let Some(path) = path_by_id(dir, id)
    {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(sidecar(&path));
    }
}

pub fn path_by_id(dir: &Path, id: &str) -> Option<PathBuf> {
    let parsed = parse_id(id)?;
    if let Some(ext) = parsed.extension {
        let path = dir.join(format!("{id}.{ext}"));
        return path.exists().then_some(path);
    }
    IMAGE_EXTENSIONS
        .iter()
        .chain(std::iter::once(&".bin"))
        .map(|ext| dir.join(format!("{id}{ext}")))
        .find(|path| path.exists())
}

pub fn ensure_svg_name(name: &str, mime_type: &str) -> String {
    let svg = mime_type.eq_ignore_ascii_case("image/svg+xml")
        || name.to_ascii_lowercase().ends_with(".svg");
    if svg && !name.to_ascii_lowercase().ends_with(".svg") {
        format!("{name}.svg")
    } else {
        name.to_owned()
    }
}

fn pending_id(kind: AttachmentKind, name: &str) -> String {
    match kind {
        AttachmentKind::Image => segment_file_id(PENDING_SEGMENT, None),
        AttachmentKind::File => segment_file_id(PENDING_SEGMENT, Some(&file_extension(name))),
    }
}

pub(crate) fn pending_attachment(
    name: &str,
    mime_type: &str,
    size_bytes: u64,
) -> Result<Attachment, AttachmentRejection> {
    let kind = s1_protocol::attachment::check_upload(mime_type, size_bytes)?;
    Ok(Attachment {
        kind,
        id: pending_id(kind, name),
        name: name.to_owned(),
        mime_type: mime_type.to_ascii_lowercase(),
        size_bytes,
        source: None,
    })
}

pub(crate) fn store_pending(
    dir: &Path,
    attachment: &Attachment,
    bytes: &[u8],
) -> Result<(), AttachmentRejection> {
    let target = dir.join(relative_path(attachment));
    let part = dir.join(format!("{}.{}.part", attachment.id, uuid::Uuid::new_v4()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&part, bytes))
        .and_then(|()| std::fs::rename(&part, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return Err(AttachmentRejection::PersistFailed);
    }
    read_text(&target);
    Ok(())
}

pub(crate) fn accept_partial(
    dir: &Path,
    attachment: &Attachment,
) -> Result<(), AttachmentRejection> {
    let kind = s1_protocol::attachment::check_upload(&attachment.mime_type, attachment.size_bytes)?;
    if kind != attachment.kind || !is_pending(&attachment.id) {
        return Err(AttachmentRejection::Unavailable);
    }
    let target = dir.join(relative_path(attachment));
    let holds = |path: &Path| {
        std::fs::symlink_metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.len() == attachment.size_bytes)
    };
    let part = partial_path(dir, &attachment.id);
    if holds(&target) {
        let _ = std::fs::remove_file(&part);
        return Ok(());
    }
    if !holds(&part) {
        return Err(AttachmentRejection::Unreadable);
    }
    std::fs::rename(&part, &target).map_err(|_| AttachmentRejection::PersistFailed)?;
    read_text(&target);
    Ok(())
}

pub(crate) fn read_text(stored: &Path) {
    let text = std::panic::catch_unwind(|| document::extract(stored)).unwrap_or_else(|_| {
        tracing::warn!("reading the text of an attached document failed");
        None
    });
    if let Some(text) = text
        && let Err(error) = std::fs::write(sidecar(stored), text)
    {
        tracing::warn!(%error, "the text of an attached document was not saved");
    }
}

pub(crate) fn text_of(stored: &Path) -> Option<PathBuf> {
    Some(sidecar(stored)).filter(|text| text.exists())
}

pub(crate) fn forget(dir: &Path, attachment: &Attachment) {
    if let Some(path) = path_of(dir, attachment) {
        let _ = std::fs::remove_file(sidecar(&path));
        let _ = std::fs::remove_file(path);
    }
}

fn link_or_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(drop))
}

pub fn readable_by(id: &str, thread: Option<&ThreadId>) -> bool {
    parse_id(id).is_some_and(|parsed| {
        parsed.segment == PENDING_SEGMENT
            || thread.is_some_and(|thread| Some(parsed.segment) == thread_segment(thread))
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    pub kind: AttachmentKind,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Claims {
    version: u8,
    kind: String,
    #[serde(rename = "type")]
    pub upload_kind: AttachmentKind,
    pub attachment_id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub expires_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub attachment_id: String,
    pub relative_url: String,
    pub expires_at: Timestamp,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DiscardError {
    #[error("Only the caller that prepared a pending upload can discard it.")]
    NotOwner,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ClaimError {
    #[error("Duplicate attachment ids are not allowed.")]
    Duplicate,
    #[error("Attachment '{name}' cannot be sent: {reason}.")]
    Rejected { name: String, reason: &'static str },
    #[error("Failed to claim attachment '{0}' for this thread.")]
    Copy(String),
}

struct Owner {
    key: String,
    issued_at: Timestamp,
}

#[derive(Default)]
struct State {
    owners: HashMap<String, Owner>,
    swept: HashMap<PathBuf, Instant>,
}

#[derive(Default)]
pub struct Attachments {
    clock: Clock,
    home: Mutex<PathBuf>,
    key: OnceLock<[u8; 32]>,
    state: Mutex<State>,
}

fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).expect("system randomness unavailable");
    key
}

fn load_key(home: &Path) -> [u8; 32] {
    let Some(home) = configured_home(home) else {
        return random_key();
    };
    let path = home.join("secrets").join("asset-access-signing-key");
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return key;
    }
    let key = random_key();
    let written = std::fs::create_dir_all(path.parent().unwrap_or(home)).and_then(|()| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&path)?.write_all(&key)
    });
    if let Err(err) = written {
        tracing::warn!("attachment signing key not persisted: {err}");
    }
    key
}

impl Attachments {
    pub(crate) fn with_clock(clock: Clock) -> Self {
        Self {
            clock,
            ..Self::default()
        }
    }

    pub fn with_home(home: impl Into<PathBuf>) -> Self {
        let attachments = Self::default();
        attachments.set_home(home.into());
        attachments
    }

    pub fn set_home(&self, home: PathBuf) {
        *self.home.locked() = home;
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.home.locked().clone()
    }

    pub fn dir(&self) -> PathBuf {
        dir(&self.home())
    }

    fn mac(&self) -> HmacSha256 {
        let key = self.key.get_or_init(|| load_key(&self.home()));
        HmacSha256::new_from_slice(key).expect("hmac accepts any key length")
    }

    pub(crate) fn sign(&self, usage: &[u8], payload: &str) -> String {
        let mut mac = self.mac();
        mac.update(usage);
        mac.update(payload.as_bytes());
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    pub(crate) fn verified_payload(&self, usage: &[u8], token: &str) -> Option<Vec<u8>> {
        let (payload, signature) = token.split_once('.')?;
        let mut mac = self.mac();
        mac.update(usage);
        mac.update(payload.as_bytes());
        mac.verify_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?)
            .ok()?;
        URL_SAFE_NO_PAD.decode(payload).ok()
    }

    pub fn prepare(&self, owner: &str, upload: Upload) -> Prepared {
        let now = self.clock.now_ms();
        let dir = self.dir();
        self.sweep(&dir);
        let name = match upload.kind {
            AttachmentKind::File => ensure_svg_name(&upload.name, &upload.mime_type),
            AttachmentKind::Image => upload.name,
        };
        let attachment_id = pending_id(upload.kind, &name);
        let expires_at = now + UPLOAD_TTL_MS;
        let claims = Claims {
            version: 1,
            kind: "attachment-upload".into(),
            upload_kind: upload.kind,
            attachment_id: attachment_id.clone(),
            name,
            mime_type: upload.mime_type,
            size_bytes: upload.size_bytes,
            expires_at,
        };
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap_or_default());
        let signature = self.sign(b"", &payload);
        let mut state = self.state.locked();
        state
            .owners
            .retain(|_, owner| now - owner.issued_at <= OWNER_TTL_MS);
        state.owners.insert(
            attachment_id.clone(),
            Owner {
                key: owner.to_owned(),
                issued_at: now,
            },
        );
        Prepared {
            attachment_id,
            relative_url: format!("{UPLOAD_PREFIX}{payload}.{signature}"),
            expires_at,
        }
    }

    pub fn verify(&self, token: &str) -> Option<Claims> {
        let claims: Claims = serde_json::from_slice(&self.verified_payload(b"", token)?).ok()?;
        (claims.version == 1
            && claims.kind == "attachment-upload"
            && claims.expires_at > self.clock.now_ms())
        .then_some(claims)
    }

    pub fn discard(&self, owner: &str, id: &str) -> Result<(), DiscardError> {
        let mut state = self.state.locked();
        if state.owners.get(id).is_none_or(|entry| entry.key != owner) {
            return Err(DiscardError::NotOwner);
        }
        discard_pending(&self.dir(), id);
        state.owners.remove(id);
        Ok(())
    }

    pub(crate) fn sweep(&self, dir: &Path) {
        {
            let mut state = self.state.locked();
            let now = Instant::now();
            if state
                .swept
                .get(dir)
                .is_some_and(|last| now.duration_since(*last) < SWEEP_EVERY)
            {
                return;
            }
            state.swept.insert(dir.to_path_buf(), now);
        }
        sweep_stale(dir, self.clock.now());
    }
}

fn sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".txt");
    PathBuf::from(name)
}

fn id_of_entry(entry: &str) -> Option<&str> {
    let base = match entry.strip_suffix(".txt") {
        Some(stem) if stem.contains('.') => stem,
        _ => entry,
    };
    let (id, _) = base.rsplit_once('.')?;
    (!id.is_empty() && !id.contains('.')).then_some(id)
}

pub fn sweep_stale(dir: &Path, now: SystemTime) -> usize {
    remove_aged(dir, now, PENDING_MAX_AGE, |name| {
        name.ends_with(".part") || id_of_entry(name).is_some_and(is_pending)
    })
}

pub(crate) fn drop_orphans(
    home: &Path,
    store: &crate::store::Store,
    now: SystemTime,
) -> crate::store::StoreResult<usize> {
    if configured_home(home).is_none() {
        return Ok(0);
    }
    let owners: std::collections::HashSet<String> = store
        .thread_ids()?
        .iter()
        .filter_map(thread_segment)
        .collect();
    Ok(remove_aged(&dir(home), now, UNOWNED_MAX_AGE, |name| {
        id_of_entry(name)
            .and_then(parse_id)
            .is_some_and(|id| id.segment != PENDING_SEGMENT && !owners.contains(&id.segment))
    }))
}

fn remove_aged(
    dir: &Path,
    now: SystemTime,
    max_age: Duration,
    select: impl Fn(&str) -> bool,
) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut deleted = 0;
    for entry in entries.flatten() {
        if !select(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > max_age);
        if stale && std::fs::remove_file(entry.path()).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

pub fn final_path(dir: &Path, claims: &Claims) -> PathBuf {
    let attachment = Attachment {
        kind: claims.upload_kind,
        id: claims.attachment_id.clone(),
        name: claims.name.clone(),
        mime_type: claims.mime_type.clone(),
        size_bytes: claims.size_bytes,
        source: None,
    };
    dir.join(relative_path(&attachment))
}

pub fn same_file(path: &Path, size: u64, digest: &[u8]) -> bool {
    std::fs::read(path).is_ok_and(|bytes| {
        bytes.len() as u64 == size && Sha256::digest(&bytes).as_slice() == digest
    })
}

pub(crate) fn resolve(
    store: &crate::store::Store,
    thread: &ThreadId,
    requested: &[Attachment],
) -> crate::store::StoreResult<Option<Vec<Attachment>>> {
    if requested.iter().all(|file| is_pending(&file.id)) {
        return Ok(Some(requested.to_vec()));
    }
    let mut stored = HashMap::new();
    for item in store.attachment_items(thread)? {
        if let s1_protocol::item::ItemBody::UserMsg { attachments, .. } = item.body {
            for file in attachments {
                stored.insert(file.id.clone(), file);
            }
        }
    }
    Ok(requested
        .iter()
        .map(|file| {
            if is_pending(&file.id) {
                Some(file.clone())
            } else {
                stored.get(&file.id).cloned()
            }
        })
        .collect())
}

pub(crate) fn claim_new(
    dir: &Path,
    thread: &ThreadId,
    resolved: &mut [Attachment],
) -> Result<Vec<Attachment>, ClaimError> {
    let claimed = claim_selected(dir, thread, resolved, |file| is_pending(&file.id))?;
    for (file, stored) in resolved
        .iter_mut()
        .filter(|file| is_pending(&file.id))
        .zip(&claimed)
    {
        file.clone_from(stored);
    }
    Ok(claimed)
}

pub fn claim(
    dir: &Path,
    thread: &ThreadId,
    attachments: &[Attachment],
) -> Result<Vec<Attachment>, ClaimError> {
    claim_selected(dir, thread, attachments, |_| true)
}

fn claim_selected(
    dir: &Path,
    thread: &ThreadId,
    attachments: &[Attachment],
    select: impl Fn(&Attachment) -> bool,
) -> Result<Vec<Attachment>, ClaimError> {
    let mut seen = std::collections::HashSet::new();
    if !attachments
        .iter()
        .all(|attachment| seen.insert(attachment.id.as_str()))
    {
        return Err(ClaimError::Duplicate);
    }
    let mut copied: Vec<PathBuf> = Vec::new();
    let result = attachments
        .iter()
        .filter(|file| select(file))
        .map(|attachment| claim_one(dir, thread, attachment, &mut copied))
        .collect::<Result<Vec<_>, _>>();
    if result.is_err() {
        for path in copied {
            let _ = std::fs::remove_file(path);
        }
    }
    result
}

fn claim_one(
    dir: &Path,
    thread: &ThreadId,
    attachment: &Attachment,
    copied: &mut Vec<PathBuf>,
) -> Result<Attachment, ClaimError> {
    let reject = |reason: &'static str| ClaimError::Rejected {
        name: attachment.name.clone(),
        reason,
    };
    let parsed = parse_id(&attachment.id).ok_or_else(|| reject("invalid attachment id"))?;
    let segment = thread_segment(thread).ok_or_else(|| reject("invalid thread id"))?;
    if parsed.segment != PENDING_SEGMENT {
        return Err(reject("attachment must be a pending upload"));
    }
    let current = path_by_id(dir, &attachment.id)
        .ok_or_else(|| reject("attachment not found (removed or expired)"))?;
    let final_id = segment_file_id(&segment, parsed.extension.as_deref());
    let current_ext = current
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    let planned = dir.join(format!("{final_id}{current_ext}"));
    let size = std::fs::metadata(&current)
        .map_err(|_| ClaimError::Rejected {
            name: attachment.name.clone(),
            reason: "attachment not found",
        })?
        .len();
    if size != attachment.size_bytes {
        return Err(reject("stored size does not match"));
    }
    let name = match attachment.kind {
        AttachmentKind::File => ensure_svg_name(&attachment.name, &attachment.mime_type),
        AttachmentKind::Image => attachment.name.clone(),
    };
    let normalized = Attachment {
        id: final_id,
        name,
        mime_type: attachment.mime_type.to_ascii_lowercase(),
        ..attachment.clone()
    };
    if dir.join(relative_path(&normalized)) != planned {
        return Err(reject("attachment type does not match the upload"));
    }
    link_or_copy(&current, &planned).map_err(|_| ClaimError::Copy(attachment.name.clone()))?;
    copied.push(planned.clone());
    let text = sidecar(&current);
    if text.exists() {
        let target = sidecar(&planned);
        link_or_copy(&text, &target).map_err(|_| ClaimError::Copy(attachment.name.clone()))?;
        copied.push(target);
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(kind: AttachmentKind, name: &str, mime_type: &str) -> Upload {
        Upload {
            kind,
            name: name.into(),
            mime_type: mime_type.into(),
            size_bytes: 3,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn pending_uploads_get_an_id_and_an_expiry() {
        let home = tempfile::tempdir().unwrap();
        let start = std::time::UNIX_EPOCH + Duration::from_secs(1);
        let attachments = Attachments::with_clock(Clock::fixed(start));
        attachments.set_home(home.path().to_owned());
        let image =
            attachments.prepare("thr_a", upload(AttachmentKind::Image, "a.png", "image/png"));
        assert!(is_pending(&image.attachment_id));
        assert_eq!(image.attachment_id.len(), "pending-".len() + 36);
        assert_eq!(image.expires_at, 601_000);
        let file = attachments.prepare(
            "thr_a",
            upload(AttachmentKind::File, "Notes.MD", "text/markdown"),
        );
        assert!(
            file.attachment_id.ends_with("-md"),
            "{}",
            file.attachment_id
        );
        let odd = attachments.prepare(
            "thr_a",
            upload(AttachmentKind::File, "x.part", "text/plain"),
        );
        assert!(odd.attachment_id.ends_with("-bin"));
        let svg = attachments.prepare(
            "thr_a",
            upload(AttachmentKind::File, "logo", "image/svg+xml"),
        );
        assert!(svg.attachment_id.ends_with("-svg"));
    }

    #[tokio::test(start_paused = true)]
    async fn tokens_verify_and_expire() {
        let home = tempfile::tempdir().unwrap();
        let start = std::time::UNIX_EPOCH + Duration::from_secs(1);
        let attachments = Attachments::with_clock(Clock::fixed(start));
        attachments.set_home(home.path().to_owned());
        let prepared =
            attachments.prepare("thr_a", upload(AttachmentKind::Image, "a.png", "image/png"));
        let token = prepared.relative_url.strip_prefix(UPLOAD_PREFIX).unwrap();
        let claims = attachments.verify(token).unwrap();
        assert_eq!(claims.attachment_id, prepared.attachment_id);
        let (payload, _) = token.split_once('.').unwrap();
        assert!(attachments.verify(&format!("{payload}.AAAA")).is_none());
        assert!(attachments.verify(payload).is_none());
        tokio::time::advance(Duration::from_millis(UPLOAD_TTL_MS as u64 - 1)).await;
        assert!(attachments.verify(token).is_some());
        tokio::time::advance(Duration::from_millis(1)).await;
        assert!(attachments.verify(token).is_none());
        assert_eq!(
            std::fs::read(home.path().join("secrets/asset-access-signing-key"))
                .unwrap()
                .len(),
            32
        );
    }

    #[test]
    fn files_go_with_their_deleted_chat_and_no_other() {
        let home = tempfile::tempdir().unwrap();
        let store = crate::store::Store::open(&crate::store::Store::path(home.path())).unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let chat = || {
            let thread = crate::store::fixtures::new_thread(project.project_id.clone());
            store.create_thread(thread, 1).unwrap().thread_id
        };
        let (kept, gone) = (chat(), chat());
        let folder = dir(home.path());
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: String| {
            let path = folder.join(name);
            std::fs::write(&path, "x").unwrap();
            path
        };
        let named = |thread: &ThreadId| thread_file_id(thread, "html").unwrap();
        let stays = [
            file(format!("{}.html", named(&kept))),
            file(format!("{}.png", pending_id(AttachmentKind::Image, "a"))),
            file("notes.html".to_owned()),
        ];
        let goes = file(format!("{}.html", named(&gone)));
        store.delete_thread(&gone).unwrap();
        let now = SystemTime::now();
        assert_eq!(drop_orphans(home.path(), &store, now).unwrap(), 0);
        let later = now + UNOWNED_MAX_AGE + Duration::from_secs(1);
        assert_eq!(drop_orphans(home.path(), &store, later).unwrap(), 1);
        assert!(!goes.exists());
        assert!(stays.iter().all(|path| path.exists()));
    }

    #[test]
    fn stored_images_are_pending_claimable_and_scoped_to_their_thread() {
        let home = tempfile::tempdir().unwrap();
        let dir = dir(home.path());
        let image = pending_attachment("Shot.png", "image/PNG", 3).unwrap();
        store_pending(&dir, &image, b"png").unwrap();
        assert!(is_pending(&image.id));
        assert_eq!(image.mime_type, "image/png");
        assert_eq!(
            std::fs::read(path_by_id(&dir, &image.id).unwrap()).unwrap(),
            b"png"
        );
        let thread = ThreadId::from_raw("thr_a");
        assert!(readable_by(&image.id, None));
        let claimed = claim(&dir, &thread, std::slice::from_ref(&image)).unwrap();
        assert!(readable_by(&claimed[0].id, Some(&thread)));
        assert!(!readable_by(&claimed[0].id, None));
        assert!(!readable_by(
            &claimed[0].id,
            Some(&ThreadId::from_raw("thr_b"))
        ));
        assert!(!readable_by("../secrets", Some(&thread)));
        assert_eq!(
            pending_attachment("a.svg", "image/svg+xml", 6)
                .unwrap()
                .kind,
            AttachmentKind::File
        );
        assert_eq!(
            pending_attachment("a.png", "image/png", 0),
            Err(AttachmentRejection::Unreadable)
        );
    }

    #[test]
    fn only_the_preparer_discards() {
        let home = tempfile::tempdir().unwrap();
        let attachments = Attachments::with_home(home.path());
        let prepared =
            attachments.prepare("thr_a", upload(AttachmentKind::File, "n.txt", "text/plain"));
        let path = dir(home.path()).join(format!("{}.txt", prepared.attachment_id));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(
            attachments.discard("thr_b", &prepared.attachment_id),
            Err(DiscardError::NotOwner)
        );
        attachments
            .discard("thr_a", &prepared.attachment_id)
            .unwrap();
        assert!(!path.exists());
        assert_eq!(
            attachments.discard("thr_a", &prepared.attachment_id),
            Err(DiscardError::NotOwner)
        );
    }

    #[test]
    fn thread_segments_are_safe() {
        assert_eq!(
            thread_segment(&ThreadId::from_raw("thr_ABC")).as_deref(),
            Some("thr_abc")
        );
        assert_eq!(
            thread_segment(&ThreadId::from_raw("--a b//c__")).as_deref(),
            Some("a-b-c")
        );
        assert_eq!(
            thread_segment(&ThreadId::from_raw("pending")).as_deref(),
            Some("_pending")
        );
        assert_eq!(thread_segment(&ThreadId::from_raw("///")), None);
    }

    #[test]
    fn claims_copy_pending_files_into_the_thread() {
        let home = tempfile::tempdir().unwrap();
        let dir = dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let id = format!("pending-{}-md", uuid::Uuid::new_v4());
        std::fs::write(dir.join(format!("{id}.md")), "abc").unwrap();
        let pending = Attachment {
            kind: AttachmentKind::File,
            id: id.clone(),
            name: "notes.md".into(),
            mime_type: "Text/Markdown".into(),
            size_bytes: 3,
            source: None,
        };
        let thread = ThreadId::from_raw("thr_X1");
        let claimed = claim(&dir, &thread, std::slice::from_ref(&pending)).unwrap();
        assert!(claimed[0].id.starts_with("thr_x1-") && claimed[0].id.ends_with("-md"));
        assert_eq!(claimed[0].mime_type, "text/markdown");
        assert_eq!(
            std::fs::read_to_string(path_of(&dir, &claimed[0]).unwrap()).unwrap(),
            "abc"
        );
        assert!(dir.join(format!("{id}.md")).exists());
        assert_eq!(
            claim(&dir, &thread, &[pending.clone(), pending.clone()]),
            Err(ClaimError::Duplicate)
        );
        let wrong = Attachment {
            size_bytes: 9,
            ..pending
        };
        assert_eq!(
            claim(&dir, &thread, &[wrong]).unwrap_err().to_string(),
            "Attachment 'notes.md' cannot be sent: stored size does not match."
        );
        assert_eq!(
            claim(&dir, &thread, &[claimed[0].clone()])
                .unwrap_err()
                .to_string(),
            "Attachment 'notes.md' cannot be sent: attachment must be a pending upload."
        );
    }

    #[test]
    fn a_handed_over_file_is_accepted_once_complete_and_keeps_its_text() {
        let home = tempfile::tempdir().unwrap();
        let dir = dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let body = br"{\rtf1 Quarterly plan}";
        let plan = pending_attachment("plan.rtf", "application/rtf", body.len() as u64).unwrap();
        let part = partial_path(&dir, &plan.id);
        assert_eq!(
            accept_partial(&dir, &plan),
            Err(AttachmentRejection::Unreadable)
        );
        std::fs::write(&part, &body[..4]).unwrap();
        assert_eq!(
            accept_partial(&dir, &plan),
            Err(AttachmentRejection::Unreadable)
        );
        std::fs::write(&part, body).unwrap();
        accept_partial(&dir, &plan).unwrap();
        accept_partial(&dir, &plan).unwrap();
        assert!(!part.exists());
        let foreign = Attachment {
            id: plan.id.replace("pending", "thr_a"),
            ..plan.clone()
        };
        assert_eq!(
            accept_partial(&dir, &foreign),
            Err(AttachmentRejection::Unavailable)
        );

        let thread = ThreadId::from_raw("thr_a");
        let claimed = claim(&dir, &thread, std::slice::from_ref(&plan)).unwrap();
        let stored = path_of(&dir, &claimed[0]).unwrap();
        let text = text_of(&stored).unwrap();
        assert_eq!(std::fs::read_to_string(&text).unwrap(), "Quarterly plan\n");
        discard_pending(&dir, &plan.id);
        assert_eq!(std::fs::read(&stored).unwrap(), body);
        forget(&dir, &claimed[0]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn sweeps_only_stale_pending_files() {
        let home = tempfile::tempdir().unwrap();
        let dir = dir(home.path());
        std::fs::create_dir_all(&dir).unwrap();
        let pending = format!("pending-{}.png", uuid::Uuid::new_v4());
        let kept = format!("thr_a-{}.png", uuid::Uuid::new_v4());
        let start = std::time::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        let attachments = Attachments::with_clock(Clock::fixed(start));
        attachments.set_home(home.path().to_owned());
        let partial = "a.png.1234.part";
        for file in [&pending, &kept, partial] {
            std::fs::File::create(dir.join(file))
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(start))
                .unwrap();
        }
        attachments.sweep(&dir);
        assert!(dir.join(&pending).exists());
        assert!(dir.join(partial).exists());
        tokio::time::advance(PENDING_MAX_AGE + Duration::from_secs(1)).await;
        attachments.sweep(&dir);
        assert!(!dir.join(pending).exists());
        assert!(!dir.join(partial).exists());
        assert!(dir.join(kept).exists());
    }
}
